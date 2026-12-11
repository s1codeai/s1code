mod actions;
mod activity;
mod intent;
pub mod memory;
pub(crate) mod patrol;
pub mod schedule;
mod triage;

use std::sync::Arc;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ProjectId;
use s1_protocol::model::{Actor, CreationSource, ProjectSummary, ThreadSummary, Timestamp};
use s1_protocol::ops::{MessageSendParams, ThreadUpdateParams};
use s1_protocol::steward::{
    MAX_IDLE_THRESHOLD_MINUTES, MIN_IDLE_THRESHOLD_MINUTES, MIN_PATROL_INTERVAL_MINUTES, Proposal,
    ProposalStatus, StewardAskParams, StewardConfigureParams, StewardGetParams, StewardMemoryFiles,
    StewardMemoryTarget, StewardMemoryUpdateParams, StewardPatrolReport, StewardPatrolRunParams,
    StewardProposalActParams, StewardProposalAction, StewardRecord, StewardState, StewardStatus,
    StewardSummary,
};
use s1_protocol::{ErrorCode, RpcError};

use crate::engine::Engine;
use crate::scheduler::math::{
    initial_next_run, normalize_and_validate_schedule, validate_timezone,
};
use crate::store::NewThread;

impl Engine {
    pub(crate) fn resolve_steward_agent(
        &self,
        project: &ProjectSummary,
        record: &StewardRecord,
    ) -> String {
        if let Some(agent_id) = &record.agent_id {
            return agent_id.clone();
        }
        if let Some(agent_id) = &project.default_agent_id
            && self.known_agent(agent_id)
            && self.launcher().is_enabled(agent_id)
        {
            return agent_id.clone();
        }
        let agents = self.agents();
        for preferred in ["claude", "codex", "fake"] {
            if agents
                .iter()
                .any(|agent| agent.agent_id == preferred && agent.enabled)
            {
                return preferred.to_owned();
            }
        }
        agents
            .into_iter()
            .find(|agent| agent.enabled)
            .map(|agent| agent.agent_id)
            .unwrap_or_else(|| "claude".to_owned())
    }

    pub(crate) fn agent_supports_mcp(&self, agent_id: &str) -> bool {
        self.launcher()
            .capabilities(agent_id)
            .is_some_and(|caps| caps.mcp)
    }

    pub(crate) fn compute_steward_status(
        &self,
        record: &StewardRecord,
        open_proposal_count: u32,
    ) -> StewardStatus {
        if !record.enabled {
            return StewardStatus::Disabled;
        }
        if open_proposal_count > 0 {
            StewardStatus::NeedsAttention
        } else {
            StewardStatus::Idle
        }
    }

    pub(crate) fn refresh_steward_summary(
        &self,
        project_id: &ProjectId,
        now: Timestamp,
    ) -> Result<StewardSummary, RpcError> {
        self.store().project(project_id)?;
        let mut stored = self.store().ensure_steward(project_id, now)?;
        stored.record.status =
            self.compute_steward_status(&stored.record, stored.record.open_proposal_count);
        stored.record.updated_at = now;
        let saved = self
            .store()
            .upsert_steward(&stored.record, stored.last_digest.as_ref())?;
        let summary = saved.record.summary(saved.last_digest);
        self.hub().publish_env(&EnvEvent::StewardUpdated {
            summary: summary.clone(),
        });
        Ok(summary)
    }

    pub(crate) fn steward_summaries(&self) -> Result<Vec<StewardSummary>, RpcError> {
        let mut out = Vec::new();
        for mut stored in self.store().list_stewards()? {
            stored.record.status =
                self.compute_steward_status(&stored.record, stored.record.open_proposal_count);
            out.push(stored.record.summary(stored.last_digest));
        }
        Ok(out)
    }

