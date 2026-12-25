use std::cell::Cell;

use s1_protocol::ids::ClientMsgId;
use s1_protocol::permission::PermissionMode;
use s1_provider::{AgentRegistry, Env};

use super::*;
use crate::agent::launcher::Launcher;
use crate::store::{NewMessage, NewThread, Store};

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
    let store = Arc::new(Store::open_in_memory().unwrap());
    let launcher = Arc::new(Launcher::new(AgentRegistry::empty(), Env::new()));
    let engine = Engine::new(store.clone(), launcher, "lifetime");
    let dir = tempfile::tempdir().unwrap();
    let project = store
        .create_project(dir.path().to_str().unwrap(), "Work", None, 1000)
        .unwrap();
    let thread = store
        .create_thread(
            NewThread {
                project_id: project.project_id,
                parent_thread_id: None,
                title: "Task".into(),
                agent_id: "fixture".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::ApprovalRequired,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            1000,
        )
        .unwrap();
    assert!(!engine.has_work().unwrap());
    store
        .enqueue(
            &thread.thread_id,
            &ClientMsgId::new(),
            NewMessage::text("next"),
            1000,
        )
        .unwrap();
    assert!(engine.has_work().unwrap());
    store.clear_queue(&thread.thread_id).unwrap();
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
