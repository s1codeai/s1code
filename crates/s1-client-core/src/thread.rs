use std::collections::{HashMap, HashSet, VecDeque, hash_map::Entry};
use std::ops::Range;
use std::sync::Arc;

use s1_protocol::checkpoint::{Checkpoint, CheckpointFile, CheckpointStatus};
use s1_protocol::event::{
    DeltaChannel, PermissionOutcome, StopReason, ThreadEvent, TurnTrigger, Usage,
};
use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::message::substantial;
use s1_protocol::model::{PendingPermission, ThreadStatus, Timestamp};
use s1_protocol::ops::{
    HistoryWindow, QueueAction, QueueUpdateParams, ThreadSubscription, TurnSummary,
};

use crate::change::{ItemDelta, advance, merge_unique};
use crate::git_progress::GitActionProgressState;
use crate::outbox::{Claimed, Outbox};
use crate::queue::{Queue, client_msg_id, sent_message};
use crate::thread_cache::{self, CachedThread};

#[derive(Clone, Debug, PartialEq)]
pub struct TurnState {
    pub turn_id: TurnId,
    pub trigger: TurnTrigger,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    pub stop_reason: Option<StopReason>,
    pub context_tokens: Option<u64>,
    pub context_window: Option<u64>,
    pub output_tokens: Option<u64>,
    pub stream_ms: Option<u64>,
    pub stream_tokens: Option<u64>,
    pub model_id: Option<String>,
    pub checkpoint_files: Option<Vec<CheckpointFile>>,
}

impl TurnState {
    fn summary(&self) -> TurnSummary {
        TurnSummary {
            turn_id: self.turn_id.clone(),
            stop_reason: self.stop_reason,
            trigger: self.trigger,
            started_at: self.started_at,
            ended_at: self.ended_at,
            context_tokens: self.context_tokens,
            context_window: self.context_window,
            output_tokens: self.output_tokens,
            stream_ms: self.stream_ms,
            stream_tokens: self.stream_tokens,
            model_id: self.model_id.clone(),
            checkpoint_files: self.checkpoint_files.clone(),
        }
    }
}

