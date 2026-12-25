#[path = "mcp/browser.rs"]
mod browser;
#[path = "mcp/cloud.rs"]
mod cloud;
mod common;
#[path = "common/browser.rs"]
mod preview_server;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use s1_daemon::clock::Clock;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::mcp::Capability;
use s1_daemon::store::{NewThread, Store};
use s1_protocol::event::{EnvEvent, ThreadEvent, TurnTrigger};
use s1_protocol::ids::{TaskId, TurnId};
use s1_protocol::item::{DelegationStatus, Item, ItemBody, ItemStatus};
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::permission::PermissionMode;
use s1_protocol::platform::canonicalize;
use s1_protocol::task::{CompletionDelivery, CompletionWake};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, watch};

const EVENT_WAIT: Duration = Duration::from_secs(10);

struct Harness {
    engine: Arc<Engine>,
    endpoint: String,
    thread: ThreadSummary,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    harness_with_clock(Clock::default()).await
}

async fn harness_with_clock(clock: Clock) -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::with_clock(
        store.clone(),
        common::fake_launcher(Duration::ZERO),
        "test",
        clock,
    );
    let endpoint = engine.start_mcp().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = store
        .create_project(&dir.path().display().to_string(), "repo", None, now_ms())
        .unwrap();
    let thread = store
        .create_thread(
            NewThread {
                project_id: project.project_id,
                parent_thread_id: None,
                title: "Parent".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap();
    Harness {
        engine,
        endpoint,
        thread,
        _dir: dir,
    }
}

fn token(h: &Harness) -> String {
    let capabilities: BTreeSet<Capability> = [Capability::Orchestration].into_iter().collect();
    h.engine
        .mcp()
        .registry
        .issue(&h.thread.thread_id, "fake", false, capabilities)
        .1
}

async fn post(endpoint: &str, token: Option<&str>, body: &Value) -> (u16, String) {
    post_with(endpoint, token, "", body).await
}

async fn post_with(
    endpoint: &str,
    token: Option<&str>,
    headers: &str,
    body: &Value,
) -> (u16, String) {
    let url = endpoint.strip_prefix("http://").unwrap();
    let (authority, path) = url.split_once('/').unwrap();
    let mut stream = TcpStream::connect(authority).await.unwrap();
    let body = body.to_string();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "POST /{path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-06-18\r\n{auth}{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let text = String::from_utf8_lossy(&response).into_owned();
    let status = text[9..12].parse().unwrap();
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_owned())
        .unwrap_or_default();
    (status, body)
}

fn json_body(raw: &str) -> Value {
    let start = raw.find('{').unwrap();
    let end = raw.rfind('}').unwrap();
    serde_json::from_str(&raw[start..=end]).unwrap()
}

async fn rpc(h: &Harness, token: &str, method: &str, params: Value) -> Value {
    let (status, body) = post(
        &h.endpoint,
        Some(token),
        &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    json_body(&body)
}

#[tokio::test]
async fn rejects_requests_without_a_thread_credential() {
    let h = harness().await;
    assert!(h.endpoint.starts_with("http://127.0.0.1:"));
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    assert_eq!(post(&h.endpoint, None, &body).await.0, 401);
    assert_eq!(post(&h.endpoint, Some("forged"), &body).await.0, 401);
}

#[tokio::test]
async fn serves_t3_tools_over_http_with_a_bearer_token() {
    let h = harness().await;
    let token = token(&h);
    let init = rpc(
        &h,
        &token,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" }
        }),
    )
    .await;
    assert_eq!(init["result"]["serverInfo"]["name"], "s1code");

    let list = rpc(&h, &token, "tools/list", json!({})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"orchestrator_capabilities"));
    assert!(names.contains(&"s1_thread_read"));
    assert!(!names.contains(&"s1_background_wait"));
    assert!(!names.contains(&"s1_environment_links"));

    let caps = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "orchestrator_capabilities", "arguments": {} }),
    )
    .await;
    let structured = &caps["result"]["structuredContent"];
    assert_eq!(structured["inheritedProviderInstanceId"], "fake");
    assert_eq!(structured["runtimeMode"], "full-access");
    assert_eq!(structured["features"]["appOwnedSubagents"], true);

    let threads = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "s1_thread_list", "arguments": {} }),
    )
    .await;
    let listed = &threads["result"]["structuredContent"]["threads"][0];
    assert_eq!(listed["threadId"], h.thread.thread_id.as_str());
    assert_eq!(
        listed["link"],
        format!("[Parent](s1-thread://v2/local/{})", h.thread.thread_id)
    );

    let remote = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "s1_thread_read", "arguments": { "threadId": h.thread.thread_id, "environmentId": "vps" } }),
    )
    .await;
    assert_eq!(remote["result"]["isError"], true);
    assert!(remote["result"].get("structuredContent").is_none());
    let failure = tool_output(&remote["result"]);
    assert_eq!(failure["_tag"], "OrchestratorMcpFailure");
    assert_eq!(failure["code"], "capability_denied");

    let unknown = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "task_status", "arguments": { "taskId": "t", "verbose": true } }),
    )
    .await;
    assert_eq!(unknown["result"]["isError"], true);
    let text = unknown["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with(
        "Unknown argument \"verbose\". Accepted arguments: taskId.\nExpected inputSchema: {"
    ));
}

fn tool_output(result: &Value) -> Value {
    if result["isError"] == true {
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        serde_json::from_str(text).unwrap_or_else(|_| json!({ "text": text }))
    } else {
        result["structuredContent"].clone()
    }
}

async fn until_published<T: Clone>(
    events: &mut broadcast::Receiver<T>,
    mut reached: impl FnMut() -> bool,
) {
    tokio::time::timeout(EVENT_WAIT, async {
        while !reached() {
            if let Err(broadcast::error::RecvError::Closed) = events.recv().await {
                panic!("the event channel closed");
            }
        }
    })
    .await
    .expect("no published event reached the condition");
}

async fn until_noticed(changes: &mut watch::Receiver<u64>, mut reached: impl FnMut() -> bool) {
    tokio::time::timeout(EVENT_WAIT, async {
        while !reached() {
            changes.changed().await.expect("the notice channel closed");
        }
    })
    .await
    .expect("no status change reached the condition");
}

async fn until_active_run(
    h: &Harness,
    frames: &mut broadcast::Receiver<s1_protocol::rpc::EventFrame>,
    thread: &s1_protocol::ids::ThreadId,
) {
    let store = h.engine.store().clone();
    until_published(frames, || {
        store
            .runs(thread)
            .unwrap()
            .last()
            .is_some_and(|run| run.ended_at.is_none())
    })
    .await;
}

async fn until_run_ended(h: &Harness, thread: &s1_protocol::ids::ThreadId) {
    let mut frames = h.engine.hub().subscribe_thread(thread);
    let store = h.engine.store().clone();
    until_published(&mut frames, || {
        store
            .runs(thread)
            .unwrap()
            .last()
            .is_some_and(|run| run.ended_at.is_some())
    })
    .await;
}

async fn paced_harness(pace: Duration, mode: PermissionMode) -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    harness_in(store, tempfile::tempdir().unwrap(), pace, mode).await
}

