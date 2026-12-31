use std::cell::Cell;

use s1_protocol::handoff::{Phase, Problem, State};
use s1_protocol::ids::{ClientMsgId, ThreadId, TurnId};
use s1_protocol::item::DelegationStatus;
use s1_provider::{AgentRegistry, Env};

use super::*;
use crate::agent::launcher::Launcher;
use crate::store::fixtures::{delegated_task, new_thread};
use crate::store::{NewMessage, RemoteChild, Store};

fn engine_with_a_thread() -> (Arc<Engine>, ThreadId) {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let launcher = Arc::new(Launcher::new(AgentRegistry::empty(), Env::new()));
    let project = store.create_project("/work", "Work", None, 1000).unwrap();
    let thread = store
        .create_thread(new_thread(project.project_id), 1000)
        .unwrap();
    (Engine::new(store, launcher, "lifetime"), thread.thread_id)
}

async fn still_watching(watching: &mut (impl Future<Output = Ended> + Unpin), time: Duration) {
    assert!(tokio::time::timeout(time, watching).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn an_update_swap_is_not_an_uninstall() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("s1code");
    let mut watching = Box::pin(watch(&app, || true));
    still_watching(&mut watching, CHECK_EVERY / 2).await;
    std::fs::write(&app, []).unwrap();
    still_watching(&mut watching, CHECK_EVERY * 10).await;
    std::fs::remove_file(&app).unwrap();
    let ended = tokio::time::timeout(CHECK_EVERY * MISSES, &mut watching).await;
    assert_eq!(ended.unwrap(), Ended::Uninstalled);
}

#[tokio::test(start_paused = true)]
async fn a_short_disconnect_keeps_the_daemon_and_running_work_delays_the_stop() {
    let app = tempfile::NamedTempFile::new().unwrap();
    let needed = Cell::new(false);
    let mut watching = Box::pin(watch(app.path(), || needed.get()));
    still_watching(&mut watching, CHECK_EVERY / 2).await;
    needed.set(true);
    still_watching(&mut watching, CHECK_EVERY * 10).await;
    needed.set(false);
    let ended = tokio::time::timeout(CHECK_EVERY * MISSES, &mut watching).await;
    assert_eq!(ended.unwrap(), Ended::Quit);
}

#[tokio::test(start_paused = true)]
async fn a_new_daemon_waits_for_its_app_and_then_follows_its_connections() {
    let clients = LocalClients::default();
    assert!(clients.expected());
    tokio::time::advance(FIRST_CLIENT_WAIT).await;
    assert!(!clients.expected());

    let clients = LocalClients::default();
    let first = clients.attach();
    let second = clients.attach();
    drop(first);
    assert!(clients.expected());
    drop(second);
    assert!(!clients.expected());
}

#[tokio::test]
async fn queued_messages_count_as_work() {
    let (engine, thread) = engine_with_a_thread();
    let store = engine.store();
    assert!(!engine.has_work().unwrap());
    store
        .enqueue(&thread, &ClientMsgId::new(), NewMessage::text("next"), 1000)
        .unwrap();
    assert!(engine.has_work().unwrap());
    store.clear_queue(&thread).unwrap();
    assert!(!engine.has_work().unwrap());
}

#[tokio::test]
async fn tasks_on_other_machines_and_moving_chats_count_as_work() {
    let (engine, thread) = engine_with_a_thread();
    let store = engine.store();
    let child = RemoteChild {
        questions: Vec::new(),
        environment_id: "studio".into(),
        thread_id: ThreadId::new(),
        run_id: TurnId::new(),
        label: "Studio".into(),
        parent_archived: false,
    };
    let mut task = delegated_task(&thread);
    task.remote_child = Some(child.clone());
    store.insert_task(&task).unwrap();
    assert!(engine.has_work().unwrap());
    store
        .remote_progress(&task, &child, DelegationStatus::Completed, None, 1001)
        .unwrap();
    assert!(!engine.has_work().unwrap());

    let moving = State {
        id: "move".into(),
        environment_id: "studio".into(),
        label: "Studio".into(),
        phase: Phase::Waiting,
        project_id: None,
        item_id: None,
        other_thread: None,
        error: None,
        fenced: false,
        after_seq: 0,
    };
    store
        .change_handoff(&thread, None, Some(&moving), 1002)
        .unwrap();
    assert!(engine.has_work().unwrap());
    let failed = State {
        phase: Phase::Failed,
        error: Some(Problem::Unavailable),
        ..moving.clone()
    };
    store
        .change_handoff(&thread, Some(&moving), Some(&failed), 1003)
        .unwrap();
    assert!(!engine.has_work().unwrap());
}

#[test]
fn running_waiting_and_background_threads_count_as_work() {
    let thread = |change: serde_json::Value| {
        let mut value = serde_json::json!({
            "thread_id": "t", "project_id": "p", "title": "Task", "agent_id": "a",
            "permission_mode": "approval-required", "status": "completed",
            "last_seq": 0, "created_at": 0, "updated_at": 0,
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        serde_json::from_value::<ThreadSummary>(value).unwrap()
    };
    let shell = serde_json::json!([{"task_id": "b", "kind": "command"}]);
    for (change, expected) in [
        (serde_json::json!({}), false),
        (serde_json::json!({"status": "failed"}), false),
        (serde_json::json!({"status": "running"}), true),
        (serde_json::json!({"status": "waiting_approval"}), true),
        (serde_json::json!({"background": shell}), true),
        (
            serde_json::json!({"background": shell, "archived": true}),
            false,
        ),
    ] {
        assert_eq!(working(&thread(change.clone())), expected, "{change}");
    }
}
