use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use s1_opencode::http::Client;
use s1_opencode::probe::fetch_models;
use s1_opencode::server::ManagedServer;
use s1_opencode::{OpencodeProvider, session};
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::InteractionMode;
use s1_provider::{
    DriverCommand, DriverEvent, Env, Instruction, LaunchCommand, McpServerConfig, Provider,
    SessionConfig, TurnOptions,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

type BoxBody = http_body_util::combinators::BoxBody<Bytes, std::convert::Infallible>;

fn full_json(status: StatusCode, body: Value) -> Response<BoxBody> {
    let bytes = Bytes::from(serde_json::to_vec(&body).unwrap());
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Full::new(bytes).boxed())
        .unwrap()
}

fn base_config() -> SessionConfig {
    SessionConfig {
        thread_key: "oc-1".into(),
        cwd: PathBuf::from("/tmp"),
        env: Env::new(),
        program: "opencode".into(),
        args: vec![],
        mode: PermissionMode::ApprovalRequired,
        resume: None,
        resume_at: None,
        model: None,
        effort: None,
        service_tier: None,
        title: Some("Check".into()),
        client_name: "s1code".into(),
        client_version: "0.1.0".into(),
        mcp: Some(McpServerConfig {
            name: "s1code".into(),
            direct_name: "s1code-direct".into(),
            url: "http://127.0.0.1:9999/mcp".into(),
            authorization: "Bearer tok".into(),
            direct_tools: vec![],
            timeout: Duration::from_secs(60),
        }),
        instructions: vec![Instruction {
            key: "s1code_orchestration_01".into(),
            text: "Follow rules.".into(),
        }],
        interaction_mode: InteractionMode::Default,
    }
}

