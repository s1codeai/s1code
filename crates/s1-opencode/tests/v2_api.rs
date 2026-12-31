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
use s1_opencode::probe::server_status;
use s1_opencode::server::ManagedServer;
use s1_opencode::{OpencodeProvider, session};
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::InteractionMode;
use s1_provider::testing::{next, turn_ended, until, user_prompt};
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
        title: Some("Check".into()),
        mcp: Some(McpServerConfig {
            name: "s1code".into(),
            direct_name: "s1code-direct".into(),
            url: "http://127.0.0.1:9999/mcp".into(),
            authorization: "Bearer tok".into(),
            direct_tools: vec![],
            unasked_tools: vec![],
            timeout: Duration::from_secs(60),
        }),
        instructions: vec![Instruction {
            key: "s1code_orchestration_01".into(),
            text: "Follow rules.".into(),
        }],
        ..SessionConfig::new("oc-1", "/tmp", "opencode")
    }
}

async fn serve<H, F>(handler: H) -> (u16, tokio::task::JoinHandle<()>)
where
    H: Fn(Request<Incoming>) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = Response<BoxBody>> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let handler = handler.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let response = handler(request);
                    async move { Ok::<_, std::convert::Infallible>(response.await) }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    (port, task)
}

#[tokio::test]
async fn drives_session_mcp_instructions_sse_tools_approvals_and_interrupt() {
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

    let (port, server_task) = serve(move |req: Request<Incoming>| {
                    let seen_c = seen_srv.clone();
                    let sse_tx_c = sse_tx_srv.clone();
                    let sse_rx_c = sse_rx_srv.clone();
                    let reconnected_tx = reconnected_tx.clone();
                    async move {
                        let method = req.method().as_str().to_owned();
                        let path = req.uri().path().to_owned();
                        let query = req.uri().query().map(str::to_owned);
                        if method == "GET" && path == "/api/event" {
                            let rx = sse_rx_c.lock().await.pop_front();
                            let stream = futures_sse(rx);
                            let body = StreamBody::new(stream).boxed();
                            return Response::builder()
                                    .status(StatusCode::OK)
                                    .header("content-type", "text/event-stream")
                                    .body(body)
                                    .unwrap();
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
                        match (method.as_str(), path.as_str()) {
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
                                    push_sse(
                                        &sse_tx_c,
                                        &json!({"type": "permission.asked", "data": {"id": "perm-waiting", "sessionID": "child-1", "action": "shell", "resources": ["cargo test --all"], "save": ["cargo test *"]}}),
                                    );
                                } else if body["text"] == "Replay decline" {
                                    for event in decline_replay()
                                        .take_while(|event| event["type"] != "permission.replied")
                                    {
                                        push_sse(&sse_tx_c, &event);
                                    }
                                } else if body["text"] == "Reconnect" {
                                    sse_tx_c.send(None).unwrap();
                                    return full_json(
                                        StatusCode::OK,
                                        json!({"data": {"id": "lost-prompt"}}),
                                    );
                                } else if body["text"] == "Wait for exit" {
                                    push_sse(
                                        &reconnected_tx,
                                        &json!({
                                            "type": "session.text.delta",
                                            "data": {"sessionID":"sess-oc-1","assistantMessageID":"waiting","ordinal":0,"delta":"running"}
                                        }),
                                    );
                                } else if body["text"] == "Too late" {
                                    return full_json(StatusCode::CONFLICT, json!({}));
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
                                    &json!({"type": "permission.asked", "data": {"id": "perm-late", "sessionID": "child-1", "action": "shell", "resources": ["cargo test -p next"], "save": ["cargo test *"]}}),
                                );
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
                        }
                    }
    })
    .await;

    let server =
        ManagedServer::from_existing(Client::new(port, "Basic dGVzdA==".into()), "2.4.2".into());

    let mut cfg = base_config();
    cfg.resume = Some("missing".into());
    cfg.extra_roots = vec!["/shared/docs".into(), "/shared/glob*".into()];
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
    let mut asked = Vec::new();
    loop {
        match next(&mut handle).await {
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
                asked.push(req.command.unwrap());
                if asked.len() == 2 {
                    handle.send(DriverCommand::Answer {
                        request_key: "perm-1".into(),
                        decision: Decision::AllowSession,
                    });
                }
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
    assert_eq!(asked, ["cargo test", "cargo test --all"]);

    handle.send(DriverCommand::prompt("Replay decline"));
    let mut response = String::new();
    loop {
        match next(&mut handle).await {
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
    let late = user_prompt("Too late");
    handle.send(DriverCommand::Prompt(late.clone()));
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;
    assert!(events.contains(&DriverEvent::SteerRejected(late)));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::Cancelled,
            ..
        })
    ));

    handle.send(DriverCommand::prompt("Reconnect"));
    let mut recovered = false;
    loop {
        match next(&mut handle).await {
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
    let runtime: Vec<_> = recorded
        .iter()
        .filter(|(m, p, _)| {
            m == "PUT"
                && p == "/api/experimental/session/sess-oc-1/instructions/entries/s1code_runtime"
        })
        .collect();
    assert_eq!(runtime.len(), 1);
    assert!(
        runtime[0].2["value"]
            .as_str()
            .unwrap()
            .contains("through the OpenCode harness")
    );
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
                    && rules.contains(&json!({"action":"external_directory","effect":"allow","resource":"/shared/docs/*"}))
                    && !rules.iter().any(|rule| rule["resource"] == "/shared/glob*/*")
                    && rules.contains(
                        &json!({"action":"edit","effect":"allow","resource":".opencode/plans/*"}),
                    )
            })
    }));

    for covered in ["perm-waiting", "perm-late"] {
        let path = format!("/api/session/child-1/permission/{covered}/reply");
        assert!(
            recorded
                .iter()
                .any(|(_, to, body)| *to == path && body["decision"] == "once")
        );
    }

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
        matches!(next(&mut handle).await, DriverEvent::Text { delta, .. } if delta == "running")
    );
    server.shutdown().await;
    assert!(matches!(
        next(&mut handle).await,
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

fn push_sse(tx: &mpsc::UnboundedSender<Option<Bytes>>, value: &Value) {
    let line = format!("data: {}\n\n", serde_json::to_string(value).unwrap());
    let _ = tx.send(Some(Bytes::from(line)));
}

fn futures_sse(
    rx: Option<mpsc::UnboundedReceiver<Option<Bytes>>>,
) -> impl futures::Stream<Item = Result<Frame<Bytes>, std::convert::Infallible>> {
    futures::stream::unfold(rx, |rx| async move {
        let mut rx = rx?;
        let bytes = rx.recv().await??;
        Some((Ok(Frame::data(bytes)), Some(rx)))
    })
}

#[tokio::test]
async fn probe_retries_activation_and_waits_for_two_equal_catalogs() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = calls.clone();

    let (port, server_task) = serve(move |req: Request<Incoming>| {
        let calls_c = calls_srv.clone();
        async move {
            let method = req.method().as_str().to_owned();
            let path = req.uri().path().to_owned();
            if method == "GET" && path == "/api/experimental/usage/limits" {
                return full_json(StatusCode::OK, json!({"location":{"directory":"/test"}, "data":{
                    "workspace":{"id":"ws","name":"Test Workspace"},
                    "go":{
                        "rolling":{"percent":23,"limited":false,"resetsAt":1793491200000_i64},
                        "weekly":{"percent":99,"limited":true,"resetsAt":1793491200000_i64},
                        "monthly":{"percent":12,"limited":false,"resetsAt":1793491200000_i64}
                    },
                    "budgets":[
                        {"id":"all","limit":20,"spent":15,"scope":"combined","per":"set","coverage":"all","models":[],"shared":true,"resetsAt":1793491200000_i64},
                        {"id":"models","limit":10,"spent":12,"scope":"each","per":"model","coverage":"models","shared":false,"resetsAt":1793491200000_i64,
                         "models":[{"providerID":"opencode","modelID":"a","name":"Model A","spent":12},{"providerID":"opencode","modelID":"b","name":"Model B","spent":2}]}
                    ]
                }}));
            }
            if method == "GET" && path == "/api/model" {
                let n = calls_c.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    return full_json(
                        StatusCode::SERVICE_UNAVAILABLE,
                        json!({"service": "plugin"}),
                    );
                }
                let id = if n == 1 {
                    "partial-model"
                } else {
                    "kimi-k2.7-code"
                };
                return full_json(
                    StatusCode::OK,
                    json!({
                        "data": [{
                            "id": id,
                            "providerID": "opencode",
                            "name": "Kimi K2.7 Code",
                            "variants": [{"id": "low"}, {"id": "high"}]
                        }]
                    }),
                );
            }
            full_json(StatusCode::NOT_FOUND, json!({}))
        }
    })
    .await;

    let client = Client::new(port, "Basic dGVzdA==".into());
    let server = ManagedServer::from_existing(client, "2.5.1".into());
    let status = server_status(&server, &Env::new()).await;
    server.shutdown().await;
    server_task.abort();
    let models = status.models;
    let limits = status
        .limits
        .expect("Go and Console report workspace limits");
    assert_eq!(
        limits
            .windows
            .iter()
            .map(|w| w.used_percent)
            .collect::<Vec<_>>(),
        [23, 100, 12, 75, 100, 20]
    );
    assert_eq!(limits.windows[0].resets_at, Some(1793491200000));
    assert_eq!(limits.windows[5].scope.as_deref(), Some("Model B"));

    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].model_id, "opencode/kimi-k2.7-code");
    assert_eq!(models[0].name, "Kimi K2.7 Code");
    assert_eq!(models[0].efforts, vec!["low", "high"]);
}

