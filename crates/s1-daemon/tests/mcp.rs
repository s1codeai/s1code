mod common;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use s1_daemon::engine::Engine;
use s1_daemon::mcp::Capability;
use s1_daemon::store::{NewThread, Store};
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::permission::PermissionMode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Harness {
    engine: Arc<Engine>,
    endpoint: String,
    thread: ThreadSummary,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store.clone(), common::fake_launcher(Duration::ZERO), "test");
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
                permission_mode: PermissionMode::FullAccess,
                orchestration_enabled: false,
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
    let url = endpoint.strip_prefix("http://").unwrap();
    let (authority, path) = url.split_once('/').unwrap();
    let mut stream = TcpStream::connect(authority).await.unwrap();
    let body = body.to_string();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "POST /{path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-06-18\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
        format!("<s1-thread://v1/{}>", h.thread.thread_id)
    );

    let remote = rpc(
        &h,
        &token,
        "tools/call",
        json!({ "name": "s1_thread_read", "arguments": { "threadId": h.thread.thread_id, "environmentId": "vps" } }),
    )
    .await;
    assert_eq!(remote["result"]["isError"], true);
    assert_eq!(
        remote["result"]["structuredContent"]["code"],
        "invalid_request"
    );
}
