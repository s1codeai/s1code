mod common;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use s1_daemon::clock::{Clock, ManualClock};
use s1_daemon::engine::Engine;
use s1_daemon::mcp::Capability;
use s1_daemon::scheduler::tick_once;
use s1_daemon::store::{NewThread, Store};
use s1_protocol::event::TurnTrigger;
use s1_protocol::ids::{ProjectId, ScheduledTaskId, ThreadId};
use s1_protocol::model::{ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::permission::PermissionMode;
use s1_protocol::settings::{ChatDefaults, SettingsUpdateParams};
use s1_protocol::task::InteractionMode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Harness {
    engine: Arc<Engine>,
    clock: ManualClock,
    endpoint: String,
    project: ProjectSummary,
    other_project: ProjectSummary,
    thread: ThreadSummary,
    _dir: tempfile::TempDir,
}

async fn setup_harness(
    start_ms: i64,
    permission_mode: PermissionMode,
    interaction_mode: InteractionMode,
) -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let (clock, manual) = Clock::manual(start_ms);
    let engine = Engine::with_clock(
        store.clone(),
        common::fake_launcher(Duration::ZERO),
        "test",
        clock,
    );
    engine.refresh_agents().await;
    engine
        .launcher()
        .settings()
        .update(
            SettingsUpdateParams {
                defaults: Some(ChatDefaults {
                    permission_mode: Some(PermissionMode::FullAccess),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_| true,
        )
        .unwrap();
    let endpoint = engine.start_mcp().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let repo_a = dir.path().join("repo-a");
    let repo_b = dir.path().join("repo-b");
    std::fs::create_dir_all(&repo_a).unwrap();
    std::fs::create_dir_all(&repo_b).unwrap();
    let project = store
        .create_project(
            &repo_a.display().to_string(),
            "repo-a",
            Some("fake"),
            start_ms,
        )
        .unwrap();
    let other_project = store
        .create_project(
            &repo_b.display().to_string(),
            "repo-b",
            Some("fake"),
            start_ms,
        )
        .unwrap();
    let thread = create_thread(
        &store,
        &project.project_id,
        "Caller",
        permission_mode,
        interaction_mode,
        start_ms,
    );
    start_active_turn(&engine, &thread.thread_id, "boot", start_ms).await;
    Harness {
        engine,
        clock: manual,
        endpoint,
        project,
        other_project,
        thread,
        _dir: dir,
    }
}

fn create_thread(
    store: &Store,
    project_id: &ProjectId,
    title: &str,
    permission_mode: PermissionMode,
    interaction_mode: InteractionMode,
    at: i64,
) -> ThreadSummary {
    store
        .create_thread(
            NewThread {
                project_id: project_id.clone(),
                parent_thread_id: None,
                title: title.into(),
                agent_id: "fake".into(),
                model_id: Some("question".into()),
                effort: None,
                service_tier: None,
                permission_mode,
                interaction_mode,
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            at,
        )
        .unwrap()
}

async fn start_active_turn(engine: &Engine, thread_id: &ThreadId, key: &str, at: i64) {
    let mut frames = engine.hub().subscribe_thread(thread_id);
    engine
        .store()
        .enqueue_message(
            thread_id,
            &s1_protocol::ids::ClientMsgId::from_raw(key),
            "question",
            at,
        )
        .unwrap();
    engine.wake(thread_id);
    let store = engine.store().clone();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let active = store
                .runs(thread_id)
                .unwrap()
                .last()
                .is_some_and(|run| run.ended_at.is_none());
            let parked_on_question = store
                .timeline(thread_id)
                .unwrap()
                .iter()
                .any(|item| matches!(item.body, s1_protocol::item::ItemBody::Question { .. }));
            if active && parked_on_question {
                break;
            }
            if let Err(tokio::sync::broadcast::error::RecvError::Closed) = frames.recv().await {
                panic!("thread event channel closed while waiting for active caller turn");
            }
        }
    })
    .await
    .expect("timed out waiting for active caller turn");
}

fn token_for(engine: &Engine, thread_id: &ThreadId) -> String {
    let capabilities: BTreeSet<Capability> = [Capability::Orchestration].into_iter().collect();
    engine
        .mcp()
        .registry
        .issue(thread_id, "fake", false, capabilities)
        .1
}

async fn rpc(endpoint: &str, token: &str, method: &str, params: Value) -> Value {
    let url = endpoint.strip_prefix("http://").unwrap();
    let (authority, path) = url.split_once('/').unwrap();
    let mut stream = TcpStream::connect(authority).await.unwrap();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    let request = format!(
        "POST /{path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-06-18\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let text = String::from_utf8_lossy(&response).into_owned();
    let status: u16 = text[9..12].parse().unwrap();
    assert_eq!(status, 200, "{text}");
    let raw = text.split_once("\r\n\r\n").unwrap().1;
    let start = raw.find('{').unwrap();
    let end = raw.rfind('}').unwrap();
    serde_json::from_str(&raw[start..=end]).unwrap()
}

async fn call_raw(endpoint: &str, token: &str, name: &str, arguments: Value) -> Value {
    rpc(
        endpoint,
        token,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
    .await
}

fn tool_output(response: &Value) -> (bool, Value) {
    let result = &response["result"];
    if result["isError"] == true {
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        let parsed = serde_json::from_str(text).unwrap_or_else(|_| json!({ "text": text }));
        (true, parsed)
    } else {
        (false, result["structuredContent"].clone())
    }
}

#[tokio::test]
async fn tools_list_advertises_scheduled_task_tools_without_webhook() {
    let h = setup_harness(
        now_ms(),
        PermissionMode::FullAccess,
        InteractionMode::Default,
    )
    .await;
    let token = token_for(&h.engine, &h.thread.thread_id);
    let list = rpc(&h.endpoint, &token, "tools/list", json!({})).await;
    let tools = list["result"]["tools"].as_array().unwrap();
    for expected in [
        "schedule_task",
        "list_scheduled_tasks",
        "delete_scheduled_task",
        "run_scheduled_task_now",
    ] {
        let tool = tools
            .iter()
            .find(|t| t["name"] == expected)
            .unwrap_or_else(|| panic!("missing tool {expected}"));
        assert!(
            !tool.to_string().to_lowercase().contains("webhook"),
            "{expected} must not expose webhook fields: {tool}"
        );
    }
    let run_now = tools
        .iter()
        .find(|t| t["name"] == "run_scheduled_task_now")
        .unwrap();
    assert_eq!(run_now["inputSchema"]["required"], json!(["taskId"]));
    assert!(run_now["inputSchema"]["properties"]["scheduledTaskId"].is_null());
}

#[tokio::test]
async fn schedule_task_creates_updates_lists_and_deletes_end_to_end() {
    let start_ms = "2026-12-10T10:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond();
    let h = setup_harness(
        start_ms,
        PermissionMode::FullAccess,
        InteractionMode::Default,
    )
    .await;
    let token = token_for(&h.engine, &h.thread.thread_id);

    let (is_err, interval) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "schedule_task",
            json!({
                "prompt": "\n  Check repository health  \nAnd report",
                "schedule": { "type": "interval", "everyMs": 60_000 },
                "title": "   ",
                "freshSession": true,
                "clientRequestId": "idem-interval-1"
            }),
        )
        .await,
    );
    assert!(!is_err, "{interval}");
    let interval_id = interval["scheduledTaskId"].as_str().unwrap().to_owned();
    assert_eq!(interval["projectId"], h.project.project_id.as_str());
    assert_eq!(interval["threadId"], h.thread.thread_id.as_str());
    assert_eq!(interval["title"], "Check repository health");
    assert_eq!(interval["enabled"], true);
    assert_eq!(interval["freshSession"], true);
    assert_eq!(
        interval["schedule"],
        json!({ "type": "interval", "everyMs": 60_000 })
    );
    assert!(interval["nextRunAt"].as_str().is_some());

    let (is_err, replay) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "schedule_task",
            json!({
                "prompt": "Duplicate call should replay",
                "schedule": { "type": "interval", "everyMs": 120_000 },
                "clientRequestId": "idem-interval-1"
            }),
        )
        .await,
    );
    assert!(!is_err, "{replay}");
    assert_eq!(replay["scheduledTaskId"], interval_id);

    let (is_err, fixed) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "schedule_task",
            json!({
                "projectId": h.other_project.project_id,
                "prompt": "Weekday summary",
                "schedule": { "type": "fixed_time", "timeOfDay": "09:30", "weekdays": [1, 3, 5] },
                "title": "Weekday digest"
            }),
        )
        .await,
    );
    assert!(!is_err, "{fixed}");
    let fixed_id = fixed["scheduledTaskId"].as_str().unwrap().to_owned();
    assert_eq!(fixed["projectId"], h.other_project.project_id.as_str());
    assert!(fixed["threadId"].is_null());
    assert_eq!(
        fixed["schedule"],
        json!({ "type": "fixed_time", "timeOfDay": "09:30", "weekdays": [1, 3, 5] })
    );

    let (is_err, cross_bind_err) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "schedule_task",
            json!({
                "projectId": h.other_project.project_id,
                "prompt": "Should fail",
                "schedule": { "type": "interval", "everyMs": 60_000 },
                "bindToCurrentThread": true
            }),
        )
        .await,
    );
    assert!(is_err);
    assert_eq!(cross_bind_err["code"], "invalid_request");

    let (is_err, once) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "schedule_task",
            json!({
                "prompt": "One-shot check",
                "schedule": { "type": "once", "runAt": "2026-12-10T18:00:00+08:00" },
                "bindToCurrentThread": false
            }),
        )
        .await,
    );
    assert!(!is_err, "{once}");
    assert!(once["threadId"].is_null());
    assert_eq!(
        once["schedule"],
        json!({ "type": "once", "runAt": "2026-12-10T10:00:00.000Z" })
    );
    assert_eq!(once["nextRunAt"], "2026-12-10T10:00:00.000Z");

    let (is_err, paused) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "schedule_task",
            json!({
                "scheduledTaskId": interval_id,
                "enabled": false
            }),
        )
        .await,
    );
    assert!(!is_err, "{paused}");
    assert_eq!(paused["enabled"], false);
    assert!(paused["nextRunAt"].is_null());
    assert_eq!(paused["threadId"], h.thread.thread_id.as_str());
    assert_eq!(paused["title"], "Check repository health");

    let (is_err, unbound) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "schedule_task",
            json!({
                "scheduledTaskId": interval_id,
                "bindToCurrentThread": false
            }),
        )
        .await,
    );
    assert!(!is_err, "{unbound}");
    assert!(unbound["threadId"].is_null());

    let (is_err, own_list) =
        tool_output(&call_raw(&h.endpoint, &token, "list_scheduled_tasks", json!({})).await);
    assert!(!is_err, "{own_list}");
    let own_tasks = own_list["tasks"].as_array().unwrap();
    assert_eq!(own_tasks.len(), 2);
    assert!(
        own_tasks
            .iter()
            .all(|t| t["projectId"] == h.project.project_id.as_str())
    );

    let (is_err, by_id) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "list_scheduled_tasks",
            json!({ "scheduledTaskId": fixed_id }),
        )
        .await,
    );
    assert!(!is_err, "{by_id}");
    assert_eq!(by_id["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(by_id["tasks"][0]["scheduledTaskId"], fixed_id);
    assert!(by_id["runs"].as_array().is_some());

    let (is_err, other_list) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "list_scheduled_tasks",
            json!({ "projectId": h.other_project.project_id }),
        )
        .await,
    );
    assert!(!is_err, "{other_list}");
    assert_eq!(other_list["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(other_list["tasks"][0]["scheduledTaskId"], fixed_id);

    let once_id = once["scheduledTaskId"].as_str().unwrap().to_owned();
    let (is_err, deleted) = tool_output(
        &call_raw(
            &h.endpoint,
            &token,
            "delete_scheduled_task",
            json!({ "scheduledTaskId": once_id }),
        )
        .await,
    );
    assert!(!is_err, "{deleted}");
    assert_eq!(
        deleted,
        json!({ "scheduledTaskId": once_id, "deleted": true })
    );

    h.clock.set(start_ms + 3_600_000);
    tick_once(&h.engine).await.unwrap();
    let typed_once_id = ScheduledTaskId::from_raw(&once_id);
    assert!(h.engine.store().scheduled_task(&typed_once_id).is_err());
}

#[tokio::test]
async fn run_scheduled_task_now_enforces_caller_mode_and_starts_scheduled_turn() {
    let start_ms = now_ms();
    let h = setup_harness(
        start_ms,
        PermissionMode::FullAccess,
        InteractionMode::Default,
    )
    .await;
    let full_token = token_for(&h.engine, &h.thread.thread_id);

    let (is_err, created) = tool_output(
        &call_raw(
            &h.endpoint,
            &full_token,
            "schedule_task",
            json!({
                "prompt": "Run diagnostics now",
                "title": "Diagnostics",
                "schedule": { "type": "interval", "everyMs": 60_000 },
                "bindToCurrentThread": false
            }),
        )
        .await,
    );
    assert!(!is_err, "{created}");
    let task_id = created["scheduledTaskId"].as_str().unwrap().to_owned();

    let restricted_thread = create_thread(
        h.engine.store(),
        &h.project.project_id,
        "Supervised",
        PermissionMode::AutoAcceptEdits,
        InteractionMode::Default,
        start_ms,
    );
    start_active_turn(
        &h.engine,
        &restricted_thread.thread_id,
        "boot-restricted",
        start_ms,
    )
    .await;
    let restricted_token = token_for(&h.engine, &restricted_thread.thread_id);
    let (is_err, restricted_res) = tool_output(
        &call_raw(
            &h.endpoint,
            &restricted_token,
            "run_scheduled_task_now",
            json!({ "taskId": task_id }),
        )
        .await,
    );
    assert!(is_err);
    assert_eq!(restricted_res["code"], "runtime_mode_escalation_denied");

    let plan_thread = create_thread(
        h.engine.store(),
        &h.project.project_id,
        "Planner",
        PermissionMode::FullAccess,
        InteractionMode::Plan,
        start_ms,
    );
    start_active_turn(&h.engine, &plan_thread.thread_id, "boot-plan", start_ms).await;
    let plan_token = token_for(&h.engine, &plan_thread.thread_id);
    let (is_err, plan_res) = tool_output(
        &call_raw(
            &h.endpoint,
            &plan_token,
            "run_scheduled_task_now",
            json!({ "taskId": task_id }),
        )
        .await,
    );
    assert!(is_err);
    assert_eq!(plan_res["code"], "interaction_mode_escalation_denied");

    let (is_err, bad_arg) = tool_output(
        &call_raw(
            &h.endpoint,
            &full_token,
            "run_scheduled_task_now",
            json!({ "scheduledTaskId": task_id }),
        )
        .await,
    );
    assert!(is_err);
    assert!(
        bad_arg["text"]
            .as_str()
            .unwrap_or_default()
            .contains("Unknown argument \"scheduledTaskId\". Accepted arguments:")
    );

    let (is_err, started) = tool_output(
        &call_raw(
            &h.endpoint,
            &full_token,
            "run_scheduled_task_now",
            json!({ "taskId": task_id }),
        )
        .await,
    );
    assert!(!is_err, "{started}");
    assert_eq!(started["started"], true);
    assert!(started["runId"].as_str().is_some());
    let run_thread_id = ThreadId::from_raw(started["thread"]["threadId"].as_str().unwrap());
    assert_eq!(
        started["thread"]["link"],
        format!("[Diagnostics](s1-thread://v2/local/{run_thread_id})")
    );

    let mut frames = h.engine.hub().subscribe_thread(&run_thread_id);
    let store = h.engine.store().clone();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let runs = store.runs(&run_thread_id).unwrap();
            if let Some(run) = runs.last()
                && run.ended_at.is_some()
            {
                let items = store.timeline(&run_thread_id).unwrap();
                let turns = store.turns_for(&run_thread_id, &items).unwrap();
                assert_eq!(turns.len(), 1);
                assert_eq!(turns[0].trigger, TurnTrigger::Scheduled);
                break;
            }
            let _ = frames.recv().await;
        }
    })
    .await
    .expect("timed out waiting for scheduled Fake Agent turn to finish");
}
