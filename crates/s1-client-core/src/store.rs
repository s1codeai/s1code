use std::collections::BTreeMap;

use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::item::Item;
use s1_protocol::model::{ThreadStatus, ThreadSummary};
use s1_protocol::ops::{EnvSnapshot, ThreadSubscription, TurnSummary};
use s1_protocol::rpc::EventFrame;

use crate::change::{FrameChange, ItemDelta, push_unique};
use crate::env::{EnvChange, EnvState};
use crate::thread::{ThreadChange, ThreadState};

#[derive(Clone, Debug, Default)]
pub struct ClientStore {
    env: EnvState,
    threads: BTreeMap<ThreadId, ThreadState>,
}

impl ClientStore {
    pub fn env(&self) -> &EnvState {
        &self.env
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&ThreadState> {
        self.threads.get(id)
    }

    pub fn thread_ids(&self) -> impl Iterator<Item = &ThreadId> {
        self.threads.keys()
    }

    pub fn find_item(&self, id: &ItemId) -> Option<(&ThreadId, &Item)> {
        self.threads
            .iter()
            .find_map(|(thread, state)| state.item(id).map(|item| (thread, item)))
    }

    pub fn status(&self, summary: &ThreadSummary) -> ThreadStatus {
        if !summary.status.is_busy() {
            return summary.status;
        }
        self.threads
            .get(&summary.thread_id)
            .and_then(ThreadState::settled_status)
            .unwrap_or(summary.status)
    }

    fn status_of(&self, id: &ThreadId) -> Option<ThreadStatus> {
        self.env.thread(id).map(|summary| self.status(summary))
    }

    fn note_status(&self, change: &mut FrameChange, id: &ThreadId, before: Option<ThreadStatus>) {
        if self.status_of(id) != before {
            push_unique(&mut change.env.threads, id.clone());
        }
    }

    fn state_mut(&mut self, id: &ThreadId) -> &mut ThreadState {
        self.threads
            .entry(id.clone())
            .or_insert_with(|| ThreadState::new(id.clone()))
    }

    fn forget_thread(&mut self, thread_id: ThreadId) -> Option<(ThreadId, ThreadChange)> {
        let state = self.threads.remove(&thread_id)?;
        Some((thread_id, ThreadChange::all(state.item_ids().to_vec())))
    }

    pub fn reset_env(&mut self, snapshot: EnvSnapshot) -> FrameChange {
        self.env = EnvState::from_snapshot(snapshot);
        let gone: Vec<ThreadId> = self
            .threads
            .keys()
            .filter(|id| self.env.thread(id).is_none())
            .cloned()
            .collect();
        let threads = gone
            .into_iter()
            .filter_map(|id| self.forget_thread(id))
            .collect();
        FrameChange {
            threads,
            env: EnvChange::all(self.env.threads().map(|t| t.thread_id.clone()).collect()),
            ..FrameChange::default()
        }
    }

    pub fn apply_frame(&mut self, frame: &EventFrame) -> FrameChange {
        let mut change = FrameChange::default();
        if let Some(env_event) = frame.env_event() {
            let removed: Vec<ThreadId> = match &env_event {
                EnvEvent::ThreadRemoved { thread_id } => vec![thread_id.clone()],
                EnvEvent::ProjectRemoved { project_id } => self
                    .env
                    .threads()
                    .filter(|t| &t.project_id == project_id)
                    .map(|t| t.thread_id.clone())
                    .collect(),
                _ => Vec::new(),
            };
            change.env = self.env.apply(frame.seq, env_event);
            if change.env.thread_list {
                for thread_id in removed {
                    if self.env.thread(&thread_id).is_none()
                        && let Some(forgotten) = self.forget_thread(thread_id)
                    {
                        change.threads.push(forgotten);
                    }
                }
            }
        } else if let Some((thread_id, thread_event)) = frame.thread_event() {
            let before = self.status_of(&thread_id);
            let state = self.state_mut(&thread_id);
            if let ThreadEvent::AgentDelta { item_id, text, .. } = &thread_event
                && frame.seq > state.last_seq
                && state.item(item_id).is_some()
            {
                change.deltas.push(ItemDelta {
                    item_id: item_id.clone(),
                    text: text.clone(),
                });
            }
            let thread_change = state.apply(frame.seq, thread_event);
            self.note_status(&mut change, &thread_id, before);
            change.threads.push((thread_id, thread_change));
        }
        change
    }

    pub fn apply_subscription(
        &mut self,
        thread_id: ThreadId,
        subscription: ThreadSubscription,
    ) -> FrameChange {
        let before = self.status_of(&thread_id);
        let thread_change = self.state_mut(&thread_id).apply_subscription(subscription);
        let mut change = FrameChange::default();
        self.note_status(&mut change, &thread_id, before);
        change.threads.push((thread_id, thread_change));
        change
    }

    pub fn prepend_history(
        &mut self,
        thread_id: &ThreadId,
        items: Vec<Item>,
        turns: Vec<TurnSummary>,
        has_more: bool,
    ) -> FrameChange {
        let Some(state) = self.threads.get_mut(thread_id) else {
            return FrameChange::default();
        };
        FrameChange::of_thread(
            thread_id.clone(),
            state.prepend_history(items, turns, has_more),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::{DeltaChannel, EnvEvent, StopReason, TurnTrigger};
    use s1_protocol::ids::{ProjectId, TurnId};
    use s1_protocol::item::{ItemBody, ItemStatus};
    use s1_protocol::permission::PermissionMode;

    fn delta(thread: &ThreadId, seq: u64, text: &str) -> EventFrame {
        EventFrame::thread(
            thread.clone(),
            seq,
            &ThreadEvent::AgentDelta {
                item_id: ItemId::from_raw("itm_a"),
                turn_id: TurnId::from_raw("trn_1"),
                channel: DeltaChannel::Message,
                text: text.into(),
            },
        )
    }

    #[test]
    fn snapshot_then_tail_reports_appends_only_for_known_items() {
        let mut store = ClientStore::default();
        let thread = ThreadId::from_raw("thr_1");
        let first = store.apply_frame(&delta(&thread, 1, "Hel"));
        assert!(first.deltas.is_empty());
        assert!(first.thread(&thread).unwrap().list_changed);
        let second = store.apply_frame(&delta(&thread, 2, "lo"));
        assert_eq!(second.delta(&ItemId::from_raw("itm_a")), Some("lo"));
        let stale = store.apply_frame(&delta(&thread, 2, "lo"));
        assert!(stale.deltas.is_empty());
        let (_, item) = store.find_item(&ItemId::from_raw("itm_a")).unwrap();
        assert!(matches!(&item.body, ItemBody::AgentMsg { text } if text == "Hello"));

        let replaced = store.apply_subscription(
            thread.clone(),
            ThreadSubscription::Snapshot {
                snapshot_seq: 9,
                items: vec![Item {
                    item_id: ItemId::from_raw("itm_b"),
                    turn_id: TurnId::from_raw("trn_1"),
                    status: ItemStatus::Completed,
                    body: ItemBody::AgentMsg { text: "b".into() },
                    created_at: 1,
                    updated_at: 1,
                }],
                turns: vec![],
                has_more: true,
                git_action_progress: vec![],
            },
        );
        assert!(replaced.thread(&thread).unwrap().list_changed);
        assert_eq!(store.thread(&thread).unwrap().item_ids().len(), 1);
        assert_eq!(store.thread(&thread).unwrap().last_seq, 9);
    }

    fn upserted(thread: &ThreadId, seq: u64, status: ThreadStatus) -> EventFrame {
        EventFrame::env(
            seq,
            &EnvEvent::ThreadUpserted {
                thread: Box::new(ThreadSummary {
                    thread_id: thread.clone(),
                    project_id: ProjectId::from_raw("prj_1"),
                    parent_thread_id: None,
                    delegation_result: None,
                    title: "t".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: PermissionMode::ApprovalRequired,
                    interaction_mode: Default::default(),
                    status,
                    last_seq: 0,
                    worktree_path: None,
                    worktree_removed: false,
                    worktree_recovery: None,
                    worktree_setup: None,
                    branch: None,
                    local_checkout_branch: None,
                    git_status: None,
                    pull_requests: Vec::new(),
                    issues: Vec::new(),
                    context_updated_at: None,
                    pending_request: None,
                    archived: false,
                    organization: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                    created_at: 1,
                    updated_at: seq as i64,
                }),
            },
        )
    }

    fn turn(thread: &ThreadId, seq: u64, ended: Option<StopReason>) -> EventFrame {
        let turn_id = TurnId::from_raw("trn_1");
        let event = match ended {
            None => ThreadEvent::TurnStarted {
                turn_id,
                trigger: TurnTrigger::User,
                at: 10,
            },
            Some(stop_reason) => ThreadEvent::TurnEnded {
                turn_id,
                stop_reason,
                at: 20,
                usage: Default::default(),
            },
        };
        EventFrame::thread(thread.clone(), seq, &event)
    }

    fn status(store: &ClientStore, thread: &ThreadId) -> ThreadStatus {
        store.status(store.env().thread(thread).unwrap())
    }

    #[test]
    fn a_turn_end_settles_a_busy_status_before_the_env_update_arrives() {
        let mut store = ClientStore::default();
        let thread = ThreadId::from_raw("thr_1");
        store.apply_frame(&upserted(&thread, 1, ThreadStatus::Running));
        let started = store.apply_frame(&turn(&thread, 1, None));
        assert!(started.env.threads.is_empty());
        assert_eq!(status(&store, &thread), ThreadStatus::Running);

        let ended = store.apply_frame(&turn(&thread, 2, Some(StopReason::Cancelled)));
        assert_eq!(ended.env.threads, vec![thread.clone()]);
        assert_eq!(status(&store, &thread), ThreadStatus::Cancelled);

        store.apply_frame(&upserted(&thread, 2, ThreadStatus::WaitingApproval));
        assert_eq!(status(&store, &thread), ThreadStatus::Cancelled);

        let settled = store.apply_frame(&upserted(&thread, 3, ThreadStatus::Idle));
        assert_eq!(settled.env.threads, vec![thread.clone()]);
        assert_eq!(status(&store, &thread), ThreadStatus::Idle);
    }

    #[test]
    fn a_thread_subscribed_before_its_summary_survives_other_list_changes() {
        let mut store = ClientStore::default();
        let early = ThreadId::from_raw("thr_early");
        store.apply_frame(&turn(&early, 7, None));
        store.apply_frame(&upserted(
            &ThreadId::from_raw("thr_other"),
            1,
            ThreadStatus::Idle,
        ));
        assert!(store.thread(&early).is_some());
        store.apply_frame(&upserted(&early, 2, ThreadStatus::Idle));
        assert_eq!(store.thread(&early).unwrap().last_seq, 7);
    }

    #[test]
    fn removing_a_thread_or_its_project_forgets_its_details_and_approvals() {
        let mut store = ClientStore::default();
        let kept = ThreadId::from_raw("thr_kept");
        let gone = ThreadId::from_raw("thr_gone");
        store.apply_frame(&upserted(&kept, 1, ThreadStatus::Idle));
        store.apply_frame(&upserted(&gone, 2, ThreadStatus::Idle));
        store.apply_frame(&turn(&kept, 1, None));
        store.apply_frame(&turn(&gone, 1, None));
        let removed = store.apply_frame(&EventFrame::env(
            3,
            &EnvEvent::ThreadRemoved {
                thread_id: gone.clone(),
            },
        ));
        let invalidated = removed.thread(&gone).unwrap();
        assert!(invalidated.list_changed && invalidated.turns_changed);
        assert!(store.thread(&gone).is_none());
        assert!(store.thread(&kept).is_some());

        store.apply_frame(&upserted(&gone, 4, ThreadStatus::Idle));
        store.apply_frame(&turn(&gone, 2, None));
        let change = store.apply_frame(&EventFrame::env(
            5,
            &EnvEvent::ProjectRemoved {
                project_id: ProjectId::from_raw("prj_1"),
            },
        ));
        assert!(change.env.permissions);
        assert!(store.thread(&gone).is_none());
        assert!(store.thread(&kept).is_none());
    }

    #[test]
    fn a_reset_reports_pruned_threads_and_a_stale_removal_changes_nothing() {
        let mut store = ClientStore::default();
        let kept = ThreadId::from_raw("thr_kept");
        let gone = ThreadId::from_raw("thr_gone");
        store.apply_frame(&upserted(&kept, 5, ThreadStatus::Idle));
        store.apply_frame(&turn(&kept, 1, None));
        store.apply_frame(&turn(&gone, 1, None));
        let stale = store.apply_frame(&EventFrame::env(
            4,
            &EnvEvent::ThreadRemoved {
                thread_id: kept.clone(),
            },
        ));
        assert!(stale.threads.is_empty());
        assert!(store.thread(&kept).is_some());

        let reset = store.reset_env(EnvSnapshot {
            env_seq: 6,
            projects: Vec::new(),
            threads: store.env().thread(&kept).cloned().into_iter().collect(),
            permissions: Vec::new(),
            agents: Vec::new(),
            settings: Default::default(),
            project_clones: vec![],
            worktree_cleanup: None,
            worktree_disk_pressure: None,
            daemon_update: None,
            stewards: vec![],
            scheduled_tasks: vec![],
        });
        let pruned = reset.thread(&gone).unwrap();
        assert!(pruned.list_changed && pruned.turns_changed);
        assert!(reset.thread(&kept).is_none());
        assert!(store.thread(&gone).is_none());
        assert!(store.thread(&kept).is_some());
    }

    #[test]
    fn reset_rebuilds_stewards_and_merged_frame_changes_keep_latest_proposals_and_digests() {
        use s1_protocol::ids::ProposalId;
        use s1_protocol::steward::{
            Proposal, ProposalActionKind, ProposalPayload, ProposalStatus, StewardDigest,
            StewardStatus, StewardSummary,
        };

        let mut store = ClientStore::default();
        let stale_project = ProjectId::from_raw("prj_stale");
        let active_project = ProjectId::from_raw("prj_active");
        let stale_summary = StewardSummary {
            project_id: stale_project.clone(),
            enabled: true,
            status: StewardStatus::Idle,
            open_proposal_count: 0,
            thread_id: None,
            last_patrol_at: None,
            next_patrol_at: None,
            next_report_at: None,
            instruction_preview: None,
            last_digest: None,
        };
        let active_summary = StewardSummary {
            project_id: active_project.clone(),
            enabled: true,
            status: StewardStatus::NeedsAttention,
            open_proposal_count: 1,
            thread_id: Some(ThreadId::from_raw("thr_stew")),
            last_patrol_at: Some(50),
            next_patrol_at: Some(110),
            next_report_at: None,
            instruction_preview: None,
            last_digest: None,
        };

        let mut merged = FrameChange::default();
        merged.merge(store.apply_frame(&EventFrame::env(
            1,
            &EnvEvent::StewardUpdated {
                summary: stale_summary,
            },
        )));
        merged.merge(store.apply_frame(&EventFrame::env(
            2,
            &EnvEvent::StewardProposalUpdated {
                proposal: Box::new(Proposal {
                    proposal_id: ProposalId::from_raw("prp_1"),
                    project_id: active_project.clone(),
                    fingerprint: "cache:target".into(),
                    action_kind: ProposalActionKind::ClearBuildCaches,
                    payload: ProposalPayload::BuildCaches {
                        path: "/repo/target".into(),
                        bytes: 1024,
                    },
                    status: ProposalStatus::Open,
                    snoozed_until: None,
                    child_thread_id: None,
                    error_code: None,
                    first_seen_at: 10,
                    last_seen_at: 10,
                    updated_at: 10,
                }),
            },
        )));
        merged.merge(store.apply_frame(&EventFrame::env(
            3,
            &EnvEvent::StewardProposalUpdated {
                proposal: Box::new(Proposal {
                    proposal_id: ProposalId::from_raw("prp_1"),
                    project_id: active_project.clone(),
                    fingerprint: "cache:target".into(),
                    action_kind: ProposalActionKind::ClearBuildCaches,
                    payload: ProposalPayload::BuildCaches {
                        path: "/repo/target".into(),
                        bytes: 1024,
                    },
                    status: ProposalStatus::Executed,
                    snoozed_until: None,
                    child_thread_id: None,
                    error_code: None,
                    first_seen_at: 10,
                    last_seen_at: 20,
                    updated_at: 20,
                }),
            },
        )));
        merged.merge(store.apply_frame(&EventFrame::env(
            4,
            &EnvEvent::StewardDigestReady {
                digest: StewardDigest {
                    project_id: active_project.clone(),
                    generated_at: 50,
                    open_count: 1,
                    auto_executed_count: 0,
                    failed_ci_count: 0,
                    reclaimable_bytes: 1024,
                    stale_branch_count: 0,
                    stale_worktree_count: 0,
                    review_requested_count: 0,
                    new_issue_count: 0,
                    uncommitted_thread_count: 0,
                    file_overlap_count: 0,
                    unpushed_branch_count: 0,
                    stalled_thread_count: 0,
                },
            },
        )));
        assert!(merged.env.stewards);
        assert_eq!(merged.env.steward_proposals.len(), 1);
        assert_eq!(
            merged.env.steward_proposals[0].status,
            ProposalStatus::Executed
        );
        assert_eq!(merged.env.steward_digests.len(), 1);

        let reset = store.reset_env(EnvSnapshot {
            env_seq: 5,
            projects: Vec::new(),
            threads: Vec::new(),
            permissions: Vec::new(),
            agents: Vec::new(),
            settings: Default::default(),
            project_clones: vec![],
            worktree_cleanup: None,
            worktree_disk_pressure: None,
            daemon_update: None,
            stewards: vec![active_summary.clone()],
            scheduled_tasks: vec![],
        });
        assert!(reset.env.stewards);
        assert!(store.env().steward(&stale_project).is_none());
        assert_eq!(store.env().steward(&active_project), Some(&active_summary));
        assert_eq!(store.env().stewards().count(), 1);
    }
}
