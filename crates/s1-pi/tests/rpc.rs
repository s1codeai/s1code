use std::path::PathBuf;

use s1_pi::{PiProvider, extension::APPROVAL_PREFIX, session};
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::{
    DriverCommand, DriverEvent, Env, LaunchCommand, Provider, SessionConfig, TurnOptions,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn base_config() -> SessionConfig {
    SessionConfig {
        thread_key: "pi-1".into(),
        cwd: PathBuf::from("/tmp"),
        env: Env::new(),
        program: "pi".into(),
        args: vec![],
        mode: PermissionMode::ApprovalRequired,
        resume: None,
        resume_at: None,
        model: None,
        effort: None,
        service_tier: None,
        title: None,
        client_name: "s1code".into(),
        client_version: "0.1.0".into(),
        mcp: None,
        instructions: vec![],
        interaction_mode: Default::default(),
    }
}

async fn write_frame<W: AsyncWriteExt + Unpin>(writer: &mut W, value: &Value) {
    let mut bytes = serde_json::to_vec(value).unwrap();
    bytes.push(b'\n');
    writer.write_all(&bytes).await.unwrap();
    writer.flush().await.unwrap();
}

async fn read_frame<R: AsyncBufReadExt + Unpin>(lines: &mut tokio::io::Lines<R>) -> Value {
    let line = lines.next_line().await.unwrap().unwrap();
    serde_json::from_str(&line).unwrap()
}

#[tokio::test]
async fn streams_text_thinking_tools_approvals_and_steer() {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);
    let (server_r, mut server_w) = tokio::io::split(server_io);

    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let state = read_frame(&mut lines).await;
        assert_eq!(state["type"], "get_state");
        write_frame(
            &mut server_w,
            &json!({
                "id": state["id"],
                "type": "response",
                "command": "get_state",
                "success": true,
                "data": {"sessionId": "pi-sess-1", "sessionFile": "/tmp/pi-sess-1.jsonl"}
            }),
        )
        .await;

        let set_model = read_frame(&mut lines).await;
        assert_eq!(set_model["type"], "set_model");
        assert_eq!(set_model["provider"], "anthropic");
        assert_eq!(set_model["modelId"], "claude-sonnet-4");
        write_frame(
            &mut server_w,
            &json!({"id": set_model["id"], "type": "response", "command": "set_model", "success": true}),
        )
        .await;

        let set_think = read_frame(&mut lines).await;
        assert_eq!(set_think["type"], "set_thinking_level");
        assert_eq!(set_think["level"], "high");
        write_frame(
            &mut server_w,
            &json!({"id": set_think["id"], "type": "response", "command": "set_thinking_level", "success": true}),
        )
        .await;

        let prompt = read_frame(&mut lines).await;
        assert_eq!(prompt["type"], "prompt");
        assert_eq!(prompt["message"], "Run tests");
        write_frame(
            &mut server_w,
            &json!({"id": prompt["id"], "type": "response", "command": "prompt", "success": true, "data": {"disposition": "started"}}),
        )
        .await;

        write_frame(
            &mut server_w,
            &json!({"type": "message_update", "usage": {"input": 100, "output": 5, "totalTokens": 105}, "assistantMessageEvent": {"type": "thinking_delta", "contentIndex": 0, "delta": "Checking..."}}),
        )
        .await;
        write_frame(
            &mut server_w,
            &json!({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "thinking_end", "contentIndex": 0, "content": "Checking..."}}),
        )
        .await;

        let approval_payload =
            json!({"toolCallId": "tc-1", "toolName": "bash", "input": {"command": "cargo test"}})
                .to_string();
        write_frame(
            &mut server_w,
            &json!({
                "type": "extension_ui_request",
                "id": "ui-1",
                "method": "select",
                "title": format!("{APPROVAL_PREFIX}{approval_payload}"),
                "options": ["allow_once", "allow_session", "deny"]
            }),
        )
        .await;

        let ui_reply = read_frame(&mut lines).await;
        assert_eq!(ui_reply["type"], "extension_ui_response");
        assert_eq!(ui_reply["id"], "ui-1");
        assert_eq!(ui_reply["value"], "allow_once");

        let steer = read_frame(&mut lines).await;
        assert_eq!(steer["type"], "steer");
        assert_eq!(steer["message"], "Also check lint");
        write_frame(
            &mut server_w,
            &json!({"id": steer["id"], "type": "response", "command": "steer", "success": false, "error": "queue full"}),
        )
        .await;

        write_frame(
            &mut server_w,
            &json!({"type": "tool_execution_start", "toolCallId": "tc-1", "toolName": "bash", "args": {"command": "cargo test"}}),
        )
        .await;
        write_frame(
            &mut server_w,
            &json!({"type": "tool_execution_end", "toolCallId": "tc-1", "toolName": "bash", "args": {"command": "cargo test"}, "result": {"content": [{"type": "text", "text": "ok"}]}, "isError": false}),
        )
        .await;
        write_frame(
            &mut server_w,
            &json!({"type": "message_update", "usage": {"input": 120, "output": 15, "totalTokens": 135}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 1, "delta": "All green."}}),
        )
        .await;
        write_frame(
            &mut server_w,
            &json!({"type": "agent_settled", "aborted": false}),
        )
        .await;
    });

    let mut handle = session::start_io(
        base_config(),
        client_w,
        BufReader::new(client_r),
        None,
        None,
    )
    .await
    .unwrap();

    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { native_id }) if native_id == "/tmp/pi-sess-1.jsonl"
    ));

    handle.send(DriverCommand::Configure(TurnOptions {
        model: Some("anthropic/claude-sonnet-4".into()),
        effort: Some("high".into()),
        service_tier: None,
    }));
    handle.send(DriverCommand::prompt("Run tests"));

    let mut saw_thought = false;
    let mut saw_text = String::new();
    let mut saw_steer_rejected = false;
    let mut saw_cmd_done = false;
    while let Some(event) = handle.events.recv().await {
        match event {
            DriverEvent::Text {
                channel: DeltaChannel::Thought,
                delta,
                ..
            } if delta == "Checking..." => saw_thought = true,
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => saw_text.push_str(&delta),
            DriverEvent::Approval(req) => {
                assert_eq!(req.action, ActionCode::Execute);
                assert_eq!(req.command.as_deref(), Some("cargo test"));
                handle.send(DriverCommand::Answer {
                    request_key: req.request_key,
                    decision: Decision::AllowOnce,
                });
                handle.send(DriverCommand::prompt("Also check lint"));
            }
            DriverEvent::SteerRejected { text, .. } => {
                assert_eq!(text, "Also check lint");
                saw_steer_rejected = true;
            }
            DriverEvent::Tool {
                status: ItemStatus::Completed,
                body:
                    ItemBody::ExecCommand {
                        exit_code: Some(0), ..
                    },
                ..
            } => saw_cmd_done = true,
            DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                usage,
                ..
            } => {
                assert_eq!(usage.input_tokens, Some(120));
                assert_eq!(usage.output_tokens, Some(15));
                break;
            }
            _ => {}
        }
    }
    assert!(saw_thought);
    assert_eq!(saw_text, "All green.");
    assert!(saw_steer_rejected);
    assert!(saw_cmd_done);
    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}