async fn harness_in(
    store: Arc<Store>,
    dir: tempfile::TempDir,
    pace: Duration,
    mode: PermissionMode,
) -> Harness {
    let engine = Engine::new(store.clone(), common::fake_launcher(pace), "test");
    engine.refresh_agents().await;
    let endpoint = engine.start_mcp().await.unwrap();
    let project = store
        .create_project(&dir.path().display().to_string(), "repo", None, now_ms())
        .unwrap();
    let thread = store
        .create_thread(
            NewThread {
                project_id: project.project_id,
                parent_thread_id: None,
                title: "Parent".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: mode,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap();
    Harness {
        engine,
        endpoint,
        thread,
        _dir: dir,
    }
}

async fn start_parent_turn(h: &Harness) {
    start_parent_turn_as(h, "first").await;
}

async fn start_parent_turn_as(h: &Harness, client_msg_id: &str) {
    let mut frames = h.engine.hub().subscribe_thread(&h.thread.thread_id);
    h.engine
        .store()
        .enqueue_message(
            &h.thread.thread_id,
            &s1_protocol::ids::ClientMsgId::from_raw(client_msg_id),
            "Plan the work",
            now_ms(),
        )
        .unwrap();
    h.engine.wake(&h.thread.thread_id);
    until_active_run(h, &mut frames, &h.thread.thread_id).await;
}

async fn call(h: &Harness, token: &str, name: &str, arguments: Value) -> Value {
    let response = rpc(
        h,
        token,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
    .await;
    tool_output(&response["result"])
}

#[tokio::test]
async fn delegated_task_runs_in_a_child_thread_and_wakes_the_parent_like_t3() {
    let h = paced_harness(Duration::from_millis(40), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);

    let mut events = h.engine.hub().subscribe_env();
    let mut parent_frames = h.engine.hub().subscribe_thread(&h.thread.thread_id);
    let started = call(
        &h,
        &token,
        "delegate_task",
        json!({ "task": "Review the auth flow\nReport findings.", "role": "review" }),
    )
    .await;
    let task_id = started["taskId"].as_str().unwrap().to_owned();
    let child_id = started["childThreadId"].as_str().unwrap().to_owned();
    assert!(
        h.engine
            .store()
            .thread(&h.thread.thread_id)
            .unwrap()
            .background
            .iter()
            .any(|work| work.task_id == task_id)
    );
    assert_eq!(started["workState"], "working");
    assert_eq!(
        started["next"],
        "Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left."
    );
    assert_eq!(started["providerInstanceId"], "fake");

    let child = h
        .engine
        .store()
        .thread(&s1_protocol::ids::ThreadId::from_raw(child_id.clone()))
        .unwrap();
    assert_eq!(child.parent_thread_id, Some(h.thread.thread_id.clone()));
    assert_eq!(child.title, "Review the auth flow\nReport findings.");
    assert_eq!(child.permission_mode, PermissionMode::FullAccess);

    let store = h.engine.store().clone();
    let task_key = TaskId::from_raw(task_id.clone());
    until_published(&mut parent_frames, || {
        store
            .task(&task_key)
            .unwrap()
            .is_some_and(|t| t.completion_delivery == Some(CompletionDelivery::Delivered))
    })
    .await;
    let row = h.engine.store().task(&task_key).unwrap().unwrap();
    assert!(
        store
            .thread(&h.thread.thread_id)
            .unwrap()
            .background
            .is_empty()
    );
    assert_eq!(row.status, DelegationStatus::Completed);
    assert!(row.summary.is_some());
    let result = std::iter::from_fn(|| events.try_recv().ok())
        .find_map(|event| match event.env_event()? {
            EnvEvent::ThreadUpserted { thread } if thread.thread_id == child.thread_id => {
                thread.delegation_result
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(result.status, row.status);
    assert_eq!(Some(result.completed_at), row.completed_at);
    assert_eq!(
        result.preview,
        row.summary
            .as_ref()
            .map(|text| text.chars().take(256).collect())
    );

    let parent = h.thread.thread_id.clone();
    until_published(&mut parent_frames, || {
        store.timeline(&parent).unwrap().iter().any(|item| {
            matches!(&item.body, s1_protocol::item::ItemBody::UserMsg { text, .. } if text.starts_with(&format!("Delegated task {task_id}")))
        })
    })
    .await;

    let status = call(&h, &token, "task_status", json!({ "taskId": task_id })).await;
    assert_eq!(status["status"], "completed");
    assert_eq!(status["workState"], "result_available");
    assert!(status["summary"].is_string());
    assert!(status.get("next").is_none());

    let answer = store
        .timeline(&child.thread_id)
        .unwrap()
        .into_iter()
        .rev()
        .find(|item| matches!(item.body, ItemBody::AgentMsg { .. }))
        .unwrap();
    store
        .update_task(
            &task_key,
            s1_daemon::store::TaskUpdate::delivery(CompletionDelivery::Acknowledged),
            now_ms(),
        )
        .unwrap();
    for (offset, delivery) in [
        (100_000, CompletionDelivery::Acknowledged),
        (0, CompletionDelivery::Delivered),
    ] {
        let read = call(
            &h,
            &token,
            "s1_thread_read",
            json!({"threadId":child_id,"itemId":answer.item_id,"textOffset":offset}),
        )
        .await;
        assert_eq!(read["items"][0]["itemId"], answer.item_id.as_str());
        assert_eq!(
            store.task(&task_key).unwrap().unwrap().completion_delivery,
            Some(delivery)
        );
    }
}

#[tokio::test]
async fn delegated_questions_wake_the_parent_and_answer_through_pending_request() {
    let h = paced_harness(Duration::from_millis(400), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let mut changes = h.engine.notices().subscribe();
    let started = call(
        &h,
        &token,
        "delegate_task",
        json!({ "task": "Pick storage", "target": {"model": "inbox-question"} }),
    )
    .await;
    let task_id = started["taskId"].as_str().unwrap().to_owned();
    let child_id = started["childThreadId"].as_str().unwrap().to_owned();
    let child = s1_protocol::ids::ThreadId::from_raw(child_id.clone());
    let store = h.engine.store().clone();
    let parent = h.thread.thread_id.clone();
    until_noticed(&mut changes, || {
        store.queued(&parent).unwrap().iter().any(|entry| {
            entry
                .client_msg_id
                .as_ref()
                .is_some_and(|id| id.as_str().starts_with("s1-wake:question:"))
        })
    })
    .await;
    let wake = store
        .queued(&parent)
        .unwrap()
        .into_iter()
        .find(|entry| {
            entry
                .client_msg_id
                .as_ref()
                .is_some_and(|id| id.as_str().starts_with("s1-wake:question:"))
        })
        .unwrap();
    assert!(wake.text.starts_with(&format!(
        "Delegated task {task_id} is blocked on a question and cannot continue until it is answered."
    )));

    let pending = store.thread(&child).unwrap().pending_request.unwrap();
    assert_eq!(
        pending.kind,
        s1_protocol::model::PendingRequestKind::Question
    );
    assert!(
        wake.text
            .contains(&format!("requestId {}", pending.request_id))
    );
    assert!(store.thread(&parent).unwrap().pending_request.is_none());
    let status = call(&h, &token, "task_status", json!({ "taskId": task_id })).await;
    assert_eq!(status["hasPendingQuestion"], true);
    let read = call(
        &h,
        &token,
        "s1_thread_read",
        json!({ "threadId": child_id }),
    )
    .await;
    assert_eq!(read["thread"]["pendingRequestCount"], 1);

    let listed = call(
        &h,
        &token,
        "s1_pending_request",
        json!({ "action": "list", "threadId": child_id }),
    )
    .await;
    let request_id = listed["requestIds"][0].as_str().unwrap().to_owned();
    assert!(wake.text.contains(&format!("requestId {request_id}")));
    let question = call(
        &h,
        &token,
        "s1_pending_request",
        json!({ "action": "read", "threadId": child_id, "requestId": request_id }),
    )
    .await;
    assert_eq!(
        question["questions"][0]["question"],
        "Which sandbox change should we review?"
    );
    assert_eq!(
        pending.preview.as_deref(),
        question["questions"][0]["question"].as_str()
    );
    assert_eq!(question["questions"][0]["header"], "Question");

    let mut parent_frames = h.engine.hub().subscribe_thread(&parent);
    let mut environment = h.engine.hub().subscribe_env();
    let answered = call(
        &h,
        &token,
        "s1_pending_request",
        json!({
            "action": "respond",
            "threadId": child_id,
            "requestId": request_id,
            "answers": { "Which sandbox change should we review?": "SQLite" }
        }),
    )
    .await;
    assert!(answered["sequence"].is_u64(), "{answered}");
    until_published(&mut parent_frames, || {
        !store.queued(&parent).unwrap().iter().any(|entry| {
            entry
                .client_msg_id
                .as_ref()
                .is_some_and(|id| id.as_str().starts_with("s1-wake:question:"))
        })
    })
    .await;
    assert!(store.thread(&child).unwrap().pending_request.is_none());
    let again = call(
        &h,
        &token,
        "s1_pending_request",
        json!({ "action": "read", "threadId": child_id, "requestId": request_id }),
    )
    .await;
    assert_eq!(
        again["message"],
        "The user-input request was already answered."
    );

    let task_key = TaskId::from_raw(task_id.clone());
    until_published(&mut environment, || {
        store
            .task(&task_key)
            .unwrap()
            .is_some_and(|t| t.status == DelegationStatus::Completed)
    })
    .await;
    let row = store.task(&task_key).unwrap().unwrap();
    assert_eq!(row.summary.as_deref(), Some("Answer: SQLite"));
    let status = call(&h, &token, "task_status", json!({ "taskId": task_id })).await;
    assert_eq!(status["hasPendingQuestion"], false);
    let answers = store
        .timeline(&child)
        .unwrap()
        .into_iter()
        .find_map(|item| match item.body {
            s1_protocol::item::ItemBody::Question { answers, .. } => answers,
            _ => None,
        });
    assert_eq!(
        answers,
        Some(
            [(
                "Which sandbox change should we review?".to_owned(),
                vec!["SQLite".to_owned()]
            )]
            .into()
        )
    );
}

async fn upload(url: &str, length: Option<usize>, body: &[u8]) -> (u16, String) {
    let rest = url.strip_prefix("http://").unwrap();
    let (authority, path) = rest.split_once('/').unwrap();
    let mut stream = TcpStream::connect(authority).await.unwrap();
    let framing = length.map_or_else(
        || "Transfer-Encoding: chunked\r\n".to_owned(),
        |n| format!("Content-Length: {n}\r\n"),
    );
    let head =
        format!("POST /{path} HTTP/1.1\r\nHost: {authority}\r\n{framing}Connection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).await.unwrap();
    if length.is_some() {
        stream.write_all(body).await.unwrap();
    } else {
        stream
            .write_all(format!("{:x}\r\n", body.len()).as_bytes())
            .await
            .unwrap();
        stream.write_all(body).await.unwrap();
        stream.write_all(b"\r\n0\r\n\r\n").await.unwrap();
    }
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let text = String::from_utf8_lossy(&response).into_owned();
    let status = text[9..12].parse().unwrap();
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_owned())
        .unwrap_or_default();
    (status, body)
}

#[tokio::test(start_paused = true)]
async fn upload_and_snooze_deadlines_follow_the_virtual_utc_clock() {
    let start = UNIX_EPOCH + Duration::from_secs(1_767_225_600);
    let clock = Clock::fixed(start);
    let h = harness_with_clock(clock).await;
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().to_path_buf(),
        ..Default::default()
    });
    h.engine
        .store()
        .start_turn(
            &h.thread.thread_id,
            &TurnId::new(),
            TurnTrigger::User,
            now_ms(),
        )
        .unwrap();
    let token = token(&h);
    let sibling = sibling(&h);
    let id = &sibling.thread_id;
    let until = "2026-01-01T00:10:00Z";
    let snooze = call(
        &h,
        &token,
        "s1_thread_organize",
        json!({ "threadId": id, "action": "snooze", "snoozedUntil": until }),
    )
    .await;
    assert!(snooze["sequence"].is_u64(), "{snooze}");

    let prepared = call(
        &h,
        &token,
        "s1_attachment_prepare_upload",
        json!({ "upload": { "type": "file", "name": "notes.md", "mimeType": "text/markdown", "sizeBytes": 5 } }),
    )
    .await;
    assert_eq!(prepared["expiresAt"], clock.now_ms() + 600_000);
    let url = prepared["uploadUrl"].as_str().unwrap();

    tokio::time::advance(Duration::from_millis(599_999)).await;
    let listed = call(&h, &token, "s1_thread_list", json!({ "snoozed": true })).await;
    assert_eq!(listed["threads"][0]["threadId"], id.as_str());
    assert_eq!(listed["threads"][0]["snoozed"], true);
    assert_eq!(upload(url, Some(5), b"hello").await.0, 204);

    tokio::time::advance(Duration::from_millis(1)).await;
    assert_eq!(upload(url, Some(5), b"hello").await.0, 404);
    let listed = call(&h, &token, "s1_thread_list", json!({ "snoozed": true })).await;
    assert_eq!(listed["threads"], json!([]));
    let read = call(&h, &token, "s1_thread_read", json!({ "threadId": id })).await;
    assert_eq!(read["thread"]["snoozed"], false);

    let settle = call(
        &h,
        &token,
        "s1_thread_organize",
        json!({ "threadId": id, "action": "settle" }),
    )
    .await;
    assert!(settle["sequence"].is_u64(), "{settle}");
    let organized = h.engine.store().thread(id).unwrap().organization;
    assert!(organized.settled());
    assert_eq!(organized.settled_at, Some(clock.now_ms()));
}

#[tokio::test]
async fn attachments_upload_launch_and_resend_like_t3() {
    let h = paced_harness(Duration::from_millis(300), PermissionMode::FullAccess).await;
    let home = tempfile::tempdir().unwrap();
    h.engine.set_paths(s1_daemon::engine::DaemonPaths {
        home: home.path().to_path_buf(),
        ..Default::default()
    });
    start_parent_turn(&h).await;
    let token = token(&h);

    let prepared = call(
        &h,
        &token,
        "s1_attachment_prepare_upload",
        json!({ "upload": { "type": "file", "name": "notes.md", "mimeType": "text/markdown", "sizeBytes": 5 } }),
    )
    .await;
    let attachment_id = prepared["attachmentId"].as_str().unwrap().to_owned();
    assert!(attachment_id.starts_with("pending-") && attachment_id.ends_with("-md"));
    let relative = prepared["relativeUrl"].as_str().unwrap();
    assert!(relative.starts_with("/api/attachments/upload/"));
    let url = prepared["uploadUrl"].as_str().unwrap().to_owned();
    assert!(url.ends_with(relative));

    assert_eq!(
        upload(&url, Some(4), b"hell").await,
        (400, "Content-Length must match the upload size.".into())
    );
    assert_eq!(
        upload(&url, None, b"hello!").await,
        (400, "Body was 6 bytes, expected 5.".into())
    );
    let forged = format!("{}x", url);
    assert_eq!(
        upload(&forged, Some(5), b"hello").await,
        (404, "Not Found".into())
    );
    assert_eq!(upload(&url, Some(5), b"hello").await.0, 204);
    assert_eq!(upload(&url, Some(5), b"hello").await.0, 204);
    assert_eq!(
        upload(&url, Some(5), b"world").await,
        (409, "Attachment already uploaded.".into())
    );

    let attachment = json!({ "type": "file", "id": attachment_id, "name": "notes.md", "mimeType": "text/markdown", "sizeBytes": 5 });
    let launched = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "Read the notes", "message": "Summarize", "attachments": [attachment] }),
    )
    .await;
    let child = s1_protocol::ids::ThreadId::from_raw(launched["threadId"].as_str().unwrap());
    let mut child_frames = h.engine.hub().subscribe_thread(&child);
    let store = h.engine.store().clone();
    let sent = |thread: &s1_protocol::ids::ThreadId| {
        store
            .timeline(thread)
            .unwrap()
            .into_iter()
            .filter_map(|item| match item.body {
                s1_protocol::item::ItemBody::UserMsg { attachments, .. } => Some(attachments),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>()
    };
    until_published(&mut child_frames, || !sent(&child).is_empty()).await;
    let claimed = sent(&child)[0].clone();
    assert!(
        claimed
            .id
            .starts_with(&format!("{}-", child.as_str().to_lowercase()))
    );
    let dir = home.path().join("attachments");
    assert_eq!(
        std::fs::read(dir.join(format!("{}.md", claimed.id))).unwrap(),
        b"hello"
    );

    let rejected = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "x", "message": "y", "attachments": [{ "type": "file", "id": claimed.id, "name": "notes.md", "mimeType": "text/markdown", "sizeBytes": 5 }] }),
    )
    .await;
    assert_eq!(
        rejected["message"],
        "A new thread accepts only pending attachment uploads."
    );

    let resent = call(
        &h,
        &token,
        "s1_thread_send_attachments",
        json!({ "threadId": child.as_str(), "message": "Again", "attachments": [
            { "type": "file", "id": claimed.id, "name": "ignored", "mimeType": "text/plain", "sizeBytes": 5 },
            attachment
        ] }),
    )
    .await;
    assert!(resent["messageId"].is_string(), "{resent}");
    until_published(&mut child_frames, || sent(&child).len() == 3).await;
    let again = sent(&child);
    assert_eq!(again[1], claimed);
    assert_ne!(again[2].id, claimed.id);

    let foreign = call(
        &h,
        &token,
        "s1_thread_send_attachments",
        json!({ "attachments": [{ "type": "file", "id": claimed.id, "name": "n", "mimeType": "text/plain", "sizeBytes": 5 }] }),
    )
    .await;
    assert_eq!(
        foreign["message"],
        "Attachments must be pending uploads or already belong to the target thread."
    );

    let discarded = call(
        &h,
        &token,
        "s1_attachment_discard",
        json!({ "attachmentId": attachment_id }),
    )
    .await;
    assert_eq!(discarded, json!({}));
    assert!(!dir.join(format!("{attachment_id}.md")).exists());
    let twice = call(
        &h,
        &token,
        "s1_attachment_discard",
        json!({ "attachmentId": attachment_id }),
    )
    .await;
    assert_eq!(
        twice["message"],
        "Only the caller that prepared a pending upload can discard it."
    );
}

#[tokio::test]
async fn titles_regenerate_in_the_background_like_t3() {
    let h = paced_harness(Duration::from_millis(300), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let store = h.engine.store().clone();
    let parent = h.thread.thread_id.clone();
    let mut environment = h.engine.hub().subscribe_env();

    let updated = call(
        &h,
        &token,
        "s1_thread_update",
        json!({ "action": "regenerate_title", "clientRequestId": "regen-1" }),
    )
    .await;
    assert_eq!(updated["title"], "Parent", "{updated}");
    let command = updated["commandId"].as_str().unwrap();
    assert_eq!(updated["titleRegeneration"]["requestId"], command);
    assert!(updated["titleRegeneration"]["startedAt"].is_string());
    until_published(&mut environment, || {
        store.thread(&parent).unwrap().title == "Regenerated Title"
    })
    .await;
    let read = call(
        &h,
        &token,
        "s1_thread_read",
        json!({ "threadId": parent.as_str() }),
    )
    .await;
    assert!(read["thread"]["titleRegeneration"].is_null(), "{read}");

    let launched = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "Seed", "message": "Fix the flaky login test that fails after a token refresh in the browser", "generateTitle": true }),
    )
    .await;
    let child = s1_protocol::ids::ThreadId::from_raw(launched["threadId"].as_str().unwrap());
    until_published(&mut environment, || {
        store.thread(&child).unwrap().title == "Generated Title"
    })
    .await;
}

#[tokio::test]
async fn delegation_refuses_wider_modes_and_needs_an_active_parent_run() {
    let h = paced_harness(Duration::from_millis(40), PermissionMode::AutoAcceptEdits).await;
    let token = token(&h);
    let idle = call(&h, &token, "delegate_task", json!({ "task": "x" })).await;
    assert_eq!(idle["code"], "parent_not_active");
    start_parent_turn(&h).await;
    let token = self::token(&h);
    let wider = call(
        &h,
        &token,
        "delegate_task",
        json!({ "task": "x", "runtimeMode": "full-access" }),
    )
    .await;
    assert_eq!(wider["code"], "runtime_mode_escalation_denied");
    let unknown = call(
        &h,
        &token,
        "delegate_task",
        json!({ "task": "x", "target": { "providerInstanceId": "nope" } }),
    )
    .await;
    assert_eq!(unknown["code"], "provider_unavailable");
}

