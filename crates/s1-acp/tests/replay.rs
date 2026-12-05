use std::path::PathBuf;
use std::time::Duration;

use s1_acp::{AcpProfile, AcpProvider, session};
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::{
    DriverCommand, DriverEvent, Env, Instruction, LaunchCommand, McpServerConfig, Provider,
    SessionConfig,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn base_config() -> SessionConfig {
    SessionConfig {
        thread_key: "t-1".into(),
        cwd: PathBuf::from("/tmp"),
        env: Env::new(),
        program: "fake-acp".into(),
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
async fn negotiates_v2_fallback_to_v1_and_streams_plain_text_turn() {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);
    let (server_r, mut server_w) = tokio::io::split(server_io);

    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let init_v2 = read_frame(&mut lines).await;
        assert_eq!(init_v2["method"], "initialize");
        assert_eq!(init_v2["params"]["protocolVersion"], 2);
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": init_v2["id"], "error": {"code": -32602, "message": "v2 unsupported"}}),
        )
        .await;

        let init_v1 = read_frame(&mut lines).await;
        assert_eq!(init_v1["method"], "initialize");
        assert_eq!(init_v1["params"]["protocolVersion"], 1);
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": init_v1["id"], "result": {"protocolVersion": 1, "agentCapabilities": {}}}),
        )
        .await;

        let new_sess = read_frame(&mut lines).await;
        assert_eq!(new_sess["method"], "session/new");
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": new_sess["id"], "result": {"sessionId": "s-1"}}),
        )
        .await;

        let prompt = read_frame(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "Hello");

        write_frame(
            &mut server_w,
            &json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": "s-1",
                    "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Hi there"}}
                }
            }),
        )
        .await;
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });

    let mut handle = session::start_io(
        AcpProfile::generic(),
        base_config(),
        client_w,
        BufReader::new(client_r),
        None,
    )
    .await
    .unwrap();

    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { native_id }) if native_id == "s-1"
    ));

    handle.send(DriverCommand::prompt("Hello"));
    let mut text = String::new();
    while let Some(event) = handle.events.recv().await {
        match event {
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => text.push_str(&delta),
            DriverEvent::TurnEnded { stop, .. } => {
                assert_eq!(stop, StopReason::EndTurn);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(text, "Hi there");
    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}

#[tokio::test]
async fn dsh_profile_mounts_http_mcp_sets_config_options_wraps_instructions_and_resumes() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/dsh-discovery.json")).unwrap();
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);
    let (server_r, mut server_w) = tokio::io::split(server_io);

    let fixture_init = fixture["initialize"].clone();
    let fixture_sess = fixture["session_new"].clone();
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let init = read_frame(&mut lines).await;
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": init["id"], "result": fixture_init}),
        )
        .await;

        let resume = read_frame(&mut lines).await;
        assert_eq!(resume["method"], "session/resume");
        assert_eq!(resume["params"]["sessionId"], "prev-session");
        assert_eq!(resume["params"]["mcpServers"][0]["type"], "http");
        assert_eq!(resume["params"]["mcpServers"][0]["name"], "s1code");
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": resume["id"], "result": fixture_sess}),
        )
        .await;

        let set_model = read_frame(&mut lines).await;
        assert_eq!(set_model["method"], "session/set_config_option");
        assert_eq!(set_model["params"]["configId"], "model");
        assert_eq!(
            set_model["params"]["value"],
            "[\"deepseek-official\",\"deepseek-v4-flash\"]"
        );
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": set_model["id"], "result": {"configOptions": []}}),
        )
        .await;

        let set_effort = read_frame(&mut lines).await;
        assert_eq!(set_effort["method"], "session/set_config_option");
        assert_eq!(set_effort["params"]["configId"], "reasoning_effort");
        assert_eq!(set_effort["params"]["value"], "max");
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": set_effort["id"], "result": {"configOptions": []}}),
        )
        .await;

        let prompt = read_frame(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        let sent = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
        assert!(
            sent.starts_with("<s1code_instructions>\nUse tools wisely.\n</s1code_instructions>")
        );
        assert!(sent.ends_with("Do work"));
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;

        let close = read_frame(&mut lines).await;
        assert_eq!(close["method"], "session/close");
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": close["id"], "result": {}}),
        )
        .await;
    });

    let mut cfg = base_config();
    cfg.resume = Some("prev-session".into());
    cfg.model = Some("[\"deepseek-official\",\"deepseek-v4-flash\"]".into());
    cfg.effort = Some("max".into());
    cfg.mcp = Some(McpServerConfig {
        name: "s1code".into(),
        direct_name: "s1code-direct".into(),
        url: "http://127.0.0.1:9999/mcp".into(),
        authorization: "Bearer secret".into(),
        direct_tools: vec![],
        timeout: Duration::from_secs(60),
    });
    cfg.instructions = vec![Instruction {
        key: "orch".into(),
        text: "Use tools wisely.".into(),
    }];

    let mut handle = session::start_io(
        AcpProfile::dsh(),
        cfg,
        client_w,
        BufReader::new(client_r),
        None,
    )
    .await
    .unwrap();

    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { native_id }) if native_id == "prev-session"
    ));

    handle.send(DriverCommand::prompt("Do work"));
    while let Some(event) = handle.events.recv().await {
        if matches!(
            event,
            DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            }
        ) {
            break;
        }
    }
    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}

