use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::RpcError;
use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ProjectId;
use s1_protocol::model::Timestamp;
use s1_protocol::steward::{
    IssueTriage, ProposalPayload, ProposalStatus, StewardRecord, TriagePriority,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::memory::append_memory_note;
use crate::engine::Engine;
use crate::git::text_generation::TextGenerator;
use crate::sync::LockExt;

const MAX_TRIAGE_PER_PATROL: usize = 5;
const TRIAGE_TIMEOUT: Duration = Duration::from_secs(30);
const RATE_LIMIT_COOLDOWN_MS: i64 = 15 * 60_000;
const USAGE_QUOTA_THRESHOLD_PERCENT: u8 = 95;

#[derive(Deserialize)]
struct TriageOutput {
    priority: TriagePriority,
    #[serde(default)]
    duplicate_of: Option<u32>,
    summary: String,
}

fn triage_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"] },
            "duplicate_of": { "type": ["integer", "null"] },
            "summary": { "type": "string" }
        },
        "required": ["priority", "summary"],
        "additionalProperties": false
    })
}

fn triage_prompt(issue_number: u32, title: &str, url: &str, labels: &[String]) -> String {
    let labels = if labels.is_empty() {
        "none".to_owned()
    } else {
        labels.join(", ")
    };
    format!(
        "Triage GitHub issue #{issue_number} in read-only mode.\nTitle: {title}\nURL: {url}\nLabels: {labels}\nReturn JSON with priority (low|medium|high|urgent), optional duplicate_of issue number, and a concise 1-sentence summary."
    )
}

impl Engine {
    pub(super) fn triage_quota_ok(
        &self,
        project_id: &ProjectId,
        agent_id: &str,
        now: Timestamp,
    ) -> bool {
        if self
            .steward_triage_cooldowns
            .locked()
            .get(project_id)
            .is_some_and(|until| *until > now)
        {
            return false;
        }
        let Some(agent) = self
            .agents()
            .into_iter()
            .find(|agent| agent.agent_id == agent_id)
        else {
            return false;
        };
        if !agent.enabled {
            return false;
        }
        let exhausted = agent.limits.is_some_and(|limits| {
            limits
                .windows
                .iter()
                .any(|window| window.used_percent >= USAGE_QUOTA_THRESHOLD_PERCENT)
        });
        !exhausted
    }

    pub(super) async fn triage_new_issues(
        self: &Arc<Self>,
        project_id: &ProjectId,
        record: &StewardRecord,
        agent_id: &str,
        mcp_supported: bool,
        now: Timestamp,
    ) -> Result<u32, RpcError> {
        if !record.triage_enabled
            || !mcp_supported
            || !self.triage_quota_ok(project_id, agent_id, now)
        {
            return Ok(0);
        }
        let Some(_) = TextGenerator::for_agent(self.launcher(), agent_id) else {
            return Ok(0);
        };
        let project = self.store().project(project_id)?;
        let cwd = PathBuf::from(&project.workspace_root);
        let candidates: Vec<_> = self
            .store()
            .list_proposals(project_id)?
            .into_iter()
            .filter(|proposal| proposal.status == ProposalStatus::Open)
            .filter_map(|proposal| {
                if let ProposalPayload::NewIssue {
                    issue_number,
                    title,
                    url,
                    labels,
                    triage: None,
                } = proposal.payload
                {
                    Some((proposal.proposal_id, issue_number, title, url, labels))
                } else {
                    None
                }
            })
            .take(MAX_TRIAGE_PER_PATROL)
            .collect();
        if candidates.is_empty() {
            return Ok(0);
        }
        let mut triaged = 0u32;
        for (proposal_id, issue_number, title, url, labels) in candidates {
            let Some(generator) = TextGenerator::for_agent(self.launcher(), agent_id) else {
                break;
            };
            let prompt = triage_prompt(issue_number, &title, &url, &labels);
            let result = tokio::time::timeout(
                TRIAGE_TIMEOUT,
                generator.generate(cwd.clone(), prompt, triage_schema()),
            )
            .await;
            let value = match result {
                Ok(Ok(value)) => value,
                Ok(Err(error)) => {
                    tracing::warn!(project = %project_id, issue = issue_number, %error, "steward triage failed");
                    self.steward_triage_cooldowns.locked().insert(
                        project_id.clone(),
                        now.saturating_add(RATE_LIMIT_COOLDOWN_MS),
                    );
                    break;
                }
                Err(_) => {
                    tracing::warn!(project = %project_id, issue = issue_number, "steward triage timed out");
                    self.steward_triage_cooldowns.locked().insert(
                        project_id.clone(),
                        now.saturating_add(RATE_LIMIT_COOLDOWN_MS),
                    );
                    break;
                }
            };
            let Ok(parsed) = serde_json::from_value::<TriageOutput>(value) else {
                continue;
            };
            let triage = IssueTriage {
                priority: parsed.priority,
                duplicate_of: parsed.duplicate_of,
                summary: parsed.summary,
                triaged_at: now,
            };
            let note = format!(
                "triaged issue #{issue_number} [{}]: {}",
                triage.priority.as_str(),
                triage.summary
            );
            let updated = self
                .store()
                .set_proposal_triage(&proposal_id, triage, now)?;
            if let Err(error) = append_memory_note(&self.home(), project_id, &note) {
                tracing::warn!(project = %project_id, %error, "could not record triage memory note");
            }
            self.hub().publish_env(&EnvEvent::StewardProposalUpdated {
                proposal: Box::new(updated),
            });
            triaged += 1;
        }
        Ok(triaged)
    }
}