#[tokio::test]
async fn wait_mode_times_out_without_cancelling_and_upgrades_the_wake() {
    let h = paced_harness(Duration::from_millis(400), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let waited = call(
        &h,
        &token,
        "delegate_task",
        json!({ "task": "Slow work", "mode": "wait", "timeoutMs": 100 }),
    )
    .await;
    assert_eq!(waited["waitTimedOut"], true);
    let task_id = waited["taskId"].as_str().unwrap();
    let row = h
        .engine
        .store()
        .task(&TaskId::from_raw(task_id))
        .unwrap()
        .unwrap();
    assert_eq!(row.completion_wake, CompletionWake::Always);
    assert_ne!(row.status, DelegationStatus::Cancelled);
    let cancelled = call(&h, &token, "task_cancel", json!({ "taskId": task_id })).await;
    assert!(matches!(
        cancelled["status"].as_str(),
        Some("cancel_requested" | "cancelled")
    ));
}

fn sibling(h: &Harness) -> ThreadSummary {
    h.engine
        .store()
        .create_thread(
            NewThread {
                project_id: h.thread.project_id.clone(),
                parent_thread_id: None,
                title: "Sibling".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap()
}

fn token_for(h: &Harness, thread: &ThreadSummary) -> String {
    let capabilities: BTreeSet<Capability> = [Capability::Orchestration].into_iter().collect();
    h.engine
        .mcp()
        .registry
        .issue(&thread.thread_id, "fake", false, capabilities)
        .1
}

#[tokio::test]
async fn thread_tools_send_wait_queue_and_collect_output_like_t3() {
    let h = paced_harness(Duration::from_millis(300), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let other = sibling(&h);
    let mut other_frames = h.engine.hub().subscribe_thread(&other.thread_id);

    let sent = call(
        &h,
        &token,
        "s1_thread_send",
        json!({
            "threadId": other.thread_id,
            "message": "Summarize the repo",
            "outputSchema": { "type": "object", "required": ["ok"], "properties": { "ok": { "type": "boolean" } } },
            "clientRequestId": "send-1"
        }),
    )
    .await;
    assert_eq!(sent["delivery"], "started", "{sent}");
    assert_eq!(sent["status"], "starting");
    assert_eq!(
        sent["link"],
        format!(
            "[{}](s1-thread://v2/local/{})",
            other.title, other.thread_id
        )
    );
    let run_id = sent["runId"].as_str().unwrap().to_owned();
    let replay = call(
        &h,
        &token,
        "s1_thread_send",
        json!({ "threadId": other.thread_id, "message": "Summarize the repo", "clientRequestId": "send-1" }),
    )
    .await;
    assert_eq!(replay["runId"], run_id.as_str());

    until_active_run(&h, &mut other_frames, &other.thread_id).await;
    let other_token = token_for(&h, &other);
    let wrong = call(
        &h,
        &other_token,
        "s1_submit_output",
        json!({ "json": "{\"ok\":5}" }),
    )
    .await;
    assert_eq!(wrong["code"], "invalid_request");
    assert!(
        wrong["message"]
            .as_str()
            .unwrap()
            .starts_with("The result does not match the schema.\n")
    );
    let submitted = call(
        &h,
        &other_token,
        "s1_submit_output",
        json!({ "json": "{\"ok\":true}" }),
    )
    .await;
    assert_eq!(submitted["runId"], run_id.as_str());

    let waited = call(
        &h,
        &token,
        "s1_thread_wait",
        json!({ "threadId": other.thread_id, "untilOutput": true, "timeoutMs": 20000 }),
    )
    .await;
    assert_eq!(waited["runId"], run_id.as_str());
    assert_eq!(waited["status"], "completed");
    assert_eq!(waited["timedOut"], false);
    assert_eq!(waited["output"], json!({ "ok": true }));

    until_run_ended(&h, &h.thread.thread_id).await;
    start_parent_turn_as(&h, "second").await;
    let first = call(
        &h,
        &token,
        "s1_thread_send",
        json!({ "threadId": other.thread_id, "message": "Keep going" }),
    )
    .await;
    assert_eq!(first["delivery"], "started", "{first}");
    until_active_run(&h, &mut other_frames, &other.thread_id).await;
    let queued_a = call(
        &h,
        &token,
        "s1_thread_send",
        json!({ "threadId": other.thread_id, "message": "First queued", "mode": "queue" }),
    )
    .await;
    assert_eq!(queued_a["delivery"], "queued");
    let queued_b = call(
        &h,
        &token,
        "s1_thread_send",
        json!({ "threadId": other.thread_id, "message": "Second queued", "mode": "queue" }),
    )
    .await;
    let listed = call(
        &h,
        &token,
        "s1_queue",
        json!({ "action": "list", "threadId": other.thread_id }),
    )
    .await;
    let texts: Vec<&str> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["First queued", "Second queued"]);
    let moved = call(
        &h,
        &token,
        "s1_queue",
        json!({ "action": "reorder", "threadId": other.thread_id, "queuedRunId": queued_b["runId"], "beforeRunId": queued_a["runId"] }),
    )
    .await;
    assert!(moved["sequence"].is_u64());
    call(
        &h,
        &token,
        "s1_queue",
        json!({ "action": "edit", "threadId": other.thread_id, "queuedRunId": queued_a["runId"], "text": "First, edited" }),
    )
    .await;
    let missing = call(
        &h,
        &token,
        "s1_queue",
        json!({ "action": "cancel", "threadId": other.thread_id }),
    )
    .await;
    assert_eq!(missing["message"], "This action needs `queuedRunId`.");
    call(
        &h,
        &token,
        "s1_queue",
        json!({ "action": "cancel", "threadId": other.thread_id, "queuedRunId": queued_b["runId"] }),
    )
    .await;
    let read = call(
        &h,
        &token,
        "s1_queue",
        json!({ "action": "read", "threadId": other.thread_id, "queuedRunId": queued_a["runId"] }),
    )
    .await;
    assert_eq!(read["text"], "First, edited");
    assert_eq!(read["truncated"], false);

    let interrupted = call(
        &h,
        &token,
        "s1_thread_interrupt",
        json!({ "threadId": other.thread_id }),
    )
    .await;
    assert_eq!(interrupted["status"], "interrupt_requested");
    let steer_idle = call(
        &h,
        &token,
        "s1_thread_send",
        json!({ "threadId": h.thread.thread_id, "message": "x", "mode": "steer", "freshContext": true }),
    )
    .await;
    assert_eq!(steer_idle["delivery"], "queued");

    let pending = call(
        &h,
        &token,
        "s1_pending_request",
        json!({ "action": "list" }),
    )
    .await;
    assert_eq!(pending, json!({ "requestIds": [] }));
}

async fn git(dir: &std::path::Path, args: &[&str]) {
    let status = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .await
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[tokio::test]
async fn messages_sent_while_a_compact_command_runs_are_queued() {
    let h = paced_harness(Duration::from_secs(60), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let other = sibling(&h);
    let mut frames = h.engine.hub().subscribe_thread(&other.thread_id);
    let send = |message: &'static str, mode: &'static str| {
        let target = json!({ "threadId": other.thread_id, "message": message, "mode": mode });
        call(&h, &token, "s1_thread_send", target)
    };
    let compaction = send("/compact", "auto").await;
    assert_eq!(compaction["delivery"], "started", "{compaction}");
    until_active_run(&h, &mut frames, &other.thread_id).await;
    let explicit = send("Fix the parser", "steer").await;
    assert_eq!(explicit["delivery"], "queued", "{explicit}");
    let refused = call(
        &h,
        &token,
        "s1_queue",
        json!({
            "action": "promote_to_steer", "threadId": other.thread_id,
            "queuedRunId": explicit["runId"], "targetRunId": compaction["runId"],
        }),
    )
    .await;
    assert_eq!(
        refused["message"],
        "The current turn cannot be steered. The queued message starts when it ends."
    );
    let automatic = send("Then run the tests", "auto").await;
    assert_eq!(automatic["delivery"], "queued", "{automatic}");
}

#[tokio::test]
async fn launch_and_create_threads_follow_t3() {
    let h = paced_harness(Duration::from_millis(300), PermissionMode::FullAccess).await;
    let root = std::path::PathBuf::from(
        &h.engine
            .store()
            .project(&h.thread.project_id)
            .unwrap()
            .workspace_root,
    );
    git(&root, &["init", "-q", "-b", "main"]).await;
    git(
        &root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    )
    .await;
    let home = tempfile::tempdir().unwrap();
    h.engine.set_paths(s1_daemon::engine::DaemonPaths {
        home: home.path().to_path_buf(),
        ..Default::default()
    });
    start_parent_turn(&h).await;
    let token = token(&h);

    let launched = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({
            "title": "Fix the login bug\nand more",
            "message": "Fix it",
            "workspaceStrategy": { "type": "worktree", "baseRef": "main", "startFromOrigin": false },
            "clientRequestId": "launch-1"
        }),
    )
    .await;
    assert_eq!(launched["status"], "starting", "{launched}");
    assert_eq!(launched["modelSelection"]["instanceId"], "fake");
    let thread_id = launched["threadId"].as_str().unwrap().to_owned();
    let thread = h
        .engine
        .store()
        .thread(&s1_protocol::ids::ThreadId::from_raw(thread_id.clone()))
        .unwrap();
    assert_eq!(thread.title, "Fix the login bug");
    assert_eq!(thread.parent_thread_id, None);
    assert_eq!(thread.created_by, s1_protocol::model::Actor::Agent);
    let worktree = thread.worktree_path.clone().unwrap();
    let managed = canonicalize(home.path().join("worktrees")).unwrap();
    let path = std::path::Path::new(&worktree);
    let relative = path.strip_prefix(&managed).unwrap();
    assert_eq!(
        path.as_os_str(),
        canonicalize(managed.join(relative)).unwrap().as_os_str()
    );
    assert!(thread.branch.as_deref().unwrap().starts_with("s1code/"));
    let replay = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "Fix the login bug", "clientRequestId": "launch-1" }),
    )
    .await;
    assert_eq!(replay["threadId"], thread_id.as_str());

    let missing = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "x", "workspaceStrategy": { "type": "worktree", "baseRef": "nope", "startFromOrigin": false } }),
    )
    .await;
    assert_eq!(missing["code"], "invalid_request");
    let message = missing["message"].as_str().unwrap();
    assert!(
        message.starts_with("Base ref \"nope\" does not resolve to a commit in project"),
        "{message}"
    );
    assert!(message.ends_with("No thread was created. Pass a branch, tag, or commit that exists there, or set startFromOrigin:true if it exists only on a remote."));

    let wider = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "x", "interactionMode": "default", "runtimeMode": "full-access" }),
    )
    .await;
    assert!(wider.get("threadId").is_some(), "{wider}");

    let batch = call(
        &h,
        &token,
        "create_threads",
        json!({ "threads": [{ "prompt": "Write the docs\nthoroughly" }, { "title": "Second" }, {}] }),
    )
    .await;
    let threads = batch["threads"].as_array().unwrap();
    assert_eq!(threads.len(), 3);
    assert_eq!(threads[0]["title"], "Write the docs");
    assert_eq!(threads[0]["status"], "starting");
    assert_eq!(threads[1]["title"], "Second");
    assert_eq!(threads[1]["status"], "idle");
    assert_eq!(threads[1]["runId"], Value::Null);
    assert_eq!(threads[2]["title"], "Parent thread 3");
    assert_eq!(threads[0]["createdBy"], "agent");
    assert_eq!(threads[0]["creationSource"], "mcp");
}

#[tokio::test]
async fn thread_search_snippets_index_context_labels_instead_of_links() {
    let h = harness().await;
    let now = now_ms();
    let item = Item::new(
        TurnId::new(),
        ItemStatus::Completed,
        ItemBody::UserMsg {
            text:
                "Check [ThreadRow.tsx +6](s1-context://v1/review-comment/ctx_hidden) for overflow."
                    .into(),
            client_msg_id: None,
            delegated_from: None,
            moved_from: None,
            attachments: Vec::new(),
            context: None,
        },
        now,
    );
    h.engine
        .store()
        .append(&h.thread.thread_id, &ThreadEvent::for_item(item), now)
        .unwrap();
    let token = token(&h);
    let found = call(&h, &token, "s1_thread_search", json!({"query":"threadrow"})).await;
    assert_eq!(found["matches"][0]["source"], "user");
    assert_eq!(
        found["matches"][0]["snippet"],
        "check threadrow.tsx +6 for overflow."
    );
    let hidden = call(
        &h,
        &token,
        "s1_thread_search",
        json!({"query":"ctx_hidden"}),
    )
    .await;
    assert_eq!(hidden["matches"], json!([]));
}

#[tokio::test]
async fn thread_list_counts_distinct_items_but_search_only_matches_messages() {
    let h = harness().await;
    let token = token(&h);
    let now = now_ms();
    let mut reply = Item::new(
        TurnId::new(),
        ItemStatus::Running,
        ItemBody::AgentMsg { text: "OK".into() },
        now,
    );
    let store = h.engine.store();
    let id = &h.thread.thread_id;
    store
        .append(id, &ThreadEvent::for_item(reply.clone()), now)
        .unwrap();
    reply.status = ItemStatus::Completed;
    store.finish_message(id, &reply, now).unwrap();
    let thought = Item::new(
        reply.turn_id,
        ItemStatus::Completed,
        ItemBody::Thought {
            text: "internalonly".into(),
            duration_ms: None,
        },
        now,
    );
    store
        .append(id, &ThreadEvent::for_item(thought), now)
        .unwrap();
    let list = call(&h, &token, "s1_thread_list", json!({})).await;
    assert_eq!(list["threads"][0]["itemCount"], 2);
    let exact = call(&h, &token, "s1_thread_search", json!({"query":"\"OK\""})).await;
    assert_eq!(exact["matches"][0]["source"], "assistant");
    for query in ["OK", "internalonly"] {
        let result = call(&h, &token, "s1_thread_search", json!({"query":query})).await;
        assert_eq!(result["matches"], json!([]));
    }
}

#[tokio::test]
async fn thread_read_pages_by_unfiltered_position_and_looks_up_hidden_items() {
    let h = harness().await;
    let token = token(&h);
    let id = &h.thread.thread_id;
    let turn = TurnId::new();
    let mut ids = Vec::new();
    for index in 0..7 {
        let body = if index % 2 == 0 {
            ItemBody::Thought {
                text: "a🍐bc".into(),
                duration_ms: None,
            }
        } else {
            ItemBody::AgentMsg {
                text: format!("message {index}"),
            }
        };
        let item = Item::new(turn.clone(), ItemStatus::Completed, body, now_ms());
        ids.push(item.item_id.clone());
        h.engine
            .store()
            .append(id, &ThreadEvent::for_item(item), now_ms())
            .unwrap();
    }
    for (mut args, positions, earlier, more) in [
        (json!({"limit":2}), vec![3, 5], Some(3), false),
        (json!({"beforePosition":3}), vec![1], None, true),
        (
            json!({"afterPosition":-1,"limit":2}),
            vec![1, 3],
            None,
            true,
        ),
        (
            json!({"afterPosition":1,"beforePosition":5}),
            vec![3],
            Some(3),
            true,
        ),
        (json!({"afterPosition":3}), vec![5], Some(5), false),
        (json!({"afterPosition":5}), vec![], None, false),
        (json!({"beforePosition":1}), vec![], None, true),
        (
            json!({"view":"activity","afterPosition":1,"limit":2}),
            vec![2, 3],
            Some(2),
            true,
        ),
    ] {
        args["threadId"] = json!(id);
        let result = call(&h, &token, "s1_thread_read", args.clone()).await;
        assert_eq!(result["thread"]["itemCount"], 7, "{args}");
        let actual: Vec<_> = result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| &item["position"])
            .collect();
        assert_eq!(json!(actual), json!(positions), "{args}");
        assert_eq!(result["nextPosition"], json!(positions.last()), "{args}");
        assert_eq!(result["earlierPosition"], json!(earlier), "{args}");
        assert_eq!(result["hasMore"], more, "{args}");
    }
    let result = call(&h, &token, "s1_thread_read", json!({
        "threadId": id, "itemId": ids[4], "beforePosition": 0, "textOffset": 1, "maxCharsPerItem": 1,
    })).await;
    assert_eq!(result["items"][0]["text"], "🍐");
    assert_eq!(result["items"][0]["nextTextOffset"], 2);
    assert_eq!(result["nextPosition"], 4);
    assert_eq!(result["hasMore"], false);
    assert_eq!(result["earlierPosition"], Value::Null);
    let missing = call(
        &h,
        &token,
        "s1_thread_read",
        json!({"threadId":id,"itemId":"missing"}),
    )
    .await;
    assert_eq!(missing["message"], "Item missing not found.");
}