#[tokio::test]
#[ignore = "requires a locally installed opencode 2.x CLI"]
async fn local_opencode_passive_probe_reads_server_info() {
    let temp = tempfile::tempdir().unwrap();
    let mut env: Env = std::env::vars().collect();
    for key in [
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
    ] {
        env.insert(key.into(), temp.path().join(key).display().to_string());
    }
    env.insert(
        "OPENCODE_SERVER_PASSWORD".into(),
        "unused-inherited-password".into(),
    );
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

#[tokio::test]
async fn background_work_tracks_shells_children_tasks_and_images_until_stop() {
    use s1_protocol::task::BackgroundKind;
    use s1_provider::testing::{ready, turn_ended, until};
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (sse, rx) = mpsc::unbounded_channel();
    let rx = Arc::new(Mutex::new(Some(rx)));
    let (prompted, mut prompts) = mpsc::unbounded_channel();
    let attempts = Arc::new(AtomicUsize::new(0));
    let (port, server_task) = serve({
        let seen = seen.clone();
        move |req| {
            let rx = rx.clone();
            let seen = seen.clone();
            let prompted = prompted.clone();
            let attempts = attempts.clone();
            async move {
                let path = req.uri().path().to_owned();
                if path == "/api/event" {
                    let stream = futures_sse(rx.lock().unwrap().take());
                    return Response::new(StreamBody::new(stream).boxed());
                }
                seen.lock()
                    .unwrap()
                    .push((req.method().to_string(), path.clone()));
                let reply = match path.as_str() {
                    "/api/session" => json!({"data":{"id":"root"}}),
                    "/api/session/root/prompt" => {
                        prompted.send(()).unwrap();
                        json!({"data":{"id":"prompt"}})
                    }
                    "/api/shell/shell-1/output" => {
                        let query = req.uri().query().unwrap();
                        assert!(query.contains("limit=65536"));
                        if query.contains("cursor=0") {
                            json!({"data":{"output":"開","cursor":3,"size":9}})
                        } else {
                            assert!(query.contains("cursor=3") || query.contains("cursor=9"));
                            json!({"data":{"output":"ready\n","cursor":9,"size":9}})
                        }
                    }
                    "/api/experimental/job/image/cancel"
                        if attempts.fetch_add(1, Ordering::SeqCst) == 0 =>
                    {
                        return full_json(StatusCode::SERVICE_UNAVAILABLE, json!({}));
                    }
                    _ => json!({}),
                };
                full_json(StatusCode::OK, reply)
            }
        }
    })
    .await;
    let server = ManagedServer::from_existing(Client::new(port, String::new()), "2.4.5".into());
    let mut handle = session::start_with_server(server.clone(), base_config())
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("start jobs"));
    prompts.recv().await.unwrap();
    let send = |kind: &str, mut data: Value| {
        data["sessionID"] = json!("root");
        push_sse(&sse, &json!({"type":kind, "data":data}));
    };
    let launch_jobs = || {
        for (id, name, input, meta) in [
            (
                "s",
                "shell",
                json!({"command":"make"}),
                json!({"shellID":"shell-1"}),
            ),
            (
                "c",
                "subagent",
                json!({"description":"Review","background":true}),
                json!({"sessionID":"child","status":"running"}),
            ),
            (
                "t",
                "subagent",
                json!({"description":"Inspect","background":true}),
                json!({"status":"running"}),
            ),
            (
                "i",
                "experimental_image_generate",
                json!({"prompt":"Sky"}),
                json!({"jobID":"image","path":"sky","model":"draw"}),
            ),
        ] {
            send("session.tool.input.started", json!({"id":id,"name":name}));
            send("session.tool.called", json!({"id":id,"input":input}));
            send(
                "session.tool.success",
                json!({"id":id,"metadata":meta,"content":[]}),
            );
        }
    };
    launch_jobs();
    push_sse(
        &sse,
        &json!({"type":"session.created","data":{"sessionID":"child","parentID":"root"}}),
    );
    let permission = |id: &str| {
        push_sse(
            &sse,
            &json!({"type":"permission.asked","data":{
                "sessionID":"child","id":id,"action":"shell","resources":["make"]
            }}),
        );
    };
    permission("pending");
    send("session.execution.succeeded", json!({}));
    let events = until(&mut handle, turn_ended).await;
    let tasks = events
        .iter()
        .rev()
        .find_map(|event| match event {
            DriverEvent::BackgroundTasks(tasks) => Some(tasks),
            _ => None,
        })
        .unwrap();
    let actual: Vec<_> = tasks
        .iter()
        .map(|t| {
            (
                &*t.task_id,
                t.kind,
                t.description.as_deref(),
                t.command.as_deref(),
                t.auto_awaited,
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            ("c", BackgroundKind::Subagent, Some("Review"), None, false),
            (
                "image",
                BackgroundKind::BackgroundTask,
                Some("Sky"),
                None,
                false
            ),
            (
                "shell-1",
                BackgroundKind::Command,
                Some("make"),
                Some("make"),
                false
            ),
            (
                "t",
                BackgroundKind::BackgroundTask,
                Some("Inspect"),
                None,
                false
            ),
        ]
    );
    permission("late");
    send(
        "session.text.ended",
        json!({"assistantMessageID":"barrier","text":"barrier"}),
    );
    let idle = until(&mut handle, |event| matches!(event, DriverEvent::TextDone { text: Some(text), .. } if text == "barrier")).await;
    for id in ["pending", "late"] {
        assert!(
            idle.iter().any(
                |event| matches!(event, DriverEvent::Approval(request) if request.request_key == id)
            ),
            "missing idle child approval {id}: {idle:?}"
        );
        handle.send(DriverCommand::Answer {
            request_key: id.to_owned(),
            decision: Decision::AllowOnce,
        });
    }
    until(&mut handle, |event| {
        matches!(event, DriverEvent::Tool {
        key, status: ItemStatus::Running, body: ItemBody::ExecCommand {output,..}, ..
    } if key == "s" && output.head == "開ready\n")
    })
    .await;
    handle.send(DriverCommand::prompt("continue"));
    prompts.recv().await.unwrap();
    send("shell.exited", json!({"id":"shell-1","exit":0}));
    send(
        "session.inbox.enqueued",
        json!({"item":{"type":"synthetic","payload":{"metadata":{"source":"subagent","childID":"child"}}}}),
    );
    send("session.execution.succeeded", json!({}));
    let next = until(&mut handle, turn_ended).await;
    assert!(next.iter().any(|event| matches!(event, DriverEvent::Tool {
        key, status: ItemStatus::Completed, body: ItemBody::ExecCommand {output, exit_code:Some(0),..}, ..
    } if key == "s" && output.head == "開ready\n")));
    let rosters: Vec<_> = next
        .iter()
        .filter_map(|event| match event {
            DriverEvent::BackgroundTasks(tasks) => Some(
                tasks
                    .iter()
                    .map(|task| task.task_id.as_str())
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .collect();
    assert_eq!(rosters, [vec!["c", "image", "t"], vec!["image", "t"]]);
    send(
        "session.tool.failed",
        json!({"id":"t","error":{"message":"ended"}}),
    );
    send(
        "session.inbox.enqueued",
        json!({"item":{"type":"synthetic","payload":{"metadata":{"source":"experimental_image_generate","jobID":"image","state":"completed"}}}}),
    );
    until(
        &mut handle,
        |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
    )
    .await;

    handle.send(DriverCommand::prompt("start jobs again"));
    prompts.recv().await.unwrap();
    launch_jobs();
    send("session.execution.succeeded", json!({}));
    until(&mut handle, turn_ended).await;
    handle.send(DriverCommand::Interrupt);
    until(&mut handle, |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.len() == 1 && tasks[0].task_id == "image")).await;
    handle.send(DriverCommand::Interrupt);
    until(
        &mut handle,
        |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
    )
    .await;
    {
        let seen = seen.lock().unwrap();
        for (method, path) in [
            ("POST", "/api/session/root/interrupt"),
            ("DELETE", "/api/shell/shell-1"),
            ("POST", "/api/session/child/permission/pending/reply"),
            ("POST", "/api/session/child/permission/late/reply"),
            ("POST", "/api/session/child/interrupt"),
            ("POST", "/api/experimental/job/image/cancel"),
        ] {
            assert!(seen.contains(&(method.into(), path.into())));
        }
    }
    handle.send(DriverCommand::Shutdown);
    server.shutdown().await;
    server_task.abort();
}

#[tokio::test]
async fn reconnect_restores_background_jobs_for_the_session_and_routes_descendant_updates() {
    use s1_provider::testing::{ready, until};
    let (first, first_rx) = mpsc::unbounded_channel();
    let (second, second_rx) = mpsc::unbounded_channel();
    let streams = Arc::new(Mutex::new(std::collections::VecDeque::from([
        first_rx, second_rx,
    ])));
    let inventory_reads = Arc::new(AtomicUsize::new(0));
    let image =
        json!({"kind":"image","sessionID":"child","id":"image","model":"draw","status":"running"});
    let (port, server_task) = serve({
        let image = image.clone();
        move |req| {
            let streams = streams.clone();
            let reads = inventory_reads.clone();
            let image = image.clone();
            async move {
                let path = req.uri().path();
                if path == "/api/event" {
                    let stream = futures_sse(streams.lock().unwrap().pop_front());
                    return Response::new(StreamBody::new(stream).boxed());
                }
                let value = if path == "/api/experimental/job" {
                    assert_eq!(req.uri().query(), Some("sessionID=root&descendants=true"));
                    if reads.fetch_add(1, Ordering::SeqCst) == 0 {
                        json!({"data":[{"kind":"shell","id":"job","shellID":"shell","sessionID":"root","command":"make","status":"running"}]})
                    } else {
                        json!({"data":[image]})
                    }
                } else if path == "/api/session/child/permission" {
                    json!({"data":[{"sessionID":"child","id":"offline","action":"shell","resources":["make"]}]})
                } else {
                    json!({})
                };
                full_json(StatusCode::OK, value)
            }
        }
    }).await;
    let server = ManagedServer::from_existing(Client::new(port, String::new()), "2.4.5".into());
    let mut config = base_config();
    config.resume = Some("root".into());
    let mut handle = session::start_with_server(server.clone(), config)
        .await
        .unwrap();
    ready(&mut handle).await;
    until(&mut handle, |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.len() == 1 && tasks[0].task_id == "shell" && tasks[0].command.as_deref() == Some("make") && !tasks[0].auto_awaited)).await;
    first.send(None).unwrap();
    until(&mut handle, |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.len() == 1 && tasks[0].task_id == "image")).await;
    push_sse(
        &second,
        &json!({"type":"session.text.ended","data":{"sessionID":"root","assistantMessageID":"barrier","text":"barrier"}}),
    );
    let restored = until(&mut handle, |event| matches!(event, DriverEvent::TextDone { text: Some(text), .. } if text == "barrier")).await;
    assert!(restored.iter().any(|event| matches!(event, DriverEvent::Approval(request) if request.request_key == "offline")), "missing approval after reconnect: {restored:?}");
    let mut completed = image;
    completed["status"] = json!("completed");
    push_sse(
        &second,
        &json!({"type":"experimental.job.updated","data":{"info":completed}}),
    );
    until(
        &mut handle,
        |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
    )
    .await;
    completed["status"] = json!("running");
    push_sse(
        &second,
        &json!({"type":"experimental.job.updated","data":{"info":completed}}),
    );
    until(&mut handle, |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.iter().any(|task| task.task_id == "image"))).await;
    server.shutdown().await;
    let lost = until(&mut handle, |event| {
        matches!(event, DriverEvent::Exited { .. })
    })
    .await;
    assert!(
        !lost
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty())),
        "{lost:?}"
    );
    server_task.abort();
}