#[tokio::test]
async fn interrupt_cancels_pending_approval_and_aborts_turn() {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);
    let (server_r, mut server_w) = tokio::io::split(server_io);

    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let state = read_frame(&mut lines).await;
        write_frame(
            &mut server_w,
            &json!({"id": state["id"], "type": "response", "command": "get_state", "success": true, "data": {"sessionId": "s-abort"}}),
        )
        .await;
        let prompt = read_frame(&mut lines).await;
        write_frame(
            &mut server_w,
            &json!({"id": prompt["id"], "type": "response", "command": "prompt", "success": true, "data": {"disposition": "started"}}),
        )
        .await;
        let payload = json!({"toolCallId": "tc-del", "toolName": "bash", "input": {"command": "rm -rf build"}}).to_string();
        write_frame(
            &mut server_w,
            &json!({"type": "extension_ui_request", "id": "ui-del", "method": "select", "title": format!("{APPROVAL_PREFIX}{payload}"), "options": ["allow_once", "allow_session", "deny"]}),
        )
        .await;
        let clear = read_frame(&mut lines).await;
        assert_eq!(clear["type"], "clear_queue");
        let ui_cancel = read_frame(&mut lines).await;
        assert_eq!(ui_cancel["type"], "extension_ui_response");
        assert_eq!(ui_cancel["cancelled"], true);
        let abort = read_frame(&mut lines).await;
        assert_eq!(abort["type"], "abort");
        write_frame(
            &mut server_w,
            &json!({"type": "agent_settled", "aborted": true}),
        )
        .await;
    });

    let mut handle = session::start_io(
        base_config(),
        client_w,
        BufReader::new(client_r),
        None,
        None,
    )
    .await
    .unwrap();
    let _ = handle.events.recv().await;
    handle.send(DriverCommand::prompt("Clean up"));
    let mut withdrew = false;
    while let Some(event) = handle.events.recv().await {
        match event {
            DriverEvent::Approval(req) => {
                assert_eq!(req.action, ActionCode::Delete);
                assert!(!req.offers_session);
                handle.send(DriverCommand::Interrupt);
            }
            DriverEvent::ApprovalWithdrawn { request_key } => {
                assert_eq!(request_key, "ui-del");
                withdrew = true;
            }
            DriverEvent::TurnEnded {
                stop: StopReason::Cancelled,
                ..
            } => break,
            _ => {}
        }
    }
    assert!(withdrew);
    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}

#[tokio::test]
#[ignore = "requires a locally installed pi CLI"]
async fn local_pi_passive_probe_creates_no_session_files() {
    let dir = tempfile::tempdir().unwrap();
    let agent_dir = dir.path().join("agent");
    std::fs::create_dir_all(&agent_dir).unwrap();
    let mut env: Env = std::env::vars().collect();
    env.insert(
        "PI_CODING_AGENT_DIR".into(),
        agent_dir.to_string_lossy().into_owned(),
    );
    let status = PiProvider::new()
        .probe(LaunchCommand {
            program: "pi".into(),
            args: vec![],
            env,
        })
        .await;
    assert!(status.installed);
    assert!(status.version.is_some());
    assert!(!agent_dir.join("sessions").exists());
}
