use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard};

use s1_protocol::ids::ThreadId;
use s1_provider::BackgroundTask;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    pub tasks: Vec<BackgroundTask>,
    pub awaited: BTreeSet<String>,
}

impl Roster {
    pub fn awaits(&self, task: &BackgroundTask) -> bool {
        self.awaited.contains(&task.task_id)
    }

    pub fn holds(&self) -> bool {
        self.tasks
            .iter()
            .any(|task| task.kind.always_holds() || self.awaits(task))
    }
}

#[derive(Default)]
pub struct Rosters {
    live: Mutex<HashMap<ThreadId, Roster>>,
}

impl Rosters {
    fn lock(&self) -> MutexGuard<'_, HashMap<ThreadId, Roster>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn open(&self, thread: &ThreadId) {
        self.lock().entry(thread.clone()).or_default();
    }

    pub fn close(&self, thread: &ThreadId) {
        self.lock().remove(thread);
    }

    pub fn get(&self, thread: &ThreadId) -> Option<Roster> {
        self.lock().get(thread).cloned()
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
        assert!(roster.holds());
        assert!(roster.awaited.contains("timer"));
        assert_eq!(
            rosters.mark(&thread, &["a".into(), "a".into(), "zz".into()], true),
            Some(vec!["a".into()])
        );
        rosters.replace(&thread, vec![task("a", false)]);
        let roster = rosters.get(&thread).unwrap();
        assert_eq!(roster.awaited.iter().collect::<Vec<_>>(), ["a"]);
        rosters.mark(&thread, &["a".into()], false);
        assert!(!rosters.get(&thread).unwrap().holds());
        rosters.close(&thread);
        assert_eq!(rosters.get(&thread), None);
    }
}
