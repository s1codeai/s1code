use std::collections::BTreeMap;

use s1_protocol::ErrorCode;
use s1_protocol::attachment::Attachment;
use s1_protocol::ids::{ItemId, ProjectId, ThreadId, TurnId};
use s1_protocol::item::Item;
use s1_protocol::model::{ThreadStatus, ThreadSummary, Timestamp};
use s1_protocol::ops::{
    EnvSnapshot, HistoryPage, MessageDispatchParams, MessageSendParams, QueueUpdateParams,
    ThreadHistoryParams, ThreadSubscription, ThreadUpdateParams,
};
use s1_protocol::rpc::EventFrame;
use s1_protocol::workbench::{ProjectWorktreeRefs, VcsRef, WorkspaceSearchRoot};

use crate::ask::{self, Reply, Settlement};
use crate::branch_picker::{displayed_branch, listed_refs};
use crate::change::{FrameChange, push_unique};
use s1_protocol::workstream::WorkstreamUpdateParams;

use crate::draft::Draft;
use crate::env::{EnvChange, EnvState};
use crate::links::LinkChange;
use crate::outbox::Outbox;
use crate::side::SideLaunches;
use crate::thread::{ThreadChange, ThreadState};
use crate::thread_cache::CachedThread;
use crate::upload::Held;
use crate::workspace::{WorktreeOptions, worktree_options};
use crate::workstream::Workstreams;

const KEPT_TIMELINES: usize = 50;

#[derive(Clone, Debug, Default)]
pub struct ClientStore {
    env: EnvState,
    threads: BTreeMap<ThreadId, ThreadState>,
    opened: Vec<ThreadId>,
    refs: BTreeMap<ProjectId, ProjectWorktreeRefs>,
    pub sides: SideLaunches,
    pub workstreams: Workstreams,
    pub branches: crate::branch_picker::BranchPicker,
}

