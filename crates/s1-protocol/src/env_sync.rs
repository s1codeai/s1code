use std::collections::BTreeSet;
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    AgentInfo, ErrorCode, ProjectSummary, RpcError, ThreadId, model::ThreadSummary,
    ops::EnvSnapshot,
};

const BLOCK: usize = 16;
const MAX_BLOCKS: usize = 256;
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Resume {
    pub instance: String,
    pub hashes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_cursor: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_projects: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_agents: Option<String>,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct ThreadChanges {
    pub cursor: u64,
    pub after: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<ThreadId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reuse_projects: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reuse_agents: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotDelta {
    pub snapshot: EnvSnapshot,
    pub instance: String,
    pub reused: Vec<usize>,
    pub count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<ThreadChanges>,
}

pub struct Base {
    pub resume: Resume,
    threads: Vec<ThreadSummary>,
    members: Arc<BTreeSet<ThreadId>>,
    projects: Arc<Vec<ProjectSummary>>,
    agents: Arc<Vec<AgentInfo>>,
}

impl Default for Base {
    fn default() -> Self {
        Self {
            resume: Resume {
                thread_cursor: Some(0),
                ..Default::default()
            },
            threads: Vec::new(),
            members: Arc::default(),
            projects: Arc::default(),
            agents: Arc::default(),
        }
    }
}

pub struct Restored {
    pub snapshot: EnvSnapshot,
    pub removed: Option<Vec<ThreadId>>,
    pub base: Base,
}

fn hashes(threads: &[ThreadSummary]) -> Result<Vec<String>, RpcError> {
    if threads.len() > BLOCK * MAX_BLOCKS {
        return Ok(vec![]);
    }
    let mut size = 0;
    let mut hashes = Vec::new();
    for block in threads.chunks(BLOCK) {
        let bytes = serde_json::to_vec(block).map_err(RpcError::internal)?;
        size += bytes.len();
        if size > MAX_BYTES {
            return Ok(vec![]);
        }
        hashes.push(URL_SAFE_NO_PAD.encode(Sha256::digest(bytes)));
    }
    Ok(hashes)
}

fn list_digest<T: Serialize>(rows: &[T]) -> Result<Option<String>, RpcError> {
    if rows.is_empty() {
        return Ok(None);
    }
    let bytes = serde_json::to_vec(rows).map_err(RpcError::internal)?;
    Ok((512..=MAX_BYTES)
        .contains(&bytes.len())
        .then(|| URL_SAFE_NO_PAD.encode(Sha256::digest(bytes))))
}

fn omit_matching<T: Serialize>(rows: &mut Vec<T>, tag: &Option<String>) -> Result<bool, RpcError> {
    if tag.is_some() && list_digest(rows)? == *tag {
        *rows = Vec::new();
        return Ok(true);
    }
    Ok(false)
}

fn restore_list<T: Serialize + Clone>(
    rows: &mut Vec<T>,
    reuse: bool,
    saved: &Arc<Vec<T>>,
    tag: &mut Option<String>,
) -> Result<Arc<Vec<T>>, RpcError> {
    if reuse {
        if !rows.is_empty() || saved.is_empty() || tag.is_none() {
            return Err(ErrorCode::InvalidParams.into());
        }
        rows.clone_from(saved);
        return Ok(saved.clone());
    }
    *tag = list_digest(rows)?;
    Ok(if tag.is_some() {
        Arc::new(rows.clone())
    } else {
        Arc::default()
    })
}

impl SnapshotDelta {
    pub fn omit_known_lists(&mut self, base: &Resume) -> Result<(), RpcError> {
        if let Some(changes) = &mut self.changes
            && changes.after.is_some()
            && base.thread_cursor == changes.after
            && self.instance == base.instance
        {
            changes.reuse_projects =
                omit_matching(&mut self.snapshot.projects, &base.known_projects)?;
            changes.reuse_agents = omit_matching(&mut self.snapshot.agents, &base.known_agents)?;
        }
        Ok(())
    }

    pub fn encode(
        mut snapshot: EnvSnapshot,
        instance: String,
        base: &Resume,
    ) -> Result<Self, RpcError> {
        let count = snapshot.threads.len();
        let mut reused = Vec::new();
        if base.instance == instance && !base.hashes.is_empty() {
            let current = hashes(&snapshot.threads)?;
            let mut index: usize = 0;
            snapshot.threads.retain(|_| {
                let block = index / BLOCK;
                let keep = current
                    .get(block)
                    .is_none_or(|hash| base.hashes.get(block) != Some(hash));
                if !keep && index.is_multiple_of(BLOCK) {
                    reused.push(block)
                }
                index += 1;
                keep
            });
        }
        Ok(Self {
            snapshot,
            instance,
            reused,
            count,
            changes: None,
        })
    }

    pub fn restore(mut self, base: &Base) -> Result<Restored, RpcError> {
        if let Some(changes) = self.changes.take() {
            return self.restore_changes(base, changes);
        }
        if !self.reused.is_empty() {
            if base.resume.instance != self.instance || self.count > BLOCK * MAX_BLOCKS {
                return Err(ErrorCode::InvalidParams.into());
            }
            let mut supply = std::mem::take(&mut self.snapshot.threads).into_iter();
            let mut reused = self.reused.into_iter().peekable();
            for start in (0..self.count).step_by(BLOCK) {
                let end = (start + BLOCK).min(self.count);
                if reused.next_if_eq(&(start / BLOCK)).is_some() {
                    let slice = base
                        .threads
                        .get(start..end)
                        .ok_or(ErrorCode::InvalidParams)?;
                    if end != base.threads.len().min(start + BLOCK) {
                        return Err(ErrorCode::InvalidParams.into());
                    }
                    self.snapshot.threads.extend_from_slice(slice);
                } else {
                    self.snapshot
                        .threads
                        .extend(supply.by_ref().take(end - start));
                }
            }
            if reused.next().is_some() || supply.next().is_some() {
                return Err(ErrorCode::InvalidParams.into());
            }
        }
        if self.snapshot.threads.len() != self.count {
            return Err(ErrorCode::InvalidParams.into());
        }
        let hashes = hashes(&self.snapshot.threads)?;
        let threads = if hashes.is_empty() {
            vec![]
        } else {
            self.snapshot.threads.clone()
        };
        let resume = Resume {
            instance: self.instance,
            hashes,
            thread_cursor: Some(0),
            ..Default::default()
        };
        Ok(Restored {
            snapshot: self.snapshot,
            removed: None,
            base: Base {
                threads,
                resume,
                ..Base::default()
            },
        })
    }

    fn restore_changes(
        mut self,
        base: &Base,
        changes: ThreadChanges,
    ) -> Result<Restored, RpcError> {
        if self.instance.is_empty() || changes.cursor == 0 || !self.reused.is_empty() {
            return Err(ErrorCode::InvalidParams.into());
        }
        let mut members = match changes.after {
            Some(after)
                if after > 0
                    && after < changes.cursor
                    && self.instance == base.resume.instance
                    && Some(after) == base.resume.thread_cursor =>
            {
                base.members.clone()
            }
            None if changes.removed.is_empty()
                && !changes.reuse_projects
                && !changes.reuse_agents =>
            {
                Arc::default()
            }
            Some(_) | None => return Err(ErrorCode::InvalidParams.into()),
        };
        let mut seen = BTreeSet::new();
        for id in &changes.removed {
            if !seen.insert(id) {
                return Err(ErrorCode::InvalidParams.into());
            }
            Arc::make_mut(&mut members).remove(id);
        }
        for row in &self.snapshot.threads {
            if !seen.insert(&row.thread_id) {
                return Err(ErrorCode::InvalidParams.into());
            }
            if !members.contains(&row.thread_id) {
                Arc::make_mut(&mut members).insert(row.thread_id.clone());
            }
        }
        if self.count != members.len() {
            return Err(ErrorCode::InvalidParams.into());
        }
        let mut resume = Resume {
            instance: self.instance,
            thread_cursor: Some(changes.cursor),
            hashes: Vec::new(),
            known_projects: base.resume.known_projects.clone(),
            known_agents: base.resume.known_agents.clone(),
        };
        let projects = restore_list(
            &mut self.snapshot.projects,
            changes.reuse_projects,
            &base.projects,
            &mut resume.known_projects,
        )?;
        let agents = restore_list(
            &mut self.snapshot.agents,
            changes.reuse_agents,
            &base.agents,
            &mut resume.known_agents,
        )?;
        Ok(Restored {
            snapshot: self.snapshot,
            removed: changes.after.map(|_| changes.removed),
            base: Base {
                threads: Vec::new(),
                resume,
                members,
                projects,
                agents,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot(count: usize) -> EnvSnapshot {
        let threads=(0..count).map(|id|json!({"thread_id":format!("thr_{id}"),"project_id":"p","title":"chat","agent_id":"a","permission_mode":"full-access","status":"idle","last_seq":0,"created_at":1,"updated_at":1})).collect::<Vec<_>>();
        serde_json::from_value(
            json!({"env_seq":1,"threads":threads,"agents":[],"permissions":[],"projects":[]}),
        )
        .unwrap()
    }

    fn listing(after: Option<u64>, count: usize) -> SnapshotDelta {
        SnapshotDelta {
            snapshot: snapshot(count),
            instance: "host:read".into(),
            reused: vec![],
            count,
            changes: Some(ThreadChanges {
                cursor: after.unwrap_or(0) + 1,
                after,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn revalidation_of_agent_and_project_catalogs_is_independent_and_rejects_missing_bases() {
        let mut original = listing(None, 0);
        let project: ProjectSummary = serde_json::from_value(json!({
            "project_id":"a", "name":"Workspace", "workspace_root": "path".repeat(160),
            "created_at":1, "updated_at":1,
        }))
        .unwrap();
        let agent: AgentInfo = serde_json::from_value(json!({
            "agent_id":"demo", "kind":"fake", "name":"Tool", "available":true, "status":"ready",
            "command":"command".repeat(128)
        }))
        .unwrap();
        original.snapshot.projects.push(project);
        original.snapshot.agents.push(agent);
        let first = original.clone().restore(&Base::default()).unwrap();
        let mut next = listing(Some(1), 0);
        next.snapshot = original.snapshot.clone();
        next.snapshot.agents[0].available = false;
        next.omit_known_lists(&first.base.resume).unwrap();
        assert!(next.snapshot.projects.is_empty());
        assert!(!next.snapshot.agents[0].available);
        let mut mixed = next.clone();
        mixed.snapshot.projects = first.snapshot.projects.clone();
        assert!(mixed.restore(&first.base).is_err());
        let changed = next.restore(&first.base).unwrap();
        let mut newer = listing(Some(2), 0);
        newer.snapshot = changed.snapshot.clone();
        newer.snapshot.projects[0].name = "New name".into();
        newer.omit_known_lists(&changed.base.resume).unwrap();
        assert!(newer.snapshot.agents.is_empty());
        assert_eq!(newer.snapshot.projects[0].name, "New name");
        let fresh = newer.restore(&changed.base).unwrap();
        assert!(!fresh.snapshot.agents[0].available);
        let empty = listing(Some(3), 0).restore(&fresh.base).unwrap();
        assert!(empty.snapshot.agents.is_empty());
        assert!(empty.base.resume.known_agents.is_none());
        let mut invalid = listing(Some(4), 0);
        invalid.changes.as_mut().unwrap().reuse_agents = true;
        assert!(invalid.restore(&empty.base).is_err());
    }

    #[test]
    fn a_sparse_resume_requires_the_exact_host_grants_cursor_and_membership() {
        let first = listing(None, 3).restore(&Base::default()).unwrap();
        assert!(first.removed.is_none());
        let base = first.base;
        let mut next = listing(Some(1), 1);
        next.count = 2;
        next.changes
            .as_mut()
            .unwrap()
            .removed
            .push("thr_2".to_string().into());
        let reject = |mutate: fn(&mut SnapshotDelta)| {
            let mut bad = next.clone();
            mutate(&mut bad);
            assert!(bad.restore(&base).is_err());
        };
        reject(|d| d.instance = "host:admin".into());
        reject(|d| d.changes.as_mut().unwrap().after = Some(0));
        reject(|d| {
            let removed = &mut d.changes.as_mut().unwrap().removed;
            removed.push(removed[0].clone());
        });
        reject(|d| {
            d.changes
                .as_mut()
                .unwrap()
                .removed
                .push(d.snapshot.threads[0].thread_id.clone())
        });
        reject(|d| d.count = 1);
        reject(|d| d.reused = vec![0]);
        reject(|d| d.changes.as_mut().unwrap().cursor = 1);
        let result = next.clone().restore(&base).unwrap();
        assert_eq!(result.removed.unwrap()[0].as_str(), "thr_2");
        assert_eq!(result.snapshot.threads.len(), 1);
        assert!(next.restore(&result.base).is_err());
        let mut replacement = listing(None, 4);
        replacement.instance = "new:read".into();
        let fresh = replacement.restore(&result.base).unwrap();
        assert_eq!(fresh.snapshot.threads.len(), 4);
        assert!(fresh.removed.is_none());
    }

    #[test]
    fn a_legacy_response_does_not_prevent_negotiating_a_cursor_on_upgrade() {
        let old: Resume = serde_json::from_value(json!({"instance":"old","hashes":[]})).unwrap();
        assert_eq!(old.thread_cursor, None);
        assert!(
            serde_json::to_value(&old)
                .unwrap()
                .get("thread_cursor")
                .is_none()
        );
        let first = SnapshotDelta::encode(snapshot(16), "old".into(), &old)
            .unwrap()
            .restore(&Base::default())
            .unwrap();
        assert_eq!(first.base.resume.thread_cursor, Some(0));
        let reused = SnapshotDelta::encode(snapshot(16), "old".into(), &first.base.resume).unwrap();
        assert_eq!(reused.reused, [0]);
        assert_eq!(
            reused.restore(&first.base).unwrap().snapshot,
            first.snapshot
        );
        let modern = listing(None, 16).restore(&first.base).unwrap();
        assert_eq!(modern.base.resume.thread_cursor, Some(1));
        assert!(modern.base.resume.hashes.is_empty());
    }

    #[test]
    fn reconnect_reuses_only_matching_blocks_and_replaces_all_other_state() {
        let original = snapshot(48);
        let Restored { base, .. } = SnapshotDelta::encode(original, "a".into(), &Resume::default())
            .unwrap()
            .restore(&Base::default())
            .unwrap();
        let mut next = snapshot(46);
        next.threads[20].title = "changed".into();
        next.env_seq = 77;
        let partial = SnapshotDelta::encode(next.clone(), "a".into(), &base.resume).unwrap();
        assert_eq!(partial.reused, vec![0]);
        assert!(partial.clone().restore(&Base::default()).is_err());
        assert_eq!(partial.restore(&base).unwrap().snapshot, next);
        let fresh = SnapshotDelta::encode(next.clone(), "b".into(), &base.resume).unwrap();
        assert!(fresh.reused.is_empty());
        assert_eq!(fresh.restore(&base).unwrap().snapshot, next);
    }
}