fn question_replay(fixture: &str) -> Vec<Value> {
    fixture
        .lines()
        .map(|line| {
            let mut event: Value = serde_json::from_str(line).unwrap();
            for pointer in ["/data/sessionID", "/data/form/sessionID"] {
                if let Some(session) = event.pointer_mut(pointer) {
                    *session = json!("root");
                }
            }
            event
        })
        .collect()
}

fn said(events: &[DriverEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::TextDone {
                channel: DeltaChannel::Message,
                text: Some(text),
                ..
            } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_finished_background_task_continues_the_chat_unless_the_user_stopped_it() {
    use s1_provider::testing::ready;
    let recorded = question_replay(include_str!("fixtures/opencode-2.6.7-background.jsonl"));
    let ends: Vec<_> = (0..recorded.len())
        .filter(|at| recorded[*at]["type"] == "session.execution.succeeded")
        .map(|at| at + 1)
        .collect();
    let (sse, rx) = mpsc::unbounded_channel();
    let rx = Arc::new(Mutex::new(Some(rx)));
    let (posted, mut posts) = mpsc::unbounded_channel();
    let (port, server_task) = serve(move |req: Request<Incoming>| {
        let (rx, posted) = (rx.clone(), posted.clone());
        async move {
            let path = req.uri().path().to_owned();
            if path == "/api/event" {
                let stream = futures_sse(rx.lock().unwrap().take());
                return Response::new(StreamBody::new(stream).boxed());
            }
            if path.ends_with("/prompt") || path.ends_with("/interrupt") {
                posted.send(path.clone()).unwrap();
            }
            full_json(StatusCode::OK, json!({"data": {"id": "root"}}))
        }
    })
    .await;
    let server = ManagedServer::from_existing(Client::new(port, String::new()), "2.6.7".into());
    let mut handle = session::start_with_server(server.clone(), base_config())
        .await
        .unwrap();
    ready(&mut handle).await;
    let play = |range: std::ops::Range<usize>| {
        recorded[range]
            .iter()
            .for_each(|event| push_sse(&sse, event));
    };

    handle.send(DriverCommand::prompt("Run it in the background"));
    assert_eq!(posts.recv().await.unwrap(), "/api/session/root/prompt");
    play(0..ends[1]);
    let asked = until(&mut handle, turn_ended).await;
    assert!(!asked.contains(&DriverEvent::WakeStarted), "{asked:?}");
    let woken = until(&mut handle, turn_ended).await;
    let started = woken
        .iter()
        .position(|event| *event == DriverEvent::WakeStarted)
        .expect("the finished task continues the chat");
    assert_eq!(
        said(&woken[started..]),
        ["It finished — the command printed `finished`."]
    );

    handle.send(DriverCommand::Interrupt);
    assert_eq!(posts.recv().await.unwrap(), "/api/session/root/interrupt");
    play(ends[1]..ends[2]);
    assert_eq!(posts.recv().await.unwrap(), "/api/session/root/interrupt");
    handle.send(DriverCommand::prompt("Again"));
    assert_eq!(posts.recv().await.unwrap(), "/api/session/root/prompt");
    play(0..ends[0]);
    let again = until(&mut handle, turn_ended).await;
    assert!(!again.contains(&DriverEvent::WakeStarted), "{again:?}");
    handle.send(DriverCommand::Shutdown);
    server.shutdown().await;
    server_task.abort();
}

fn context_of(events: &[DriverEvent]) -> Vec<(u64, u64)> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Context(report) => Some((report.used, report.window)),
            _ => None,
        })
        .collect()
}

