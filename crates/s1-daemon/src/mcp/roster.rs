use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard};

use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::task::BackgroundWork;
use s1_provider::BackgroundTask;

use crate::rpc::hub::Hub;
use crate::store::{Store, StoreResult};

use crate::sync::LockExt;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    pub tasks: Vec<BackgroundTask>,
    pub awaited: BTreeSet<String>,
    user_action: BTreeSet<String>,
    native: BTreeMap<String, BackgroundWork>,
    items: HashMap<String, ItemId>,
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
                item_id: self.items.get(&task.task_id).cloned(),
                kind: task.kind,
                label: task.description.clone(),
                command: task.command.clone(),
                progress: None,
                child_thread_id: None,
                pull_request_number: None,
                started_at: None,
                scheduled_at: task.scheduled_at,
                awaited: self.awaits(task),
                needs_user_action: self.awaits(task) && self.user_action.contains(&task.task_id),
                delegated: false,
                queued: false,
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

pub fn offers_background_wait(kind: s1_protocol::AgentKind) -> bool {
    use s1_protocol::AgentKind::{Acp, Agy, Claude, Codex, Dsh, Fake, Grok, Opencode, Pi};
    match kind {
        Claude | Fake => true,
        Acp | Agy | Codex | Dsh | Grok | Opencode | Pi => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Waiting { needs_user_action: bool },
    Cleared,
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

    pub fn relays(&self, thread: &ThreadId, child: &ThreadId) -> bool {
        self.lock().get(thread).is_some_and(|roster| {
            roster
                .native
                .values()
                .any(|work| work.child_thread_id.as_ref() == Some(child))
        })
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
        self.replace_linked(thread, tasks, HashMap::new());
    }

    pub fn replace_linked(
        &self,
        thread: &ThreadId,
        tasks: Vec<BackgroundTask>,
        items: HashMap<String, ItemId>,
    ) {
        let mut live = self.lock();
        let roster = live.entry(thread.clone()).or_default();
        let previously_auto_awaited: BTreeSet<String> = roster
            .tasks
            .iter()
            .filter(|task| task.auto_awaited)
            .map(|task| task.task_id.clone())
            .collect();
        let listed: BTreeSet<String> = tasks.iter().map(|task| task.task_id.clone()).collect();
        roster.awaited.retain(|id| listed.contains(id));
        roster.user_action.retain(|id| listed.contains(id));
        for task in &tasks {
            if task.auto_awaited && !previously_auto_awaited.contains(&task.task_id) {
                roster.awaited.insert(task.task_id.clone());
            }
        }
        roster.items = items;
        roster.tasks = tasks;
    }

    pub fn mark(&self, thread: &ThreadId, task_ids: &[String], mark: Mark) -> Option<Vec<String>> {
        let mut live = self.lock();
        let roster = live.get_mut(thread)?;
        let mut matched: Vec<String> = Vec::new();
        for id in task_ids {
            if !matched.contains(id) && roster.tasks.iter().any(|task| task.task_id == *id) {
                matched.push(id.clone());
            }
        }
        for id in &matched {
            match mark {
                Mark::Waiting { needs_user_action } => {
                    roster.awaited.insert(id.clone());
                    if needs_user_action {
                        roster.user_action.insert(id.clone());
                    } else {
                        roster.user_action.remove(id);
                    }
                }
                Mark::Cleared => {
                    roster.awaited.remove(id);
                    roster.user_action.remove(id);
                }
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
            tool_key: None,
            kind: BackgroundKind::Command,
            description: None,
            command: None,
            auto_awaited: auto,
            scheduled_at: None,
        }
    }

    #[test]
    fn awaited_marks_follow_the_roster() {
        let rosters = Rosters::default();
        let thread = ThreadId::new();
        assert_eq!(
            rosters.mark(
                &thread,
                &["a".into()],
                Mark::Waiting {
                    needs_user_action: false
                }
            ),
            None
        );
        rosters.open(&thread);
        rosters.replace(&thread, vec![task("a", false), task("timer", true)]);
        let roster = rosters.get(&thread).unwrap();
        assert!(roster.work().iter().any(BackgroundWork::holds));
        assert!(roster.awaited.contains("timer"));
        assert_eq!(
            rosters.mark(
                &thread,
                &["a".into(), "a".into(), "zz".into()],
                Mark::Waiting {
                    needs_user_action: false
                }
            ),
            Some(vec!["a".into()])
        );
        rosters.replace(&thread, vec![task("a", false)]);
        let roster = rosters.get(&thread).unwrap();
        assert_eq!(roster.awaited.iter().collect::<Vec<_>>(), ["a"]);
        rosters.mark(&thread, &["a".into()], Mark::Cleared);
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

    #[test]
    fn a_wait_that_needs_the_user_is_marked_until_it_is_cleared_or_unlisted() {
        let rosters = Rosters::default();
        let thread = ThreadId::new();
        rosters.open(&thread);
        rosters.replace(&thread, vec![task("login", false), task("build", false)]);
        let login = Mark::Waiting {
            needs_user_action: true,
        };
        rosters.mark(&thread, &["login".into()], login);
        let needing = |rosters: &Rosters| -> Vec<String> {
            rosters
                .get(&thread)
                .unwrap()
                .work()
                .into_iter()
                .filter(|work| work.needs_user_action)
                .map(|work| work.task_id)
                .collect()
        };
        assert_eq!(needing(&rosters), ["login"]);
        let plain = Mark::Waiting {
            needs_user_action: false,
        };
        rosters.mark(&thread, &["login".into()], plain);
        assert!(needing(&rosters).is_empty());
        rosters.mark(&thread, &["login".into()], login);
        rosters.replace(&thread, vec![task("build", false)]);
        rosters.replace(&thread, vec![task("login", false), task("build", false)]);
        rosters.mark(&thread, &["login".into()], plain);
        assert!(needing(&rosters).is_empty());
        rosters.mark(&thread, &["login".into()], login);
        rosters.mark(&thread, &["login".into()], Mark::Cleared);
        assert!(needing(&rosters).is_empty());
    }

    #[tokio::test]
    async fn background_wait_publishes_only_changed_marks_and_preserves_an_explicit_unmark() {
        use crate::agent::launcher::Launcher;
        use crate::engine::Engine;
        use crate::mcp::{Capability, tools};
        use s1_protocol::model::AgentKind;
        use s1_provider::{AgentRegistry, AgentSpec, Env};
        use serde_json::json;
        use std::sync::Arc;

        let store = Arc::new(Store::open_in_memory().unwrap());
        let project = store.create_project("/tmp/repo", "repo", None, 0).unwrap();
        let thread = store
            .create_thread(
                crate::store::NewThread {
                    agent_id: "claude".into(),
                    ..crate::store::fixtures::new_thread(project.project_id)
                },
                1,
            )
            .unwrap()
            .thread_id;
        let registry = AgentRegistry::empty().with(AgentSpec::new(
            "claude",
            "Claude",
            AgentKind::Claude,
            "claude",
        ));
        let engine = Engine::new(
            store.clone(),
            Arc::new(Launcher::new(registry, Env::new())),
            "marks",
        );
        let (scope, _) = engine.mcp().registry.issue(
            &thread,
            "claude",
            false,
            [Capability::BackgroundWait].into(),
        );
        let cx = tools::Context::new(&engine, &scope);
        let rosters = &engine.mcp().rosters;
        rosters.replace(&thread, vec![task("timer", false)]);
        let tasks = vec![task("server", false), task("timer", true)];
        rosters.replace(&thread, tasks.clone());
        engine.publish_background(&thread);
        assert!(store.thread(&thread).unwrap().background[1].awaited);
        let mut events = engine.hub().subscribe_env();
        for (id, waiting, changed) in [
            ("server", true, true),
            ("server", true, false),
            ("server", false, true),
            ("timer", false, true),
        ] {
            let args = json!({"taskIds":[id,"gone"],"waiting":waiting});
            let result = tools::call(
                &cx,
                tools::ToolName::BackgroundWait,
                args.as_object().unwrap().clone(),
            )
            .await
            .unwrap();
            assert_eq!(result, json!({"matched":[id],"unmatched":["gone"]}));
            let work = store.thread(&thread).unwrap().background;
            let marked = work.iter().find(|w| w.task_id == id).unwrap();
            assert_eq!(marked.awaited, waiting);
            assert_eq!(marked.holds(), waiting);
            if changed {
                assert_eq!(
                    crate::rpc::hub::next_thread_upsert(&mut events, &thread).background,
                    work
                );
            }
            assert!(matches!(
                events.try_recv(),
                Err(tokio::sync::broadcast::error::TryRecvError::Empty)
            ));
        }
        rosters.replace(&thread, tasks);
        engine.publish_background(&thread);
        assert!(matches!(
            events.try_recv(),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
        ));
        rosters.replace(&thread, vec![]);
        engine.publish_background(&thread);
        assert!(
            crate::rpc::hub::next_thread_upsert(&mut events, &thread)
                .background
                .is_empty()
        );
    }

    #[tokio::test]
    async fn a_wait_on_the_user_reaches_the_snapshot_and_clears() {
        use crate::agent::launcher::Launcher;
        use crate::engine::Engine;
        use crate::mcp::{Capability, tools};
        use crate::store::background::LossCause;
        use s1_protocol::model::AgentKind;
        use s1_provider::{AgentRegistry, AgentSpec, Env};
        use serde_json::{Value, json};
        use std::sync::Arc;

        let store = Arc::new(Store::open_in_memory().unwrap());
        let project = store.create_project("/tmp/repo", "repo", None, 0).unwrap();
        let thread = store
            .create_thread(
                crate::store::NewThread {
                    agent_id: "fake".into(),
                    ..crate::store::fixtures::new_thread(project.project_id)
                },
                1,
            )
            .unwrap()
            .thread_id;
        let registry =
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake"));
        let engine = Engine::new(
            store.clone(),
            Arc::new(Launcher::new(registry, Env::new())),
            "user-wait",
        );
        let (scope, _) = engine.mcp().registry.issue(
            &thread,
            "fake",
            false,
            [Capability::BackgroundWait, Capability::Orchestration].into(),
        );
        let cx = tools::Context::new(&engine, &scope);
        let rosters = &engine.mcp().rosters;
        rosters.open(&thread);
        rosters.replace(&thread, vec![task("login", false), task("server", false)]);
        let wait = |args: Value| {
            let cx = &cx;
            async move {
                tools::call(
                    cx,
                    tools::ToolName::BackgroundWait,
                    args.as_object().unwrap().clone(),
                )
                .await
                .unwrap()
            }
        };
        let needing = || -> Vec<String> {
            store
                .thread(&thread)
                .unwrap()
                .background
                .into_iter()
                .filter(|work| work.needs_user_action)
                .map(|work| work.task_id)
                .collect()
        };
        let mut events = engine.hub().subscribe_env();
        wait(json!({"taskIds":["login"],"needsUserAction":true})).await;
        assert_eq!(needing(), ["login"]);
        let upserted = crate::rpc::hub::next_thread_upsert(&mut events, &thread);
        assert!(
            upserted
                .background
                .iter()
                .any(|work| work.needs_user_action)
        );
        let snapshot = engine.env_snapshot(1).await.unwrap();
        let restored = snapshot
            .threads
            .iter()
            .find(|summary| summary.thread_id == thread)
            .unwrap();
        assert!(
            restored
                .background
                .iter()
                .any(|work| work.needs_user_action)
        );
        let listed = tools::call(&cx, tools::ToolName::ThreadList, serde_json::Map::new())
            .await
            .unwrap();
        let row = &listed["threads"][0];
        assert_eq!(row["waitingForInput"], false);
        assert_eq!(row["status"], "waiting");
        assert_eq!(
            row["pendingBackgroundTasks"][0],
            json!({"taskId":"login","kind":"command","awaited":true})
        );

        wait(json!({"taskIds":["login"]})).await;
        assert!(needing().is_empty());
        wait(json!({"taskIds":["login"],"needsUserAction":true})).await;
        wait(json!({"taskIds":["login"],"waiting":false,"needsUserAction":true})).await;
        assert!(needing().is_empty());
        wait(json!({"taskIds":["login"],"needsUserAction":true})).await;
        rosters.replace(&thread, vec![task("server", false)]);
        engine.publish_background(&thread);
        assert!(needing().is_empty());
        rosters.replace(&thread, vec![task("login", false)]);
        wait(json!({"taskIds":["login"],"needsUserAction":true})).await;
        assert_eq!(needing(), ["login"]);
        rosters
            .release(&store, engine.hub(), &thread, LossCause::Exit)
            .unwrap();
        assert!(needing().is_empty());
    }
}