#[tokio::test]
async fn drives_session_mcp_instructions_sse_tools_approvals_and_interrupt() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::<(String, String, Value)>::new()));
    let (sse_tx, sse_rx) = mpsc::unbounded_channel::<Option<Bytes>>();
    let (reconnected_tx, reconnected_rx) = mpsc::unbounded_channel();
    let sse_rx = Arc::new(tokio::sync::Mutex::new(std::collections::VecDeque::from([
        sse_rx,
        reconnected_rx,
    ])));

    let seen_srv = seen.clone();
    let sse_tx_srv = sse_tx.clone();
    let sse_rx_srv = sse_rx.clone();

    let server_task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let seen_c = seen_srv.clone();
            let sse_tx_c = sse_tx_srv.clone();
            let sse_rx_c = sse_rx_srv.clone();
            let reconnected_tx = reconnected_tx.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    let seen_c = seen_c.clone();
                    let sse_tx_c = sse_tx_c.clone();
                    let sse_rx_c = sse_rx_c.clone();
                    let reconnected_tx = reconnected_tx.clone();
                    async move {
                        let method = req.method().as_str().to_owned();
                        let path = req.uri().path().to_owned();
                        let query = req.uri().query().map(str::to_owned);
                        if method == "GET" && path == "/api/event" {
                            let rx = sse_rx_c.lock().await.pop_front();
                            let stream = futures_sse(rx);
                            let body = StreamBody::new(stream).boxed();
                            return Ok::<_, std::convert::Infallible>(
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .header("content-type", "text/event-stream")
                                    .body(body)
                                    .unwrap(),
                            );
                        }
                        let raw = req.into_body().collect().await.unwrap().to_bytes();
                        let body: Value = if raw.is_empty() {
                            Value::Null
                        } else {
                            serde_json::from_slice(&raw).unwrap_or(Value::Null)
                        };
                        seen_c
                            .lock()
                            .unwrap()
                            .push((method.clone(), path.clone(), body.clone()));
                        if method == "PUT" && path.starts_with("/api/experimental/mcp/s1code-") {
                            assert_eq!(query.as_deref(), Some("location%5Bdirectory%5D=%2Ftmp"));
                        }
                        let resp = match (method.as_str(), path.as_str()) {
                            ("GET", "/api/session/missing") => {
                                full_json(StatusCode::NOT_FOUND, json!({"error": "missing"}))
                            }
                            ("GET", "/api/agent") => full_json(
                                StatusCode::OK,
                                json!({
                                    "data": [{"id": "plan", "permissions": [
                                        {"action":"edit","effect":"allow","resource":".opencode/plans/*"}
                                    ]}]
                                }),
                            ),
                            ("GET", "/api/session/active") => {
                                full_json(StatusCode::OK, json!({"data": {}}))
                            }
                            ("GET", "/api/session/sess-oc-1/message") => full_json(
                                StatusCode::OK,
                                json!({
                                    "data": [
                                        {"id":"idle", "type":"idle", "outcome":"succeeded"},
                                        {"id":"lost-reply","type":"assistant","content":[
                                            {"type":"reasoning","text":"Recovered reasoning"},
                                            {"type":"text","text":"Recovered message"}
                                        ], "model":{"id":"deepseek-v4.1-flash-free","providerID":"opencode"},
                                        "tokens":{"input":12,"output":4,"reasoning":3,"cache":{"read":1,"write":0}}},
                                        {"id":"lost-prompt","type":"user"}
                                    ]
                                }),
                            ),
                            ("GET", "/api/model") => full_json(
                                StatusCode::OK,
                                json!({
                                    "data": [{"id": "deepseek-v4.1-flash-free", "providerID": "opencode", "limit": {"context": 200000}}]
                                }),
                            ),
                            ("POST", "/api/session") => {
                                full_json(StatusCode::OK, json!({"data": {"id": "sess-oc-1"}}))
                            }
                            ("POST", "/api/session/sess-oc-1/prompt") => {
                                if body["text"] == "Run build" {
                                    push_sse(
                                        &sse_tx_c,
                                        &json!({"type": "session.reasoning.delta", "data": {"sessionID": "sess-oc-1", "assistantMessageID": "m1", "ordinal": 0, "delta": "Thinking..."}}),
                                    );
                                    push_sse(
                                        &sse_tx_c,
                                        &json!({"type": "session.created", "data": {"sessionID": "child-1", "parentID": "sess-oc-1"}}),
                                    );
                                    push_sse(
                                        &sse_tx_c,
                                        &json!({"type": "permission.asked", "data": {"id": "perm-1", "sessionID": "child-1", "action": "shell", "resources": ["cargo test"], "save": ["cargo test *"]}}),
                                    );
                                } else if body["text"] == "Replay decline" {
                                    for event in decline_replay()
                                        .take_while(|event| event["type"] != "permission.replied")
                                    {
                                        push_sse(&sse_tx_c, &event);
                                    }
                                } else if body["text"] == "Reconnect" {
                                    sse_tx_c.send(None).unwrap();
                                    return Ok(full_json(
                                        StatusCode::OK,
                                        json!({"data": {"id": "lost-prompt"}}),
                                    ));
                                } else if body["text"] == "Wait for exit" {
                                    push_sse(
                                        &reconnected_tx,
                                        &json!({
                                            "type": "session.text.delta",
                                            "data": {"sessionID":"sess-oc-1","assistantMessageID":"waiting","ordinal":0,"delta":"running"}
                                        }),
                                    );
                                } else if body["text"] == "Cancel me" {
                                    push_sse(
                                        &sse_tx_c,
                                        &json!({"type": "session.execution.started", "data": {"sessionID": "sess-oc-1"}}),
                                    );
                                }
                                full_json(StatusCode::OK, json!({"data": {"id": "in-1"}}))
                            }
                            ("POST", "/api/session/child-1/permission/perm-1/reply") => {
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "session.tool.input.started", "data": {"sessionID": "sess-oc-1", "assistantMessageID": "m1", "id": "t1", "name": "bash"}}),
                                );
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "session.tool.called", "data": {"sessionID": "sess-oc-1", "assistantMessageID": "m1", "id": "t1", "input": {"command": "cargo test"}}}),
                                );
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "session.tool.success", "data": {"sessionID": "sess-oc-1", "assistantMessageID": "m1", "id": "t1", "content": [{"text": "ok"}]}}),
                                );
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "session.text.delta", "data": {"sessionID": "sess-oc-1", "assistantMessageID": "m1", "ordinal": 1, "delta": "Build passed"}}),
                                );
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "session.step.ended", "data": {"sessionID": "sess-oc-1", "cost": 0, "tokens": {"input": 50, "output": 10, "reasoning": 2, "cache": {"read": 3, "write": 4}}}}),
                                );
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "session.execution.succeeded", "data": {"sessionID": "sess-oc-1"}}),
                                );
                                full_json(StatusCode::OK, json!({}))
                            }
                            (
                                "POST",
                                "/api/session/sess-oc-1/permission/per_2494688c5001Cn3LDGErEMXUOJ/reply",
                            ) => {
                                assert_eq!(
                                    body,
                                    json!({"decision": "reject", "message": "The user declined this request."})
                                );
                                for event in decline_replay()
                                    .skip_while(|event| event["type"] != "permission.replied")
                                {
                                    push_sse(&sse_tx_c, &event);
                                }
                                full_json(StatusCode::OK, json!({}))
                            }
                            ("POST", "/api/session/sess-oc-1/interrupt") => {
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "session.execution.interrupted", "data": {"sessionID": "sess-oc-1", "reason": "user"}}),
                                );
                                full_json(StatusCode::OK, json!({}))
                            }
                            _ => full_json(StatusCode::OK, json!({})),
                        };
                        Ok(resp)
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });

    let server =
        ManagedServer::from_existing(Client::new(port, "Basic dGVzdA==".into()), "2.4.2".into());

    let mut cfg = base_config();
    cfg.resume = Some("missing".into());
    let mut handle = session::start_with_server(server.clone(), cfg)
        .await
        .unwrap();

    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::ResumeFailed { .. })
    ));
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { native_id }) if native_id == "sess-oc-1"
    ));

    handle.send(DriverCommand::Configure(TurnOptions {
        model: Some("anthropic/claude-sonnet-4".into()),
        effort: Some("high".into()),
        service_tier: None,
    }));
    handle.send(DriverCommand::SetInteractionMode(InteractionMode::Plan));
    handle.send(DriverCommand::SetMode(PermissionMode::AutoAcceptEdits));
    handle.send(DriverCommand::prompt("Run build"));

    let mut saw_thought = false;
    let mut saw_cmd = false;
    let mut reply = String::new();
    loop {
        match receive(&mut handle).await {
            DriverEvent::Text {
                channel: DeltaChannel::Thought,
                delta,
                ..
            } if delta == "Thinking..." => saw_thought = true,
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => reply.push_str(&delta),
            DriverEvent::Approval(req) => {
                assert_eq!(req.action, ActionCode::Execute);
                assert_eq!(req.command.as_deref(), Some("cargo test"));
                handle.send(DriverCommand::Answer {
                    request_key: req.request_key,
                    decision: Decision::AllowSession,
                });
            }
            DriverEvent::Tool {
                status: ItemStatus::Completed,
                body:
                    ItemBody::ExecCommand {
                        exit_code: Some(0), ..
                    },
                ..
            } => saw_cmd = true,
            DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                usage,
                ..
            } => {
                assert_eq!(usage.input_tokens, Some(57));
                assert_eq!(usage.output_tokens, Some(12));
                break;
            }
            _ => {}
        }
    }
    assert!(saw_thought);
    assert!(saw_cmd);
    assert_eq!(reply, "Build passed");

    handle.send(DriverCommand::prompt("Replay decline"));
    let mut response = String::new();
    loop {
        match receive(&mut handle).await {
            DriverEvent::Approval(request) => {
                assert_eq!(request.command.as_deref(), Some("echo parity"));
                assert_eq!(
                    request.tool_key.as_deref(),
                    Some("call_5a41810610d44dfda1241072")
                );
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key,
                    decision: Decision::Deny,
                });
            }
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => response.push_str(&delta),
            DriverEvent::TurnEnded { stop, usage, .. } => {
                assert_eq!(stop, StopReason::EndTurn);
                assert_eq!(usage.input_tokens, Some(15797));
                assert_eq!(usage.output_tokens, Some(117));
                assert_eq!(usage.context_tokens, Some(7981));
                assert_eq!(usage.context_window, Some(200000));
                break;
            }
            _ => {}
        }
    }
    assert_eq!(response, "hello");

    handle.send(DriverCommand::prompt("Cancel me"));
    handle.send(DriverCommand::Interrupt);
    loop {
        if matches!(
            receive(&mut handle).await,
            DriverEvent::TurnEnded {
                stop: StopReason::Cancelled,
                ..
            }
        ) {
            break;
        }
    }

    handle.send(DriverCommand::prompt("Reconnect"));
    let mut recovered = false;
    loop {
        match receive(&mut handle).await {
            DriverEvent::TextDone { key, text, .. } if key == "lost-reply:text:0" => {
                assert_eq!(text.as_deref(), Some("Recovered message"));
                recovered = true;
            }
            DriverEvent::TurnEnded { stop, usage, .. } => {
                assert_eq!(stop, StopReason::EndTurn);
                assert_eq!(usage.input_tokens, Some(13));
                assert_eq!(usage.output_tokens, Some(7));
                assert!(recovered);
                break;
            }
            _ => {}
        }
    }

    let recorded = seen.lock().unwrap().clone();
    assert!(
        recorded
            .iter()
            .any(|(m, p, _)| m == "PUT" && p.starts_with("/api/experimental/mcp/s1code-"))
    );
    assert!(recorded.iter().any(|(m, p, _)| {
        m == "PUT" && p == "/api/experimental/session/sess-oc-1/instructions/entries/s1code_orchestration_01"
    }));
    assert!(recorded.iter().any(|(m, p, b)| m == "POST"
        && p == "/api/session/sess-oc-1/agent"
        && b["agent"] == "plan"));

    assert!(recorded.iter().any(|(_, path, body)| {
        path == "/api/session/child-1/permission/perm-1/reply" && body["decision"] == "once"
    }));
    assert!(recorded.iter().any(|(_, path, body)| {
        path == "/api/session/sess-oc-1"
            && body["permissions"].as_array().is_some_and(|rules| {
                rules.contains(&json!({"action":"edit","effect":"deny","resource":"*"}))
                    && rules.contains(&json!({"action":"edit","effect":"allow","resource":"*"}))
                    && rules.contains(
                        &json!({"action":"edit","effect":"allow","resource":".opencode/plans/*"}),
                    )
            })
    }));

    let grant = recorded
        .iter()
        .position(|(method, path, body)| {
            method == "PATCH"
                && path == "/api/session/child-1"
                && body["permissions"].as_array().is_some_and(|rules| {
                    rules.contains(
                        &json!({"action":"shell","resource":"cargo test *","effect":"allow"}),
                    )
                })
        })
        .unwrap();
    let approve = recorded
        .iter()
        .position(|(_, path, body)| {
            path == "/api/session/child-1/permission/perm-1/reply" && body["decision"] == "once"
        })
        .unwrap();
    assert!(grant < approve);
    let steer = recorded
        .iter()
        .position(|(m, path, body)| {
            m == "POST"
                && path == "/api/session/sess-oc-1/synthetic"
                && body["text"]
                    .as_str()
                    .is_some_and(|note| note.contains("echo parity"))
                && body["delivery"] == "steer"
                && body["resume"] == false
        })
        .unwrap();
    let reject = recorded
        .iter()
        .position(|(_, path, body)| {
            path.contains("per_2494688c5001Cn3LDGErEMXUOJ") && body["decision"] == "reject"
        })
        .unwrap();
    assert!(steer < reject);

    handle.send(DriverCommand::prompt("Wait for exit"));
    assert!(
        matches!(receive(&mut handle).await, DriverEvent::Text { delta, .. } if delta == "running")
    );
    server.shutdown().await;
    assert!(matches!(
        receive(&mut handle).await,
        DriverEvent::Exited { .. }
    ));
    server_task.abort();
}