impl ClientStore {
    pub fn env(&self) -> &EnvState {
        &self.env
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&ThreadState> {
        self.threads.get(id)
    }

    pub fn learn_refs(&mut self, project: ProjectId, refs: ProjectWorktreeRefs) {
        self.refs.insert(project, refs);
    }

    pub fn worktree_options(
        &self,
        project: &ProjectId,
    ) -> Option<(WorktreeOptions, &ProjectWorktreeRefs)> {
        let refs = self.refs.get(project)?;
        Some((worktree_options(&self.env, project, refs), refs))
    }

    pub fn known_branches(&self, root: &WorkspaceSearchRoot, query: &str) -> Option<Vec<VcsRef>> {
        self.branches.known(root, query, || {
            let (project, current) = match root {
                WorkspaceSearchRoot::ProjectId(project) => (project, None),
                WorkspaceSearchRoot::ThreadId(thread) => {
                    let thread = self.env.thread(thread)?;
                    (&thread.project_id, Some(displayed_branch(thread)))
                }
            };
            let refs = self.refs.get(project).filter(|refs| refs.repository)?;
            let current = current.unwrap_or(refs.current_branch.as_deref());
            Some(listed_refs(refs, current))
        })
    }

    pub fn suspend(&mut self) {
        self.branches.reset();
        for (id, change) in self.env.abandon_edits() {
            if let Some(outbox) = self.pending(&id) {
                outbox.keep_back(change);
            }
        }
        for state in self.threads.values_mut() {
            state.outbox.suspend();
        }
    }

    pub fn outbox(&mut self, id: &ThreadId) -> &mut Outbox {
        &mut self.state_mut(id).outbox
    }

    pub fn pending(&mut self, id: &ThreadId) -> Option<&mut Outbox> {
        self.threads.get_mut(id).map(|state| &mut state.outbox)
    }

    pub fn begin_queue_change(
        &mut self,
        update: &QueueUpdateParams,
        at: Timestamp,
    ) -> Option<(u64, ThreadChange)> {
        self.threads
            .get_mut(&update.thread_id)?
            .begin_queue_change(update, at)
    }

    pub fn finish_queue_change(
        &mut self,
        id: &ThreadId,
        ticket: u64,
        accepted: bool,
    ) -> Option<ThreadChange> {
        self.threads
            .get_mut(id)?
            .finish_queue_change(ticket, accepted)
    }

    pub fn begin_stop(&mut self, id: &ThreadId, at: Timestamp) -> (Option<TurnId>, FrameChange) {
        self.env.begin_stop(id);
        let running = self
            .threads
            .get_mut(id)
            .and_then(|state| state.begin_stop(at));
        let Some((turn_id, change)) = running else {
            return (None, FrameChange::of_row(id.clone()));
        };
        let change = FrameChange {
            threads: vec![(id.clone(), change)],
            ..FrameChange::of_row(id.clone())
        };
        (Some(turn_id), change)
    }

    pub fn undo_stop(&mut self, id: &ThreadId, turn_id: Option<&TurnId>) -> FrameChange {
        self.env.end_stop(id);
        let change = turn_id
            .zip(self.threads.get_mut(id))
            .and_then(|(turn_id, state)| state.undo_stop(turn_id));
        FrameChange {
            threads: change
                .into_iter()
                .map(|change| (id.clone(), change))
                .collect(),
            ..FrameChange::of_row(id.clone())
        }
    }

    pub fn outboxes(&self) -> impl Iterator<Item = (&ThreadId, &Outbox)> {
        self.threads
            .iter()
            .map(|(id, state)| (id, &state.outbox))
            .filter(|(_, outbox)| !outbox.is_empty())
    }

    pub fn expect_snapshots(&mut self) {
        for state in self.threads.values_mut() {
            state.outbox.expect_snapshot();
        }
    }

    pub fn resume(&mut self) -> Vec<(ThreadId, ThreadChange)> {
        self.threads
            .iter_mut()
            .filter(|(_, state)| !state.outbox.is_empty())
            .map(|(id, state)| (id.clone(), state.outbox.resume()))
            .collect()
    }

    pub fn begin_project_edit(
        &mut self,
        patch: &s1_protocol::ops::ProjectUpdateParams,
    ) -> Result<Option<u64>, ErrorCode> {
        self.env.begin_project_edit(patch)
    }

    pub fn finish_project_edit(
        &mut self,
        id: &ProjectId,
        ticket: u64,
        receipt: Option<s1_protocol::ops::ProjectReceipt>,
    ) -> bool {
        self.env.finish_project_edit(id, ticket, receipt)
    }

    pub fn begin_preferences(
        &mut self,
        patch: &s1_protocol::settings::SettingsUpdateParams,
    ) -> Result<Option<u64>, ErrorCode> {
        self.env.begin_preferences(patch)
    }

    pub fn finish_preferences(
        &mut self,
        ticket: u64,
        receipt: Option<s1_protocol::ops::SettingsReceipt>,
    ) -> bool {
        self.env.finish_preferences(ticket, receipt)
    }

    pub fn begin_edit(
        &mut self,
        params: &ThreadUpdateParams,
        now: i64,
    ) -> Result<(u64, ThreadUpdateParams), ErrorCode> {
        self.env.begin_edit(params, now)
    }

    pub fn begin_workstream_edit(
        &mut self,
        params: &WorkstreamUpdateParams,
        now: i64,
    ) -> Result<u64, ErrorCode> {
        self.env.begin_workstream_edit(params, now)
    }

    pub fn see_posts(&mut self, id: &ThreadId) -> bool {
        self.env.see_posts(id)
    }

    pub fn unsee_posts(&mut self, id: &ThreadId) {
        self.env.unsee_posts(id);
    }

    pub fn begin_link(
        &mut self,
        id: &ThreadId,
        change: LinkChange,
        now: i64,
    ) -> Result<u64, ErrorCode> {
        self.env.begin_link(id, change, now)
    }

    pub fn finish_link(&mut self, id: &ThreadId, ticket: u64, accepted: bool) {
        self.env.finish_link(id, ticket, accepted);
    }

    pub fn finish_edit(
        &mut self,
        id: &ThreadId,
        ticket: u64,
        ack: Option<&ThreadSummary>,
    ) -> ThreadChange {
        let ack = ack.filter(|ack| ack.thread_id == *id);
        let configuring = self.env.finish_edit(id, ticket, ack);
        let settled = !self.env.configuring(id);
        let Some(outbox) = self.pending(id).filter(|_| configuring) else {
            return ThreadChange::default();
        };
        let mut change = ThreadChange::default();
        match ack {
            Some(ack) => outbox.configured(ticket, ack.organization.configuration),
            None => change = outbox.keep_back(ticket),
        }
        if settled {
            outbox.settings_settled();
        }
        change
    }

    pub fn stage(
        &mut self,
        message: MessageSendParams,
        original: Draft,
        at: i64,
    ) -> Result<ThreadChange, ErrorCode> {
        self.stage_with_selection(message, original, None, at)
    }

    pub fn stage_with_selection(
        &mut self,
        message: MessageSendParams,
        original: Draft,
        selection: Option<s1_protocol::model_selection::ModelSelection>,
        at: i64,
    ) -> Result<ThreadChange, ErrorCode> {
        let id = message.thread_id.clone();
        if self
            .env
            .thread(&id)
            .is_some_and(ThreadSummary::handoff_frozen)
        {
            return Err(ErrorCode::ThreadBusy);
        }
        let basis = self.env.basis(&id).unwrap_or_default();
        let transition = selection.map(|selection| s1_protocol::ops::ModelTransition {
            selection,
            replace_turn: self
                .thread(&id)
                .and_then(ThreadState::running_turn)
                .map(|t| t.turn_id.clone()),
        });
        self.outbox(&id)
            .stage(message, basis, transition, original, at)
    }

    pub fn next_delivery(
        &mut self,
        id: &ThreadId,
        held: impl Fn(&Attachment) -> Held,
    ) -> Option<(MessageDispatchParams, ThreadChange)> {
        if self.env.configuring(id)
            || self
                .env
                .thread(id)
                .is_some_and(ThreadSummary::handoff_frozen)
        {
            return None;
        }
        self.pending(id)?.begin(held)
    }

    pub fn retry(&mut self, id: &ThreadId, item: &ItemId) -> Option<ThreadChange> {
        let basis = self.env.basis(id);
        self.pending(id)?.retry(item, basis)
    }

    pub fn thread_ids(&self) -> impl Iterator<Item = &ThreadId> {
        self.threads.keys()
    }

    pub fn status(&self, summary: &ThreadSummary) -> ThreadStatus {
        if !summary.status.is_busy() {
            return summary.status;
        }
        let id = &summary.thread_id;
        self.threads
            .get(id)
            .and_then(ThreadState::settled_status)
            .or_else(|| self.env.is_stopping(id).then_some(ThreadStatus::Cancelled))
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

    pub fn park(&mut self) {
        self.suspend();
        self.env.clear();
        self.refs.clear();
        self.threads.retain(|_, state| state.outbox.has_unsent());
    }

    pub fn forget_unlisted(&mut self, id: &ThreadId) -> Option<FrameChange> {
        if self.env.thread(id).is_some() {
            return None;
        }
        let (id, change) = self.forget_thread(id.clone())?;
        Some(FrameChange::of_thread(id, change))
    }

    fn forget_thread(&mut self, thread_id: ThreadId) -> Option<(ThreadId, ThreadChange)> {
        self.threads.remove(&thread_id)?;
        Some((thread_id, ThreadChange::all()))
    }

    pub fn reset_env(&mut self, snapshot: EnvSnapshot) -> FrameChange {
        self.sync_env(snapshot, None)
    }

    pub fn refresh_env(&mut self, snapshot: EnvSnapshot, removed: Vec<ThreadId>) -> FrameChange {
        self.sync_env(snapshot, Some(removed))
    }

    fn sync_env(&mut self, snapshot: EnvSnapshot, removed: Option<Vec<ThreadId>>) -> FrameChange {
        let finished_guides = snapshot
            .review_guide_runs
            .iter()
            .filter(|run| self.env.completed_guide(run))
            .cloned()
            .collect();
        let mut env = EnvChange {
            finished_guides,
            reset_reads: self.env.lost_places(&snapshot),
            listed: removed.is_none(),
            ..EnvChange::all(Vec::new())
        };
        if let Some(ids) = &removed {
            env.thread_list = false;
            env.reset_threads = false;
            env.projects = !self.env.same_projects(&snapshot);
            env.agents = self.env.agents() != snapshot.agents;
            let updated = snapshot
                .threads
                .iter()
                .map(|row| (&row.thread_id, Some(row)));
            self.env
                .changed_rows(&mut env, updated.chain(ids.iter().map(|id| (id, None))));
        } else {
            env.threads = snapshot
                .threads
                .iter()
                .map(|row| row.thread_id.clone())
                .collect();
        }
        self.env
            .replace_snapshot(snapshot, removed, env.thread_list);
        self.branches.reset();
        self.refs
            .retain(|id, _| self.env.projects().any(|project| project.project_id == *id));
        let gone: Vec<ThreadId> = self
            .threads
            .iter()
            .filter(|(id, state)| self.env.thread(id).is_none() && !state.outbox.has_unsent())
            .map(|(id, _)| id.clone())
            .collect();
        let threads = gone
            .into_iter()
            .filter_map(|id| self.forget_thread(id))
            .collect();
        FrameChange { threads, env }
    }

    pub fn restore_env(&mut self, snapshot: EnvSnapshot) -> Option<FrameChange> {
        if self.env.hydrated() {
            return None;
        }
        let mut change = self.reset_env(snapshot);
        change.env.listed = false;
        Some(change)
    }

    pub fn cached_thread(&self, id: &ThreadId) -> Option<CachedThread> {
        self.threads.get(id)?.cached()
    }

    pub fn restore_cached(&mut self, cached: CachedThread) -> Option<FrameChange> {
        let id = cached.thread_id.clone();
        if self.threads.get(&id).is_some_and(ThreadState::is_read) {
            return None;
        }
        let mut change = self.apply_subscription(id.clone(), cached.into_subscription());
        change.merge(self.leave(&id));
        self.open_timeline(&id);
        Some(change)
    }

    pub fn leave(&mut self, id: &ThreadId) -> FrameChange {
        let before = self.status_of(id);
        if let Some(state) = self.threads.get_mut(id) {
            state.leave();
        }
        let mut change = FrameChange::default();
        self.note_status(&mut change, id, before);
        change
    }

    pub fn apply_frame(&mut self, frame: &EventFrame) -> FrameChange {
        let mut change = FrameChange::default();
        if let Some(env_event) = frame.env_event() {
            change.env = self.env.apply(frame.seq, env_event);
            for id in &change.env.removed_threads {
                self.workstreams.forget(id);
                if let Some(forgotten) = self.forget_thread(id.clone()) {
                    change.threads.push(forgotten);
                }
            }
        } else if let Some((thread_id, thread_event)) = frame.thread_event() {
            let before = self.status_of(&thread_id);
            let state = self.state_mut(&thread_id);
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
        let restored = match &subscription {
            ThreadSubscription::Snapshot { .. } => Some(
                self.env
                    .permissions()
                    .filter(|p| p.thread_id == thread_id)
                    .cloned()
                    .collect(),
            ),
            ThreadSubscription::Catchup { .. } => None,
        };
        let state = self.state_mut(&thread_id);
        let mut thread_change = state.apply_subscription(subscription);
        if let Some(permissions) = restored {
            thread_change.permissions_changed = state.restore_permissions(permissions);
        }
        let mut change = FrameChange::default();
        self.note_status(&mut change, &thread_id, before);
        change.threads.push((thread_id, thread_change));
        change
    }

    pub fn open_timeline(&mut self, id: &ThreadId) {
        let lead = self
            .env
            .thread(id)
            .is_some_and(|thread| thread.workstream.is_some());
        if let Some(thread) = self.threads.get_mut(id) {
            thread.open_timeline(lead);
        }
        self.opened.retain(|known| known != id);
        self.opened.push(id.clone());
    }

    pub fn forget_oldest_timelines(&mut self, watched: impl Fn(&ThreadId) -> bool) {
        let mut spare = self.opened.len().saturating_sub(KEPT_TIMELINES);
        let threads = &mut self.threads;
        self.opened.retain(|id| {
            let idle = threads
                .get(id)
                .is_none_or(|state| state.outbox.is_empty() && !watched(id));
            if spare == 0 || !idle {
                return true;
            }
            spare -= 1;
            threads.remove(id);
            false
        });
    }

    pub fn insert_turn(&mut self, id: &ThreadId, items: Vec<Item>) -> Option<FrameChange> {
        let change = self.threads.get_mut(id)?.insert_turn(items)?;
        Some(FrameChange::of_thread(id.clone(), change))
    }

    pub fn settle_ask(
        &mut self,
        id: &ThreadId,
        item: &ItemId,
        reply: Reply,
        at: i64,
    ) -> Option<(Settlement, FrameChange)> {
        let state = self.threads.get_mut(id)?;
        let (settled, settlement) = ask::settle(id, state.item(item)?, reply, at)?;
        let change = state.settle(settled)?;
        Some((settlement, FrameChange::of_thread(id.clone(), change)))
    }

    pub fn take_back_ask(&mut self, id: &ThreadId, item: &ItemId) -> Option<FrameChange> {
        let change = self.threads.get_mut(id)?.take_back(item)?;
        Some(FrameChange::of_thread(id.clone(), change))
    }

    pub fn reveal_earlier(&mut self, id: &ThreadId) -> Option<FrameChange> {
        let change = self.threads.get_mut(id)?.reveal_earlier()?;
        Some(FrameChange::of_thread(id.clone(), change))
    }

    pub fn prepend_history(
        &mut self,
        request: &ThreadHistoryParams,
        page: HistoryPage,
    ) -> Result<FrameChange, ErrorCode> {
        let Some(state) = self.threads.get_mut(&request.thread_id) else {
            return Ok(FrameChange::default());
        };
        if !state.has_more_before || state.item_ids().first() != Some(&request.before_item) {
            return Ok(FrameChange::default());
        }
        if page.has_more
            && !page
                .items
                .iter()
                .any(|item| state.item(&item.item_id).is_none())
        {
            return Err(ErrorCode::InvalidParams);
        }
        Ok(FrameChange::of_thread(
            request.thread_id.clone(),
            state.prepend_history(page.items, page.turns, page.has_more),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outbox::{Delivery, draft_message};
    use crate::thread_cache::Cached;
    use s1_protocol::RpcError;
    use s1_protocol::event::{DeltaChannel, EnvEvent, StopReason, ThreadEvent, TurnTrigger};
    use s1_protocol::ids::TurnId;
    use s1_protocol::item::{Item, ItemBody, ItemStatus};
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
        assert!(first.thread(&thread).unwrap().deltas.is_empty());
        assert!(first.thread(&thread).unwrap().list_changed);
        let second = store.apply_frame(&delta(&thread, 2, "lo"));
        assert_eq!(
            second
                .thread(&thread)
                .unwrap()
                .delta(&ItemId::from_raw("itm_a")),
            Some("lo")
        );
        let stale = store.apply_frame(&delta(&thread, 2, "lo"));
        assert!(stale.thread(&thread).unwrap().deltas.is_empty());
        let item = store
            .thread(&thread)
            .unwrap()
            .item(&ItemId::from_raw("itm_a"))
            .unwrap();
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
                    ordinal: None,
                    phase: None,
                    omits_steps: false,
                }],
                turns: vec![],
                has_more: true,
                git_action_progress: vec![],
            },
        );
        assert!(replaced.thread(&thread).unwrap().list_changed);
        assert!(replaced.thread(&thread).unwrap().items.is_empty());
        assert_eq!(store.thread(&thread).unwrap().item_ids().len(), 1);
        assert_eq!(store.thread(&thread).unwrap().last_seq, 9);
        let load = |cursor: &str| ThreadHistoryParams {
            thread_id: thread.clone(),
            before_item: cursor.into(),
            limit: 50,
        };
        let empty = |has_more| HistoryPage {
            items: vec![],
            turns: vec![],
            has_more,
        };
        store.prepend_history(&load("itm_a"), empty(false)).unwrap();
        assert!(store.thread(&thread).unwrap().has_more_before);
        assert_eq!(
            store
                .prepend_history(&load("itm_b"), empty(true))
                .unwrap_err(),
            ErrorCode::InvalidParams
        );
        store.prepend_history(&load("itm_b"), empty(false)).unwrap();
        assert!(!store.thread(&thread).unwrap().has_more_before);
    }

    fn upserted(thread: &ThreadId, seq: u64, status: ThreadStatus) -> EventFrame {
        EventFrame::env(
            seq,
            &EnvEvent::ThreadUpserted {
                thread: Box::new(ThreadSummary {
                    thread_id: thread.clone(),
                    project_id: ProjectId::from_raw("prj_1"),
                    parent_thread_id: None,
                    remote_parent: None,
                    delegation_result: None,
                    cloud: None,
                    workstream: None,
                    awaiting_slot: false,
                    project_chat: None,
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
                    handoff: None,
                    worktree_recovery: None,
                    worktree_setup: None,
                    branch: None,
                    local_checkout_branch: None,
                    git_status: None,
                    pull_requests: Vec::new(),
                    issues: Vec::new(),
                    context_updated_at: None,
                    latest_user_message_at: None,
                    run_started_at: None,
                    replied_at: None,
                    pending_request: None,
                    background: Vec::new(),
                    archived: false,
                    archived_at: None,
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
    fn a_stopped_chat_stops_in_the_list_at_once_whether_it_is_open_or_not() {
        for open in [true, false] {
            let id = ThreadId::from_raw("thr_1");
            let mut store = ClientStore::default();
            store.apply_frame(&upserted(&id, 1, ThreadStatus::Running));
            if open {
                store.apply_frame(&turn(&id, 1, None));
            }
            let (turn_id, change) = store.begin_stop(&id, 15);
            assert_eq!(turn_id.is_some(), open);
            assert_eq!(change.env.threads, std::slice::from_ref(&id));
            assert_eq!(change.thread(&id).is_some(), open);
            assert_eq!(status(&store, &id), ThreadStatus::Cancelled);
            store.apply_frame(&upserted(&id, 2, ThreadStatus::Running));
            assert_eq!(status(&store, &id), ThreadStatus::Cancelled);

            store.undo_stop(&id, turn_id.as_ref());
            assert_eq!(status(&store, &id), ThreadStatus::Running);

            store.begin_stop(&id, 16);
            if open {
                store.apply_frame(&turn(&id, 2, Some(StopReason::Cancelled)));
            }
            store.apply_frame(&upserted(&id, 3, ThreadStatus::Cancelled));
            store.apply_frame(&upserted(&id, 4, ThreadStatus::Running));
            assert_eq!(
                status(&store, &id) == ThreadStatus::Running,
                !open,
                "an open chat waits for its own turn"
            );
        }
    }

    #[test]
    fn a_chat_that_was_left_follows_its_row_until_it_is_open_again() {
        let id = ThreadId::from_raw("thr_1");
        let mut store = ClientStore::default();
        store.apply_frame(&upserted(&id, 1, ThreadStatus::Running));
        store.apply_frame(&turn(&id, 1, None));
        let left = store.leave(&id);
        assert!(left.env.threads.is_empty());

        let (turn_id, _) = store.begin_stop(&id, 15);
        assert_eq!(turn_id, None, "the turn it knows may be over");
        assert_eq!(status(&store, &id), ThreadStatus::Cancelled);
        store.undo_stop(&id, None);
        assert_eq!(status(&store, &id), ThreadStatus::Running);

        store.apply_subscription(id.clone(), ThreadSubscription::Catchup { from_seq: 1 });
        store.apply_frame(&turn(&id, 2, Some(StopReason::EndTurn)));
        assert_eq!(status(&store, &id), ThreadStatus::Completed);
        let left = store.leave(&id);
        assert_eq!(left.env.threads, std::slice::from_ref(&id));
        assert_eq!(status(&store, &id), ThreadStatus::Running);
    }

    #[test]
    fn a_stopped_chat_stays_stopped_in_the_list_when_it_is_left() {
        let id = ThreadId::from_raw("thr_1");
        let mut store = ClientStore::default();
        store.apply_frame(&upserted(&id, 1, ThreadStatus::Running));
        store.apply_frame(&turn(&id, 1, None));
        assert!(store.begin_stop(&id, 15).0.is_some());
        assert!(store.leave(&id).env.threads.is_empty());
        assert_eq!(status(&store, &id), ThreadStatus::Cancelled);
        store.apply_frame(&upserted(&id, 2, ThreadStatus::Cancelled));
        store.apply_frame(&upserted(&id, 3, ThreadStatus::Running));
        assert_eq!(status(&store, &id), ThreadStatus::Running);
    }

    #[test]
    fn stopping_an_idle_chat_changes_nothing_in_the_list() {
        let id = ThreadId::from_raw("thr_1");
        let mut store = ClientStore::default();
        store.apply_frame(&upserted(&id, 1, ThreadStatus::Completed));
        store.begin_stop(&id, 15);
        assert_eq!(status(&store, &id), ThreadStatus::Completed);
        store.apply_frame(&upserted(&id, 2, ThreadStatus::Running));
        assert_eq!(status(&store, &id), ThreadStatus::Running);
    }

    #[test]
    fn a_settled_thread_round_trips_through_its_cache_and_a_busy_one_is_never_cached() {
        let thread = ThreadId::from_raw("thr_1");
        let mut store = ClientStore::default();
        store.apply_frame(&turn(&thread, 1, None));
        store.apply_frame(&delta(&thread, 2, "Hello"));
        assert!(store.cached_thread(&thread).is_none());
        store.apply_frame(&turn(&thread, 3, Some(StopReason::EndTurn)));
        let cached = store.cached_thread(&thread).unwrap();
        assert_eq!(cached.last_seq, 3);
        let bytes = cached.clone().encode().unwrap();
        let decoded = CachedThread::decode(&bytes, &thread).unwrap();

        let mut fresh = ClientStore::default();
        let restored = fresh.restore_cached(decoded).unwrap();
        assert!(restored.thread(&thread).is_some());
        let state = fresh.thread(&thread).unwrap();
        assert_eq!(state.last_seq, 3);
        assert_eq!(state.visible_ids(), &[ItemId::from_raw("itm_a")]);
        assert_eq!(state.turns().len(), 1);
        assert!(state.running_turn().is_none());
        assert!(fresh.restore_cached(cached).is_none());

        let long = ThreadId::from_raw("thr_long");
        let turn_id = TurnId::from_raw("trn_long");
        let items: Vec<_> = (0..200)
            .map(|n| Item {
                item_id: ItemId::from_raw(format!("itm_{n}")),
                turn_id: turn_id.clone(),
                status: ItemStatus::Completed,
                body: ItemBody::AgentMsg { text: "x".into() },
                created_at: 1,
                updated_at: 1,
                ordinal: None,
                phase: None,
                omits_steps: false,
            })
            .collect();
        let mut opened = ClientStore::default();
        opened.restore_cached(CachedThread {
            version: crate::thread_cache::VERSION,
            thread_id: long.clone(),
            last_seq: 9,
            has_more_before: false,
            items: items.into_iter().map(std::sync::Arc::new).collect(),
            turns: Vec::new(),
        });
        assert_eq!(opened.thread(&long).unwrap().visible_ids().len(), 75);
        assert!(opened.reveal_earlier(&long).is_some());
        assert_eq!(opened.thread(&long).unwrap().visible_ids().len(), 200);
    }

    #[test]
    fn only_the_chats_opened_last_stay_in_memory_besides_the_one_on_screen() {
        let mut store = ClientStore::default();
        let id = |n: usize| ThreadId::from_raw(format!("thr_{n}"));
        for n in 0..KEPT_TIMELINES + 3 {
            store.apply_frame(&delta(&id(n), 1, "Hello"));
            store.open_timeline(&id(n));
        }
        store.open_timeline(&id(1));
        store.forget_oldest_timelines(|thread| *thread == id(0));
        let gone: Vec<_> = (0..KEPT_TIMELINES + 3)
            .filter(|n| store.thread(&id(*n)).is_none())
            .collect();
        assert_eq!(gone, [2, 3, 4]);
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
        assert_eq!(removed.env.removed_threads, std::slice::from_ref(&gone));
        let invalidated = removed.thread(&gone).unwrap();
        assert!(invalidated.list_changed && invalidated.turns_from.is_some());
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
        assert_eq!(change.env.removed_threads, [gone.clone(), kept.clone()]);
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
        let stale_frame = EventFrame::env(
            4,
            &EnvEvent::ThreadRemoved {
                thread_id: kept.clone(),
            },
        );
        let stale = store.apply_frame(&stale_frame);
        assert!(stale.env.removed_threads.is_empty());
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
            host_pressure: Box::default(),
            review_guide_runs: vec![],
            daemon_update: None,
            desktop_update: None,
        });
        let pruned = reset.thread(&gone).unwrap();
        assert!(pruned.list_changed && pruned.turns_from.is_some());
        assert!(reset.thread(&kept).is_none());
        assert!(store.thread(&gone).is_none());
        assert!(store.thread(&kept).is_some());
    }

    fn held(file: &Attachment) -> Held {
        Held::Ready(file.clone())
    }

    fn stage(store: &mut ClientStore, thread: &ThreadId, key: &str) {
        let draft = Draft::from_message(key.into(), None);
        let message = draft_message(thread.clone(), key.into(), &draft, key.into());
        store.stage(message, draft, 0).unwrap();
    }

    fn deliver(store: &mut ClientStore, thread: &ThreadId, result: Result<(), ErrorCode>) {
        let outbox = store.outbox(thread);
        let (sent, _) = outbox.begin(held).unwrap();
        let result = result.map_err(RpcError::new);
        outbox
            .settle(&sent.message.client_msg_id, result.as_ref().map(|_| ()))
            .unwrap();
    }

    fn settings(thread: &ThreadId, seq: u64, configuration: u64) -> (EventFrame, ThreadSummary) {
        let mut frame = upserted(thread, seq, ThreadStatus::Idle);
        let Some(EnvEvent::ThreadUpserted { mut thread }) = frame.env_event() else {
            unreachable!()
        };
        thread.organization.configuration = configuration;
        let summary = (*thread).clone();
        frame = EventFrame::env(seq, &EnvEvent::ThreadUpserted { thread });
        (frame, summary)
    }

    #[test]
    fn a_reconnected_moved_thread_stops_local_dispatch_and_preserves_the_draft() {
        use s1_protocol::handoff::{Phase, State};
        let mut store = ClientStore::default();
        let id = ThreadId::from_raw("thr_1");
        store.apply_frame(&settings(&id, 1, 1).0);
        stage(&mut store, &id, "unsent");
        for (index, phase) in [
            Phase::Preparing,
            Phase::Sending,
            Phase::Checking,
            Phase::Moved,
        ]
        .into_iter()
        .enumerate()
        {
            let seq = index as u64 + 2;
            let mut thread = settings(&id, seq, 1).1;
            thread.handoff = Some(Box::new(State {
                id: "move".into(),
                phase,
                environment_id: "work".into(),
                label: "Work".into(),
                project_id: None,
                item_id: None,
                other_thread: None,
                fenced: false,
                error: None,
                after_seq: 1,
            }));
            store.apply_frame(&EventFrame::env(
                seq,
                &EnvEvent::ThreadUpserted {
                    thread: Box::new(thread),
                },
            ));
            let draft = Draft::from_message("text".into(), None);
            let message = draft_message(id.clone(), "late".into(), &draft, "text".into());
            assert!(matches!(
                store.stage(message, draft, 1),
                Err(ErrorCode::ThreadBusy)
            ));
            assert!(store.next_delivery(&id, held).is_none());
        }
        store.apply_frame(&settings(&id, 6, 1).0);
        assert_eq!(leaving(&mut store, &id), [("unsent".into(), 1)]);
    }

    #[test]
    fn unsent_messages_follow_the_settings_changed_here_and_a_retry_takes_the_current_ones() {
        let mut store = ClientStore::default();
        let id = ThreadId::from_raw("thr_1");
        store.apply_frame(&settings(&id, 1, 1).0);
        for key in ["first", "second", "third"] {
            stage(&mut store, &id, key);
        }
        let change = |store: &mut ClientStore, seq: u64, configuration: u64| {
            let ticket = store.begin_edit(&effort(&id, "high"), 0).unwrap().0;
            assert!(store.next_delivery(&id, held).is_none());
            let (_, ack) = settings(&id, seq, configuration);
            store.finish_edit(&id, ticket, Some(&ack));
        };
        change(&mut store, 2, 2);
        let (first, _) = store.next_delivery(&id, held).unwrap();
        assert_eq!(first.configuration, 2);
        let settle = |store: &mut ClientStore, key: &str, code: ErrorCode| {
            let outbox = store.outbox(&id);
            outbox
                .settle(&key.into(), Err(&RpcError::new(code)))
                .unwrap();
        };
        settle(&mut store, "first", ErrorCode::Disconnected);
        change(&mut store, 3, 3);
        store.retry(&id, &"local/first".into()).unwrap();
        assert_eq!(store.next_delivery(&id, held).unwrap().0, first);
        settle(&mut store, "first", ErrorCode::ThreadChanged);
        store.retry(&id, &"local/first".into()).unwrap();
        assert_eq!(store.next_delivery(&id, held).unwrap().0.configuration, 3);
        store.outbox(&id).settle(&"first".into(), Ok(())).unwrap();

        store.apply_frame(&settings(&id, 4, 4).0);
        change(&mut store, 5, 5);
        assert_eq!(store.next_delivery(&id, held).unwrap().0.configuration, 3);
        settle(&mut store, "second", ErrorCode::ThreadChanged);
        store.retry(&id, &"local/second".into()).unwrap();
        assert_eq!(store.next_delivery(&id, held).unwrap().0.configuration, 5);
    }

    fn effort(thread: &ThreadId, level: &str) -> ThreadUpdateParams {
        ThreadUpdateParams {
            effort: Some(level.into()),
            ..ThreadUpdateParams::new(thread.clone())
        }
    }

    fn leaving(store: &mut ClientStore, thread: &ThreadId) -> Vec<(String, u64)> {
        let mut sent = Vec::new();
        while let Some((request, _)) = store.next_delivery(thread, held) {
            let key = &request.message.client_msg_id;
            store.outbox(thread).settle(key, Ok(())).unwrap();
            sent.push((key.to_string(), request.configuration));
        }
        sent
    }

    fn kept_back(store: &ClientStore, thread: &ThreadId) -> Vec<String> {
        let outbox = &store.thread(thread).unwrap().outbox;
        outbox
            .ids()
            .filter(|id| {
                let pending = outbox.item(id, held).unwrap();
                let reason = pending.failure.and_then(|error| error.params.get("reason"));
                pending.delivery == Delivery::Rejected && reason.is_some_and(|r| r == "settings")
            })
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_message_written_after_a_settings_change_leaves_with_it_or_not_at_all() {
        let id = ThreadId::from_raw("thr_1");
        let changing = || {
            let mut store = ClientStore::default();
            store.apply_frame(&settings(&id, 1, 1).0);
            stage(&mut store, &id, "before");
            let first = store.begin_edit(&effort(&id, "high"), 0).unwrap().0;
            let second = store.begin_edit(&effort(&id, "max"), 0).unwrap().0;
            stage(&mut store, &id, "after");
            assert!(store.next_delivery(&id, held).is_none());
            (store, first, second)
        };
        let at = |key: &str, configuration: u64| (key.to_owned(), configuration);

        let (mut store, first, second) = changing();
        store.finish_edit(&id, first, Some(&settings(&id, 2, 2).1));
        assert!(store.next_delivery(&id, held).is_none());
        store.finish_edit(&id, second, Some(&settings(&id, 3, 3).1));
        assert_eq!(leaving(&mut store, &id), [at("before", 3), at("after", 3)]);

        let (mut store, first, second) = changing();
        store.finish_edit(&id, second, Some(&settings(&id, 3, 3).1));
        assert!(store.next_delivery(&id, held).is_none());
        store.finish_edit(&id, first, Some(&settings(&id, 2, 2).1));
        assert_eq!(leaving(&mut store, &id), [at("before", 3), at("after", 3)]);

        let (mut store, first, second) = changing();
        store.finish_edit(&id, first, Some(&settings(&id, 2, 2).1));
        let change = store.finish_edit(&id, second, None);
        assert_eq!(change.items, ["local/after".into()]);
        assert_eq!(leaving(&mut store, &id), [at("before", 2)]);
        assert_eq!(kept_back(&store, &id), ["local/after"]);
        let third = store.begin_edit(&effort(&id, "low"), 0).unwrap().0;
        store.retry(&id, &"local/after".into()).unwrap();
        store.finish_edit(&id, third, None);
        assert_eq!(kept_back(&store, &id), ["local/after"]);
        store.retry(&id, &"local/after".into()).unwrap();
        assert_eq!(leaving(&mut store, &id), [at("after", 2)]);
    }

    #[test]
    fn a_change_made_elsewhere_counts_as_seen_only_while_no_choice_of_this_device_covers_it() {
        let id = ThreadId::from_raw("thr_1");
        for (own, elsewhere, sent) in [(2, 3, 2), (3, 2, 3)] {
            let mut store = ClientStore::default();
            store.apply_frame(&settings(&id, 1, 1).0);
            let change = store.begin_edit(&effort(&id, "high"), 0).unwrap().0;
            store.apply_frame(&settings(&id, 2, elsewhere).0);
            stage(&mut store, &id, "after");
            store.finish_edit(&id, change, Some(&settings(&id, 3, own).1));
            assert_eq!(leaving(&mut store, &id), [("after".to_owned(), sent)]);
        }
    }

    #[test]
    fn losing_the_host_during_a_settings_change_keeps_back_what_was_written_for_it() {
        let id = ThreadId::from_raw("thr_1");
        for away in [ClientStore::suspend, ClientStore::park] {
            let mut store = ClientStore::default();
            store.apply_frame(&settings(&id, 1, 1).0);
            stage(&mut store, &id, "before");
            store.begin_edit(&effort(&id, "high"), 0).unwrap();
            stage(&mut store, &id, "after");
            away(&mut store);
            store.apply_frame(&settings(&id, 2, 1).0);
            store.resume();
            assert_eq!(leaving(&mut store, &id), [("before".to_owned(), 1)]);
            assert_eq!(kept_back(&store, &id), ["local/after"]);

            stage(&mut store, &id, "later");
            let change = store.begin_edit(&effort(&id, "high"), 0).unwrap().0;
            store.finish_edit(&id, change, None);
            assert_eq!(kept_back(&store, &id), ["local/after"]);
        }
    }

    #[test]
    fn pinning_renaming_and_archiving_hold_no_message_back() {
        let id = ThreadId::from_raw("thr_1");
        let patch = ThreadUpdateParams::new(id.clone());
        for patch in [
            ThreadUpdateParams {
                pinned: Some(true),
                ..patch.clone()
            },
            ThreadUpdateParams {
                title: Some("Renamed".into()),
                ..patch.clone()
            },
            ThreadUpdateParams {
                archived: Some(true),
                ..patch.clone()
            },
        ] {
            let mut store = ClientStore::default();
            store.apply_frame(&settings(&id, 1, 1).0);
            let ticket = store.begin_edit(&patch, 0).unwrap().0;
            stage(&mut store, &id, "first");
            assert_eq!(leaving(&mut store, &id), [("first".to_owned(), 1)]);
            stage(&mut store, &id, "second");
            store.finish_edit(&id, ticket, None);
            assert_eq!(leaving(&mut store, &id), [("second".to_owned(), 1)]);
        }
    }

    fn echo(store: &ClientStore, thread: &ThreadId, key: &str) -> Item {
        let id = ItemId::from_raw(format!("local/{key}"));
        let outbox = &store.thread(thread).unwrap().outbox;
        Item {
            item_id: ItemId::from_raw(format!("itm_{key}")),
            ..outbox.item(&id, held).unwrap().item.clone()
        }
    }

    fn waiting(store: &ClientStore) -> Vec<String> {
        store
            .outboxes()
            .flat_map(|(_, outbox)| outbox.ids().map(ToString::to_string))
            .collect()
    }

    #[test]
    fn a_late_echo_of_an_unconfirmed_message_lets_the_next_one_go() {
        let mut store = ClientStore::default();
        let thread = ThreadId::from_raw("thr_1");
        stage(&mut store, &thread, "first");
        stage(&mut store, &thread, "second");
        deliver(&mut store, &thread, Err(ErrorCode::Disconnected));
        assert!(store.outbox(&thread).begin(held).is_none());
        let event = ThreadEvent::UserMsg {
            item: echo(&store, &thread, "first"),
        };
        let change = store.apply_frame(&EventFrame::thread(thread.clone(), 1, &event));
        assert!(change.thread(&thread).unwrap().outbox_freed);
        deliver(&mut store, &thread, Ok(()));

        let subscription = ThreadSubscription::Snapshot {
            snapshot_seq: 2,
            items: vec![echo(&store, &thread, "second")],
            turns: vec![],
            has_more: false,
            git_action_progress: vec![],
        };
        let change = store.apply_subscription(thread.clone(), subscription);
        assert!(!change.thread(&thread).unwrap().outbox_freed);
        assert!(waiting(&store).is_empty());
    }

    fn snapshot(env_seq: u64) -> EnvSnapshot {
        serde_json::from_value(serde_json::json!({
            "env_seq": env_seq, "projects": [], "threads": [], "permissions": [], "agents": []
        }))
        .unwrap()
    }

    #[test]
    fn reconnect_only_publishes_changed_rows_and_keeps_loaded_history_until_deletion() {
        let mut store = ClientStore::default();
        let kept = ThreadId::from_raw("kept");
        let gone = ThreadId::from_raw("gone");
        store.apply_frame(&upserted(&kept, 1, ThreadStatus::Idle));
        store.apply_frame(&upserted(&gone, 2, ThreadStatus::Idle));
        store.apply_frame(&turn(&kept, 7, None));
        store.apply_frame(&turn(&gone, 8, None));
        let mut edited = store.env().thread(&kept).unwrap().clone();
        edited.title = "edited remotely".into();
        let mut changed = snapshot(3);
        changed.threads.push(edited.clone());
        let refresh = store.refresh_env(changed, vec![]);
        assert!(!refresh.env.thread_list);
        assert_eq!(refresh.env.threads, std::slice::from_ref(&kept));
        assert_eq!(store.env().thread(&kept), Some(&edited));
        assert!(store.env().thread(&gone).is_some());
        let same = store.refresh_env(snapshot(4), vec![]);
        assert!(!same.env.thread_list);
        assert!(same.env.threads.is_empty());
        assert!(!same.env.projects && !same.env.agents);
        assert!(same.env.permissions && same.env.settings);
        assert!(same.env.recheck_reads && !same.env.reset_reads);
        let removed = store.refresh_env(snapshot(5), vec![gone.clone()]);
        assert!(removed.env.thread_list && !removed.env.reset_threads);
        assert_eq!(removed.env.threads, std::slice::from_ref(&gone));
        assert!(removed.thread(&gone).is_some());
        assert!(store.env().thread(&gone).is_none());
        assert!(store.thread(&gone).is_none());
        assert_eq!(store.thread(&kept).unwrap().last_seq, 7);
        assert_eq!(store.env().env_seq, 5);
        store.reset_env(snapshot(6));
        assert!(store.env().thread(&kept).is_none());
    }

    #[test]
    fn a_snapshot_without_a_chat_keeps_what_it_has_not_sent_until_the_host_denies_it() {
        let mut store = ClientStore::default();
        let (unsent, sent) = (ThreadId::from_raw("unsent"), ThreadId::from_raw("sent"));
        stage(&mut store, &unsent, "waiting");
        stage(&mut store, &sent, "accepted");
        deliver(&mut store, &sent, Ok(()));
        let reset = store.reset_env(snapshot(3));
        assert!(reset.thread(&sent).is_some() && reset.thread(&unsent).is_none());
        assert_eq!(waiting(&store), ["local/waiting"]);

        store.apply_frame(&upserted(&unsent, 4, ThreadStatus::Idle));
        assert!(store.forget_unlisted(&unsent).is_none());
        store.reset_env(snapshot(5));
        assert!(store.forget_unlisted(&unsent).is_some());
        assert!(waiting(&store).is_empty());
    }

    #[test]
    fn a_parked_environment_shows_nothing_and_still_holds_unsent_messages() {
        let mut store = ClientStore::default();
        let (unsent, sent) = (ThreadId::from_raw("unsent"), ThreadId::from_raw("sent"));
        for (seq, thread) in [(1, &unsent), (2, &sent)] {
            store.apply_frame(&upserted(thread, seq, ThreadStatus::Idle));
        }
        stage(&mut store, &unsent, "first");
        stage(&mut store, &unsent, "second");
        stage(&mut store, &sent, "accepted");
        deliver(&mut store, &sent, Ok(()));
        let (first, _) = store.outbox(&unsent).begin(held).unwrap();
        store.park();
        assert_eq!(store.env().threads().count(), 0);
        assert_eq!(store.thread_ids().collect::<Vec<_>>(), [&unsent]);
        store.reset_env(snapshot(9));
        store.resume();
        assert_eq!(waiting(&store), ["local/first", "local/second"]);
        assert_eq!(store.outbox(&unsent).begin(held).unwrap().0, first);
    }

    #[test]
    fn workspace_choices_stay_known_while_the_host_is_away_and_leave_with_their_project() {
        let mut store = ClientStore::default();
        let project = ProjectId::from_raw("prj_1");
        let listed: EnvSnapshot = serde_json::from_value(serde_json::json!({
            "env_seq": 1, "threads": [], "permissions": [], "agents": [],
            "projects": [{
                "project_id": "prj_1", "name": "repo", "workspace_root": "/repo",
                "created_at": 0, "updated_at": 0
            }]
        }))
        .unwrap();
        store.reset_env(listed.clone());
        assert!(store.worktree_options(&project).is_none());
        let refs: ProjectWorktreeRefs = serde_json::from_value(serde_json::json!({
            "repository": true, "current_branch": "main", "worktree_paths": [],
            "refs": { "branches": [{ "name": "main", "remote": false }] }
        }))
        .unwrap();
        store.learn_refs(project.clone(), refs.clone());
        store.suspend();
        store.reset_env(listed.clone());
        let (options, known) = store.worktree_options(&project).unwrap();
        assert!(options.available && options.base_ref.unwrap().name == "main");
        assert_eq!(known, &refs);
        store.reset_env(snapshot(2));
        assert!(store.worktree_options(&project).is_none());
        store.reset_env(listed);
        store.learn_refs(project.clone(), refs);
        store.park();
        assert!(store.worktree_options(&project).is_none());
    }
}
