use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use s1_protocol::attachment::{Attachment, AttachmentRejection, Coverage, UploadGrant};
use s1_protocol::{ErrorCode, RpcError};

const LOCAL_PREFIX: &str = "local-";
const RESEND_LIMIT: u32 = 2;

pub fn is_local(id: &str) -> bool {
    id.starts_with(LOCAL_PREFIX)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Rejected(AttachmentRejection),
    Failed(ErrorCode),
}

impl From<RpcError> for Fault {
    fn from(error: RpcError) -> Self {
        let reason = error
            .params
            .get("reason")
            .and_then(|value| value.as_str())
            .and_then(AttachmentRejection::parse);
        match reason {
            Some(reason) if error.code == ErrorCode::AttachmentRejected => Self::Rejected(reason),
            _ => Self::Failed(error.code),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partial {
    pub grant: UploadGrant,
    pub covered: Coverage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Reading,
    Queued,
    Sending,
    Ready(Attachment),
    Failed(Fault),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    Ready(Attachment),
    Moving,
    Failed(Fault),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Live,
    History,
    Gone,
}

#[derive(Clone, Debug)]
pub struct Upload<S> {
    pub env: String,
    pub file: Attachment,
    pub source: Option<S>,
    pub stage: Stage,
    partial: Option<Partial>,
    urgent: Arc<AtomicBool>,
    attempt: u64,
    resent: u32,
    parked: bool,
}

impl<S> Upload<S> {
    fn new(env: &str, file: Attachment, source: Option<S>, stage: Stage) -> Self {
        Self {
            env: env.to_owned(),
            file,
            source,
            stage,
            partial: None,
            urgent: Arc::default(),
            attempt: 0,
            resent: 0,
            parked: false,
        }
    }

    pub fn retryable(&self) -> bool {
        matches!(self.stage, Stage::Failed(_)) && self.source.is_some()
    }

    pub fn sent(&self) -> u64 {
        match &self.stage {
            Stage::Ready(_) => self.file.size_bytes,
            Stage::Reading | Stage::Queued | Stage::Sending | Stage::Failed(_) => self
                .partial
                .as_ref()
                .map_or(0, |partial| partial.covered.received()),
        }
    }

    fn waits(&self) -> bool {
        match self.stage {
            Stage::Reading => true,
            Stage::Queued | Stage::Sending | Stage::Failed(_) => self.source.is_some(),
            Stage::Ready(_) => false,
        }
    }

    fn urgent(&self) -> bool {
        self.urgent.load(Ordering::Relaxed)
    }

    fn on_host(&self) -> Option<&Attachment> {
        match &self.stage {
            Stage::Ready(remote) => Some(remote),
            Stage::Reading | Stage::Queued | Stage::Sending | Stage::Failed(_) => self
                .partial
                .as_ref()
                .map(|partial| &partial.grant.attachment),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Job<S> {
    pub id: String,
    pub attempt: u64,
    pub file: Attachment,
    pub source: S,
    pub partial: Option<Partial>,
    pub urgent: Arc<AtomicBool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Released {
    pub id: String,
    pub env: String,
    pub remote: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Swept {
    pub released: Vec<Released>,
    pub paused: Vec<String>,
}

#[derive(Debug)]
pub struct Uploads<S> {
    entries: Vec<Upload<S>>,
    serial: u64,
}

impl<S> Default for Uploads<S> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            serial: 0,
        }
    }
}

impl<S: Clone> Uploads<S> {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Upload<S>> {
        self.entries.iter()
    }

    pub fn waiting_bytes(&self, in_memory: impl Fn(&S) -> u64) -> u64 {
        self.entries
            .iter()
            .filter(|entry| entry.waits())
            .map(|entry| {
                entry
                    .source
                    .as_ref()
                    .map_or(entry.file.size_bytes, &in_memory)
            })
            .sum()
    }

    pub fn get(&self, id: &str) -> Option<&Upload<S>> {
        self.entries.iter().find(|entry| entry.file.id == id)
    }

    fn entry(&mut self, id: &str) -> Option<&mut Upload<S>> {
        self.entries.iter_mut().find(|entry| entry.file.id == id)
    }

    fn running(&mut self, id: &str, attempt: u64) -> Option<&mut Upload<S>> {
        self.entry(id)
            .filter(|entry| entry.stage == Stage::Sending && entry.attempt == attempt)
    }

    pub fn add(&mut self, env: &str, file: Attachment, source: Option<S>, now: i64) -> Attachment {
        self.serial += 1;
        let file = Attachment {
            id: format!("{LOCAL_PREFIX}{now}-{}", self.serial),
            ..file
        };
        let stage = if source.is_some() {
            Stage::Queued
        } else {
            Stage::Reading
        };
        self.entries
            .push(Upload::new(env, file.clone(), source, stage));
        file
    }

    pub fn restore(&mut self, env: &str, file: Attachment, remote: Option<String>) {
        if !is_local(&file.id) || self.get(&file.id).is_some() {
            return;
        }
        let stage = match remote {
            Some(id) => Stage::Ready(Attachment { id, ..file.clone() }),
            None => Stage::Failed(Fault::Rejected(AttachmentRejection::Unavailable)),
        };
        self.entries.push(Upload::new(env, file, None, stage));
    }

    pub fn supply(&mut self, id: &str, source: S, size_bytes: u64) -> bool {
        let Some(entry) = self.entry(id).filter(|entry| entry.stage == Stage::Reading) else {
            return false;
        };
        entry.source = Some(source);
        entry.file.size_bytes = size_bytes;
        entry.stage = Stage::Queued;
        true
    }

    pub fn unreadable(&mut self, id: &str, reason: AttachmentRejection) -> bool {
        let Some(entry) = self.entry(id).filter(|entry| entry.stage == Stage::Reading) else {
            return false;
        };
        entry.stage = Stage::Failed(Fault::Rejected(reason));
        true
    }

    pub fn promote(&mut self, ids: &HashSet<String>) {
        self.entries
            .sort_by_key(|entry| !ids.contains(&entry.file.id));
        for entry in self
            .entries
            .iter()
            .filter(|entry| ids.contains(&entry.file.id))
        {
            entry.urgent.store(true, Ordering::Relaxed);
        }
    }

    pub fn next(&mut self, env: &str, lanes: usize) -> Option<Job<S>> {
        let sending = || {
            self.entries
                .iter()
                .filter(|entry| entry.env == env && entry.stage == Stage::Sending)
        };
        let (busy, urgent) = (
            sending().count(),
            sending().filter(|entry| entry.urgent()).count(),
        );
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.env == env && entry.stage == Stage::Queued && !entry.parked)?;
        let overtakes = lanes > 1 && entry.urgent() && urgent < lanes;
        if busy >= lanes && !overtakes {
            return None;
        }
        let source = entry.source.clone()?;
        entry.stage = Stage::Sending;
        entry.attempt += 1;
        Some(Job {
            id: entry.file.id.clone(),
            attempt: entry.attempt,
            file: entry.file.clone(),
            source,
            partial: entry.partial.clone(),
            urgent: entry.urgent.clone(),
        })
    }

    pub fn progress(&mut self, id: &str, attempt: u64, partial: Partial) -> bool {
        let Some(entry) = self.running(id, attempt) else {
            return false;
        };
        entry.partial = Some(partial);
        true
    }

    pub fn settle(&mut self, id: &str, attempt: u64, result: Result<Attachment, Fault>) -> bool {
        let Some(entry) = self.running(id, attempt) else {
            return false;
        };
        entry.stage = match result {
            Ok(remote) => {
                entry.partial = None;
                Stage::Ready(remote)
            }
            Err(Fault::Failed(ErrorCode::Disconnected)) => Stage::Queued,
            Err(fault) => Stage::Failed(fault),
        };
        true
    }

    pub fn trim(&mut self, budget: u64, in_memory: impl Fn(&S) -> u64) {
        let mut held = 0;
        for entry in self.entries.iter_mut().rev() {
            let Some(source) = &entry.source else {
                continue;
            };
            if !matches!(entry.stage, Stage::Ready(_)) {
                continue;
            }
            held += in_memory(source);
            if held > budget {
                entry.source = None;
            }
        }
    }

    pub fn retry(&mut self, id: &str) -> bool {
        let Some(entry) = self.entry(id).filter(|entry| entry.retryable()) else {
            return false;
        };
        entry.stage = Stage::Queued;
        true
    }

    pub fn expire(&mut self, remote: &HashSet<String>) -> bool {
        let mut recovering = true;
        for entry in &mut self.entries {
            if !matches!(&entry.stage, Stage::Ready(file) if remote.contains(&file.id)) {
                continue;
            }
            entry.stage = if entry.source.is_some() && entry.resent < RESEND_LIMIT {
                entry.resent += 1;
                Stage::Queued
            } else {
                recovering = false;
                Stage::Failed(Fault::Rejected(AttachmentRejection::Unavailable))
            };
        }
        recovering
    }

    pub fn held(&self, file: &Attachment) -> Held {
        if !is_local(&file.id) {
            return Held::Ready(file.clone());
        }
        match self.get(&file.id).map(|entry| &entry.stage) {
            Some(Stage::Ready(remote)) => Held::Ready(remote.clone()),
            Some(Stage::Failed(fault)) => Held::Failed(*fault),
            Some(Stage::Reading | Stage::Queued | Stage::Sending) => Held::Moving,
            None => Held::Failed(Fault::Rejected(AttachmentRejection::Unavailable)),
        }
    }

    pub fn remote_id(&self, id: &str) -> Option<String> {
        match &self.get(id)?.stage {
            Stage::Ready(remote) => Some(remote.id.clone()),
            Stage::Reading | Stage::Queued | Stage::Sending | Stage::Failed(_) => None,
        }
    }

    pub fn sweep(&mut self, holder: impl Fn(&str) -> Holder) -> Swept {
        let mut swept = Swept::default();
        self.entries.retain_mut(|entry| {
            let held = holder(&entry.file.id);
            entry.parked = held != Holder::Live;
            match held {
                Holder::Live => true,
                Holder::History => {
                    if entry.stage == Stage::Sending {
                        entry.stage = Stage::Queued;
                        swept.paused.push(entry.file.id.clone());
                    }
                    true
                }
                Holder::Gone => {
                    swept.released.push(Released {
                        id: entry.file.id.clone(),
                        env: entry.env.clone(),
                        remote: entry.on_host().map(|remote| remote.id.clone()),
                    });
                    false
                }
            }
        });
        swept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::attachment::AttachmentKind;

    fn file(name: &str) -> Attachment {
        Attachment {
            kind: AttachmentKind::File,
            id: String::new(),
            name: name.into(),
            mime_type: "text/plain".into(),
            size_bytes: 100,
            source: None,
        }
    }

    fn stored(id: &str, local: &Attachment) -> Attachment {
        Attachment {
            id: id.into(),
            ..local.clone()
        }
    }

    fn partial(id: &str, local: &Attachment, received: u64) -> Partial {
        let mut covered = Coverage::default();
        covered.add(0..received);
        Partial {
            grant: UploadGrant {
                attachment: stored(id, local),
                token: "token".into(),
                expires_at: 1,
                path: None,
            },
            covered,
        }
    }

    #[test]
    fn lanes_bound_each_environment_and_a_submitted_file_may_overtake() {
        let mut uploads = Uploads::default();
        let files: Vec<_> = ["a1", "a2", "a3", "a4"]
            .iter()
            .map(|name| uploads.add("a", file(name), Some(()), 1))
            .collect();
        uploads.add("b", file("b1"), Some(()), 1);
        let single = uploads.next("a", 1).unwrap();
        assert_eq!(single.file.name, "a1");
        assert!(uploads.next("a", 1).is_none());
        assert_eq!(uploads.next("b", 1).unwrap().file.name, "b1");
        assert_eq!(uploads.next("a", 2).unwrap().file.name, "a2");
        assert!(uploads.next("a", 2).is_none());
        uploads.promote(&HashSet::from([files[3].id.clone()]));
        assert!(uploads.next("a", 1).is_none());
        let urgent = uploads.next("a", 2).unwrap();
        assert_eq!(urgent.file.name, "a4");
        assert!(urgent.urgent.load(Ordering::Relaxed));
        assert!(uploads.next("a", 2).is_none());
        assert!(!single.urgent.load(Ordering::Relaxed));
        uploads.promote(&HashSet::from([files[0].id.clone()]));
        assert!(single.urgent.load(Ordering::Relaxed));
    }

    #[test]
    fn a_late_result_only_reaches_the_attempt_that_produced_it() {
        let mut uploads = Uploads::default();
        let local = uploads.add("a", file("shot"), Some(()), 1);
        let first = uploads.next("a", 1).unwrap();
        assert!(uploads.progress(&first.id, first.attempt, partial("old", &local, 40)));
        let dropped = Err(Fault::Failed(ErrorCode::Disconnected));
        assert!(uploads.settle(&first.id, first.attempt, dropped));
        assert_eq!(uploads.held(&local), Held::Moving);
        let second = uploads.next("a", 1).unwrap();
        assert!(!uploads.progress(&first.id, first.attempt, partial("old", &local, 90)));
        assert!(!uploads.settle(&first.id, first.attempt, Ok(stored("old", &local))));
        assert_eq!(uploads.get(&local.id).unwrap().sent(), 40);
        assert!(uploads.settle(&second.id, second.attempt, Ok(stored("new", &local))));
        assert_eq!(uploads.remote_id(&local.id).as_deref(), Some("new"));
        assert_eq!(uploads.get(&local.id).unwrap().sent(), 100);
        assert!(!uploads.settle(&second.id, second.attempt, Ok(stored("again", &local))));
    }

    #[test]
    fn what_the_host_already_has_survives_a_disconnect_and_is_named_when_released() {
        let mut uploads = Uploads::default();
        let local = uploads.add("a", file("shot"), Some(()), 1);
        let first = uploads.next("a", 3).unwrap();
        assert_eq!(first.partial, None);
        let held = partial("half", &local, 60);
        uploads.progress(&first.id, first.attempt, held.clone());
        uploads.settle(
            &first.id,
            first.attempt,
            Err(Fault::Failed(ErrorCode::Disconnected)),
        );
        let second = uploads.next("a", 3).unwrap();
        assert_eq!(second.partial, Some(held));
        assert_eq!(uploads.remote_id(&local.id), None);
        let swept = uploads.sweep(|_| Holder::Gone);
        assert_eq!(swept.released[0].remote.as_deref(), Some("half"));
    }

    #[test]
    fn identity_exists_before_the_file_is_read_and_a_failed_read_stays_in_place() {
        let mut uploads = Uploads::default();
        let a = uploads.add("a", file("a"), None, 7);
        let b = uploads.add("a", file("b"), None, 7);
        assert_ne!(a.id, b.id);
        assert!(is_local(&a.id));
        assert!(uploads.next("a", 1).is_none());
        assert_eq!(uploads.held(&a), Held::Moving);
        assert!(uploads.unreadable(&a.id, AttachmentRejection::Unreadable));
        assert_eq!(
            uploads.held(&a),
            Held::Failed(Fault::Rejected(AttachmentRejection::Unreadable))
        );
        assert!(!uploads.retry(&a.id));
        assert!(uploads.supply(&b.id, (), 120));
        assert!(!uploads.supply(&b.id, (), 120));
        assert_eq!(uploads.next("a", 1).unwrap().id, b.id);
    }

    #[test]
    fn a_failure_keeps_its_source_and_retries_as_a_new_attempt() {
        let mut uploads = Uploads::default();
        let local = uploads.add("a", file("a"), Some(()), 1);
        let job = uploads.next("a", 1).unwrap();
        let fault = Fault::Rejected(AttachmentRejection::PersistFailed);
        assert!(uploads.settle(&job.id, job.attempt, Err(fault)));
        assert_eq!(uploads.held(&local), Held::Failed(fault));
        assert!(uploads.next("a", 1).is_none());
        assert!(uploads.retry(&local.id));
        assert!(uploads.next("a", 1).unwrap().attempt > job.attempt);
    }

    #[test]
    fn only_bytes_the_host_still_needs_count_as_waiting() {
        let mut uploads = Uploads::default();
        let [reading, broken, failed, done] = ["reading", "broken", "failed", "done"]
            .map(|name| uploads.add("a", file(name), None, 1));
        assert_eq!(uploads.waiting_bytes(|()| 120), 400);
        uploads.unreadable(&broken.id, AttachmentRejection::Unreadable);
        assert_eq!(uploads.waiting_bytes(|()| 120), 300);
        for id in [&failed.id, &done.id] {
            uploads.supply(id, (), 120);
        }
        assert_eq!(uploads.waiting_bytes(|()| 120), 340);
        let job = uploads.next("a", 1).unwrap();
        let fault = Fault::Rejected(AttachmentRejection::DiskFull);
        uploads.settle(&job.id, job.attempt, Err(fault));
        let job = uploads.next("a", 1).unwrap();
        assert_eq!(uploads.waiting_bytes(|()| 120), 340);
        uploads.settle(&job.id, job.attempt, Ok(stored("pending", &done)));
        assert_eq!(uploads.waiting_bytes(|()| 120), 220);
        assert_eq!(uploads.waiting_bytes(|()| 0), 100);
        uploads.sweep(|id| {
            if id == reading.id {
                Holder::Live
            } else {
                Holder::Gone
            }
        });
        assert_eq!(uploads.waiting_bytes(|()| 120), 100);
    }

    #[test]
    fn submitted_files_move_ahead_of_unsent_drafts_in_selection_order() {
        let mut uploads = Uploads::default();
        let names = ["draft", "one", "two"];
        let files: Vec<_> = names
            .iter()
            .map(|name| uploads.add("a", file(name), Some(()), 1))
            .collect();
        uploads.promote(&HashSet::from([files[2].id.clone(), files[1].id.clone()]));
        for name in ["one", "two", "draft"] {
            let job = uploads.next("a", 1).unwrap();
            assert_eq!(job.file.name, name);
            uploads.settle(&job.id, job.attempt, Ok(stored(name, &job.file)));
        }
    }

    #[test]
    fn only_the_last_holder_releases_a_file_and_names_its_stored_copy() {
        let mut uploads = Uploads::default();
        let kept = uploads.add("a", file("kept"), Some(()), 1);
        let gone = uploads.add("a", file("gone"), Some(()), 1);
        for _ in 0..2 {
            let job = uploads.next("a", 1).unwrap();
            let remote = stored(&format!("pending-{}", job.file.name), &job.file);
            uploads.settle(&job.id, job.attempt, Ok(remote));
        }
        let swept = uploads.sweep(|id| {
            if id == kept.id {
                Holder::Live
            } else {
                Holder::Gone
            }
        });
        let released = Released {
            id: gone.id.clone(),
            env: "a".into(),
            remote: Some("pending-gone".into()),
        };
        assert_eq!(swept.released, [released]);
        assert!(uploads.get(&kept.id).is_some());
        assert_eq!(
            uploads.held(&gone),
            Held::Failed(Fault::Rejected(AttachmentRejection::Unavailable))
        );
    }

    #[test]
    fn a_restored_draft_reuses_its_stored_copy_and_reports_a_lost_one() {
        let mut uploads = Uploads::<()>::default();
        let local = |id: &str| Attachment {
            id: id.into(),
            ..file("a")
        };
        uploads.restore("a", local("local-1-1"), Some("pending-1".into()));
        uploads.restore("a", local("local-1-2"), None);
        uploads.restore("a", local("pending-old"), None);
        assert_eq!(uploads.iter().count(), 2);
        let Held::Ready(remote) = uploads.held(&local("local-1-1")) else {
            panic!("the stored copy must be reused");
        };
        assert_eq!(remote.id, "pending-1");
        assert!(matches!(uploads.held(&local("local-1-2")), Held::Failed(_)));
        assert!(matches!(
            uploads.held(&local("pending-old")),
            Held::Ready(_)
        ));
        assert!(!uploads.expire(&HashSet::from(["pending-1".to_owned()])));
        assert!(matches!(uploads.held(&local("local-1-1")), Held::Failed(_)));
    }

    #[test]
    fn a_copy_the_host_dropped_is_sent_again_while_its_source_is_held() {
        let mut uploads = Uploads::default();
        let local = uploads.add("a", file("a"), Some(()), 1);
        let job = uploads.next("a", 1).unwrap();
        uploads.settle(&job.id, job.attempt, Ok(stored("pending-1", &local)));
        uploads.expire(&HashSet::from(["pending-2".to_owned()]));
        assert!(matches!(uploads.held(&local), Held::Ready(_)));
        assert!(uploads.expire(&HashSet::from(["pending-1".to_owned()])));
        assert_eq!(uploads.held(&local), Held::Moving);
        for id in ["pending-3", "pending-4"] {
            let job = uploads.next("a", 1).unwrap();
            assert_eq!(job.id, local.id);
            uploads.settle(&job.id, job.attempt, Ok(stored(id, &local)));
            let gone = uploads.expire(&HashSet::from([id.to_owned()]));
            assert_eq!(gone, id == "pending-3");
        }
        assert!(matches!(uploads.held(&local), Held::Failed(_)));
        assert!(uploads.retry(&local.id));
    }

    #[test]
    fn only_the_newest_stored_files_keep_their_source_within_the_budget() {
        let mut uploads = Uploads::default();
        let files: Vec<_> = ["old", "new", "waiting"]
            .iter()
            .map(|name| uploads.add("a", file(name), Some(()), 1))
            .collect();
        for _ in 0..2 {
            let job = uploads.next("a", 1).unwrap();
            uploads.settle(&job.id, job.attempt, Ok(stored("pending", &job.file)));
        }
        uploads.trim(150, |()| 100);
        let kept = |file: &Attachment| uploads.get(&file.id).unwrap().source.is_some();
        assert_eq!(
            files.iter().map(kept).collect::<Vec<_>>(),
            [false, true, true]
        );
    }

    #[test]
    fn a_removed_file_stops_sending_and_an_undo_resumes_it_as_a_new_attempt() {
        let mut uploads = Uploads::default();
        let removed = uploads.add("a", file("big"), Some(()), 1);
        let other = uploads.add("a", file("small"), Some(()), 1);
        let first = uploads.next("a", 1).unwrap();
        let undone = |id: &str| {
            if id == removed.id {
                Holder::History
            } else {
                Holder::Live
            }
        };
        assert_eq!(uploads.sweep(undone).paused, [removed.id.as_str()]);
        assert!(uploads.sweep(undone).paused.is_empty());
        assert!(!uploads.settle(&first.id, first.attempt, Ok(stored("late", &removed))));
        let next = uploads.next("a", 1).unwrap();
        assert_eq!(next.id, other.id);
        uploads.settle(&next.id, next.attempt, Ok(stored("pending-2", &other)));
        assert!(uploads.next("a", 1).is_none());
        uploads.sweep(|_| Holder::Live);
        let resumed = uploads.next("a", 1).unwrap();
        assert_eq!(resumed.id, removed.id);
        assert!(resumed.attempt > first.attempt);
    }
}