fn compactions(events: &[DriverEvent]) -> Vec<ItemStatus> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Tool { body, status, .. } if body.is_compaction() => Some(*status),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn recorded_steps_report_context_and_speed_and_compact_reports_its_progress() {
    use s1_provider::testing::ready;
    let recorded = question_replay(include_str!("fixtures/opencode-2.5.1-compact.jsonl"));
    let split = recorded
        .iter()
        .position(|event| event["type"] == "session.execution.succeeded")
        .unwrap()
        + 1;
    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let (sse, rx) = mpsc::unbounded_channel();
    let rx = Arc::new(Mutex::new(Some(rx)));
    let (port, server_task) = serve({
        let seen = seen.clone();
        move |req: Request<Incoming>| {
            let (rx, seen, sse, recorded) =
                (rx.clone(), seen.clone(), sse.clone(), recorded.clone());
            async move {
                let method = req.method().to_string();
                let path = req.uri().path().to_owned();
                if path == "/api/event" {
                    let stream = futures_sse(rx.lock().unwrap().take());
                    return Response::new(StreamBody::new(stream).boxed());
                }
                let raw = req.into_body().collect().await.unwrap().to_bytes();
                let body = serde_json::from_slice(&raw).unwrap_or(Value::Null);
                if method == "POST" {
                    seen.lock().unwrap().push((path.clone(), body));
                }
                let reply = match (method.as_str(), path.as_str()) {
                    ("POST", "/api/session") => json!({"data": {"id": "root"}}),
                    ("GET", "/api/model") => json!({"data": [{
                        "providerID": "opencode",
                        "id": "deepseek-v4.1-flash-free",
                        "limit": {"context": 200_000}
                    }]}),
                    ("POST", "/api/session/root/prompt") => {
                        recorded[..split]
                            .iter()
                            .for_each(|event| push_sse(&sse, event));
                        json!({"data": {"id": "prompt"}})
                    }
                    ("POST", "/api/session/root/compact") => {
                        recorded[split..]
                            .iter()
                            .for_each(|event| push_sse(&sse, event));
                        json!({"data": {"id": "compact"}})
                    }
                    ("GET", "/api/experimental/session/root/context/usage") => json!({
                        "data": {"estimatedTotal": 5_509, "window": {"limit": 200_000}}
                    }),
                    _ => json!({}),
                };
                full_json(StatusCode::OK, reply)
            }
        }
    })
    .await;
    let server = ManagedServer::from_existing(Client::new(port, String::new()), "2.5.1".into());
    let mut handle = session::start_with_server(server.clone(), base_config())
        .await
        .unwrap();
    ready(&mut handle).await;

    handle.send(DriverCommand::prompt("Write two sentences"));
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(context_of(&events), [(5_152, 200_000)]);
    assert!(
        events.iter().any(|event| matches!(
            event,
            DriverEvent::Generated(generated)
                if generated.tokens == 65
                    && generated.ms == 618
                    && generated.model.as_deref() == Some("opencode/deepseek-v4.1-flash-free")
        )),
        "{events:?}"
    );

    handle.send(DriverCommand::prompt("/compact"));
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(
        compactions(&events),
        [ItemStatus::Running, ItemStatus::Completed]
    );
    assert_eq!(context_of(&events), [(5_509, 200_000)]);
    let sent: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(path, _)| path.clone())
        .filter(|path| path.ends_with("/prompt") || path.ends_with("/compact"))
        .collect();
    assert_eq!(
        sent,
        ["/api/session/root/prompt", "/api/session/root/compact"]
    );
    server.shutdown().await;
    server_task.abort();
}