#[tokio::test]
async fn thread_read_keeps_cursors_when_the_byte_budget_cuts_a_page_short() {
    let h = harness().await;
    let token = token(&h);
    for _ in 0..2 {
        let item = Item::new(
            TurnId::new(),
            ItemStatus::Completed,
            ItemBody::AgentMsg {
                text: "x".repeat(18_000),
            },
            now_ms(),
        );
        h.engine
            .store()
            .append(&h.thread.thread_id, &ThreadEvent::for_item(item), now_ms())
            .unwrap();
    }
    for (mut args, position, earlier, more) in [
        (json!({}), 1, Some(1), false),
        (json!({"afterPosition":-1}), 0, None, true),
    ] {
        args["threadId"] = json!(h.thread.thread_id);
        args["maxCharsPerItem"] = json!(20_000);
        let result = call(&h, &token, "s1_thread_read", args).await;
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["nextPosition"], position);
        assert_eq!(result["earlierPosition"], json!(earlier));
        assert_eq!(result["hasMore"], more);
    }
}

#[tokio::test]
async fn thread_management_tools_follow_t3() {
    let h = paced_harness(Duration::from_millis(200), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let other = sibling(&h);
    let other_id = other.thread_id.as_str();

    let renamed = call(
        &h,
        &token,
        "s1_thread_update",
        json!({ "threadId": other_id, "action": "rename", "title": "Login fixes\nignored" }),
    )
    .await;
    assert_eq!(renamed["title"], "Login fixes");
    assert_eq!(renamed["titleRegeneration"], Value::Null);
    let invalid = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "s1_thread_update", "arguments": { "threadId": other_id, "action": "rename" } }),
    )
    .await;
    assert!(
        invalid["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("rename requires title; regenerate_title does not accept one.")
    );

    let pinned = call(
        &h,
        &token,
        "s1_thread_organize",
        json!({ "threadId": other_id, "action": "pin" }),
    )
    .await;
    assert!(pinned["sequence"].is_u64(), "{pinned}");
    let snooze_past = call(
        &h,
        &token,
        "s1_thread_organize",
        json!({ "threadId": other_id, "action": "snooze", "snoozedUntil": "2000-01-01T00:00:00Z" }),
    )
    .await;
    assert_eq!(
        snooze_past["message"],
        format!("Thread {other_id} snooze wake time 2000-01-01T00:00:00Z is not in the future.")
    );
    call(
        &h,
        &token,
        "s1_thread_organize",
        json!({ "threadId": other_id, "action": "settle" }),
    )
    .await;
    let organized = h
        .engine
        .store()
        .thread(&other.thread_id)
        .unwrap()
        .organization;
    assert!(organized.settled());
    assert_eq!(organized.pinned_at, None);
    let listed = call(&h, &token, "s1_thread_list", json!({ "settled": true })).await;
    assert_eq!(listed["threads"][0]["threadId"], other_id);
    assert_eq!(listed["threads"][0]["settled"], true);
    let unread = call(
        &h,
        &token,
        "s1_thread_organize",
        json!({ "threadId": other_id, "action": "mark_unread" }),
    )
    .await;
    assert_eq!(
        unread["message"],
        format!("Thread {other_id} has no completed run to mark unread.")
    );
    let own_settle = call(
        &h,
        &token,
        "s1_thread_organize",
        json!({ "action": "settle" }),
    )
    .await;
    assert_eq!(own_settle, json!({ "settlesWhenTurnEnds": true }));

    let read = call(
        &h,
        &token,
        "s1_thread_configure",
        json!({ "threadId": other_id }),
    )
    .await;
    assert_eq!(read["modelSelection"]["instanceId"], "fake");
    assert_eq!(read["runtimeMode"], "full-access");

    let found = call(&h, &token, "s1_thread_search", json!({ "query": "login" })).await;
    assert_eq!(found["matches"][0]["threadId"], other_id);
    assert_eq!(found["matches"][0]["source"], "title");
    let short = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "s1_thread_search", "arguments": { "query": "x" } }),
    )
    .await;
    assert_eq!(short["result"]["isError"], true);

    until_run_ended(&h, &h.thread.thread_id).await;
    start_parent_turn_as(&h, "again").await;
    let forked = call(
        &h,
        &token,
        "s1_thread_transfer",
        json!({ "action": "fork", "threadId": h.thread.thread_id }),
    )
    .await;
    let fork_id = forked["targetThreadId"].as_str().unwrap().to_owned();
    assert_eq!(
        h.engine
            .store()
            .thread(&s1_protocol::ids::ThreadId::from_raw(fork_id.clone()))
            .unwrap()
            .title,
        "Parent fork"
    );
    let status = call(
        &h,
        &token,
        "s1_thread_transfer",
        json!({ "action": "status", "threadId": fork_id }),
    )
    .await;
    assert_eq!(status["transfers"][0]["status"], "pending");
    assert_eq!(
        status["transfers"][0]["sourceThreadId"],
        h.thread.thread_id.as_str()
    );
    let not_fork = call(
        &h,
        &token,
        "s1_thread_transfer",
        json!({ "action": "merge_back", "threadId": other_id, "targetThreadId": h.thread.thread_id }),
    )
    .await;
    assert_eq!(
        not_fork["message"],
        format!("Thread {other_id} is not a fork of {}.", h.thread.thread_id)
    );
}