impl From<TurnSummary> for TurnState {
    fn from(t: TurnSummary) -> Self {
        Self {
            turn_id: t.turn_id,
            trigger: t.trigger,
            started_at: t.started_at,
            ended_at: t.ended_at,
            stop_reason: t.stop_reason,
            context_tokens: t.context_tokens,
            context_window: t.context_window,
            output_tokens: t.output_tokens,
            stream_ms: t.stream_ms,
            stream_tokens: t.stream_tokens,
            model_id: t.model_id,
            checkpoint_files: t.checkpoint_files,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineEdit {
    Insert(Range<usize>),
    ReplaceTail(usize),
    Outbox,
}

impl TimelineEdit {
    fn merge(self, next: Self) -> Option<Self> {
        use TimelineEdit::{Insert, Outbox, ReplaceTail};
        match (self, next) {
            (Insert(first), Insert(next)) => (first.start..=first.end)
                .contains(&next.start)
                .then_some(Insert(first.start..first.end + next.len())),
            (Outbox, Outbox) => Some(Outbox),
            (Outbox, Insert(range)) | (Insert(range), Outbox) => Some(ReplaceTail(range.start)),
            (Outbox, ReplaceTail(start)) | (ReplaceTail(start), Outbox) => Some(ReplaceTail(start)),
            (ReplaceTail(start), Insert(range)) | (Insert(range), ReplaceTail(start)) => {
                Some(ReplaceTail(start.min(range.start)))
            }
            (ReplaceTail(first), ReplaceTail(next)) => Some(ReplaceTail(first.min(next))),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadChange {
    pub list_changed: bool,
    pub edit: Option<TimelineEdit>,
    pub queue_changed: bool,
    pub items: Vec<ItemId>,
    pub deltas: Vec<ItemDelta>,
    pub turns_from: Option<usize>,
    pub permissions_changed: bool,
    pub git_progress_changed: bool,
    pub claimed: Vec<Claimed>,
    pub outbox_freed: bool,
}

impl ThreadChange {
    pub fn is_empty(&self) -> bool {
        !self.list_changed
            && !self.queue_changed
            && self.items.is_empty()
            && self.turns_from.is_none()
            && !self.permissions_changed
            && !self.git_progress_changed
            && self.claimed.is_empty()
            && !self.outbox_freed
    }

    pub fn delta(&self, id: &ItemId) -> Option<&str> {
        self.deltas
            .iter()
            .find(|d| &d.item_id == id)
            .map(|d| d.text.as_str())
    }

    pub fn merge(&mut self, other: ThreadChange) {
        self.deltas.retain_mut(|delta| {
            if let Some(text) = other.delta(&delta.item_id) {
                delta.text.push_str(text);
                true
            } else {
                !other.items.contains(&delta.item_id)
            }
        });
        for delta in other.deltas {
            if !self.items.contains(&delta.item_id) {
                self.deltas.push(delta);
            }
        }
        if other.list_changed {
            self.edit = if self.list_changed {
                self.edit
                    .take()
                    .zip(other.edit)
                    .and_then(|(first, next)| first.merge(next))
            } else {
                other.edit
            };
            self.list_changed = true;
        }
        self.queue_changed |= other.queue_changed;
        if let Some(start) = other.turns_from {
            self.turns_from = Some(start.min(self.turns_from.unwrap_or(start)));
        }
        self.permissions_changed |= other.permissions_changed;
        self.git_progress_changed |= other.git_progress_changed;
        self.claimed.extend(other.claimed);
        self.outbox_freed |= other.outbox_freed;
        merge_unique(&mut self.items, other.items);
    }

    pub fn all() -> Self {
        Self {
            list_changed: true,
            edit: None,
            queue_changed: true,
            items: Vec::new(),
            deltas: Vec::new(),
            turns_from: Some(0),
            permissions_changed: false,
            git_progress_changed: true,
            claimed: Vec::new(),
            outbox_freed: false,
        }
    }

    fn turns_from(index: usize) -> Self {
        Self {
            turns_from: Some(index),
            ..Self::default()
        }
    }

    fn item(id: &ItemId, added: bool) -> Self {
        Self {
            list_changed: added,
            items: vec![id.clone()],
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ThreadState {
    pub outbox: Outbox,
    pub thread_id: Option<ThreadId>,
    pub last_seq: u64,
    pub has_more_before: bool,
    read: bool,
    behind: bool,
    order: Vec<ItemId>,
    hidden: usize,
    windowed: bool,
    lead: bool,
    queue: Queue,
    items: HashMap<ItemId, Arc<Item>>,
    settling: HashMap<ItemId, Arc<Item>>,
    turns: Vec<TurnState>,
    stopping: Option<(TurnId, Timestamp)>,
    permissions: Vec<PendingPermission>,
    git_progress: VecDeque<GitActionProgressState>,
}

impl ThreadState {
    pub fn new(thread_id: ThreadId) -> Self {
        Self {
            thread_id: Some(thread_id),
            ..Self::default()
        }
    }

    pub fn is_read(&self) -> bool {
        self.read
    }

    pub(crate) fn leave(&mut self) {
        self.behind = true;
    }

    pub fn queued_messages(&self) -> Vec<Item> {
        self.queue.shown()
    }

    pub(crate) fn begin_queue_change(
        &mut self,
        update: &QueueUpdateParams,
        at: Timestamp,
    ) -> Option<(u64, ThreadChange)> {
        let ticket = self.queue.begin(update)?;
        let mut change = ThreadChange {
            queue_changed: true,
            ..ThreadChange::default()
        };
        if matches!(update.action, QueueAction::Send | QueueAction::Steer)
            && let Some(message) = self
                .queue
                .message(&update.item_id)
                .and_then(|item| sent_message(&update.thread_id, item))
        {
            change.merge(self.outbox.initial(message, at));
        }
        Some((ticket, change))
    }

    pub(crate) fn finish_queue_change(
        &mut self,
        ticket: u64,
        accepted: bool,
    ) -> Option<ThreadChange> {
        let refused = self.queue.finish(ticket, accepted)?;
        let mut change = ThreadChange {
            queue_changed: true,
            ..ThreadChange::default()
        };
        let message = self.queue.message(&refused).and_then(client_msg_id);
        if let Some(withdrawn) = message.and_then(|key| self.outbox.take_back(key)) {
            change.merge(withdrawn);
        }
        Some(change)
    }

    pub(crate) fn begin_stop(&mut self, at: Timestamp) -> Option<(TurnId, ThreadChange)> {
        let index = self.running_index().filter(|_| !self.behind)?;
        let turn = &mut self.turns[index];
        turn.ended_at = Some(at.max(turn.started_at));
        turn.stop_reason = Some(StopReason::Cancelled);
        self.stopping = Some((turn.turn_id.clone(), at));
        Some((turn.turn_id.clone(), ThreadChange::turns_from(index)))
    }

    pub(crate) fn undo_stop(&mut self, turn_id: &TurnId) -> Option<ThreadChange> {
        self.stopping.take_if(|(stopping, _)| stopping == turn_id)?;
        let index = self.turns.iter().rposition(|t| &t.turn_id == turn_id)?;
        let turn = &mut self.turns[index];
        turn.ended_at = None;
        turn.stop_reason = None;
        Some(ThreadChange::turns_from(index))
    }

    fn is_queued(&self, item: &Item) -> bool {
        item.status == ItemStatus::Pending
            && matches!(&item.body,
            ItemBody::UserMsg { client_msg_id: Some(id), .. }
                if self.thread_id.as_ref().is_none_or(|thread| *id != ClientMsgId::initial(thread)))
    }

    pub fn item_ids(&self) -> &[ItemId] {
        &self.order
    }

    pub fn visible_ids(&self) -> &[ItemId] {
        &self.order[self.hidden..]
    }

    pub fn visible_turns(&self) -> &[TurnState] {
        if self.hidden == 0 {
            return &self.turns;
        }
        let start = self
            .visible_ids()
            .first()
            .and_then(|id| self.item(id))
            .and_then(|item| {
                self.turns
                    .iter()
                    .rposition(|turn| turn.turn_id == item.turn_id)
            })
            .unwrap_or_default();
        &self.turns[start..]
    }

    pub fn has_earlier(&self) -> bool {
        self.hidden > 0 || self.has_more_before
    }

    fn page_start(&self, end: usize, window: HistoryWindow) -> usize {
        let window = if self.lead {
            HistoryWindow::LEAD
        } else {
            window
        };
        let widest = window.row_limit(window.items, true) as usize;
        let holds_prompt = self.order[..end]
            .iter()
            .rev()
            .take(widest)
            .any(|id| matches!(self.items[id].body, ItemBody::UserMsg { .. }));
        let limit = window.row_limit(window.items, holds_prompt) as usize;
        let mut turns = window.turns();
        let mut start = end;
        for id in self.order[..end].iter().rev().take(limit) {
            let item = &self.items[id];
            if !turns.includes(&item.turn_id) {
                break;
            }
            turns.record(item);
            start -= 1;
        }
        start
    }

    pub(crate) fn open_timeline(&mut self, lead: bool) {
        self.lead = lead;
        if !self.windowed {
            self.window_recent();
        }
    }

    fn window_recent(&mut self) {
        self.windowed = true;
        self.hidden = self.page_start(self.order.len(), HistoryWindow::RECENT);
    }

    pub(crate) fn reveal_earlier(&mut self) -> Option<ThreadChange> {
        if self.hidden == 0 {
            return None;
        }
        let before = self.hidden;
        self.hidden = self.page_start(before, HistoryWindow::EARLIER);
        Some(ThreadChange {
            list_changed: true,
            edit: Some(TimelineEdit::Insert(0..before - self.hidden)),
            turns_from: Some(0),
            ..ThreadChange::default()
        })
    }

    pub fn item(&self, id: &ItemId) -> Option<&Item> {
        self.items.get(id).map(Arc::as_ref)
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.order.iter().filter_map(|id| self.item(id))
    }

    pub fn turns(&self) -> &[TurnState] {
        &self.turns
    }

    pub fn git_progress(&self) -> impl Iterator<Item = &GitActionProgressState> {
        self.git_progress.iter()
    }

    pub(crate) fn restore_permissions(&mut self, permissions: Vec<PendingPermission>) -> bool {
        if permissions == self.permissions {
            return false;
        }
        self.permissions = permissions;
        true
    }

    pub fn pending_permissions(&self) -> &[PendingPermission] {
        &self.permissions
    }

    pub fn cached(&self) -> Option<CachedThread> {
        let thread_id = self.thread_id.clone()?;
        let busy = self.running_turn().is_some()
            || self.stopping.is_some()
            || !self.settling.is_empty()
            || !self.permissions.is_empty()
            || !self.queue.is_empty()
            || self.git_progress.iter().any(|action| action.running);
        if busy || self.last_seq == 0 || self.order.is_empty() {
            return None;
        }
        Some(CachedThread {
            version: thread_cache::VERSION,
            thread_id,
            last_seq: self.last_seq,
            has_more_before: self.has_more_before,
            items: self.order.iter().map(|id| self.items[id].clone()).collect(),
            turns: self.turns.iter().map(TurnState::summary).collect(),
        })
    }

    fn running_index(&self) -> Option<usize> {
        self.turns.iter().rposition(|t| t.ended_at.is_none())
    }

    pub fn running_turn(&self) -> Option<&TurnState> {
        self.running_index().map(|index| &self.turns[index])
    }

    pub fn settled_status(&self) -> Option<ThreadStatus> {
        if self.behind || self.running_turn().is_some() {
            return None;
        }
        let last = self.turns.last()?;
        Some(last.stop_reason.map_or(ThreadStatus::Idle, Into::into))
    }

    pub fn apply_subscription(&mut self, subscription: ThreadSubscription) -> ThreadChange {
        self.read = true;
        self.behind = false;
        match subscription {
            ThreadSubscription::Catchup { from_seq } => {
                self.last_seq = self.last_seq.min(from_seq);
                ThreadChange::default()
            }
            ThreadSubscription::Snapshot {
                snapshot_seq,
                items,
                turns,
                has_more,
                git_action_progress,
            } => {
                let mut claimed = Vec::new();
                let mut outbox_freed = false;
                for echo in items.iter().filter_map(|item| self.outbox.reconcile(item)) {
                    claimed.extend(echo.claimed);
                    outbox_freed |= echo.freed;
                }
                self.outbox.drop_landed();
                let (queued, items): (Vec<_>, Vec<_>) =
                    items.into_iter().partition(|item| self.is_queued(item));
                self.queue.restore(queued);
                if !(has_more && self.keep_before(&items, &turns)) {
                    self.hidden = 0;
                    self.windowed = false;
                    self.order.clear();
                    self.items.clear();
                    self.turns.clear();
                    self.has_more_before = has_more;
                }
                self.settling.clear();
                self.order.extend(items.iter().map(|i| i.item_id.clone()));
                self.items
                    .extend(items.into_iter().map(|i| (i.item_id.clone(), Arc::new(i))));
                self.turns.extend(turns.into_iter().map(TurnState::from));
                if let Some((turn_id, at)) = self.stopping.take()
                    && self
                        .running_turn()
                        .is_some_and(|turn| turn.turn_id == turn_id)
                {
                    self.begin_stop(at);
                }
                self.last_seq = snapshot_seq;
                self.git_progress.clear();
                for event in git_action_progress {
                    GitActionProgressState::apply(&mut self.git_progress, event);
                }
                ThreadChange {
                    claimed,
                    outbox_freed,
                    ..ThreadChange::all()
                }
            }
        }
    }

    fn keep_before(&mut self, items: &[Item], turns: &[TurnSummary]) -> bool {
        let Some(end) = items
            .first()
            .and_then(|first| self.order.iter().position(|id| *id == first.item_id))
        else {
            return false;
        };
        let arriving: HashSet<_> = items.iter().map(|item| &item.item_id).collect();
        let earlier = &self.order[..end];
        if earlier.iter().any(|id| {
            arriving.contains(id)
                || self.settling.contains_key(id)
                || !self.items[id].status.is_terminal()
        }) {
            return false;
        }
        let kept: HashSet<_> = earlier.iter().cloned().collect();
        self.order.truncate(end);
        self.items.retain(|id, _| kept.contains(id));
        self.hidden = self.hidden.min(end);
        let shown: HashSet<_> = self.items.values().map(|item| &item.turn_id).collect();
        self.turns.retain(|turn| {
            shown.contains(&turn.turn_id) && turns.iter().all(|next| next.turn_id != turn.turn_id)
        });
        true
    }

    pub fn prepend_history(
        &mut self,
        items: Vec<Item>,
        mut turns: Vec<TurnSummary>,
        has_more: bool,
    ) -> ThreadChange {
        let boundary_changed = self.has_more_before != has_more;
        self.has_more_before = has_more;
        if turns.len() > 1 {
            let mut missing: HashSet<_> = turns.iter().map(|turn| turn.turn_id.clone()).collect();
            for current in &self.turns {
                missing.remove(&current.turn_id);
                if missing.is_empty() {
                    break;
                }
            }
            turns.retain(|turn| missing.contains(&turn.turn_id));
        } else {
            turns.retain(|turn| !self.turns.iter().any(|t| t.turn_id == turn.turn_id));
        }
        let added_turns = turns.len();
        turns.sort_by_key(|turn| turn.started_at);
        self.turns.extend(turns.into_iter().map(TurnState::from));
        self.turns.rotate_right(added_turns);
        let previous_len = self.order.len();
        for item in items {
            if let Entry::Vacant(entry) = self.items.entry(item.item_id.clone()) {
                self.order.push(entry.key().clone());
                entry.insert(Arc::new(item));
            }
        }
        let added_items = self.order.len() - previous_len;
        self.order.rotate_right(added_items);
        if self.hidden > 0 {
            self.hidden += added_items;
        }
        ThreadChange {
            list_changed: added_items > 0 || boundary_changed,
            edit: (self.hidden == 0 && (added_items > 0 || boundary_changed))
                .then_some(TimelineEdit::Insert(0..added_items)),
            turns_from: (added_turns > 0).then_some(0),
            ..ThreadChange::default()
        }
    }

    pub(crate) fn insert_turn(&mut self, items: Vec<Item>) -> Option<ThreadChange> {
        let missing: Vec<Item> = items
            .into_iter()
            .filter(|item| !self.items.contains_key(&item.item_id))
            .collect();
        if missing.is_empty() {
            return None;
        }
        for item in missing {
            let (id, ordinal) = (item.item_id.clone(), item.ordinal);
            self.items.insert(id.clone(), Arc::new(item));
            self.place(id, ordinal);
        }
        Some(ThreadChange {
            list_changed: true,
            ..ThreadChange::default()
        })
    }

    pub fn apply(&mut self, seq: u64, event: ThreadEvent) -> ThreadChange {
        if !advance(&mut self.last_seq, seq) {
            return ThreadChange::default();
        }
        match event {
            ThreadEvent::TurnStarted {
                turn_id,
                trigger,
                at,
            } => self.start_turn(turn_id, trigger, at),
            ThreadEvent::TurnEnded {
                turn_id,
                stop_reason,
                at,
                usage,
            } => self.end_turn(&turn_id, stop_reason, at, &usage),
            ThreadEvent::TurnProgress {
                turn_id,
                model_id,
                stream_ms,
                stream_tokens,
            } => self.pace_turn(&turn_id, model_id, stream_ms, stream_tokens),
            ThreadEvent::AgentDelta {
                item_id,
                turn_id,
                channel,
                text,
            } => {
                let mut change = self.append_delta(item_id, turn_id, channel, text);
                if seq == 0 {
                    change.deltas.clear();
                }
                change
            }
            ThreadEvent::Permission {
                permission,
                outcome,
            } => self.apply_permission(permission, outcome.as_ref()),
            ThreadEvent::QueuedMessageRemoved { item_id } => self.remove_queued_message(&item_id),
            ThreadEvent::RolledBack { turn_ids } => self.roll_back(&turn_ids),
            ThreadEvent::GitActionProgress { progress } => {
                GitActionProgressState::apply(&mut self.git_progress, *progress);
                ThreadChange {
                    git_progress_changed: true,
                    ..ThreadChange::default()
                }
            }
            ThreadEvent::Checkpoint { checkpoint } => self.apply_checkpoint(checkpoint),
            ThreadEvent::UserMsg { item }
            | ThreadEvent::AgentMsg { item }
            | ThreadEvent::Thought { item }
            | ThreadEvent::Plan { item }
            | ThreadEvent::Item { item }
            | ThreadEvent::ContextReset { item }
            | ThreadEvent::System { item } => self.upsert(item),
        }
    }

    fn start_turn(&mut self, turn_id: TurnId, trigger: TurnTrigger, at: Timestamp) -> ThreadChange {
        let position = self.turns.iter().rposition(|turn| turn.turn_id == turn_id);
        let start = position.unwrap_or(self.turns.len());
        if position.is_none() {
            self.turns.push(TurnState {
                turn_id,
                trigger,
                started_at: at,
                ended_at: None,
                stop_reason: None,
                context_tokens: None,
                context_window: None,
                output_tokens: None,
                stream_ms: None,
                stream_tokens: None,
                model_id: None,
                checkpoint_files: None,
            });
        }
        ThreadChange {
            turns_from: Some(start),
            ..ThreadChange::default()
        }
    }

    fn end_turn(
        &mut self,
        turn_id: &TurnId,
        stop_reason: StopReason,
        at: Timestamp,
        usage: &Usage,
    ) -> ThreadChange {
        self.stopping.take_if(|(stopping, _)| stopping == turn_id);
        let position = self.turns.iter().rposition(|t| &t.turn_id == turn_id);
        if let Some(turn) = position.and_then(|i| self.turns.get_mut(i)) {
            turn.ended_at = Some(at);
            turn.stop_reason = Some(stop_reason);
            turn.context_tokens = usage.context_tokens;
            turn.context_window = usage.context_window;
            turn.output_tokens = usage.output_tokens;
            turn.stream_ms = usage.stream_ms;
            turn.stream_tokens = usage.stream_tokens;
            turn.model_id.clone_from(&usage.model_id);
        }
        ThreadChange {
            turns_from: Some(position.unwrap_or_default()),
            ..ThreadChange::default()
        }
    }

    fn pace_turn(
        &mut self,
        turn_id: &TurnId,
        model_id: Option<String>,
        stream_ms: u64,
        stream_tokens: u64,
    ) -> ThreadChange {
        let position = self.turns.iter().rposition(|t| &t.turn_id == turn_id);
        let Some(turn) = position.and_then(|i| self.turns.get_mut(i)) else {
            return ThreadChange::default();
        };
        turn.stream_ms = Some(stream_ms);
        turn.stream_tokens = Some(stream_tokens);
        turn.model_id = model_id.or(turn.model_id.take());
        ThreadChange {
            turns_from: position,
            ..ThreadChange::default()
        }
    }

    fn apply_permission(
        &mut self,
        permission: PendingPermission,
        outcome: Option<&PermissionOutcome>,
    ) -> ThreadChange {
        self.permissions
            .retain(|p| p.request_id != permission.request_id);
        if outcome.is_none() {
            self.permissions.push(permission);
        }
        ThreadChange {
            permissions_changed: true,
            ..ThreadChange::default()
        }
    }

    fn remove_queued_message(&mut self, item_id: &ItemId) -> ThreadChange {
        let queue_changed = self.queue.remove(item_id);
        let removed = self.items.remove(item_id).is_some();
        if removed {
            if self.order[..self.hidden].contains(item_id) {
                self.hidden -= 1;
            }
            self.order.retain(|id| id != item_id);
            if self.hidden == self.order.len() {
                self.window_recent();
            }
        }
        ThreadChange {
            list_changed: removed,
            turns_from: removed.then_some(0),
            queue_changed,
            ..ThreadChange::default()
        }
    }

    fn roll_back(&mut self, turn_ids: &[TurnId]) -> ThreadChange {
        let before = (self.order.len(), self.turns.len());
        let many = (turn_ids.len() > 1).then(|| turn_ids.iter().collect::<HashSet<_>>());
        let keep = |id: &TurnId| match &many {
            Some(dropped) => !dropped.contains(id),
            None => !turn_ids.contains(id),
        };
        self.items.retain(|_, item| keep(&item.turn_id));
        self.settling.retain(|_, item| keep(&item.turn_id));
        let items = &self.items;
        self.hidden = self.order[..self.hidden]
            .iter()
            .filter(|id| items.contains_key(id))
            .count();
        self.order.retain(|id| items.contains_key(id));
        if self.hidden == self.order.len() {
            self.window_recent();
        }
        self.turns.retain(|turn| keep(&turn.turn_id));
        ThreadChange {
            list_changed: before.0 != self.order.len(),
            turns_from: (before.1 != self.turns.len()).then_some(0),
            ..ThreadChange::default()
        }
    }

    fn apply_checkpoint(&mut self, checkpoint: Checkpoint) -> ThreadChange {
        let Some((index, turn)) = checkpoint.turn_id.as_ref().and_then(|id| {
            self.turns
                .iter_mut()
                .enumerate()
                .rev()
                .find(|(_, t)| &t.turn_id == id)
        }) else {
            return ThreadChange::default();
        };
        turn.checkpoint_files =
            (checkpoint.status == CheckpointStatus::Ready).then_some(checkpoint.files);
        ThreadChange {
            turns_from: Some(index),
            ..ThreadChange::default()
        }
    }

    pub(crate) fn settle(&mut self, item: Item) -> Option<ThreadChange> {
        let id = item.item_id.clone();
        let known = self.items.get_mut(&id)?;
        let asked = std::mem::replace(known, Arc::new(item));
        self.settling.entry(id.clone()).or_insert(asked);
        Some(ThreadChange::item(&id, false))
    }

    pub(crate) fn take_back(&mut self, id: &ItemId) -> Option<ThreadChange> {
        let asked = self.settling.remove(id)?;
        *self.items.get_mut(id)? = asked;
        Some(ThreadChange::item(id, false))
    }

    fn upsert(&mut self, mut item: Item) -> ThreadChange {
        let queued = self.is_queued(&item);
        if queued && self.queue.is_leaving(&item.item_id) {
            self.queue.put(item);
            return ThreadChange::default();
        }
        let echo = self.outbox.reconcile(&item);
        let replaced = echo.is_some();
        let (claimed, outbox_freed) =
            echo.map_or_else(Default::default, |echo| (echo.claimed, echo.freed));
        if queued {
            self.queue.put(item);
            return ThreadChange {
                list_changed: replaced,
                edit: replaced.then_some(TimelineEdit::Outbox),
                queue_changed: true,
                claimed,
                outbox_freed,
                ..ThreadChange::default()
            };
        }
        let queue_changed =
            matches!(item.body, ItemBody::UserMsg { .. }) && self.queue.remove(&item.item_id);
        let id = item.item_id.clone();
        let known = self.items.get(&id).map(|known| known.ordinal);
        if let Some(ordinal) = known {
            item.ordinal = item.ordinal.or(ordinal);
        } else if self.precedes_loaded(&item) {
            return ThreadChange {
                list_changed: replaced,
                edit: replaced.then_some(TimelineEdit::Outbox),
                queue_changed,
                claimed,
                outbox_freed,
                ..ThreadChange::default()
            };
        }
        if let Some(asked) = self.settling.get_mut(&id) {
            if !item.status.is_terminal() {
                *asked = Arc::new(item);
                return ThreadChange::default();
            }
            self.settling.remove(&id);
        }
        let ordinal = item.ordinal;
        let added = self.items.insert(id.clone(), Arc::new(item)).is_none();
        let at = if added {
            self.place(id.clone(), ordinal)
        } else {
            None
        };
        let edit = match (at, replaced) {
            (Some(index), true) => Some(TimelineEdit::ReplaceTail(index)),
            (Some(index), false) => Some(TimelineEdit::Insert(index..index + 1)),
            (None, true) => Some(TimelineEdit::Outbox),
            (None, false) => None,
        };
        ThreadChange {
            edit,
            queue_changed,
            claimed,
            outbox_freed,
            ..ThreadChange::item(&id, added || replaced)
        }
    }

    fn precedes_loaded(&self, item: &Item) -> bool {
        let first = self
            .order
            .first()
            .and_then(|id| self.items.get(id)?.ordinal);
        self.has_more_before
            && item
                .ordinal
                .zip(first)
                .is_some_and(|(ordinal, first)| ordinal < first)
    }

    fn place(&mut self, id: ItemId, ordinal: Option<u64>) -> Option<usize> {
        let at = ordinal.map_or(self.order.len(), |ordinal| {
            self.order
                .iter()
                .rposition(|known| {
                    self.items
                        .get(known)
                        .and_then(|item| item.ordinal)
                        .is_none_or(|placed| placed < ordinal)
                })
                .map_or(0, |index| index + 1)
        });
        if self.hidden > 0 && at <= self.hidden {
            self.hidden += 1;
        }
        self.order.insert(at, id);
        at.checked_sub(self.hidden)
    }

    fn append_delta(
        &mut self,
        item_id: ItemId,
        turn_id: TurnId,
        channel: DeltaChannel,
        text: String,
    ) -> ThreadChange {
        if let Some(item) = self.items.get_mut(&item_id) {
            let item = Arc::make_mut(item);
            if let ItemBody::AgentMsg { text: acc } | ItemBody::Thought { text: acc, .. } =
                &mut item.body
            {
                let was = substantial(acc);
                acc.push_str(&text);
                let mut change = ThreadChange::item(&item_id, false);
                if was == substantial(acc) {
                    change.deltas.push(ItemDelta { item_id, text });
                }
                return change;
            }
            return ThreadChange::item(&item_id, false);
        }
        let body = match channel {
            DeltaChannel::Message => ItemBody::AgentMsg { text },
            DeltaChannel::Thought => ItemBody::Thought {
                text,
                duration_ms: None,
            },
        };
        self.upsert(Item {
            item_id,
            turn_id,
            status: ItemStatus::Running,
            body,
            created_at: 0,
            updated_at: 0,
            ordinal: None,
            phase: None,
            omits_steps: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_counts_as_read_once_its_timeline_is_answered_even_when_it_is_empty() {
        let mut state = ThreadState::new(ThreadId::new());
        assert!(!state.is_read());
        let change = state.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 0,
            items: Vec::new(),
            turns: Vec::new(),
            has_more: false,
            git_action_progress: Vec::new(),
        });
        assert!(state.is_read());
        assert!(change.list_changed);
    }

    #[test]
    fn git_progress_restores_from_snapshot_and_folds_live_hook_results() {
        use s1_protocol::git_action::{
            GitActionProgressEvent, GitActionProgressKind, GitActionProgressStream,
            GitStackedAction,
        };

        let event = |id: &str, progress| GitActionProgressEvent {
            action_id: id.into(),
            cwd: "/repo".into(),
            action: GitStackedAction::Commit,
            progress,
        };
        let mut thread = ThreadState::default();
        let change = thread.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 10,
            items: vec![],
            turns: vec![],
            has_more: false,
            git_action_progress: vec![
                event(
                    "one",
                    GitActionProgressKind::HookStarted {
                        hook_name: "pre-commit".into(),
                    },
                ),
                event(
                    "one",
                    GitActionProgressKind::HookOutput {
                        hook_name: Some("pre-commit".into()),
                        stream: GitActionProgressStream::Stderr,
                        text: "Checking".into(),
                    },
                ),
            ],
        });
        assert!(change.git_progress_changed);
        let restored = thread.git_progress().next().unwrap();
        assert_eq!(restored.lines.front().map(String::as_str), Some("Checking"));
        assert!(restored.hooks[0].running);
        let terminal = event(
            "one",
            GitActionProgressKind::HookFinished {
                hook_name: "pre-commit".into(),
                exit_code: Some(17),
                duration_ms: Some(2),
            },
        );
        assert!(
            thread
                .apply(
                    11,
                    ThreadEvent::GitActionProgress {
                        progress: Box::new(terminal.clone())
                    }
                )
                .git_progress_changed
        );
        assert!(
            !thread
                .apply(
                    11,
                    ThreadEvent::GitActionProgress {
                        progress: Box::new(terminal)
                    }
                )
                .git_progress_changed
        );
        let hook = &thread.git_progress().next().unwrap().hooks[0];
        assert_eq!(hook.exit_code, Some(17));
        assert!(!hook.running);
    }

    fn waiting(text: &str) -> Item {
        Item {
            item_id: ItemId::from_raw(text),
            turn_id: TurnId::from_raw(text),
            status: ItemStatus::Pending,
            body: ItemBody::UserMsg {
                text: text.into(),
                client_msg_id: Some(ClientMsgId::from_raw(text)),
                delegated_from: None,
                moved_from: None,
                attachments: Vec::new(),
                context: None,
                selection: None,
            },
            created_at: 1,
            updated_at: 1,
            ordinal: None,
            phase: None,
            omits_steps: false,
        }
    }

    fn queue_of(messages: &[Item]) -> ThreadState {
        let mut thread = ThreadState::new(ThreadId::from_raw("chat"));
        for item in messages {
            thread.upsert(item.clone());
        }
        thread
    }

    fn update(item: &Item, action: QueueAction, text: Option<&str>) -> QueueUpdateParams {
        QueueUpdateParams {
            thread_id: ThreadId::from_raw("chat"),
            item_id: item.item_id.clone(),
            action,
            text: text.map(str::to_owned),
            target: None,
        }
    }

    #[test]
    fn a_queued_message_leaves_at_once_and_a_refusal_returns_it_to_its_place() {
        let messages = [waiting("a"), waiting("b"), waiting("c")];
        let rest = [messages[0].clone(), messages[2].clone()];
        for (action, sent) in [
            (QueueAction::Remove, false),
            (QueueAction::Send, true),
            (QueueAction::Steer, true),
        ] {
            let mut thread = queue_of(&messages);
            let (ticket, change) = thread
                .begin_queue_change(&update(&messages[1], action, None), 5)
                .unwrap();
            assert!(change.queue_changed);
            assert_eq!(change.edit.is_some(), sent);
            assert_eq!(thread.queued_messages(), rest);
            assert_eq!(thread.outbox.ids().count(), usize::from(sent));

            thread.upsert(messages[1].clone());
            assert_eq!(thread.queued_messages(), rest);
            assert_eq!(thread.outbox.ids().count(), usize::from(sent));

            assert!(thread.finish_queue_change(ticket, false).is_some());
            assert_eq!(thread.queued_messages(), messages);
            assert_eq!(thread.outbox.ids().count(), 0);
            assert!(thread.finish_queue_change(ticket, false).is_none());
        }
    }

    #[test]
    fn a_sent_queued_message_is_shown_once_while_and_after_it_lands() {
        let messages = [waiting("a"), waiting("b")];
        for reply_first in [true, false] {
            let mut thread = queue_of(&messages);
            let (ticket, _) = thread
                .begin_queue_change(&update(&messages[0], QueueAction::Send, None), 5)
                .unwrap();
            if reply_first {
                assert!(thread.finish_queue_change(ticket, true).is_none());
                assert_eq!(thread.queued_messages(), messages[1..]);
                assert_eq!(thread.outbox.ids().count(), 1);
            }
            thread.upsert(Item {
                status: ItemStatus::Completed,
                ..messages[0].clone()
            });
            if !reply_first {
                assert!(thread.finish_queue_change(ticket, true).is_none());
            }
            assert_eq!(thread.queued_messages(), messages[1..]);
            assert_eq!(thread.outbox.ids().count(), 0);
            assert_eq!(thread.item_ids(), [messages[0].item_id.clone()]);
        }
    }

    #[test]
    fn a_message_the_host_puts_back_into_the_queue_is_shown_there_again() {
        let messages = [waiting("a"), waiting("b")];
        let mut thread = queue_of(&messages);
        let (ticket, _) = thread
            .begin_queue_change(&update(&messages[0], QueueAction::Steer, None), 5)
            .unwrap();
        thread.finish_queue_change(ticket, true);
        assert_eq!(thread.queued_messages(), messages[1..]);
        assert!(thread.upsert(messages[0].clone()).queue_changed);
        assert_eq!(thread.queued_messages(), messages);
        assert_eq!(thread.outbox.ids().count(), 0);
    }

    #[test]
    fn an_edited_queued_message_reads_new_at_once_and_a_refusal_brings_the_old_text_back() {
        let messages = [waiting("a"), waiting("b")];
        let said = |thread: &ThreadState| -> Vec<String> {
            thread
                .queued_messages()
                .into_iter()
                .map(|item| match item.body {
                    ItemBody::UserMsg { text, .. } => text,
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        let edited = |text: &str| {
            let mut item = messages[0].clone();
            if let ItemBody::UserMsg { text: old, .. } = &mut item.body {
                *old = text.into();
            }
            item
        };
        let mut thread = queue_of(&messages);
        let edit = |text| update(&messages[0], QueueAction::Edit, Some(text));
        let (first, _) = thread.begin_queue_change(&edit("one"), 5).unwrap();
        let (second, _) = thread.begin_queue_change(&edit("two"), 6).unwrap();
        assert_eq!(said(&thread), ["two", "b"]);
        thread.finish_queue_change(second, false);
        assert_eq!(said(&thread), ["one", "b"]);
        assert!(thread.finish_queue_change(first, true).is_none());
        assert_eq!(said(&thread), ["one", "b"]);
        thread.upsert(edited("one"));
        thread.upsert(edited("from another window"));
        assert_eq!(said(&thread), ["from another window", "b"]);
    }

    #[test]
    fn a_removed_message_returns_at_once_when_it_is_restored() {
        let messages = [waiting("a"), waiting("b"), waiting("c")];
        let mut thread = queue_of(&messages);
        let (removal, _) = thread
            .begin_queue_change(&update(&messages[1], QueueAction::Remove, None), 5)
            .unwrap();
        thread.remove_queued_message(&messages[1].item_id);
        thread.finish_queue_change(removal, true);
        assert_eq!(thread.queued_messages().len(), 2);

        let restore = update(&messages[1], QueueAction::Restore, None);
        let (refused, _) = thread.begin_queue_change(&restore, 6).unwrap();
        assert_eq!(thread.queued_messages(), messages);
        thread.finish_queue_change(refused, false);
        assert_eq!(thread.queued_messages().len(), 2);

        let (restored, _) = thread.begin_queue_change(&restore, 7).unwrap();
        for item in [&messages[0], &messages[2]] {
            thread.remove_queued_message(&item.item_id);
        }
        for item in &messages {
            thread.upsert(item.clone());
        }
        thread.finish_queue_change(restored, true);
        assert_eq!(thread.queued_messages(), messages);
        thread.remove_queued_message(&messages[1].item_id);
        assert_eq!(thread.queued_messages().len(), 2);
    }

    fn running(turn: &str) -> ThreadState {
        let mut thread = ThreadState::new(ThreadId::from_raw("chat"));
        thread.start_turn(TurnId::from_raw(turn), TurnTrigger::User, 10);
        thread
    }

    #[test]
    fn a_stopped_turn_ends_at_once_and_runs_on_when_the_stop_is_refused() {
        let mut thread = running("one");
        let (turn, change) = thread.begin_stop(4).unwrap();
        assert_eq!(change.turns_from, Some(0));
        assert_eq!(thread.settled_status(), Some(ThreadStatus::Cancelled));
        assert_eq!(thread.turns()[0].ended_at, Some(10));
        assert!(thread.cached().is_none());
        assert!(thread.begin_stop(5).is_none());

        assert!(thread.undo_stop(&turn).is_some());
        assert_eq!(thread.running_turn().unwrap().turn_id, turn);
        assert_eq!(thread.running_turn().unwrap().stop_reason, None);
        assert!(thread.undo_stop(&turn).is_none());
    }

    #[test]
    fn the_host_has_the_last_word_on_a_stopped_turn() {
        let mut thread = running("one");
        let (turn, _) = thread.begin_stop(20).unwrap();
        thread.end_turn(&turn, StopReason::EndTurn, 25, &Usage::default());
        assert_eq!(thread.settled_status(), Some(ThreadStatus::Completed));
        assert_eq!(thread.turns()[0].ended_at, Some(25));
        assert!(thread.undo_stop(&turn).is_none());

        thread.start_turn(TurnId::from_raw("two"), TurnTrigger::User, 30);
        assert_eq!(thread.running_turn().unwrap().turn_id.as_str(), "two");
    }

    #[test]
    fn a_stop_on_its_way_survives_a_fresh_copy_of_the_chat() {
        for (still_running, expected) in [
            (true, Some(ThreadStatus::Cancelled)),
            (false, Some(ThreadStatus::Completed)),
        ] {
            let mut thread = running("one");
            thread.begin_stop(20).unwrap();
            let mut turn = thread.turns()[0].summary();
            turn.ended_at = (!still_running).then_some(15);
            turn.stop_reason = (!still_running).then_some(StopReason::EndTurn);
            thread.apply_subscription(ThreadSubscription::Snapshot {
                snapshot_seq: 9,
                items: vec![],
                turns: vec![turn],
                has_more: false,
                git_action_progress: vec![],
            });
            assert_eq!(thread.settled_status(), expected);
        }
    }

    use s1_protocol::event::PermissionOutcome;
    use s1_protocol::ids::RequestId;
    use s1_protocol::item::ActionCode;

    fn msg(id: &str, turn: &TurnId, text: &str) -> Item {
        Item {
            item_id: ItemId::from_raw(id),
            turn_id: turn.clone(),
            status: ItemStatus::Completed,
            body: ItemBody::AgentMsg { text: text.into() },
            created_at: 1,
            updated_at: 1,
            ordinal: None,
            phase: None,
            omits_steps: false,
        }
    }

    #[test]
    fn cache_capture_shares_the_item_until_a_late_delta_updates_it() {
        let mut state = ThreadState::new("thr_cache".into());
        let turn = TurnId::from_raw("turn");
        let item = msg("answer", &turn, "original");
        let id = item.item_id.clone();
        state.apply(1, ThreadEvent::for_item(item));
        let snapshot = state.cached().unwrap();
        let held: &Item = &snapshot.items[0];
        assert!(std::ptr::eq(held, state.item(&id).unwrap()));
        state.apply(
            2,
            ThreadEvent::AgentDelta {
                item_id: id.clone(),
                turn_id: turn,
                channel: DeltaChannel::Message,
                text: " text".to_owned(),
            },
        );
        assert!(matches!(&held.body, ItemBody::AgentMsg { text } if text == "original"));
        assert!(
            matches!(&state.item(&id).unwrap().body, ItemBody::AgentMsg { text } if text == "original text")
        );
    }

    #[test]
    fn coalesced_insertions_describe_only_a_contiguous_span_in_the_final_order() {
        let mut state = ThreadState::default();
        let turn = "turn".into();
        let mut write = |seq, ordinal| {
            let mut item = msg(&format!("i{ordinal}"), &turn, "answer");
            item.ordinal = Some(ordinal);
            state.apply(seq, ThreadEvent::for_item(item))
        };
        write(1, 1);
        write(2, 3);
        let mut tail = write(3, 4);
        tail.merge(write(4, 6));
        tail.merge(write(5, 5));
        tail.merge(write(6, 4));
        assert_eq!(tail.edit, Some(TimelineEdit::Insert(2..5)));
        tail.merge(write(7, 2));
        assert!(tail.list_changed);
        assert_eq!(tail.edit, None);
        tail.merge(write(8, 7));
        assert_eq!(tail.edit, None);
        let mut changes = write(9, 1);
        changes.merge(write(10, 8));
        assert_eq!(changes.edit, Some(TimelineEdit::Insert(7..8)));
        changes.merge(ThreadChange::all());
        assert_eq!(changes.edit, None);
    }

    #[test]
    fn a_batch_rewrites_only_the_affected_outbox_and_turn_suffixes() {
        let mut change = ThreadChange {
            list_changed: true,
            edit: Some(TimelineEdit::Outbox),
            turns_from: Some(12),
            ..ThreadChange::default()
        };
        for (edit, turn) in [
            (TimelineEdit::Insert(10_000..10_001), 13),
            (TimelineEdit::ReplaceTail(9_999), 11),
            (TimelineEdit::Outbox, 15),
        ] {
            change.merge(ThreadChange {
                list_changed: true,
                edit: Some(edit),
                turns_from: Some(turn),
                ..ThreadChange::default()
            });
        }
        assert_eq!(change.edit, Some(TimelineEdit::ReplaceTail(9_999)));
        assert_eq!(change.turns_from, Some(11));
        change.merge(ThreadChange::all());
        assert_eq!(change.edit, None);
        assert_eq!(change.turns_from, Some(0));
    }

    #[test]
    fn an_item_learned_late_takes_the_place_its_ordinal_gives_it() {
        let turn = TurnId::from_raw("trn_1");
        let placed = |id: &str, ordinal| Item {
            ordinal: Some(ordinal),
            ..msg(id, &turn, id)
        };
        let ids = |state: &ThreadState| -> Vec<String> {
            state.item_ids().iter().map(|id| id.to_string()).collect()
        };
        let window = |has_more| ThreadSubscription::Snapshot {
            snapshot_seq: 30,
            items: vec![placed("a", 10), placed("b", 20)],
            turns: vec![],
            has_more,
            git_action_progress: vec![],
        };
        let mut state = ThreadState::default();
        state.apply_subscription(window(true));
        state.apply(33, ThreadEvent::for_item(placed("d", 32)));
        let late = state.apply(34, ThreadEvent::for_item(placed("c", 31)));
        assert_eq!(late.edit, Some(TimelineEdit::Insert(2..3)));
        let settled = state.apply(35, ThreadEvent::for_item(placed("plan", 5)));
        assert!(!settled.list_changed);
        assert!(state.item(&ItemId::from_raw("plan")).is_none());
        assert_eq!(ids(&state), ["a", "b", "c", "d"]);
        let page = state.prepend_history(vec![placed("plan", 5)], vec![], false);
        assert_eq!(page.edit, Some(TimelineEdit::Insert(0..1)));
        assert_eq!(ids(&state), ["plan", "a", "b", "c", "d"]);
        state.apply(36, ThreadEvent::for_item(msg("old-host", &turn, "")));
        assert_eq!(ids(&state).last().map(String::as_str), Some("old-host"));
        state.apply(37, ThreadEvent::for_item(msg("c", &turn, "unplaced")));
        assert_eq!(
            state.item(&ItemId::from_raw("c")).unwrap().ordinal,
            Some(31)
        );

        let mut whole = ThreadState::default();
        whole.apply_subscription(window(false));
        assert!(
            whole
                .apply(31, ThreadEvent::for_item(placed("plan", 5)))
                .list_changed
        );
        assert_eq!(ids(&whole), ["plan", "a", "b"]);
    }

    #[test]
    fn the_steps_of_one_turn_join_a_chat_that_opened_on_its_messages() {
        let turn = TurnId::from_raw("trn_1");
        let placed = |id: &str, ordinal| Item {
            ordinal: Some(ordinal),
            ..msg(id, &turn, id)
        };
        let mut state = ThreadState::default();
        state.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 30,
            items: vec![placed("said", 20), placed("later", 40)],
            turns: vec![],
            has_more: true,
            git_action_progress: vec![],
        });
        let steps = vec![placed("read", 5), placed("said", 20), placed("sent", 30)];
        assert!(state.insert_turn(steps.clone()).unwrap().list_changed);
        let ids: Vec<_> = state.item_ids().iter().map(ToString::to_string).collect();
        assert_eq!(ids, ["read", "said", "sent", "later"]);
        assert!(state.has_more_before);
        assert!(state.insert_turn(steps).is_none());
    }

    #[test]
    fn deltas_create_then_extend_and_final_message_replaces() {
        let mut state = ThreadState::default();
        let turn = TurnId::from_raw("trn_1");
        let id = ItemId::from_raw("itm_a");
        let delta = |text: &str| ThreadEvent::AgentDelta {
            item_id: id.clone(),
            turn_id: turn.clone(),
            channel: DeltaChannel::Message,
            text: text.into(),
        };
        let first = state.apply(1, delta("Hel"));
        assert!(first.list_changed);
        let second = state.apply(2, delta("lo"));
        assert!(!second.list_changed);
        assert_eq!(second.items, vec![id.clone()]);
        assert!(
            matches!(&state.item(&id).unwrap().body, ItemBody::AgentMsg { text } if text == "Hello")
        );
        let unsequenced = state.apply(0, delta("!"));
        assert_eq!(unsequenced.items, std::slice::from_ref(&id));
        assert_eq!(unsequenced.delta(&id), None);
        assert_eq!(state.last_seq, 2);
        assert!(
            matches!(&state.item(&id).unwrap().body, ItemBody::AgentMsg { text } if text == "Hello!")
        );
        let done = state.apply(
            5,
            ThreadEvent::AgentMsg {
                item: msg("itm_a", &turn, "Hello!"),
            },
        );
        assert!(!done.list_changed);
        assert_eq!(state.item(&id).unwrap().status, ItemStatus::Completed);
        assert_eq!(state.item_ids().len(), 1);
        assert_eq!(state.last_seq, 5);
    }

    #[test]
    fn the_delta_that_makes_a_message_substantial_sends_it_whole() {
        let mut state = ThreadState::default();
        let id = ItemId::from_raw("itm_a");
        let mut seq = 0;
        let mut grow = |text: &str| {
            seq += 1;
            let delta = ThreadEvent::AgentDelta {
                item_id: id.clone(),
                turn_id: TurnId::from_raw("trn_1"),
                channel: DeltaChannel::Message,
                text: text.into(),
            };
            let change = state.apply(seq, delta);
            assert_eq!(change.items, std::slice::from_ref(&id));
            change.delta(&id).map(str::to_owned)
        };
        assert_eq!(grow("Two causes"), None);
        assert_eq!(grow(":"), Some(":".into()));
        assert_eq!(grow("\n\n- the cache"), None);
        assert_eq!(grow("\n- the fonts"), Some("\n- the fonts".into()));
    }

    #[test]
    fn duplicate_and_stale_seqs_are_ignored() {
        let mut state = ThreadState::default();
        let turn = TurnId::from_raw("trn_1");
        state.apply(
            3,
            ThreadEvent::AgentMsg {
                item: msg("itm_a", &turn, "a"),
            },
        );
        let stale = state.apply(
            2,
            ThreadEvent::AgentMsg {
                item: msg("itm_b", &turn, "b"),
            },
        );
        assert!(stale.is_empty());
        assert_eq!(state.item_ids().len(), 1);
    }

    #[test]
    fn a_background_command_link_resolves_across_snapshot_and_output_replacement() {
        let mut state = ThreadState::default();
        let task: s1_protocol::task::BackgroundWork = serde_json::from_value(serde_json::json!({
            "kind":"command","task_id":"job","item_id":"itm_cmd"
        }))
        .unwrap();
        let id = task.item_id.unwrap();
        let mut item = msg(id.as_str(), &TurnId::from_raw("trn_old"), "");
        item.status = ItemStatus::Running;
        item.body = ItemBody::ExecCommand {
            command: "make".into(),
            cwd: None,
            exit_code: None,
            duration_ms: None,
            output: Default::default(),
        };
        state.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 1,
            items: vec![item.clone()],
            turns: vec![],
            has_more: false,
            git_action_progress: vec![],
        });
        assert_eq!(state.item(&id), Some(&item));
        if let ItemBody::ExecCommand { output, .. } = &mut item.body {
            output.head = "ready".into();
        }
        let change = state.apply(2, ThreadEvent::for_item(item.clone()));
        assert_eq!(change.items, std::slice::from_ref(&id));
        assert!(!change.list_changed);
        assert_eq!(state.item(&id), Some(&item));
        assert!(state.running_turn().is_none());
    }

    #[test]
    fn reopening_a_long_chat_keeps_revealed_pages_without_losing_turns_or_live_changes() {
        let mut state = ThreadState::default();
        for n in 0..110 {
            let turn = TurnId::from_raw(format!("t{n}"));
            state.apply(
                2 * n + 1,
                ThreadEvent::TurnStarted {
                    turn_id: turn.clone(),
                    trigger: TurnTrigger::User,
                    at: n as i64,
                },
            );
            let mut item = msg(&format!("m{n}"), &turn, "");
            item.body = ItemBody::UserMsg {
                text: format!("prompt {n}"),
                client_msg_id: None,
                delegated_from: None,
                moved_from: None,
                attachments: vec![],
                context: None,
                selection: None,
            };
            state.apply(2 * n + 2, ThreadEvent::for_item(item));
        }
        state.open_timeline(false);
        assert_eq!(state.visible_ids().len(), 10);
        assert_eq!(state.visible_turns().len(), 10);
        assert_eq!(state.visible_ids()[0].as_str(), "m100");
        assert_eq!(state.item_ids().len(), 110);
        assert!(state.has_earlier());
        let arrival = state.apply(
            221,
            ThreadEvent::for_item(msg("answer", &TurnId::from_raw("t109"), "answer")),
        );
        assert_eq!(arrival.edit, Some(TimelineEdit::Insert(10..11)));
        assert_eq!(state.visible_ids().len(), 11);
        let earlier = state.reveal_earlier().unwrap();
        assert!(earlier.list_changed);
        assert_eq!(earlier.edit, Some(TimelineEdit::Insert(0..40)));
        assert_eq!(state.visible_ids()[0].as_str(), "m60");
        assert_eq!(state.visible_turns().len(), 50);
        assert!(state.reveal_earlier().is_some());
        assert_eq!(state.visible_ids()[0].as_str(), "m20");
        assert!(state.reveal_earlier().is_some());
        assert!(!state.has_earlier());
        assert_eq!(state.visible_ids(), state.item_ids());
        assert!(state.reveal_earlier().is_none());
        state.open_timeline(false);
        assert_eq!(state.visible_ids(), state.item_ids());
        state.roll_back(
            &(99..110)
                .map(|n| TurnId::from_raw(format!("t{n}")))
                .collect::<Vec<_>>(),
        );
        assert_eq!(state.visible_ids().len(), 99);
        assert_eq!(state.visible_ids().last().unwrap().as_str(), "m98");
        state.roll_back(
            &(0..99)
                .map(|n| TurnId::from_raw(format!("t{n}")))
                .collect::<Vec<_>>(),
        );
        assert!(state.visible_ids().is_empty());
    }

    #[test]
    fn a_later_snapshot_keeps_the_earlier_pages_it_continues() {
        let snapshot = |from: usize, to: usize, seq| ThreadSubscription::Snapshot {
            snapshot_seq: seq,
            items: (from..to)
                .map(|n| msg(&format!("m{n}"), &TurnId::from_raw(format!("t{n}")), "x"))
                .collect(),
            turns: Vec::new(),
            has_more: from > 0,
            git_action_progress: Vec::new(),
        };
        let ids = |state: &ThreadState| -> Vec<String> {
            state
                .visible_ids()
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        let mut state = ThreadState::default();
        state.apply_subscription(snapshot(0, 4, 4));
        state.apply_subscription(snapshot(2, 6, 9));
        assert_eq!(ids(&state), ["m0", "m1", "m2", "m3", "m4", "m5"]);
        assert!(!state.has_more_before);
        assert_eq!(state.last_seq, 9);
        state.apply_subscription(snapshot(8, 9, 20));
        assert_eq!(ids(&state), ["m8"]);
        assert!(state.has_more_before);

        let mut running = ThreadState::default();
        running.apply_subscription(snapshot(0, 4, 4));
        let mut step = msg("m0", &TurnId::from_raw("t0"), "x");
        step.status = ItemStatus::Running;
        running.apply(5, ThreadEvent::for_item(step));
        running.apply_subscription(snapshot(2, 6, 9));
        assert_eq!(ids(&running), ["m2", "m3", "m4", "m5"]);
        assert!(running.has_more_before);
    }

    #[test]
    fn a_long_turn_opens_whole_while_a_promptless_chat_keeps_the_short_window() {
        let prompt = |turn: &TurnId| {
            let mut item = msg("prompt", turn, "");
            item.body = ItemBody::UserMsg {
                text: "go".into(),
                client_msg_id: None,
                delegated_from: None,
                moved_from: None,
                attachments: vec![],
                context: None,
                selection: None,
            };
            item
        };
        let turn = TurnId::from_raw("t1");
        let mut state = ThreadState::default();
        state.apply(1, ThreadEvent::for_item(prompt(&turn)));
        for n in 0..200 {
            state.apply(
                n + 2,
                ThreadEvent::for_item(msg(&format!("step{n}"), &turn, "x")),
            );
        }
        state.open_timeline(false);
        assert_eq!(state.visible_ids().len(), 201);
        assert!(!state.has_earlier());

        let mut agent = ThreadState::default();
        for n in 0..200 {
            agent.apply(
                n + 1,
                ThreadEvent::for_item(msg(&format!("step{n}"), &turn, "x")),
            );
        }
        agent.open_timeline(false);
        assert_eq!(agent.visible_ids().len(), 75);
        assert!(agent.has_earlier());
    }

    #[test]
    fn snapshot_history_turns_and_permissions() {
        let mut state = ThreadState::default();
        let turn = TurnId::from_raw("trn_1");
        state.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 10,
            items: vec![msg("itm_c", &turn, "c")],
            turns: vec![],
            has_more: true,
            git_action_progress: vec![],
        });
        let change = state.prepend_history(
            vec![msg("itm_a", &turn, "a"), msg("itm_b", &turn, "b")],
            vec![],
            false,
        );
        assert!(change.list_changed);
        let ids: Vec<&str> = state.item_ids().iter().map(|i| i.as_str()).collect();
        assert_eq!(ids, vec!["itm_a", "itm_b", "itm_c"]);
        assert!(!state.has_more_before);

        state.apply(
            11,
            ThreadEvent::TurnStarted {
                turn_id: TurnId::from_raw("trn_2"),
                trigger: TurnTrigger::User,
                at: 100,
            },
        );
        assert!(state.running_turn().is_some());
        let permission = PendingPermission {
            request_id: RequestId::from_raw("prq_1"),
            thread_id: ThreadId::from_raw("thr_1"),
            item_id: None,
            action: ActionCode::Execute,
            title: None,
            command: Some("cargo test".into()),
            path: None,
            cwd: None,
            scope: None,
            created_at: 101,
        };
        state.apply(
            12,
            ThreadEvent::Permission {
                permission: permission.clone(),
                outcome: None,
            },
        );
        assert_eq!(state.pending_permissions().len(), 1);
        state.apply(
            13,
            ThreadEvent::Permission {
                permission,
                outcome: Some(PermissionOutcome::ApprovedOnce),
            },
        );
        assert!(state.pending_permissions().is_empty());
        state.apply(
            14,
            ThreadEvent::TurnEnded {
                turn_id: TurnId::from_raw("trn_2"),
                stop_reason: StopReason::EndTurn,
                at: 200,
                usage: Default::default(),
            },
        );
        assert!(state.running_turn().is_none());
        assert_eq!(state.turns()[0].ended_at, Some(200));
    }

    #[test]
    fn an_empty_final_page_retires_the_history_control_without_new_items() {
        let mut state = ThreadState {
            has_more_before: true,
            ..ThreadState::default()
        };
        let change = state.prepend_history(Vec::new(), Vec::new(), false);
        assert!(change.list_changed);
        assert!(!state.has_more_before);
    }

    #[test]
    fn older_history_brings_its_turns() {
        let mut state = ThreadState::default();
        let old = TurnId::from_raw("trn_1");
        let new = TurnId::from_raw("trn_2");
        let summary = |turn: &TurnId, at: i64| TurnSummary {
            stop_reason: None,
            turn_id: turn.clone(),
            trigger: TurnTrigger::User,
            started_at: at,
            ended_at: Some(at + 50),
            context_tokens: None,
            context_window: None,
            checkpoint_files: None,
            output_tokens: None,
            stream_ms: None,
            stream_tokens: None,
            model_id: None,
        };
        state.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 10,
            items: vec![msg("itm_c", &new, "c")],
            turns: vec![summary(&new, 200)],
            has_more: true,
            git_action_progress: vec![],
        });
        let change = state.prepend_history(
            vec![msg("itm_a", &old, "a"), msg("itm_b", &new, "b")],
            vec![summary(&old, 100), summary(&new, 200)],
            false,
        );
        assert!(change.list_changed);
        assert!(change.turns_from.is_some());
        let turns: Vec<&str> = state.turns().iter().map(|t| t.turn_id.as_str()).collect();
        assert_eq!(turns, vec!["trn_1", "trn_2"]);
        assert_eq!(state.turns()[0].ended_at, Some(150));
        let again = state.prepend_history(
            vec![msg("itm_c", &new, "stale")],
            vec![summary(&old, 100), summary(&new, 200)],
            false,
        );
        assert!(again.is_empty());
        assert_eq!(state.turns().len(), 2);
        assert_eq!(state.item_ids().len(), 3);
        assert_eq!(
            state.item(&ItemId::from_raw("itm_c")),
            Some(&msg("itm_c", &new, "c"))
        );
        let older = TurnId::from_raw("trn_0");
        let oldest = TurnId::from_raw("trn_first");
        state.prepend_history(
            vec![
                msg("itm_first", &oldest, "first"),
                msg("itm_0", &older, "0"),
            ],
            vec![summary(&older, 40), summary(&oldest, 10), summary(&old, 99)],
            false,
        );
        assert_eq!(
            state
                .turns()
                .iter()
                .map(|turn| turn.started_at)
                .collect::<Vec<_>>(),
            [10, 40, 100, 200]
        );
        let change = state.apply(
            11,
            ThreadEvent::RolledBack {
                turn_ids: vec![old, new],
            },
        );
        assert!(change.list_changed && change.turns_from.is_some());
        assert_eq!(
            state.item_ids(),
            [ItemId::from_raw("itm_first"), ItemId::from_raw("itm_0")]
        );
        assert_eq!(state.turns().len(), 2);
        assert!(state.item(&ItemId::from_raw("itm_b")).is_none());
    }

    #[test]
    fn a_running_turn_updates_its_speed_before_it_ends() {
        let mut state = ThreadState::default();
        let turn_id = TurnId::from_raw("trn_1");
        state.apply(
            1,
            ThreadEvent::TurnStarted {
                turn_id: turn_id.clone(),
                trigger: TurnTrigger::User,
                at: 1,
            },
        );
        let progress = |turn_id: &TurnId, stream_ms, stream_tokens| ThreadEvent::TurnProgress {
            turn_id: turn_id.clone(),
            model_id: Some("m".into()),
            stream_ms,
            stream_tokens,
        };
        let change = state.apply(2, progress(&turn_id, 1_500, 300));
        assert_eq!(change.turns_from, Some(0));
        let turn = &state.turns()[0];
        assert_eq!(
            (turn.stream_ms, turn.stream_tokens, turn.model_id.as_deref()),
            (Some(1_500), Some(300), Some("m"))
        );
        assert_eq!(turn.ended_at, None);
        let unknown = state.apply(3, progress(&TurnId::from_raw("trn_x"), 1, 1));
        assert_eq!(unknown.turns_from, None);
    }

    #[test]
    fn context_usage_comes_from_snapshot_and_turn_end() {
        let mut state = ThreadState::default();
        let old = TurnId::from_raw("trn_1");
        state.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 4,
            items: vec![msg("itm_a", &old, "a")],
            turns: vec![TurnSummary {
                stop_reason: None,
                turn_id: old.clone(),
                trigger: TurnTrigger::User,
                started_at: 1,
                ended_at: Some(2),
                context_tokens: Some(12_000),
                context_window: Some(200_000),
                checkpoint_files: None,
                output_tokens: None,
                stream_ms: None,
                stream_tokens: None,
                model_id: None,
            }],
            has_more: false,
            git_action_progress: vec![],
        });
        assert_eq!(state.turns()[0].context_tokens, Some(12_000));
        assert_eq!(state.turns()[0].context_window, Some(200_000));
        let next = TurnId::from_raw("trn_2");
        state.apply(
            5,
            ThreadEvent::TurnStarted {
                turn_id: next.clone(),
                trigger: TurnTrigger::User,
                at: 3,
            },
        );
        assert_eq!(state.turns()[1].context_tokens, None);
        state.apply(
            6,
            ThreadEvent::TurnEnded {
                turn_id: next,
                stop_reason: StopReason::EndTurn,
                at: 4,
                usage: s1_protocol::event::Usage {
                    context_tokens: Some(15_500),
                    context_window: Some(200_000),
                    model_id: Some("claude-opus-5-5".into()),
                    ..Default::default()
                },
            },
        );
        assert_eq!(state.turns()[1].context_tokens, Some(15_500));
        assert_eq!(state.turns()[1].context_window, Some(200_000));
        assert_eq!(
            state.turns()[1].model_id.as_deref(),
            Some("claude-opus-5-5")
        );
    }

    #[test]
    fn ready_checkpoints_set_the_turn_files() {
        let mut state = ThreadState::default();
        let turn = TurnId::from_raw("trn_1");
        state.apply(
            1,
            ThreadEvent::TurnStarted {
                turn_id: turn.clone(),
                trigger: TurnTrigger::User,
                at: 1,
            },
        );
        let file = CheckpointFile {
            path: "src/lib.rs".into(),
            additions: 2,
            deletions: 1,
        };
        let checkpoint = |status, turn_id: Option<TurnId>| s1_protocol::checkpoint::Checkpoint {
            thread_id: s1_protocol::ids::ThreadId::from_raw("th_1"),
            ordinal: 1,
            turn_id,
            status,
            files: vec![file.clone()],
            captured_at: 2,
        };
        let baseline = state.apply(
            2,
            ThreadEvent::Checkpoint {
                checkpoint: checkpoint(CheckpointStatus::Ready, None),
            },
        );
        assert!(baseline.turns_from.is_none());
        let ready = state.apply(
            3,
            ThreadEvent::Checkpoint {
                checkpoint: checkpoint(CheckpointStatus::Ready, Some(turn.clone())),
            },
        );
        assert!(ready.turns_from.is_some());
        assert_eq!(state.turns()[0].checkpoint_files, Some(vec![file.clone()]));
        state.apply(
            4,
            ThreadEvent::Checkpoint {
                checkpoint: checkpoint(CheckpointStatus::Error, Some(turn)),
            },
        );
        assert_eq!(state.turns()[0].checkpoint_files, None);
    }

    #[test]
    fn a_rollback_removes_the_dropped_turns_and_their_items() {
        let mut state = ThreadState::default();
        let kept = TurnId::from_raw("trn_1");
        let dropped = TurnId::from_raw("trn_2");
        for (seq, turn) in [(1, &kept), (2, &dropped)] {
            state.apply(
                seq,
                ThreadEvent::TurnStarted {
                    turn_id: turn.clone(),
                    trigger: TurnTrigger::User,
                    at: seq as i64,
                },
            );
        }
        state.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq: 3,
            items: vec![msg("itm_a", &kept, "a"), msg("itm_b", &dropped, "b")],
            turns: state
                .turns()
                .iter()
                .map(|turn| TurnSummary {
                    stop_reason: None,
                    turn_id: turn.turn_id.clone(),
                    trigger: TurnTrigger::User,
                    started_at: turn.started_at,
                    ended_at: None,
                    context_tokens: None,
                    context_window: None,
                    checkpoint_files: None,
                    output_tokens: None,
                    stream_ms: None,
                    stream_tokens: None,
                    model_id: None,
                })
                .collect(),
            has_more: false,
            git_action_progress: vec![],
        });
        let change = state.apply(
            4,
            ThreadEvent::RolledBack {
                turn_ids: vec![dropped],
            },
        );
        assert!(change.list_changed && change.turns_from.is_some());
        let ids: Vec<&str> = state.item_ids().iter().map(|id| id.as_str()).collect();
        assert_eq!(ids, ["itm_a"]);
        let turns: Vec<&str> = state.turns().iter().map(|t| t.turn_id.as_str()).collect();
        assert_eq!(turns, ["trn_1"]);
    }
}