    pub(crate) async fn ensure_steward_thread(
        &self,
        project_id: &ProjectId,
        now: Timestamp,
    ) -> Result<ThreadSummary, RpcError> {
        let project = self.store().project(project_id)?;
        if project.is_scratch() {
            return Err(RpcError::invalid_params("scratch project has no steward"));
        }
        let stored = self.store().ensure_steward(project_id, now)?;
        if let Some(thread_id) = &stored.record.thread_id
            && let Ok(existing) = self.store().thread(thread_id)
            && !existing.archived
        {
            if existing.organization.pinned_at.is_none() {
                let pinned = self.store().update_thread(
                    &ThreadUpdateParams {
                        pinned: Some(true),
                        ..ThreadUpdateParams::new(existing.thread_id.clone())
                    },
                    now,
                )?;
                self.hub().thread_upserted(&pinned);
                return Ok(pinned);
            }
            return Ok(existing);
        }
        let agent_id = self.resolve_steward_agent(&project, &stored.record);
        let caps = self.launcher().capabilities(&agent_id).ok_or_else(|| {
            RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent_id.as_str())
        })?;
        let agent_settings = self.settings().agent_or_default(&agent_id);
        let permission_mode = caps.narrow(self.settings().project_permission_mode(project_id));
        let thread = self.store().create_thread(
            NewThread {
                project_id: project_id.clone(),
                parent_thread_id: None,
                title: format!("{} Steward", project.name),
                agent_id,
                model_id: agent_settings.default_model,
                effort: agent_settings.default_effort,
                service_tier: None,
                permission_mode,
                interaction_mode: Default::default(),
                created_by: Actor::System,
                creation_source: CreationSource::Server,
            },
            now,
        )?;
        let pinned = self.store().update_thread(
            &ThreadUpdateParams {
                pinned: Some(true),
                ..ThreadUpdateParams::new(thread.thread_id)
            },
            now,
        )?;
        self.store()
            .set_steward_thread(project_id, Some(&pinned.thread_id), now)?;
        memory::ensure_memory_files(&self.home(), project_id)?;
        self.hub().thread_upserted(&pinned);
        Ok(pinned)
    }

    pub(crate) fn steward_get(&self, params: StewardGetParams) -> Result<StewardState, RpcError> {
        self.store().project(&params.project_id)?;
        let now = self.clock().now_ms();
        let mut stored = self.store().ensure_steward(&params.project_id, now)?;
        stored.record.status =
            self.compute_steward_status(&stored.record, stored.record.open_proposal_count);
        let proposals = self.store().list_proposals(&params.project_id)?;
        let memory = memory::read_memory_files(&self.home(), &params.project_id)?;
        Ok(StewardState {
            record: stored.record,
            proposals,
            digest: stored.last_digest,
            memory,
        })
    }

    fn validate_configure_params(
        &self,
        params: &StewardConfigureParams,
    ) -> Result<ProjectSummary, RpcError> {
        let project = self.store().project(&params.project_id)?;
        if project.is_scratch() {
            return Err(RpcError::invalid_params("scratch project has no steward"));
        }
        if let Some(interval) = params.patrol_interval_minutes
            && interval < MIN_PATROL_INTERVAL_MINUTES
        {
            return Err(RpcError::invalid_params(
                "patrol_interval_minutes must be at least 5",
            ));
        }
        if let Some(idle_minutes) = params.idle_threshold_minutes
            && !(MIN_IDLE_THRESHOLD_MINUTES..=MAX_IDLE_THRESHOLD_MINUTES).contains(&idle_minutes)
        {
            return Err(RpcError::invalid_params(
                "idle_threshold_minutes must be in 5..=1440",
            ));
        }
        if let Some(weekdays) = &params.weekdays
            && weekdays.iter().any(|day| *day > 6)
        {
            return Err(RpcError::invalid_params("weekdays must be in 0..=6"));
        }
        if let Some(timezone) = &params.timezone {
            validate_timezone(timezone)?;
        }
        if let Some(Some(schedule)) = &params.report_schedule {
            normalize_and_validate_schedule(schedule.clone())?;
        }
        if let Some(auto_approve) = &params.auto_approve
            && auto_approve.iter().any(|kind| !kind.allows_auto_approve())
        {
            return Err(RpcError::invalid_params(
                "auto_approve contains disallowed action kind",
            ));
        }
        if let Some(Some(agent_id)) = &params.agent_id {
            if !self.known_agent(agent_id) {
                return Err(
                    RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent_id.as_str())
                );
            }
            if !self.launcher().is_enabled(agent_id) {
                return Err(
                    RpcError::new(ErrorCode::AgentDisabled).with("agent_id", agent_id.as_str())
                );
            }
        }
        Ok(project)
    }

    fn apply_configure_params(
        &self,
        mut record: StewardRecord,
        params: StewardConfigureParams,
        now: Timestamp,
    ) -> Result<StewardRecord, RpcError> {
        let was_enabled = record.enabled;
        let mut report_dirty = false;
        if let Some(enabled) = params.enabled {
            record.enabled = enabled;
            if enabled && !was_enabled {
                report_dirty = true;
            }
        }
        if let Some(agent_id) = params.agent_id {
            record.agent_id = agent_id.filter(|id| !id.trim().is_empty());
        }
        if let Some(interval) = params.patrol_interval_minutes {
            record.patrol_interval_minutes = interval;
        }
        if let Some(weekdays) = params.weekdays {
            record.weekdays = weekdays;
        }
        if let Some(triage) = params.triage_enabled {
            record.triage_enabled = triage;
        }
        if let Some(auto_approve) = params.auto_approve {
            record.auto_approve = auto_approve;
        }
        if let Some(instruction) = params.instruction {
            record.instruction = instruction
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty());
        }
        if let Some(categories) = params.watch_categories {
            let mut deduped = Vec::new();
            for category in categories {
                if !deduped.contains(&category) {
                    deduped.push(category);
                }
            }
            record.watch_categories = deduped;
        }
        if let Some(idle_minutes) = params.idle_threshold_minutes {
            record.idle_threshold_minutes = idle_minutes;
        }
        if let Some(timezone) = params.timezone {
            record.timezone = timezone.trim().to_owned();
            report_dirty = true;
        }
        if let Some(schedule) = params.report_schedule {
            record.report_schedule = schedule.map(normalize_and_validate_schedule).transpose()?;
            record.last_report_scheduled_for = None;
            report_dirty = true;
        }
        if let Some(mode) = params.briefing_mode {
            record.briefing_mode = mode;
        }
        let _ = params.soul_directives;
        record.updated_at = now;
        record.next_patrol_at = if record.enabled {
            schedule::next_patrol_at(
                record.last_patrol_at.unwrap_or(now),
                record.patrol_interval_minutes,
                &record.weekdays,
                &record.timezone,
            )
        } else {
            None
        };
        record.next_report_at = if !record.enabled {
            None
        } else if let Some(schedule) = &record.report_schedule {
            if report_dirty || record.next_report_at.is_none() {
                let tz = validate_timezone(&record.timezone)?;
                initial_next_run(schedule, &tz, now)?
            } else {
                record.next_report_at
            }
        } else {
            None
        };
        record.status = self.compute_steward_status(&record, record.open_proposal_count);
        Ok(record)
    }

    pub(crate) async fn steward_configure(
        &self,
        params: StewardConfigureParams,
    ) -> Result<StewardState, RpcError> {
        self.validate_configure_params(&params)?;
        let now = self.clock().now_ms();
        let stored = self.store().ensure_steward(&params.project_id, now)?;
        let should_merge_soul = params.soul_directives.is_some() || params.instruction.is_some();
        let soul_directives = params.soul_directives.clone().unwrap_or_default();
        let record = self.apply_configure_params(stored.record, params.clone(), now)?;
        let mut saved = self
            .store()
            .upsert_steward(&record, stored.last_digest.as_ref())?;
        let mut memory = if saved.record.enabled {
            let thread = self.ensure_steward_thread(&params.project_id, now).await?;
            let memory = memory::ensure_memory_files(&self.home(), &params.project_id)?;
            saved = self.store().steward(&params.project_id)?.unwrap_or(saved);
            saved.record.thread_id = Some(thread.thread_id);
            saved.record.status =
                self.compute_steward_status(&saved.record, saved.record.open_proposal_count);
            memory
        } else {
            memory::read_memory_files(&self.home(), &params.project_id)?
        };
        if should_merge_soul && !self.home().as_os_str().is_empty() {
            let merged = memory::merge_soul_directives(
                &memory.soul,
                saved.record.instruction.as_deref(),
                &soul_directives,
            );
            memory = memory::write_memory_file(
                &self.home(),
                &params.project_id,
                StewardMemoryTarget::Soul,
                &merged,
            )?;
        }
        self.hub().publish_env(&EnvEvent::StewardUpdated {
            summary: saved.record.summary(saved.last_digest.clone()),
        });
        let proposals = self.store().list_proposals(&params.project_id)?;
        Ok(StewardState {
            record: saved.record,
            proposals,
            digest: saved.last_digest,
            memory,
        })
    }

    pub(crate) async fn steward_patrol(
        self: &Arc<Self>,
        params: StewardPatrolRunParams,
    ) -> Result<StewardPatrolReport, RpcError> {
        self.run_steward_patrol(&params.project_id, params.deliver_briefing)
            .await
    }

    pub(crate) async fn steward_proposal_act(
        self: &Arc<Self>,
        params: StewardProposalActParams,
    ) -> Result<Proposal, RpcError> {
        let proposal = self.store().proposal(&params.proposal_id)?;
        match params.action {
            StewardProposalAction::Approve => match proposal.status {
                ProposalStatus::Executing => Err(RpcError::new(ErrorCode::ThreadBusy)),
                ProposalStatus::Executed
                | ProposalStatus::AutoExecuted
                | ProposalStatus::Resolved
                | ProposalStatus::Dismissed => Err(RpcError::new(ErrorCode::AlreadyResolved)),
                ProposalStatus::Open | ProposalStatus::Snoozed | ProposalStatus::Failed => {
                    self.execute_proposal(&proposal, false).await
                }
            },
            StewardProposalAction::Dismiss { reason } => {
                self.dismiss_proposal(&params.proposal_id, reason.as_deref())
            }
            StewardProposalAction::Snooze { until } => {
                self.snooze_proposal(&params.proposal_id, until)
            }
        }
    }

    pub(crate) fn steward_memory_update(
        &self,
        params: StewardMemoryUpdateParams,
    ) -> Result<StewardMemoryFiles, RpcError> {
        let project = self.store().project(&params.project_id)?;
        if project.is_scratch() {
            return Err(RpcError::invalid_params("scratch project has no steward"));
        }
        memory::write_memory_file(
            &self.home(),
            &params.project_id,
            params.target,
            &params.content,
        )
    }

    pub(crate) async fn steward_ask(
        &self,
        params: StewardAskParams,
    ) -> Result<ThreadSummary, RpcError> {
        let now = self.clock().now_ms();
        let thread = self.ensure_steward_thread(&params.project_id, now).await?;
        let _ = self.refresh_steward_summary(&params.project_id, now)?;
        if let Some(prompt) = params.prompt.filter(|p| !p.trim().is_empty()) {
            self.accept_message(MessageSendParams {
                thread_id: thread.thread_id.clone(),
                client_msg_id: s1_protocol::ids::ClientMsgId::new(),
                text: prompt,
                fresh_context: false,
                context: None,
            })
            .await?;
        }
        self.store()
            .thread(&thread.thread_id)
            .map_err(RpcError::from)
    }
}