fn decline_replay() -> impl Iterator<Item = Value> {
    include_str!("fixtures/opencode-2.4.5-decline.jsonl")
        .lines()
        .map(|line| {
            let mut event: Value = serde_json::from_str(line).unwrap();
            event["data"]["sessionID"] = json!("sess-oc-1");
            event
        })
}

async fn receive(handle: &mut s1_provider::DriverHandle) -> DriverEvent {
    tokio::time::timeout(Duration::from_secs(5), handle.events.recv())
        .await
        .unwrap()
        .unwrap()
}

fn push_sse(tx: &mpsc::UnboundedSender<Option<Bytes>>, value: &Value) {
    let line = format!("data: {}\n\n", serde_json::to_string(value).unwrap());
    let _ = tx.send(Some(Bytes::from(line)));
}

fn futures_sse(
    rx: Option<mpsc::UnboundedReceiver<Option<Bytes>>>,
) -> impl futures::Stream<Item = Result<Frame<Bytes>, std::convert::Infallible>> {
    SseStream { rx }
}

struct SseStream {
    rx: Option<mpsc::UnboundedReceiver<Option<Bytes>>>,
}

impl futures::Stream for SseStream {
    type Item = Result<Frame<Bytes>, std::convert::Infallible>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let Some(rx) = self.rx.as_mut() else {
            return std::task::Poll::Ready(None);
        };
        match rx.poll_recv(cx) {
            std::task::Poll::Ready(Some(Some(bytes))) => {
                std::task::Poll::Ready(Some(Ok(Frame::data(bytes))))
            }
            std::task::Poll::Ready(Some(None) | None) => std::task::Poll::Ready(None),
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

#[tokio::test]
async fn probe_waits_for_model_updated_when_initial_catalog_is_empty() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let calls = Arc::new(AtomicUsize::new(0));
    let (sse_tx, sse_rx) = mpsc::unbounded_channel::<Option<Bytes>>();
    let sse_rx = Arc::new(tokio::sync::Mutex::new(Some(sse_rx)));

    let calls_srv = calls.clone();
    let sse_tx_srv = sse_tx.clone();
    let sse_rx_srv = sse_rx.clone();

    let server_task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let calls_c = calls_srv.clone();
            let sse_tx_c = sse_tx_srv.clone();
            let sse_rx_c = sse_rx_srv.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    let calls_c = calls_c.clone();
                    let sse_tx_c = sse_tx_c.clone();
                    let sse_rx_c = sse_rx_c.clone();
                    async move {
                        let method = req.method().as_str().to_owned();
                        let path = req.uri().path().to_owned();
                        if method == "GET" && path == "/api/event" {
                            let rx = sse_rx_c.lock().await.take();
                            let body = StreamBody::new(futures_sse(rx)).boxed();
                            return Ok::<_, std::convert::Infallible>(
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .header("content-type", "text/event-stream")
                                    .body(body)
                                    .unwrap(),
                            );
                        }
                        if method == "GET" && path == "/api/model" {
                            let n = calls_c.fetch_add(1, Ordering::SeqCst);
                            if n == 0 {
                                push_sse(
                                    &sse_tx_c,
                                    &json!({"type": "project.updated", "data": {}}),
                                );
                                push_sse(&sse_tx_c, &json!({"type": "model.updated", "data": {}}));
                                return Ok(full_json(StatusCode::OK, json!({"data": []})));
                            }
                            return Ok(full_json(
                                StatusCode::OK,
                                json!({
                                    "data": [{
                                        "id": "kimi-k2.7-code",
                                        "providerID": "opencode",
                                        "name": "Kimi K2.7 Code",
                                        "variants": [{"id": "low"}, {"id": "high"}]
                                    }]
                                }),
                            ));
                        }
                        Ok(full_json(StatusCode::NOT_FOUND, json!({})))
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });

    let client = Client::new(port, "Basic dGVzdA==".into());
    let models = fetch_models(&client).await;
    server_task.abort();

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].model_id, "opencode/kimi-k2.7-code");
    assert_eq!(models[0].name, "Kimi K2.7 Code");
    assert_eq!(models[0].efforts, vec!["low", "high"]);
}

#[tokio::test]
#[ignore = "requires a locally installed opencode 2.x CLI"]
async fn local_opencode_passive_probe_reads_server_info() {
    let env: Env = std::env::vars().collect();
    let status = OpencodeProvider::new()
        .probe(LaunchCommand {
            program: "opencode".into(),
            args: vec![],
            env,
        })
        .await;
    assert!(status.installed);
    assert!(
        status
            .version
            .as_deref()
            .is_some_and(|v| v.starts_with("2."))
    );
    assert_eq!(status.authenticated, Some(true));
    assert!(!status.models.is_empty());
}