#[tokio::test]
async fn replays_permission_approval_edit_diff_and_interrupt_withdrawal() {
    let edits: Vec<Value> = serde_json::from_str(include_str!("fixtures/agy-edit.json")).unwrap();
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);
    let (server_r, mut server_w) = tokio::io::split(server_io);

    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let init = read_frame(&mut lines).await;
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": init["id"], "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}}),
        )
        .await;

        let load = read_frame(&mut lines).await;
        assert_eq!(load["method"], "session/load");
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": load["id"], "error": {"code": -32000, "message": "not found"}}),
        )
        .await;

        let new_sess = read_frame(&mut lines).await;
        assert_eq!(new_sess["method"], "session/new");
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": new_sess["id"], "result": {"sessionId": "s-2"}}),
        )
        .await;

        let prompt = read_frame(&mut lines).await;
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s-2", "update": edits[0]}}),
        )
        .await;
        write_frame(
            &mut server_w,
            &json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "s-2",
                    "toolCall": {"toolCallId": edits[0]["toolCallId"]},
                    "options": [
                        {"optionId": "allow-once", "name": "Allow once", "kind": "allow_once"},
                        {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"}
                    ]
                }
            }),
        )
        .await;

        let reply = read_frame(&mut lines).await;
        assert_eq!(reply["id"], 99);
        assert_eq!(reply["result"]["outcome"]["optionId"], "allow-once");

        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s-2", "update": edits.last().unwrap()}}),
        )
        .await;
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;

        let prompt2 = read_frame(&mut lines).await;
        write_frame(
            &mut server_w,
            &json!({
                "jsonrpc": "2.0",
                "id": 100,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "s-2",
                    "toolCall": {"toolCallId": "del-1", "kind": "delete", "title": "rm file"},
                    "options": [{"optionId": "allow-once", "kind": "allow_once"}]
                }
            }),
        )
        .await;

        let cancel = read_frame(&mut lines).await;
        assert_eq!(cancel["method"], "session/cancel");
        let cancelled_perm = read_frame(&mut lines).await;
        assert_eq!(cancelled_perm["id"], 100);
        assert_eq!(cancelled_perm["result"]["outcome"]["outcome"], "cancelled");
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": prompt2["id"], "result": {"stopReason": "cancelled"}}),
        )
        .await;
    });

    let mut cfg = base_config();
    cfg.resume = Some("missing-id".into());
    let mut handle = session::start_io(
        AcpProfile::generic(),
        cfg,
        client_w,
        BufReader::new(client_r),
        None,
    )
    .await
    .unwrap();

    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::ResumeFailed { .. })
    ));
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { native_id }) if native_id == "s-2"
    ));

    handle.send(DriverCommand::prompt("Edit file"));
    let mut saw_diff = false;
    while let Some(event) = handle.events.recv().await {
        match event {
            DriverEvent::Approval(req) => {
                assert_eq!(req.action, ActionCode::Edit);
                handle.send(DriverCommand::Answer {
                    request_key: req.request_key,
                    decision: Decision::AllowOnce,
                });
            }
            DriverEvent::Tool {
                status: ItemStatus::Completed,
                body:
                    ItemBody::EditDiff {
                        added: 2,
                        removed: 2,
                        ..
                    },
                ..
            } => saw_diff = true,
            DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            } => break,
            _ => {}
        }
    }
    assert!(saw_diff);

    handle.send(DriverCommand::prompt("Delete file"));
    let mut withdrew = false;
    while let Some(event) = handle.events.recv().await {
        match event {
            DriverEvent::Approval(_) => {
                handle.send(DriverCommand::prompt("mid-turn steer"));
                handle.send(DriverCommand::Interrupt);
            }
            DriverEvent::SteerRejected { text, .. } => assert_eq!(text, "mid-turn steer"),
            DriverEvent::ApprovalWithdrawn { request_key } => {
                assert_eq!(request_key, "100");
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
#[ignore = "requires a locally installed dsh CLI"]
async fn local_dsh_passive_probe_writes_no_sessions_into_user_home() {
    let dir = tempfile::tempdir().unwrap();
    let dsh_home = dir.path().join("dsh_home");
    std::fs::create_dir_all(&dsh_home).unwrap();
    let mut env: Env = std::env::vars().collect();
    env.insert("DSH_HOME".into(), dsh_home.to_string_lossy().into_owned());
    let status = AcpProvider::dsh()
        .probe(LaunchCommand {
            program: "dsh".into(),
            args: vec![],
            env,
        })
        .await;
    assert!(status.installed);
    assert!(!status.models.is_empty());
    assert!(!dsh_home.join("sessions").exists());
    assert!(!dsh_home.join("storages").exists());
}