#[tokio::test]
async fn questions_round_trip_through_recorded_forms() {
    use s1_provider::testing::{ready, turn_ended, until};
    let reply = question_replay(include_str!("fixtures/opencode-2.5.1-question-reply.jsonl"));
    let cancel = question_replay(include_str!(
        "fixtures/opencode-2.5.1-question-cancel.jsonl"
    ));
    let seen = Arc::new(Mutex::new(Vec::<(String, String, Value)>::new()));
    let (sse, rx) = mpsc::unbounded_channel();
    let rx = Arc::new(Mutex::new(Some(rx)));
    let (port, server_task) = serve({
        let seen = seen.clone();
        move |req: Request<Incoming>| {
            let rx = rx.clone();
            let seen = seen.clone();
            let sse = sse.clone();
            let (reply, cancel) = (reply.clone(), cancel.clone());
            async move {
                let method = req.method().to_string();
                let path = req.uri().path().to_owned();
                if path == "/api/event" {
                    let stream = futures_sse(rx.lock().unwrap().take());
                    return Response::new(StreamBody::new(stream).boxed());
                }
                let query = req.uri().query().map(str::to_owned);
                let raw = req.into_body().collect().await.unwrap().to_bytes();
                let body = serde_json::from_slice(&raw).unwrap_or(Value::Null);
                seen.lock().unwrap().push((
                    method.clone(),
                    format!("{path}?{}", query.unwrap_or_default()),
                    body.clone(),
                ));
                let asked = |events: &[Value]| events.iter().position(|e| e["type"] == "form.created").unwrap();
                let reply_form = "/api/session/root/form/frm_293f8ed63001SROhVjMqUEWfTj";
                let cancel_form = "/api/session/root/form/frm_293f911ee001RQFkHa6VRYpYn9";
                match (method.as_str(), path.as_str()) {
                    ("POST", "/api/session") => {
                        return full_json(StatusCode::OK, json!({"data": {"id": "root"}}));
                    }
                    ("POST", "/api/session/root/prompt") => {
                        let events: Vec<Value> = match body["text"].as_str() {
                            Some("Ask") => reply[..=asked(&reply)].to_vec(),
                            Some("Skip") => cancel[..=asked(&cancel)].to_vec(),
                            _ => {
                                let mut form = reply[asked(&reply)].clone();
                                form["data"]["form"]["id"] = json!("frm_elsewhere");
                                vec![
                                    json!({"type": "session.execution.started", "data": {"sessionID": "root"}}),
                                    form,
                                    json!({"type": "form.cancelled", "data": {"id": "frm_elsewhere", "sessionID": "root"}}),
                                    json!({"type": "session.execution.succeeded", "data": {"sessionID": "root"}}),
                                ]
                            }
                        };
                        events.iter().for_each(|event| push_sse(&sse, event));
                        return full_json(StatusCode::OK, json!({"data": {"id": "prompt"}}));
                    }
                    ("POST", p) if p == format!("{reply_form}/reply") => {
                        reply[asked(&reply) + 1..].iter().for_each(|event| push_sse(&sse, event));
                    }
                    ("DELETE", p) if p == cancel_form => {
                        cancel[asked(&cancel) + 1..].iter().for_each(|event| push_sse(&sse, event));
                    }
                    _ => {}
                }
                full_json(StatusCode::NO_CONTENT, json!({}))
            }
        }
    })
    .await;
    let server = ManagedServer::from_existing(Client::new(port, String::new()), "2.5.1".into());
    let mut handle = session::start_with_server(server.clone(), base_config())
        .await
        .unwrap();
    ready(&mut handle).await;

    handle.send(DriverCommand::prompt("Ask"));
    let (request_key, questions) = loop {
        if let DriverEvent::Question {
            request_key,
            tool_key,
            questions,
        } = next(&mut handle).await
        {
            assert_eq!(tool_key.as_deref(), Some("call_8e36ee1231a34d2fbb5ce69d"));
            break (request_key, questions);
        }
    };
    assert_eq!(request_key, "frm_293f8ed63001SROhVjMqUEWfTj");
    assert_eq!(questions[0].header, "Color");
    assert!(questions[1].multi_select);
    handle.send(DriverCommand::AnswerQuestion {
        request_key,
        answers: [
            ("q0".to_owned(), vec!["Red".to_owned()]),
            (
                "q1".to_owned(),
                vec!["Small".to_owned(), "Large".to_owned()],
            ),
        ]
        .into(),
    });
    let events = until(&mut handle, turn_ended).await;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, DriverEvent::QuestionWithdrawn { .. }))
    );
    assert!(events.iter().any(|e| matches!(e, DriverEvent::TextDone { text: Some(text), .. } if text == "You chose Red and Small.")));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));

    handle.send(DriverCommand::prompt("Skip"));
    let request_key = loop {
        if let DriverEvent::Question { request_key, .. } = next(&mut handle).await {
            break request_key;
        }
    };
    handle.send(DriverCommand::AnswerQuestion {
        request_key,
        answers: Default::default(),
    });
    let events = until(&mut handle, turn_ended).await;
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));

    handle.send(DriverCommand::prompt("Elsewhere"));
    let events = until(&mut handle, turn_ended).await;
    let asked = events.iter().position(|e| matches!(e, DriverEvent::Question { request_key, .. } if request_key == "frm_elsewhere"));
    let withdrawn = events.iter().position(|e| matches!(e, DriverEvent::QuestionWithdrawn { request_key } if request_key == "frm_elsewhere"));
    assert!(asked.unwrap() < withdrawn.unwrap());

    let recorded = seen.lock().unwrap().clone();
    assert!(recorded.contains(&(
        "POST".into(),
        "/api/session/root/form/frm_293f8ed63001SROhVjMqUEWfTj/reply?".into(),
        json!({"answer": {"q0": "Red", "q1": ["Small", "Large"]}}),
    )));
    assert!(recorded.contains(&(
        "DELETE".into(),
        "/api/session/root/form/frm_293f911ee001RQFkHa6VRYpYn9?message=The+user+skipped+this+question.+Continue+without+an+answer.".into(),
        Value::Null,
    )));
    assert!(
        !recorded
            .iter()
            .any(|(_, path, _)| path.contains("frm_elsewhere"))
    );
    server.shutdown().await;
    server_task.abort();
}