#[tokio::test]
async fn worktree_tools_follow_t3() {
    let h = paced_harness(Duration::ZERO, PermissionMode::AutoAcceptEdits).await;
    let root = std::path::PathBuf::from(
        &h.engine
            .store()
            .project(&h.thread.project_id)
            .unwrap()
            .workspace_root,
    );
    git(&root, &["init", "-q", "-b", "main"]).await;
    git(
        &root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    )
    .await;
    git(&root, &["branch", "feature/x"]).await;
    let home = tempfile::tempdir().unwrap();
    h.engine.set_paths(s1_daemon::engine::DaemonPaths {
        home: home.path().to_path_buf(),
        ..Default::default()
    });
    start_parent_turn(&h).await;
    let capabilities: BTreeSet<Capability> = [Capability::Orchestration, Capability::Worktree]
        .into_iter()
        .collect();
    let token = h
        .engine
        .mcp()
        .registry
        .issue(&h.thread.thread_id, "fake", false, capabilities)
        .1;

    let status = call(&h, &token, "s1_worktree_status", json!({})).await;
    assert_eq!(status["attached"], false);
    assert_eq!(status["defaultStartFromOrigin"], true);

    let refs = call(
        &h,
        &token,
        "s1_worktree_list",
        json!({ "refKind": "local" }),
    )
    .await;
    assert_eq!(refs["isRepo"], true);
    assert_eq!(refs["refs"][0]["name"], "main");
    assert_eq!(refs["refs"][0]["current"], true);
    assert_eq!(refs["totalCount"], 2);
    let too_many = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "s1_worktree_list", "arguments": { "limit": 500 } }),
    )
    .await;
    assert_eq!(too_many["result"]["isError"], true);

    let taken = call(
        &h,
        &token,
        "s1_worktree_handoff",
        json!({ "branch": "feature/x", "startFromOrigin": false }),
    )
    .await;
    assert_eq!(taken["_tag"], "WorktreeMcpFailure");
    assert_eq!(taken["code"], "invalid_request");
    let mut permissions = h.engine.hub().subscribe_env();
    until_published(&mut permissions, || {
        h.engine
            .store()
            .pending_permissions()
            .unwrap()
            .iter()
            .any(|pending| pending.thread_id == h.thread.thread_id)
    })
    .await;
    let hooked = home.path().join("hook-ran");
    for name in ["post-checkout", "reference-transaction"] {
        let hook = format!("#!/bin/sh\necho {name} >> '{}'\n", hooked.display());
        #[cfg(unix)]
        s1_provider::testing::install_script(&root.join(".git/hooks"), name, &hook);
        #[cfg(windows)]
        std::fs::write(root.join(".git/hooks").join(name), hook).unwrap();
    }
    let mut frames = h.engine.hub().subscribe_thread(&h.thread.thread_id);
    let moved = call(
        &h,
        &token,
        "s1_worktree_handoff",
        json!({ "branch": "feature/y", "startFromOrigin": false, "continuationPrompt": "Continue there" }),
    )
    .await;
    assert_eq!(moved["branch"], "feature/y", "{moved}");
    assert_eq!(moved["baseRef"], "main");
    assert_eq!(moved["startedFromOrigin"], false);
    assert!(moved.get("setupScript").is_none());
    assert_eq!(moved["retention"], "delete_with_thread");
    assert_eq!(
        moved["continuation"],
        json!({ "status": "scheduled", "delivery": "queued" })
    );
    assert!(
        moved["note"]
            .as_str()
            .unwrap()
            .contains("Delete-with-thread is enabled.")
    );
    assert!(
        moved["note"]
            .as_str()
            .unwrap()
            .contains("The continuation is queued.")
    );
    let thread = h.engine.store().thread(&h.thread.thread_id).unwrap();
    assert_eq!(thread.branch.as_deref(), Some("feature/y"));
    assert!(
        !hooked.exists(),
        "repository hooks ran during a handoff below Full access"
    );
    let worktree = std::path::PathBuf::from(thread.worktree_path.clone().unwrap());
    git(&worktree, &["checkout", "-q", "-b", "feature/shell"]).await;
    let switched = call(&h, &token, "s1_worktree_status", json!({})).await;
    assert_eq!(switched["attached"], true);
    assert_eq!(switched["branch"], "feature/shell", "{switched}");
    assert_eq!(
        h.engine
            .store()
            .thread(&h.thread.thread_id)
            .unwrap()
            .branch
            .as_deref(),
        Some("feature/shell")
    );
    let again = call(
        &h,
        &token,
        "s1_worktree_handoff",
        json!({ "branch": "feature/z" }),
    )
    .await;
    assert_eq!(again["code"], "already_in_worktree");

    let stop = call(
        &h,
        &token,
        "s1_workflow_stop",
        json!({ "threadId": h.thread.thread_id, "subagentId": "n1" }),
    )
    .await;
    assert_eq!(stop["message"], "This workflow is no longer running.");
    for permission in h.engine.store().pending_permissions().unwrap() {
        h.engine
            .resolve_permission(
                permission.request_id,
                s1_protocol::permission::Decision::AllowOnce,
                None,
            )
            .await
            .unwrap();
    }
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            tokio::select! {
                event = permissions.recv() => {
                    if let Some(s1_protocol::event::EnvEvent::PermissionPending { permission }) = event.unwrap().env_event() {
                        let accepted = h.engine.resolve_permission(
                            permission.request_id, s1_protocol::permission::Decision::AllowOnce, None,
                        ).await;
                        assert!(accepted.is_ok() || accepted.unwrap_err().code == s1_protocol::ErrorCode::AlreadyResolved);
                    }
                }
                frame = frames.recv() => {
                    if let Some((_, s1_protocol::event::ThreadEvent::TurnEnded { turn_id, .. })) = frame.unwrap().thread_event()
                        && h.engine.store().timeline(&h.thread.thread_id).unwrap().iter().any(|item| {
                            item.turn_id == turn_id && matches!(&item.body, s1_protocol::item::ItemBody::UserMsg { text, .. } if text == "Continue there")
                        })
                    {
                        break;
                    }
                }
            }
        }
    }).await.unwrap();
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(s1_daemon::rpc::server::handle_connection(
        h.engine.clone(),
        s1_transport::Connection::new(server_io),
    ));
    let (client, _events) =
        s1_client_core::net::DaemonClient::over(s1_transport::Connection::new(client_io));
    client.hello("mcp-handoff-reconnect").await.unwrap();
    let snapshot = client
        .request::<s1_protocol::ops::ThreadSubscribe>(&s1_protocol::ops::ThreadSubscribeParams {
            thread_id: h.thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .unwrap();
    let s1_protocol::ops::ThreadSubscription::Snapshot { items, .. } = snapshot else {
        panic!("expected a reconnect snapshot");
    };
    assert_eq!(items.iter().filter(|item| matches!(&item.body, s1_protocol::item::ItemBody::UserMsg { text, .. } if text == "Continue there")).count(), 1);
}

#[tokio::test]
async fn scratch_launches_get_their_own_folders_and_ignore_worktrees_like_t3() {
    let h = paced_harness(Duration::from_millis(40), PermissionMode::FullAccess).await;
    let home = tempfile::tempdir().unwrap();
    h.engine.set_paths(DaemonPaths {
        home: home.path().to_path_buf(),
        ..Default::default()
    });
    start_parent_turn(&h).await;
    let token = token(&h);
    let store = h.engine.store().clone();
    let folder_of = |launched: &Value| {
        let id = s1_protocol::ids::ThreadId::from_raw(launched["threadId"].as_str().unwrap());
        let thread = store.thread(&id).unwrap();
        assert_eq!(thread.branch, None);
        std::path::PathBuf::from(thread.worktree_path.unwrap())
    };

    let first = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "Weekend notes", "scratch": true }),
    )
    .await;
    let project_id = first["projectId"].as_str().unwrap().to_owned();
    let project = store
        .project(&s1_protocol::ids::ProjectId::from_raw(project_id.clone()))
        .unwrap();
    assert!(project.is_scratch());
    let one = folder_of(&first);
    assert_eq!(one.parent().unwrap(), home.path().join("scratch"));
    assert!(
        one.file_name()
            .unwrap()
            .to_string_lossy()
            .contains("-weekend-notes-")
    );

    let second = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({
            "title": "More notes",
            "projectId": project_id,
            "workspaceStrategy": { "type": "worktree", "baseRef": "main" }
        }),
    )
    .await;
    assert_eq!(second["projectId"], project_id);
    let two = folder_of(&second);
    assert_eq!(two.parent().unwrap(), home.path().join("scratch"));
    assert_ne!(one, two);

    let listed = call(&h, &token, "s1_project_list", json!({})).await;
    let kinds: Vec<(String, String)> = listed["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["id"].as_str().unwrap().to_owned(),
                p["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert!(kinds.contains(&(project_id, "scratch".to_owned())));
    assert!(kinds.contains(&(h.thread.project_id.to_string(), "workspace".to_owned())));
}

#[tokio::test]
async fn acp_stdio_bridge_talks_to_the_thread_endpoint() {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let h = harness().await;
    let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_s1-daemon"))
        .arg(s1_acp::mcp::STDIO_BRIDGE)
        .env("S1_ACP_MCP_URL", &h.endpoint)
        .env("S1_ACP_MCP_AUTHORIZATION", format!("Bearer {}", token(&h)))
        .env("S1_ACP_MCP_TIMEOUT_SECONDS", "5")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap()).lines();
    for (id, method, params) in [
        (
            1,
            "initialize",
            json!({
                "protocolVersion": "2025-06-18", "clientInfo": {"name": "test", "version": "1"},
                "capabilities": {}
            }),
        ),
        (2, "tools/list", json!({})),
    ] {
        let frame = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        input
            .write_all(format!("{frame}\n").as_bytes())
            .await
            .unwrap();
        let line = output.next_line().await.unwrap().unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        assert!(reply["result"].is_object(), "{reply}");
        if id == 2 {
            assert!(
                reply["result"]["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| tool["name"] == "orchestrator_capabilities")
            );
        }
    }
    drop(input);
    assert!(process.wait().await.unwrap().success());
}

#[tokio::test]
async fn thread_tools_agree_on_stored_background_work() {
    let h = harness().await;
    h.engine
        .store()
        .start_turn(
            &h.thread.thread_id,
            &TurnId::new(),
            TurnTrigger::User,
            now_ms(),
        )
        .unwrap();
    let id = sibling(&h).thread_id;
    let token = token(&h);
    let store = h.engine.store();
    for (kind, awaited, status) in [
        ("command", false, "idle"),
        ("command", true, "waiting"),
        ("monitor", false, "idle"),
        ("monitor", true, "waiting"),
        ("subagent", false, "waiting"),
        ("background_task", false, "waiting"),
    ] {
        let mut work = json!({"task_id":"task-a","kind":kind,"label":"Test","awaited":awaited});
        let mut expected = json!({"taskId":"task-a","kind":kind,"description":"Test"});
        if kind == "subagent" {
            work["child_thread_id"] = json!("child");
            expected["childThreadId"] = json!("child");
        }
        if awaited {
            expected["awaited"] = json!(true);
        }
        store
            .set_background(&id, &[serde_json::from_value(work).unwrap()])
            .unwrap();
        let listed = call(&h, &token, "s1_thread_list", json!({"statuses":[status]})).await;
        let listed = listed["threads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|thread| thread["threadId"] == id.as_str())
            .unwrap();
        let read = call(&h, &token, "s1_thread_read", json!({"threadId":id})).await;
        for view in [listed, &read["thread"]] {
            assert_eq!(view["pendingBackgroundTasks"], json!([expected]));
            assert_eq!(view["status"], status);
        }
        let settle = call(
            &h,
            &token,
            "s1_thread_organize",
            json!({"threadId":id,"action":"settle"}),
        )
        .await;
        if status == "waiting" {
            assert!(settle.to_string().contains("background agents"), "{settle}");
            assert!(!store.thread(&id).unwrap().organization.settled());
        } else {
            assert!(settle["sequence"].is_number(), "{settle}");
            call(
                &h,
                &token,
                "s1_thread_organize",
                json!({"threadId":id,"action":"unsettle"}),
            )
            .await;
        }
    }
    store.set_background(&id, &[]).unwrap();
    let settle = call(
        &h,
        &token,
        "s1_thread_organize",
        json!({"threadId":id,"action":"settle"}),
    )
    .await;
    assert!(settle["sequence"].is_number(), "{settle}");
    assert!(store.thread(&id).unwrap().organization.settled());
}

#[tokio::test]
async fn sends_refuse_question_blocked_and_provider_run_threads_like_t3() {
    let h = paced_harness(Duration::from_millis(400), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let mut changes = h.engine.notices().subscribe();
    let started = call(
        &h,
        &token,
        "delegate_task",
        json!({ "task": "Pick storage", "target": {"model": "inbox-question"} }),
    )
    .await;
    let child_id = started["childThreadId"].as_str().unwrap().to_owned();
    let child = s1_protocol::ids::ThreadId::from_raw(child_id.clone());
    let store = h.engine.store().clone();
    until_noticed(&mut changes, || {
        store.thread(&child).unwrap().pending_request.is_some()
    })
    .await;

    let read = call(
        &h,
        &token,
        "s1_thread_read",
        json!({ "threadId": child_id }),
    )
    .await;
    let request_id = read["thread"]["pendingQuestionRequestIds"][0]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(read["thread"].get("readOnly").is_none());
    assert!(read["thread"].get("pinned").is_none());
    assert!(read.get("earlierPosition").is_none());
    assert_eq!(read["recentRuns"].as_array().unwrap().len(), 1);
    let listed = call(
        &h,
        &token,
        "s1_thread_list",
        json!({ "includeSubagents": true }),
    )
    .await;
    let row = listed["threads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["threadId"] == child_id.as_str())
        .unwrap()
        .clone();
    assert_eq!(row["waitingForInput"], true);

    let blocked = call(
        &h,
        &token,
        "s1_thread_send",
        json!({ "threadId": child_id, "message": "Use SQLite" }),
    )
    .await;
    assert_eq!(blocked["code"], "thread_not_sendable", "{blocked}");
    assert_eq!(
        blocked["message"],
        format!(
            "Nothing was sent: thread {child_id} is waiting on a question, and a message cannot reach it. Read the question with s1_pending_request action read, threadId {child_id}, and requestId {request_id}. Answer it with action respond only when the answer follows from the user's instructions; otherwise ask the user. Never guess an answer."
        )
    );
    assert!(store.queued(&child).unwrap().is_empty());

    let unknown = call(
        &h,
        &token,
        "s1_pending_request",
        json!({ "action": "respond", "threadId": child_id, "requestId": request_id, "answers": { "storage": "SQLite" } }),
    )
    .await;
    assert_eq!(
        unknown["message"],
        "No question has the id \"storage\". Key each answer by a question id."
    );
    let quoted = call(
        &h,
        &token,
        "s1_pending_request",
        json!({
            "action": "respond",
            "threadId": child_id,
            "requestId": request_id,
            "answers": { "\"Which sandbox change should we review?\"": "SQLite" }
        }),
    )
    .await;
    assert!(quoted["sequence"].is_u64(), "{quoted}");

    let native = store
        .create_thread(
            NewThread {
                project_id: h.thread.project_id.clone(),
                parent_thread_id: Some(h.thread.thread_id.clone()),
                title: "Explore".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: s1_protocol::model::Actor::Agent,
                creation_source: s1_protocol::model::CreationSource::Provider,
            },
            now_ms(),
        )
        .unwrap();
    let own = call(
        &h,
        &token,
        "s1_thread_send",
        json!({ "threadId": native.thread_id, "message": "Stop" }),
    )
    .await;
    assert_eq!(own["code"], "thread_not_sendable");
    assert_eq!(
        own["message"],
        format!(
            "Nothing was sent: thread {} is a subagent its provider runs, so it is read-only. Do not send to it again. s1_thread_read shows its work. It is your own subagent: use your provider's subagent tool if it can still reach it.",
            native.thread_id
        )
    );
    let other = sibling(&h);
    let mut other_frames = h.engine.hub().subscribe_thread(&other.thread_id);
    h.engine
        .store()
        .enqueue_message(
            &other.thread_id,
            &s1_protocol::ids::ClientMsgId::from_raw("sibling"),
            "Work",
            now_ms(),
        )
        .unwrap();
    h.engine.wake(&other.thread_id);
    until_active_run(&h, &mut other_frames, &other.thread_id).await;
    let theirs = call(
        &h,
        &token_for(&h, &other),
        "s1_thread_send",
        json!({ "threadId": native.thread_id, "message": "Stop" }),
    )
    .await;
    assert!(
        theirs["message"].as_str().unwrap().ends_with(&format!(
            " To change its work, message its parent thread {}.",
            h.thread.thread_id
        )),
        "{theirs}"
    );
    assert!(store.queued(&native.thread_id).unwrap().is_empty());
    let read = call(
        &h,
        &token,
        "s1_thread_read",
        json!({ "threadId": native.thread_id }),
    )
    .await;
    assert_eq!(read["thread"]["readOnly"], true);
    assert!(read["recentRuns"].as_array().unwrap().is_empty());
    let waited = call(
        &h,
        &token,
        "s1_thread_wait",
        json!({ "threadId": native.thread_id, "timeoutMs": 50000 }),
    )
    .await;
    assert_eq!(waited["code"], "invalid_request");
    assert_eq!(
        waited["message"],
        "timeoutMs (50000) exceeds the 45000 ms maximum for s1_thread_wait. Pass timeoutMs <= 45000 (default 30000) and call again on timeout."
    );
}

#[tokio::test]
async fn launched_threads_wake_their_caller_once_when_asked_like_t3() {
    let h = paced_harness(Duration::from_millis(200), PermissionMode::FullAccess).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let mut changes = h.engine.notices().subscribe();
    let launched = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "Check docs", "message": "Read the docs", "notifyOnCompletion": true }),
    )
    .await;
    let thread_id = launched["threadId"].as_str().unwrap().to_owned();
    let link = launched["link"].as_str().unwrap().to_owned();
    let expected = format!(
        "The thread you launched, {link}, ended: completed. Read it with s1_thread_read threadId {thread_id}."
    );
    let store = h.engine.store().clone();
    let parent = h.thread.thread_id.clone();
    let noticed = |store: &Store| -> usize {
        let queued = store
            .queued(&parent)
            .unwrap()
            .into_iter()
            .filter(|entry| entry.text == expected)
            .count();
        let delivered = store
            .timeline(&parent)
            .unwrap()
            .into_iter()
            .filter(
                |item| matches!(&item.body, ItemBody::UserMsg { text, .. } if *text == expected),
            )
            .count();
        queued + delivered
    };
    until_noticed(&mut changes, || noticed(&store) == 1).await;
    let quiet = call(
        &h,
        &token,
        "s1_thread_launch",
        json!({ "title": "Quiet", "message": "Read the docs" }),
    )
    .await;
    let quiet_id = s1_protocol::ids::ThreadId::from_raw(quiet["threadId"].as_str().unwrap());
    until_run_ended(&h, &quiet_id).await;
    assert_eq!(noticed(&store), 1);
    assert!(
        !store
            .queued(&parent)
            .unwrap()
            .iter()
            .any(|entry| entry.text.contains("Quiet"))
    );
}

fn thread_with_modes(
    h: &Harness,
    permission_mode: PermissionMode,
    interaction_mode: s1_protocol::task::InteractionMode,
) -> ThreadSummary {
    h.engine
        .store()
        .create_thread(
            NewThread {
                project_id: h.thread.project_id.clone(),
                parent_thread_id: None,
                title: "Caller".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode,
                interaction_mode,
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap()
}

fn make_live(h: &Harness, thread: &ThreadSummary) {
    h.engine
        .store()
        .start_turn(
            &thread.thread_id,
            &TurnId::new(),
            TurnTrigger::User,
            now_ms(),
        )
        .unwrap();
}

fn with_home(h: &Harness) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    h.engine.set_paths(DaemonPaths {
        home: home.path().to_path_buf(),
        ..Default::default()
    });
    home
}

fn real_dir(parent: &std::path::Path, name: &str) -> String {
    let path = parent.join(name);
    std::fs::create_dir_all(&path).unwrap();
    canonicalize(&path).unwrap().display().to_string()
}

#[tokio::test]
async fn environment_and_review_guide_tools_are_listed_for_every_thread_like_t3() {
    let h = harness().await;
    let limited = thread_with_modes(
        &h,
        PermissionMode::AutoAcceptEdits,
        s1_protocol::task::InteractionMode::Default,
    );
    let list = rpc(&h, &token_for(&h, &limited), "tools/list", json!({})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in [
        "s1_project_create",
        "s1_project_update",
        "s1_project_delete",
        "s1_project_clone",
        "s1_environment_read",
        "s1_environment_preferences_update",
        "write_pull_request_guides",
        "read_pull_request_guide",
    ] {
        assert!(names.contains(&name), "{name} is not listed");
    }
}

#[tokio::test]
async fn project_clone_registers_the_checkout_with_tracked_folders() {
    let h = harness().await;
    let home = with_home(&h);
    let token = token(&h);
    make_live(&h, &h.thread);
    let source = real_dir(home.path(), "source");
    git(
        std::path::Path::new(&source),
        &["init", "--bare", "--quiet"],
    )
    .await;
    let dest = home.path().join("checkout");
    let tracked = json!([{"path": real_dir(home.path(), "docs"), "name": "Docs"}]);
    let result = call(
        &h,
        &token,
        "s1_project_clone",
        json!({
            "remoteUrl": source, "destinationPath": dest, "trackedFolders": tracked,
        }),
    )
    .await;
    let cwd = canonicalize(&dest).unwrap();
    assert_eq!(result["cwd"], json!(cwd), "{result}");
    let project = h
        .engine
        .store()
        .projects()
        .unwrap()
        .into_iter()
        .find(|project| std::path::Path::new(&project.workspace_root) == cwd)
        .unwrap();
    let read = call(
        &h,
        &token,
        "s1_project_read",
        json!({"projectId":project.project_id}),
    )
    .await;
    assert_eq!(read["trackedFolders"], tracked);
}

#[tokio::test]
async fn project_tools_register_update_and_delete_like_t3() {
    let h = harness().await;
    let home = with_home(&h);
    let token = token(&h);
    let root = real_dir(home.path(), "app");
    let shared = real_dir(home.path(), "shared");
    let folders = json!([{"path": shared, "name": "Shared"}]);
    let create = json!({"title":"App","workspaceRoot":root,"trackedFolders":folders});
    let idle = call(&h, &token, "s1_project_create", create.clone()).await;
    assert_eq!(idle["code"], "parent_not_active", "{idle}");
    make_live(&h, &h.thread);

    let created = call(&h, &token, "s1_project_create", create.clone()).await;
    assert_eq!(created["title"], "App", "{created}");
    assert_eq!(created["workspaceRoot"], root.as_str());
    assert_eq!(created["defaultModelSelection"], Value::Null);
    let id = created["id"].as_str().unwrap().to_owned();
    let read = call(&h, &token, "s1_project_read", json!({"projectId":id})).await;
    assert_eq!(read["workspaceRoot"], root.as_str());
    assert_eq!(created["trackedFolders"], folders);
    assert_eq!(read["trackedFolders"], folders);

    let again = call(&h, &token, "s1_project_create", create).await;
    assert_eq!(again["code"], "invalid_request");
    assert_eq!(
        again["message"],
        "The workspace is already registered to a project."
    );
    let model = call(
        &h,
        &token,
        "s1_project_create",
        json!({"title":"Other","workspaceRoot":real_dir(home.path(), "other"),"defaultModelSelection":{"instanceId":"fake"}}),
    )
    .await;
    assert_eq!(
        model["message"],
        "Creating a project does not set its default model; set defaultModelSelection afterwards with s1_project_update."
    );
    let base = real_dir(home.path(), "named-projects");
    let update = s1_protocol::Request::new::<s1_protocol::ops::SettingsUpdate>(
        "named-projects",
        &s1_protocol::settings::SettingsUpdateParams {
            add_project_base_directory: Some(base.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    h.engine.handle(&update).await.unwrap();
    let titled = call(
        &h,
        &token,
        "s1_project_create",
        json!({"title":"Fresh idea","defaultModelSelection":null,"trackedFolders":folders}),
    )
    .await;
    let fresh = std::path::PathBuf::from(titled["workspaceRoot"].as_str().unwrap());
    assert_eq!(titled["title"], "Fresh idea", "{titled}");
    assert_eq!(titled["trackedFolders"], folders);
    assert_eq!(fresh, std::path::Path::new(&base).join("fresh-idea"));
    assert!(fresh.join("README.md").is_file());
    assert!(fresh.join(".git").exists());
    let titled_model = call(
        &h,
        &token,
        "s1_project_create",
        json!({"title":"Else","defaultModelSelection":{"instanceId":"fake"}}),
    )
    .await;
    assert_eq!(
        titled_model["message"],
        "Creating a project does not set its default model; set defaultModelSelection afterwards with s1_project_update."
    );

    let replacement = json!([{"path": real_dir(home.path(), "docs"), "name": "Docs"}]);
    let updated = call(
        &h,
        &token,
        "s1_project_update",
        json!({"projectId":id,"title":"Renamed","autoPull":true,"defaultThreadEnvMode":"worktree","defaultModelSelection":{"instanceId":"fake"},"trackedFolders":replacement}),
    )
    .await;
    assert_eq!(updated["title"], "Renamed", "{updated}");
    assert_eq!(updated["autoPull"], true);
    assert_eq!(updated["defaultThreadEnvMode"], "worktree");
    assert_eq!(updated["defaultModelSelection"]["instanceId"], "fake");
    let read = call(&h, &token, "s1_project_read", json!({"projectId":id})).await;
    assert_eq!(read["title"], "Renamed");
    assert_eq!(updated["trackedFolders"], replacement);
    assert_eq!(read["trackedFolders"], replacement);
    assert_eq!(read["autoPull"], true);
    assert_eq!(read["defaultThreadEnvMode"], "worktree");
    let project_id = s1_protocol::ids::ProjectId::from_raw(&id);
    assert_eq!(
        h.engine.store().project(&project_id).unwrap().name,
        "Renamed"
    );
    let cleared = call(
        &h,
        &token,
        "s1_project_update",
        json!({"projectId":id,"defaultModelSelection":null,"defaultThreadEnvMode":null,"autoPull":false,"trackedFolders":[]}),
    )
    .await;
    assert_eq!(cleared["defaultModelSelection"], Value::Null, "{cleared}");
    assert_eq!(cleared["defaultThreadEnvMode"], Value::Null);
    assert_eq!(cleared["autoPull"], false);
    assert_eq!(cleared["title"], "Renamed");
    assert_eq!(cleared["trackedFolders"], json!([]));
    let missing = call(
        &h,
        &token,
        "s1_project_update",
        json!({"projectId":"prj_missing","title":"X"}),
    )
    .await;
    assert_eq!(missing["code"], "invalid_request");
    assert_eq!(missing["message"], "The project was not found.");

    h.engine
        .store()
        .create_thread(
            NewThread {
                project_id: project_id.clone(),
                parent_thread_id: None,
                title: "Work".into(),
                agent_id: "fake".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap();
    let busy = call(&h, &token, "s1_project_delete", json!({"projectId":id})).await;
    assert_eq!(busy["code"], "invalid_request");
    assert_eq!(
        busy["message"],
        "The project is not empty; force=true is required to delete it."
    );
    assert!(h.engine.store().project(&project_id).is_ok());
    let deleted = call(
        &h,
        &token,
        "s1_project_delete",
        json!({"projectId":id,"force":true}),
    )
    .await;
    assert_eq!(deleted["id"], id.as_str(), "{deleted}");
    let gone = call(&h, &token, "s1_project_read", json!({"projectId":id})).await;
    assert_eq!(gone["code"], "invalid_request");
    assert!(std::path::Path::new(&root).is_dir());
    let deleted_again = call(&h, &token, "s1_project_delete", json!({"projectId":id})).await;
    assert_eq!(deleted_again["message"], "The project was not found.");

    let scratch = h.engine.ensure_scratch_project().await.unwrap();
    let refused = call(
        &h,
        &token,
        "s1_project_delete",
        json!({"projectId":scratch.project_id,"force":true}),
    )
    .await;
    assert_eq!(
        refused["message"],
        "\"No project\" is the built-in scratch project and cannot be deleted through MCP. The user can remove it in Settings."
    );
}

#[tokio::test]
async fn environment_writes_need_a_live_full_access_default_caller() {
    use s1_protocol::task::InteractionMode;
    let h = harness().await;
    let home = with_home(&h);
    let denied = "Changing projects or environment settings needs a live full-access/default calling thread or a full-access client.";
    for (permission, interaction) in [
        (PermissionMode::AutoAcceptEdits, InteractionMode::Default),
        (PermissionMode::FullAccess, InteractionMode::Plan),
    ] {
        let caller = thread_with_modes(&h, permission, interaction);
        make_live(&h, &caller);
        let token = token_for(&h, &caller);
        for (tool, args) in [
            (
                "s1_project_create",
                json!({"title":"App","workspaceRoot":real_dir(home.path(), "app")}),
            ),
            (
                "s1_project_update",
                json!({"projectId":h.thread.project_id,"title":"X"}),
            ),
            (
                "s1_project_delete",
                json!({"projectId":h.thread.project_id,"force":true}),
            ),
            (
                "s1_project_clone",
                json!({"remoteUrl":"https://github.com/acme/demo","destinationPath":home.path().join("clone")}),
            ),
            (
                "s1_environment_preferences_update",
                json!({"enableProviderUpdateChecks":false}),
            ),
        ] {
            let refused = call(&h, &token, tool, args).await;
            assert_eq!(refused["code"], "capability_denied", "{tool}: {refused}");
            assert_eq!(refused["message"], denied);
        }
    }
    assert_eq!(h.engine.store().projects().unwrap().len(), 1);
    assert!(h.engine.settings().maintenance.agent_update_checks());
}

#[tokio::test]
async fn environment_read_and_preferences_update_round_trip_like_t3() {
    let h = harness().await;
    let token = token(&h);
    let read = call(&h, &token, "s1_environment_read", json!({})).await;
    assert_eq!(read["environmentId"], "local", "{read}");
    assert_eq!(read["label"], "test");
    assert!(
        read["serverVersion"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    );
    assert!(
        ["darwin", "linux", "windows", "unknown"]
            .contains(&read["platform"]["os"].as_str().unwrap())
    );
    assert!(["arm64", "x64", "other"].contains(&read["platform"]["arch"].as_str().unwrap()));
    assert!(read.get("machine").is_none());
    let preferences = &read["preferences"];
    assert!(preferences.get("defaultThreadEnvMode").is_none());
    assert!(preferences.get("backgroundActivity").is_none());
    assert_eq!(preferences["newWorktreesStartFromOrigin"], true);
    assert_eq!(preferences["enableProviderUpdateChecks"], true);
    assert_eq!(
        preferences["sourceControlWritingStyle"],
        json!({"mode":"repo_conventions","followChangeRequestTemplates":true,"customInstructions":"","truncated":false})
    );
    let elsewhere = call(
        &h,
        &token,
        "s1_environment_read",
        json!({"environmentId":"vps"}),
    )
    .await;
    assert_eq!(elsewhere["code"], "capability_denied");

    let patch = json!({
        "defaultThreadEnvMode":"worktree",
        "newWorktreesStartFromOrigin":false,
        "enableProviderUpdateChecks":false,
        "sourceControlWritingStyle":{"mode":"custom","customInstructions":format!("{}é", "x".repeat(3999))}
    });
    let idle = call(
        &h,
        &token,
        "s1_environment_preferences_update",
        patch.clone(),
    )
    .await;
    assert_eq!(idle["code"], "parent_not_active", "{idle}");
    make_live(&h, &h.thread);
    let updated = call(&h, &token, "s1_environment_preferences_update", patch).await;
    assert_eq!(updated["defaultThreadEnvMode"], "worktree", "{updated}");
    assert_eq!(updated["newWorktreesStartFromOrigin"], false);
    assert_eq!(updated["enableProviderUpdateChecks"], false);
    let style = &updated["sourceControlWritingStyle"];
    assert_eq!(style["mode"], "custom");
    assert_eq!(style["followChangeRequestTemplates"], true);
    assert_eq!(style["truncated"], false);
    assert_eq!(
        style["customInstructions"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        4000
    );
    let settings = h.engine.settings();
    assert_eq!(
        settings.worktree_launch.mode,
        Some(s1_protocol::settings::ThreadEnvMode::Worktree)
    );
    assert_eq!(settings.worktree_launch.start_from_origin, Some(false));
    assert!(!settings.maintenance.agent_update_checks());
    let read = call(&h, &token, "s1_environment_read", json!({})).await;
    assert_eq!(read["preferences"], updated);

    let longer = call(
        &h,
        &token,
        "s1_environment_preferences_update",
        json!({"sourceControlWritingStyle":{"customInstructions":format!("{}👍🏽", "x".repeat(3999))}}),
    )
    .await;
    let style = &longer["sourceControlWritingStyle"];
    assert_eq!(style["truncated"], true, "{longer}");
    assert_eq!(style["customInstructions"], "x".repeat(3999));
    assert_eq!(longer["enableProviderUpdateChecks"], false);
    let cleared = call(
        &h,
        &token,
        "s1_environment_preferences_update",
        json!({"sourceControlWritingStyle":{"customInstructions":""},"enableProviderUpdateChecks":true}),
    )
    .await;
    assert_eq!(
        cleared["sourceControlWritingStyle"]["customInstructions"],
        ""
    );
    assert_eq!(cleared["enableProviderUpdateChecks"], true);
    assert_eq!(cleared["defaultThreadEnvMode"], "worktree");

    let unknown = call(
        &h,
        &token,
        "s1_environment_preferences_update",
        json!({"defaultThreadEnvMode":"cloud"}),
    )
    .await;
    assert!(unknown.to_string().contains("cloud"), "{unknown}");
    assert_eq!(
        h.engine.settings().worktree_launch.mode,
        Some(s1_protocol::settings::ThreadEnvMode::Worktree)
    );
}

#[tokio::test]
async fn review_guide_tools_report_each_pull_request_like_t3() {
    let h = harness().await;
    let token = token(&h);
    let checkout = tempfile::tempdir().unwrap();
    let root = canonicalize(checkout.path()).unwrap();
    for args in [
        vec!["init", "--initial-branch=main"],
        vec!["remote", "add", "origin", "git@github.com:acme/demo.git"],
    ] {
        let status = std::process::Command::new("git")
            .args(&args)
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(status.success());
    }
    h.engine
        .store()
        .create_project(&root.display().to_string(), "demo", None, now_ms())
        .unwrap();
    let guides = json!({"pullRequests":[
        {"url":"https://github.com/acme/demo/pull/7"},
        {"repository":"other/repo","number":3},
        {"repository":"acme/demo"}
    ]});
    let idle = call(&h, &token, "write_pull_request_guides", guides.clone()).await;
    assert_eq!(idle["code"], "parent_not_active", "{idle}");
    make_live(&h, &h.thread);
    let written = call(&h, &token, "write_pull_request_guides", guides).await;
    assert_eq!(
        written["guides"][0],
        json!({"host":"github.com","repository":"acme/demo","number":7,"url":"https://github.com/acme/demo/pull/7","outcome":"failed","detail":"Review guides are off. Turn them on in Settings → Source control."}),
        "{written}"
    );
    assert_eq!(
        written["guides"][1],
        json!({"host":"github.com","repository":"other/repo","number":3,"url":"https://github.com/other/repo/pull/3","outcome":"failed","detail":"No project in this environment is a checkout of other/repo, so its pull requests cannot be read here. Add one with s1_project_create."})
    );
    assert_eq!(
        written["guides"][2],
        json!({"host":"","repository":"acme/demo","number":0,"url":"","outcome":"failed","detail":"Pass a pull request URL or its repository and number."})
    );
    let too_many: Vec<Value> = (1..=21)
        .map(|number| json!({"repository":"acme/demo","number":number}))
        .collect();
    let refused = call(
        &h,
        &token,
        "write_pull_request_guides",
        json!({"pullRequests":too_many}),
    )
    .await;
    assert!(refused.to_string().contains("pullRequests"), "{refused}");

    let unknown = call(
        &h,
        &token,
        "read_pull_request_guide",
        json!({"repository":"other/repo","number":3}),
    )
    .await;
    assert_eq!(
        unknown["message"],
        "No project in this environment is a checkout of other/repo, so its pull requests cannot be read here. Add one with s1_project_create.",
        "{unknown}"
    );
    let unresolved = call(&h, &token, "read_pull_request_guide", json!({})).await;
    assert_eq!(
        unresolved["message"], "Pass a pull request URL or its repository and number.",
        "{unresolved}"
    );
}

struct SecretHarness {
    h: Harness,
    token: String,
    data: tempfile::TempDir,
}

async fn secret_harness() -> SecretHarness {
    let data = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&data.path().join("db").join("s1.db")).unwrap());
    let engine = Engine::new(store.clone(), common::fake_launcher(Duration::ZERO), "test");
    engine.refresh_agents().await;
    engine.set_paths(DaemonPaths {
        home: data.path().join("home"),
        ..Default::default()
    });
    let endpoint = engine.start_mcp().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = store
        .create_project(&dir.path().display().to_string(), "repo", None, now_ms())
        .unwrap();
    let thread = store
        .create_thread(
            NewThread {
                project_id: project.project_id,
                parent_thread_id: None,
                title: "Secrets".into(),
                agent_id: "fake".into(),
                model_id: Some("steer".into()),
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap();
    let h = Harness {
        engine,
        endpoint,
        thread,
        _dir: dir,
    };
    start_parent_turn(&h).await;
    let token = token(&h);
    SecretHarness { h, token, data }
}

impl SecretHarness {
    fn call(&self, name: &'static str, arguments: Value) -> tokio::task::JoinHandle<Value> {
        let endpoint = self.h.endpoint.clone();
        let token = self.token.clone();
        tokio::spawn(async move {
            let (status, body) = post(
                &endpoint,
                Some(&token),
                &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } }),
            )
            .await;
            assert_eq!(status, 200, "{body}");
            tool_output(&json_body(&body)["result"])
        })
    }

    fn card(&self, status: ItemStatus) -> Option<Item> {
        self.h
            .engine
            .store()
            .timeline(&self.h.thread.thread_id)
            .unwrap()
            .into_iter()
            .filter(|item| matches!(item.body, ItemBody::SecretRequest { .. }))
            .find(|item| item.status == status)
    }

    async fn pending_card(
        &self,
        frames: &mut broadcast::Receiver<s1_protocol::rpc::EventFrame>,
    ) -> Item {
        until_published(frames, || self.card(ItemStatus::Pending).is_some()).await;
        self.card(ItemStatus::Pending).unwrap()
    }

    async fn answer(&self, card: &Item, answer: Value) -> Result<(), s1_protocol::RpcError> {
        self.h
            .engine
            .answer_secret(
                serde_json::from_value(json!({
                    "thread_id": self.h.thread.thread_id,
                    "item_id": card.item_id,
                    "answer": answer,
                }))
                .unwrap(),
            )
            .await
    }

    fn stored_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for entry in std::fs::read_dir(self.data.path().join("db")).unwrap() {
            bytes.extend(std::fs::read(entry.unwrap().path()).unwrap());
        }
        bytes
    }
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[tokio::test]
async fn send_to_user_shows_markdown_verbatim_as_an_agent_message_like_t3() {
    let s = secret_harness().await;
    let message = "## Draft\n\n```rust\nfn main() {}\n```";
    let sent = s
        .call("send_to_user", json!({ "message": message }))
        .await
        .unwrap();
    assert_eq!(
        sent,
        json!({ "sentMessage": message, "message": "Shown to the user. Don't repeat it." })
    );
    let shown =
        s.h.engine
            .store()
            .timeline(&s.h.thread.thread_id)
            .unwrap()
            .into_iter()
            .filter(|item| item.status == ItemStatus::Completed)
            .any(|item| matches!(&item.body, ItemBody::SentMessage { text } if text == message));
    assert!(shown);

    let empty = s
        .call("send_to_user", json!({ "message": "" }))
        .await
        .unwrap();
    assert_eq!(empty["code"], "invalid_request");
    let long = s
        .call("send_to_user", json!({ "message": "é".repeat(4_001) }))
        .await
        .unwrap();
    assert_eq!(long["code"], "invalid_request");
    let tools = rpc(&s.h, &s.token, "tools/list", json!({})).await;
    let listed: Vec<&Value> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|tool| tool["name"] == "send_to_user" || tool["name"] == "request_secret")
        .collect();
    assert_eq!(listed.len(), 2);
    for tool in listed {
        assert_eq!(tool["_meta"]["anthropic/alwaysLoad"], true);
    }
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

impl SecretHarness {
    fn render_item(&self) -> Option<Item> {
        self.h
            .engine
            .store()
            .timeline(&self.h.thread.thread_id)
            .unwrap()
            .into_iter()
            .find(|item| matches!(item.body, ItemBody::HtmlRender { .. }))
    }

    fn read_render(&self, attachment_id: &str) -> Result<String, s1_protocol::RpcError> {
        let mut html = String::new();
        let mut offset = 0;
        loop {
            let content = self
                .h
                .engine
                .read_html_render(&s1_protocol::ops::HtmlRenderParams {
                    thread_id: self.h.thread.thread_id.clone(),
                    attachment_id: attachment_id.to_owned(),
                    offset,
                })?;
            html.push_str(&content.html);
            match content.next_offset {
                Some(next) => offset = next,
                None => return Ok(html),
            }
        }
    }

    fn set_mode(&self, mode: PermissionMode) {
        let patch = serde_json::from_value(json!({
            "thread_id": self.h.thread.thread_id,
            "permission_mode": mode,
        }))
        .unwrap();
        self.h
            .engine
            .store()
            .update_thread(&patch, None, now_ms())
            .unwrap();
    }
}

#[tokio::test]
async fn html_render_stores_the_page_and_shows_it_in_the_turn_like_t3() {
    let s = secret_harness().await;
    let image = s.data.path().join("chart.png");
    std::fs::write(&image, PNG).unwrap();
    let html = format!(
        "<!doctype html><h1>Report</h1><img alt=\"{0}\" src=\"{0}\">",
        image.display()
    );
    let rendered = s
        .call(
            "html_render",
            json!({ "html": html, "title": "  Weekly report ", "height": 5000 }),
        )
        .await
        .unwrap();
    let reference = &rendered["htmlRender"];
    let attachment_id = reference["attachmentId"].as_str().unwrap().to_owned();
    assert_eq!(reference["title"], "Weekly report");
    assert_eq!(reference["height"], 2000);
    assert_eq!(
        rendered["message"],
        "Shown to the reader above your reply. Don't mention or describe the page; reply with only what it doesn't already say."
    );
    assert!(attachment_id.ends_with("-html"), "{attachment_id}");
    let item = s.render_item().unwrap();
    assert_eq!(item.status, ItemStatus::Completed);
    assert_eq!(
        item.body,
        ItemBody::HtmlRender {
            attachment_id: attachment_id.clone(),
            title: "Weekly report".into(),
            height: 2000,
        }
    );
    let stored = s.read_render(&attachment_id).unwrap();
    assert!(stored.contains("<h1>Report</h1>"));
    assert!(stored.contains(&format!("alt=\"{}\"", image.display())));
    assert!(stored.contains("src=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==\""));
    assert!(
        s.read_render("pending-00000000-0000-0000-0000-000000000000-html")
            .is_err()
    );

    let page = s.data.path().join("page.html");
    std::fs::write(&page, "<!doctype html><p>From a file</p>").unwrap();
    let from_file = s
        .call(
            "html_render",
            json!({ "path": page.display().to_string(), "title": "File", "height": 10 }),
        )
        .await
        .unwrap();
    assert_eq!(from_file["htmlRender"]["height"], 80);
    let id = from_file["htmlRender"]["attachmentId"].as_str().unwrap();
    assert_eq!(
        s.read_render(id).unwrap(),
        "<!doctype html><p>From a file</p>"
    );

    let listed = rpc(&s.h, &s.token, "tools/list", json!({})).await;
    let tool = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "html_render")
        .cloned()
        .unwrap();
    let description = tool["description"].as_str().unwrap();
    assert!(description.contains("Frame fits height to 20000px."));
    assert!(!description.contains("html_preview"));
    assert!(!description.contains("mobile"));
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
}

#[tokio::test]
async fn html_render_rejects_pages_it_cannot_show_like_t3() {
    let s = secret_harness().await;
    let call = |args: Value| s.call("html_render", args);
    let both =
        call(json!({ "html": "<p>x</p>", "path": "/tmp/x.html", "title": "x", "height": 100 }))
            .await
            .unwrap();
    assert_eq!(both["code"], "invalid_request");
    assert_eq!(both["message"], "Pass exactly one of html or path.");
    let neither = call(json!({ "title": "x", "height": 100 })).await.unwrap();
    assert_eq!(neither["message"], "Pass exactly one of html or path.");
    let untitled = call(json!({ "html": "<p>x</p>", "title": "", "height": 100 }))
        .await
        .unwrap();
    assert_eq!(untitled["code"], "invalid_request");
    let tall = call(
        json!({ "html": "<style>main{min-height:100vh}</style>", "title": "x", "height": 100 }),
    )
    .await
    .unwrap();
    assert_eq!(tall["code"], "invalid_request");
    assert!(
        tall["message"]
            .as_str()
            .unwrap()
            .starts_with("The page uses a viewport height unit (100vh).")
    );
    let missing = s.data.path().join("missing.png");
    let absent = call(json!({
        "html": format!("<img src=\"{}\">", missing.display()),
        "title": "x",
        "height": 100,
    }))
    .await
    .unwrap();
    assert_eq!(absent["code"], "invalid_request");
    assert_eq!(
        absent["message"],
        format!(
            "These local images could not be read: {}. Use absolute paths to existing image files, or remove them.",
            missing.display()
        )
    );
    let secret = s.data.path().join("key.png");
    std::fs::write(&secret, "SECRET=1").unwrap();
    let disguised = call(json!({
        "html": format!("<img src=\"{}\">", secret.display()),
        "title": "x",
        "height": 100,
    }))
    .await
    .unwrap();
    assert_eq!(disguised["code"], "invalid_request");
    let text = s.data.path().join("notes.txt");
    std::fs::write(&text, "<!doctype html>").unwrap();
    let not_html = call(json!({ "path": text.display().to_string(), "title": "x", "height": 100 }))
        .await
        .unwrap();
    assert_eq!(not_html["code"], "invalid_request");
    assert!(s.render_item().is_none());

    s.set_mode(PermissionMode::Auto);
    let by_path = call(json!({ "path": "/tmp/page.html", "title": "x", "height": 100 }))
        .await
        .unwrap();
    assert_eq!(by_path["code"], "capability_denied");
    assert_eq!(
        by_path["message"],
        "Pass html instead of path: only full-access threads may pass a path."
    );
    let image = s.data.path().join("chart.png");
    std::fs::write(&image, PNG).unwrap();
    let local = call(json!({
        "html": format!("<img src=\"{}\">", image.display()),
        "title": "x",
        "height": 100,
    }))
    .await
    .unwrap();
    assert_eq!(local["code"], "capability_denied");
    let inline = call(json!({ "html": "<p>Fine</p>", "title": "x", "height": 100 }))
        .await
        .unwrap();
    assert!(inline["htmlRender"]["attachmentId"].is_string(), "{inline}");
}

#[tokio::test]
async fn request_secret_saves_fields_to_owner_only_files_and_never_records_the_values() {
    let s = secret_harness().await;
    let mut frames = s.h.engine.hub().subscribe_thread(&s.h.thread.thread_id);
    let mut env = s.h.engine.hub().subscribe_env();
    let args = json!({
        "label": "Staging login",
        "reason": "Sign in to staging for the checkout test.",
        "url": "https://staging.example.com/sign-in",
        "fields": [
            { "name": "email", "label": "Email", "secret": false },
            { "name": "password", "label": "Password" },
            { "name": "otp", "label": "One-time code", "optional": true }
        ],
        "clientRequestId": "staging-login"
    });
    let call = s.call("request_secret", args.clone());
    let card = s.pending_card(&mut frames).await;
    let ItemBody::SecretRequest {
        label,
        url,
        delivery,
        fields,
        secret_status,
        ..
    } = &card.body
    else {
        unreachable!();
    };
    assert_eq!(label, "Staging login");
    assert_eq!(url.as_deref(), Some("https://staging.example.com/sign-in"));
    assert_eq!(*delivery, Some(s1_protocol::item::SecretDelivery::File));
    assert_eq!(fields.as_ref().unwrap()[0].secret, Some(false));
    assert_eq!(*secret_status, s1_protocol::item::SecretStatus::Pending);
    assert_eq!(
        s.h.engine
            .store()
            .thread(&s.h.thread.thread_id)
            .unwrap()
            .status,
        s1_protocol::model::ThreadStatus::WaitingApproval
    );

    let mismatch = s
        .answer(
            &card,
            json!({ "type": "save", "values": { "email": "qa@example.com" } }),
        )
        .await
        .unwrap_err();
    assert_eq!(mismatch.code, s1_protocol::ErrorCode::InvalidParams);
    const PASSWORD: &str = "correct-horse-battery-staple-91";
    s.answer(
        &card,
        json!({ "type": "save", "values": { "email": "qa@example.com", "password": PASSWORD } }),
    )
    .await
    .unwrap();
    let again = s
        .answer(&card, json!({ "type": "decline" }))
        .await
        .unwrap_err();
    assert_eq!(again.code, s1_protocol::ErrorCode::AlreadyResolved);

    let result = call.await.unwrap();
    assert_eq!(result["status"], "saved", "{result}");
    let files = result["files"].as_object().unwrap();
    assert_eq!(files.keys().collect::<Vec<_>>(), ["email", "password"]);
    let password = std::path::PathBuf::from(files["password"].as_str().unwrap());
    assert_eq!(std::fs::read_to_string(&password).unwrap(), PASSWORD);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&password).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let saved = s.card(ItemStatus::Completed).unwrap();
    assert!(matches!(
        saved.body,
        ItemBody::SecretRequest {
            secret_status: s1_protocol::item::SecretStatus::Saved,
            ..
        }
    ));

    let retried = s.call("request_secret", args).await.unwrap();
    assert_eq!(retried, result);

    let mut published = Vec::new();
    while let Ok(frame) = frames.try_recv() {
        published.push(serde_json::to_string(&frame).unwrap());
    }
    while let Ok(frame) = env.try_recv() {
        published.push(serde_json::to_string(&frame).unwrap());
    }
    assert!(!published.is_empty());
    for frame in &published {
        assert!(!frame.contains(PASSWORD), "{frame}");
        assert!(!frame.contains("qa@example.com"), "{frame}");
    }
    let stored = s.stored_bytes();
    assert!(contains(&stored, "Staging login"));
    assert!(!contains(&stored, PASSWORD));
    assert!(!contains(&stored, "qa@example.com"));
}

#[tokio::test]
async fn request_secret_returns_a_one_use_ref_or_the_users_decline_like_t3() {
    let s = secret_harness().await;
    let mut frames = s.h.engine.hub().subscribe_thread(&s.h.thread.thread_id);
    let call = s.call(
        "request_secret",
        json!({ "label": "GITHUB_TOKEN", "reason": "Push the release tag." }),
    );
    let card = s.pending_card(&mut frames).await;
    assert!(matches!(
        card.body,
        ItemBody::SecretRequest {
            delivery: None,
            fields: None,
            ..
        }
    ));
    s.answer(
        &card,
        json!({ "type": "save", "secret": "ghp_example_value" }),
    )
    .await
    .unwrap();
    let saved = call.await.unwrap();
    assert_eq!(saved["status"], "saved");
    let reference = saved["secretRef"].as_str().unwrap();
    assert!(reference.starts_with("secret-ref:"));
    assert_eq!(reference.len(), "secret-ref:".len() + 32);
    assert!(!saved.to_string().contains("ghp_example_value"));

    let call = s.call(
        "request_secret",
        json!({ "label": "Deploy key", "reason": "For the deploy.", "delivery": "file" }),
    );
    until_published(&mut frames, || {
        s.card(ItemStatus::Pending)
            .is_some_and(|item| item.item_id != card.item_id)
    })
    .await;
    let second = s.card(ItemStatus::Pending).unwrap();
    s.answer(&second, json!({ "type": "decline" }))
        .await
        .unwrap();
    assert_eq!(
        call.await.unwrap(),
        json!({
            "status": "declined",
            "note": "The user declined. Don't ask for it in chat or another way; say what's blocked and go on without it."
        })
    );
}

#[tokio::test]
async fn a_steer_or_a_stop_closes_the_secret_card_as_cancelled() {
    let s = secret_harness().await;
    let thread = s.h.thread.thread_id.clone();
    let mut frames = s.h.engine.hub().subscribe_thread(&thread);
    let call = s.call(
        "request_secret",
        json!({ "label": "PIN", "reason": "Pair the phone." }),
    );
    let card = s.pending_card(&mut frames).await;
    let active =
        s.h.engine
            .store()
            .runs(&thread)
            .unwrap()
            .pop()
            .unwrap()
            .turn_id;
    let s1_daemon::store::Enqueued::New(queued, _) =
        s.h.engine
            .store()
            .enqueue_message(
                &thread,
                &s1_protocol::ids::ClientMsgId::from_raw("steer"),
                "Use the other phone",
                now_ms(),
            )
            .unwrap()
    else {
        unreachable!();
    };
    s.h.engine.steer_queued(&thread, &queued.turn_id, &active);
    let cancelled = call.await.unwrap();
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(
        cancelled["note"],
        "The card closed with the run. Ask again with a new clientRequestId only if the secret is still needed."
    );
    let closed = s.card(ItemStatus::Cancelled).unwrap();
    assert_eq!(closed.item_id, card.item_id);
    let late = s
        .answer(&card, json!({ "type": "decline" }))
        .await
        .unwrap_err();
    assert_eq!(late.code, s1_protocol::ErrorCode::AgentStopped);
    until_run_ended(&s.h, &thread).await;

    start_parent_turn_as(&s.h, "second").await;
    let call = s.call(
        "request_secret",
        json!({ "label": "Sudo password", "reason": "Install the driver.", "delivery": "file" }),
    );
    until_published(&mut frames, || s.card(ItemStatus::Pending).is_some()).await;
    s.h.engine.interrupt(&thread);
    assert_eq!(call.await.unwrap()["status"], "cancelled");
    assert!(s.card(ItemStatus::Pending).is_none());
}

#[tokio::test]
async fn an_unanswered_secret_card_times_out_and_closes() {
    let s = secret_harness().await;
    let mut frames = s.h.engine.hub().subscribe_thread(&s.h.thread.thread_id);
    let call = s.call(
        "request_secret",
        json!({ "label": "API key", "reason": "Call the API.", "timeoutMs": 1000 }),
    );
    let card = s.pending_card(&mut frames).await;
    assert_eq!(
        call.await.unwrap(),
        json!({
            "status": "timed_out",
            "note": "No answer in time. Don't ask in chat; ask again with a new clientRequestId only if it is still needed."
        })
    );
    let closed = s.card(ItemStatus::Cancelled).unwrap();
    assert_eq!(closed.item_id, card.item_id);
}

#[tokio::test]
async fn a_pasted_secret_goes_straight_to_a_file_and_bad_requests_are_refused() {
    let s = secret_harness().await;
    let pasted = s
        .call(
            "request_secret",
            json!({ "label": "Token", "reason": "From chat.", "value": " spaced token ", "clientRequestId": "p" }),
        )
        .await
        .unwrap();
    let file = pasted["file"].as_str().unwrap();
    assert_eq!(std::fs::read_to_string(file).unwrap(), " spaced token ");
    let again = s
        .call(
            "request_secret",
            json!({ "label": "Token", "reason": "From chat.", "value": "other", "clientRequestId": "p" }),
        )
        .await
        .unwrap();
    assert_eq!(again["file"], file);
    assert!(s.card(ItemStatus::Pending).is_none());

    for (args, message) in [
        (
            json!({ "label": "T", "reason": "R", "value": "v", "delivery": "secretRef" }),
            "A pasted `value` is saved as a file. Leave out `delivery: \"secretRef\"`.",
        ),
        (
            json!({ "label": "T", "reason": "R", "delivery": "secretRef", "fields": [{ "name": "a", "label": "A" }] }),
            "`fields` values are saved as files. Leave out `value` and `delivery: \"secretRef\"`.",
        ),
        (
            json!({ "label": "T", "reason": "R", "fields": [{ "name": "a", "label": "A" }, { "name": "a", "label": "B" }] }),
            "Field names must be unique.",
        ),
        (
            json!({ "label": "T", "reason": "R", "url": "javascript:alert(1)" }),
            "url must be an http(s) URL.",
        ),
    ] {
        let refused = s.call("request_secret", args).await.unwrap();
        assert_eq!(refused["code"], "invalid_request");
        assert_eq!(refused["message"], message);
    }
}
struct Exposed<'a> {
    h: &'a Harness,
    token: String,
    header: &'static str,
}

impl Exposed<'_> {
    async fn raw(&self, method: &str, params: Value) -> (u16, String) {
        post_with(
            &self.h.endpoint,
            Some(&self.token),
            self.header,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
        )
        .await
    }

    async fn messages(&self, method: &str, params: Value) -> Vec<Value> {
        let (status, body) = self.raw(method, params).await;
        assert_eq!(status, 200, "{body}");
        let frames: Vec<Value> = body
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter(|data| !data.trim().is_empty())
            .map(|data| serde_json::from_str(data.trim()).unwrap())
            .collect();
        if frames.is_empty() {
            vec![json_body(&body)]
        } else {
            frames
        }
    }

    async fn call(&self, name: &str, arguments: Value) -> Value {
        let messages = self
            .messages(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )
            .await;
        messages
            .into_iter()
            .find(|message| message["id"] == 1)
            .unwrap()
    }

    async fn listed(&self) -> Vec<String> {
        let list = self.messages("tools/list", json!({})).await;
        list[0]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

fn exposed<'a>(h: &'a Harness, header: &'static str) -> Exposed<'a> {
    Exposed {
        h,
        token: token(h),
        header,
    }
}

fn found(result: &Value) -> Vec<&str> {
    result["result"]["structuredContent"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect()
}

const CORE: [&str; 4] = [
    "orchestrator_capabilities",
    "delegate_task",
    "task_status",
    "tool_search",
];

#[tokio::test]
async fn sessions_without_an_exposure_header_list_everything_but_tool_search_and_tool_call() {
    let h = harness().await;
    let listed = exposed(&h, "").listed().await;
    assert!(listed.contains(&"s1_thread_read".to_owned()));
    assert!(!listed.contains(&"tool_search".to_owned()));
    assert!(!listed.contains(&"tool_call".to_owned()));
    let unknown = exposed(&h, "s1code-tool-exposure: proxy\r\n")
        .raw("tools/list", json!({}))
        .await;
    assert!(
        unknown
            .1
            .contains("Unknown s1code-tool-exposure value: proxy"),
        "{unknown:?}"
    );
}

#[tokio::test]
async fn deferred_exposure_lists_core_tools_and_loads_what_a_search_finds() {
    let h = harness().await;
    let session = exposed(&h, "s1code-tool-exposure: deferred\r\n");
    assert_eq!(session.listed().await, CORE);

    let messages = session
        .messages(
            "tools/call",
            json!({ "name": "tool_search", "arguments": { "query": "worktree status" } }),
        )
        .await;
    assert_eq!(messages[0]["method"], "notifications/tools/list_changed");
    let result = messages.iter().find(|message| message["id"] == 1).unwrap();
    let names = found(result);
    assert_eq!(names[0], "s1_worktree_status");
    assert!(names.contains(&"s1_worktree_list"));
    let first = &result["result"]["structuredContent"]["tools"][0];
    assert!(first["description"].as_str().unwrap().len() > 10);
    assert!(first.get("inputSchema").is_none());

    let listed = session.listed().await;
    assert!(listed.contains(&"s1_worktree_status".to_owned()));
    assert!(!listed.contains(&"s1_thread_send".to_owned()));
    assert!(!listed.contains(&"tool_call".to_owned()));

    let unlisted = session.call("s1_thread_list", json!({})).await;
    assert_eq!(
        unlisted["result"]["structuredContent"]["threads"][0]["threadId"],
        h.thread.thread_id.as_str()
    );

    let none = session
        .messages(
            "tools/call",
            json!({ "name": "tool_search", "arguments": { "query": "zzzz" } }),
        )
        .await;
    assert_eq!(none.len(), 1);
    assert_eq!(found(&none[0]), Vec::<&str>::new());

    assert_eq!(
        exposed(&h, "s1code-tool-exposure: deferred\r\n")
            .listed()
            .await,
        CORE
    );
}

#[tokio::test]
async fn tool_search_ranks_exact_names_then_name_matches_then_descriptions() {
    let h = harness().await;
    let session = exposed(&h, "s1code-tool-exposure: deferred\r\n");
    let result = session
        .call("tool_search", json!({ "query": "task_status cancel" }))
        .await;
    let names = found(&result);
    assert_eq!(&names[..2], ["task_status", "task_cancel"]);
    assert!(names.len() <= 10);
    let many = session.call("tool_search", json!({ "query": "s1" })).await;
    assert_eq!(found(&many).len(), 10);
    assert!(found(&many).iter().all(|name| *name != "tool_search"));
    let long = session
        .call("tool_search", json!({ "query": "x".repeat(501) }))
        .await;
    assert_eq!(long["result"]["isError"], true);
}

#[tokio::test]
async fn deferred_proxy_keeps_a_fixed_list_and_runs_tools_through_tool_call() {
    let h = harness().await;
    let session = exposed(&h, "s1code-tool-exposure: deferred-proxy\r\n");
    let fixed = [
        "orchestrator_capabilities",
        "delegate_task",
        "task_status",
        "tool_search",
        "tool_call",
    ];
    assert_eq!(session.listed().await, fixed);

    let messages = session
        .messages(
            "tools/call",
            json!({ "name": "tool_search", "arguments": { "query": "s1_thread_list" } }),
        )
        .await;
    assert_eq!(messages.len(), 1);
    let first = &messages[0]["result"]["structuredContent"]["tools"][0];
    assert_eq!(first["name"], "s1_thread_list");
    assert_eq!(first["inputSchema"]["type"], "object");
    assert_eq!(session.listed().await, fixed);

    let listed = session
        .call(
            "tool_call",
            json!({ "name": "s1_thread_list", "arguments": {} }),
        )
        .await;
    assert_eq!(
        listed["result"]["structuredContent"]["threads"][0]["threadId"],
        h.thread.thread_id.as_str()
    );
    let core = session
        .call(
            "tool_call",
            json!({ "name": "task_status", "arguments": { "taskId": "missing" } }),
        )
        .await;
    assert_eq!(core["result"]["isError"], true);

    let bad = session
        .call(
            "tool_call",
            json!({ "name": "task_status", "arguments": { "verbose": true } }),
        )
        .await;
    let text = bad["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("\nExpected inputSchema: {"), "{text}");

    for (arguments, message) in [
        (
            json!({ "name": "tool_call" }),
            "Cannot invoke 'tool_call' via tool_call.",
        ),
        (
            json!({ "name": "tool_search" }),
            "Cannot invoke 'tool_search' via tool_call.",
        ),
        (json!({ "name": " " }), "name is required."),
        (
            json!({ "name": "s1_thread_list", "arguments": [] }),
            "arguments must be a JSON object.",
        ),
    ] {
        let refused = session.call("tool_call", arguments).await;
        assert_eq!(refused["error"]["message"], message);
    }
}

#[tokio::test]
async fn invisible_tools_stay_unreachable_through_tool_search_and_tool_call() {
    let h = harness().await;
    for header in [
        "s1code-tool-exposure: deferred\r\n",
        "s1code-tool-exposure: deferred-proxy\r\n",
    ] {
        let session = exposed(&h, header);
        for (query, hidden) in [
            ("s1_background_wait background", "s1_background_wait"),
            ("pull_request_merge merge", "pull_request_merge"),
            ("s1_environment_links environment", "s1_environment_links"),
        ] {
            let result = session.call("tool_search", json!({ "query": query })).await;
            assert!(!found(&result).contains(&hidden), "{query} found {hidden}");
            let called = session
                .call("tool_call", json!({ "name": hidden, "arguments": {} }))
                .await;
            assert_eq!(
                called["error"]["message"],
                format!("Unknown tool: {hidden}")
            );
        }
        assert!(
            !session
                .listed()
                .await
                .contains(&"s1_background_wait".to_owned())
        );
    }
}

#[tokio::test]
async fn proxy_search_results_fit_the_response_budget() {
    let h = harness().await;
    let session = exposed(&h, "s1code-tool-exposure: deferred-proxy\r\n");
    let query = "s1_thread_launch create_threads delegate_task s1_thread_send s1_thread_configure s1_queue s1_project_update s1_thread_update s1_thread_transfer s1_project_create";
    let result = session.call("tool_search", json!({ "query": query })).await;
    let payload = &result["result"]["structuredContent"];
    assert!(
        payload.to_string().len() <= 8_000,
        "{}",
        payload.to_string().len()
    );
    let tools = payload["tools"].as_array().unwrap();
    assert!(!tools.is_empty() && tools.len() < 10, "{}", tools.len());
    assert!(tools[0].get("inputSchema").is_some());
}

#[tokio::test]
async fn a_sign_in_wait_needs_the_user_after_the_turn_until_the_run_stops() {
    let h = paced_harness(Duration::ZERO, PermissionMode::ApprovalRequired).await;
    let id = h.thread.thread_id.clone();
    h.engine
        .update_thread(&s1_protocol::ops::ThreadUpdateParams {
            model_id: Some("background-login".into()),
            ..s1_protocol::ops::ThreadUpdateParams::new(id.clone())
        })
        .await
        .unwrap();
    start_parent_turn(&h).await;
    until_run_ended(&h, &id).await;
    let store = h.engine.store().clone();
    let needing = |summary: &ThreadSummary| -> Vec<String> {
        summary
            .background
            .iter()
            .filter(|work| work.needs_user_action && work.awaited)
            .map(|work| work.label.clone().unwrap_or_default())
            .collect()
    };
    assert_eq!(needing(&store.thread(&id).unwrap()), ["GitHub sign-in"]);
    let snapshot = h.engine.env_snapshot(1).await.unwrap();
    let restored = snapshot.threads.iter().find(|t| t.thread_id == id).unwrap();
    assert_eq!(needing(restored), ["GitHub sign-in"]);

    let mut events = h.engine.hub().subscribe_env();
    h.engine.stop_run(&id).unwrap();
    until_published(&mut events, || {
        store.thread(&id).unwrap().background.is_empty()
    })
    .await;
}

#[path = "mcp/links.rs"]
mod links;
