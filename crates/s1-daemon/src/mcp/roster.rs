use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard};

use s1_protocol::ids::ThreadId;
use s1_protocol::task::BackgroundWork;
use s1_provider::BackgroundTask;

use crate::rpc::hub::Hub;
use crate::store::{Store, StoreResult};

use crate::sync::LockExt;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    pub tasks: Vec<BackgroundTask>,
    pub awaited: BTreeSet<String>,
    native: BTreeMap<String, BackgroundWork>,
}

impl Roster {
    pub fn awaits(&self, task: &BackgroundTask) -> bool {
        self.awaited.contains(&task.task_id)
    }

    fn work(&self) -> Vec<BackgroundWork> {
        self.tasks
            .iter()
            .map(|task| BackgroundWork {
                task_id: task.task_id.clone(),
                kind: task.kind,
                label: task.description.clone(),
                command: task.command.clone(),
                progress: None,
                child_thread_id: None,
                pull_request_number: None,
                started_at: None,
                scheduled_at: task.scheduled_at,
                awaited: self.awaits(task),
            })
            .chain(self.native.values().cloned())
            .collect()
    }
}

pub fn publish(store: &Store, hub: &Hub, rosters: &Rosters, thread: &ThreadId) {
    let live = rosters.lock();
    let result = derive(store, live.get(thread), thread)
        .and_then(|work| store.set_background(thread, &work));
    match result {
        Ok(Some(summary)) => hub.thread_upserted(&summary),
        Ok(None) => {}
        Err(error) => tracing::warn!(%thread, %error, "background work update failed"),
    }
}

fn derive(
    store: &Store,
    roster: Option<&Roster>,
    thread: &ThreadId,
) -> StoreResult<Vec<BackgroundWork>> {
    let mut work = roster.map(Roster::work).unwrap_or_default();
    work.extend(store.active_delegated_work(thread)?);
    let mut task_ids = BTreeSet::new();
    let mut children = BTreeSet::new();
    work.retain(|task| {
        !task.task_id.is_empty()
            && task_ids.insert(task.task_id.clone())
            && task
                .child_thread_id
                .as_ref()
                .is_none_or(|id| children.insert(id.clone()))
    });
    Ok(work)
}

impl crate::engine::Engine {
    pub(crate) fn publish_background(&self, thread: &ThreadId) {
        publish(self.store(), self.hub(), &self.mcp().rosters, thread);
    }
}

#[derive(Default)]
pub struct Rosters {
    live: Mutex<HashMap<ThreadId, Roster>>,
}

impl Rosters {
    fn lock(&self) -> MutexGuard<'_, HashMap<ThreadId, Roster>> {
        self.live.locked()
    }

    pub fn open(&self, thread: &ThreadId) {
        self.lock().entry(thread.clone()).or_default();
    }

    pub fn close(&self, thread: &ThreadId) {
        self.lock().remove(thread);
    }

    pub(crate) fn release(
        &self,
        store: &Store,
        hub: &Hub,
        thread: &ThreadId,
        cause: crate::store::background::LossCause,
    ) -> StoreResult<()> {
        let mut live = self.lock();
        let Some(roster) = live.get(thread) else {
            return Ok(());
        };
        let lost = roster.work();
        if !lost.is_empty() {
            let remaining = derive(store, None, thread)?;
            store.record_background_loss(thread, cause, &lost, &remaining)?;
            hub.thread_upserted(&store.thread(thread)?);
        }
        live.remove(thread);
        Ok(())
    }

    pub fn get(&self, thread: &ThreadId) -> Option<Roster> {
        self.lock().get(thread).cloned()
    }

    pub fn native_running(&self, thread: &ThreadId, key: &str) -> bool {
        self.lock()
            .get(thread)
            .is_some_and(|roster| roster.native.contains_key(key))
    }

    pub fn start_native(&self, thread: &ThreadId, work: BackgroundWork) {
        self.lock()
            .entry(thread.clone())
            .or_default()
            .native
            .insert(work.task_id.clone(), work);
    }

    pub fn end_native(&self, thread: &ThreadId, key: &str) -> bool {
        self.lock()
            .get_mut(thread)
            .and_then(|roster| roster.native.remove(key))
            .is_some()
    }

    pub fn progress(&self, thread: &ThreadId, key: &str, text: &str) -> bool {
        let mut live = self.lock();
        let Some(task) = live
            .get_mut(thread)
            .and_then(|roster| roster.native.get_mut(key))
        else {
            return false;
        };
        let progress: String = text.trim().chars().take(160).collect();
        if progress.is_empty() || task.progress.as_ref() == Some(&progress) {
            return false;
        }
        task.progress = Some(progress);
        true
    }

    pub fn replace(&self, thread: &ThreadId, tasks: Vec<BackgroundTask>) {
        let mut live = self.lock();
        let roster = live.entry(thread.clone()).or_default();
        let previous: BTreeSet<String> = roster
            .tasks
            .iter()
            .map(|task| task.task_id.clone())
            .collect();
        let listed: BTreeSet<String> = tasks.iter().map(|task| task.task_id.clone()).collect();
        roster.awaited.retain(|id| listed.contains(id));
        for task in &tasks {
            if task.auto_awaited && !previous.contains(&task.task_id) {
                roster.awaited.insert(task.task_id.clone());
            }
        }
        roster.tasks = tasks;
    }

    pub fn mark(
        &self,
        thread: &ThreadId,
        task_ids: &[String],
        waiting: bool,
    ) -> Option<Vec<String>> {
        let mut live = self.lock();
        let roster = live.get_mut(thread)?;
        let mut matched: Vec<String> = Vec::new();
        for id in task_ids {
            if !matched.contains(id) && roster.tasks.iter().any(|task| task.task_id == *id) {
                matched.push(id.clone());
            }
        }
        for id in &matched {
            if waiting {
                roster.awaited.insert(id.clone());
            } else {
                roster.awaited.remove(id);
            }
        }
        Some(matched)
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::task::BackgroundKind;

    use super::*;

    fn task(id: &str, auto: bool) -> BackgroundTask {
        BackgroundTask {
            task_id: id.into(),
            kind: BackgroundKind::Command,
            description: None,
            command: None,
            auto_awaited: auto,
            scheduled_at: None,
        }
    }

    #[test]
    fn awaited_marks_follow_the_roster_like_t3() {
        let rosters = Rosters::default();
        let thread = ThreadId::new();
        assert_eq!(rosters.mark(&thread, &["a".into()], true), None);
        rosters.open(&thread);
        rosters.replace(&thread, vec![task("a", false), task("timer", true)]);
        let roster = rosters.get(&thread).unwrap();
        assert!(roster.work().iter().any(BackgroundWork::holds));
        assert!(roster.awaited.contains("timer"));
        assert_eq!(
            rosters.mark(&thread, &["a".into(), "a".into(), "zz".into()], true),
            Some(vec!["a".into()])
        );
        rosters.replace(&thread, vec![task("a", false)]);
        let roster = rosters.get(&thread).unwrap();
        assert_eq!(roster.awaited.iter().collect::<Vec<_>>(), ["a"]);
        rosters.mark(&thread, &["a".into()], false);
        assert!(
            !rosters
                .get(&thread)
                .unwrap()
                .work()
                .iter()
                .any(BackgroundWork::holds)
        );
        rosters.close(&thread);
        assert_eq!(rosters.get(&thread), None);
    }
}
