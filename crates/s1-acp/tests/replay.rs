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
        auto_compact: false,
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
async fn negotiates_legacy_and_v2_responses_in_one_initialize() {
    for is_v2 in [false, true] {
        assert_negotiated_turn(is_v2).await;
    }
}

async fn assert_negotiated_turn(is_v2: bool) {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);
    let (server_r, mut server_w) = tokio::io::split(server_io);

    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let init_v2 = read_frame(&mut lines).await;
        assert_eq!(init_v2["method"], "initialize");
        assert_eq!(init_v2["params"]["protocolVersion"], 2);
        assert_eq!(init_v2["params"]["info"]["name"], "s1code");
        assert_eq!(init_v2["params"]["clientInfo"], init_v2["params"]["info"]);
        let info = if is_v2 {
            json!({"protocolVersion": 2, "info": {"name": "Fixture", "version": "1"}})
        } else {
            json!({"protocolVersion": 2, "agentCapabilities": {}})
        };
        write_frame(&mut server_w, &json!({"id": init_v2["id"], "result": info})).await;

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
        let result = if is_v2 {
            write_frame(&mut server_w, &json!({"method": "session/update", "params": {
                "sessionId": "s-1", "update": {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"}
            }})).await;
            json!({})
        } else {
            json!({"stopReason": "end_turn"})
        };
        write_frame(
            &mut server_w,
            &json!({"id": prompt["id"], "result": result}),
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
    let turn: Value = serde_json::from_str(include_str!("fixtures/dsh-turn.json")).unwrap();
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client_io);
    let (server_r, mut server_w) = tokio::io::split(server_io);

    let fixture_init = turn["initialize"].clone();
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
            &json!({"jsonrpc": "2.0", "id": resume["id"], "result": fixture_sess.clone()}),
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
            &json!({"jsonrpc": "2.0", "id": set_model["id"], "result": {"configOptions": fixture_sess["configOptions"]}}),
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
        for update in turn["updates"].as_array().unwrap() {
            write_frame(
                &mut server_w,
                &json!({"method": "session/update", "params": {
                    "sessionId": "prev-session", "update": update
                }}),
            )
            .await;
        }
        write_frame(
            &mut server_w,
            &json!({"jsonrpc": "2.0", "id": prompt["id"], "result": turn["prompt_result"]}),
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
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Text { delta, .. }) if delta == "READY"
    ));
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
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
    env.remove("DEEPSEEK_API_KEY");
    env.insert("DSH_HOME".into(), dsh_home.to_string_lossy().into_owned());
    let status = AcpProvider::dsh()
        .probe(LaunchCommand {
            program: "dsh".into(),
            args: vec![],
            env,
        })
        .await;
    assert!(status.installed);
    assert_ne!(status.authenticated, Some(true));
    assert!(!status.models.is_empty());
    assert!(!dsh_home.join("sessions").exists());
    assert!(!dsh_home.join("storages").exists());
}

#[tokio::test]
async fn configuration_failure_preserves_updates_and_allows_another_turn() {
    let (client, server) = tokio::io::duplex(8192);
    let (client_r, client_w) = tokio::io::split(client);
    let (server_r, mut writer) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let init = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": init["id"], "result": {"protocolVersion": 1}}),
        )
        .await;
        let new = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": new["id"], "result": {
                "sessionId": "session",
                "models": {"availableModels": [{"modelId": "fixture", "name": "Fixture"}]},
                "modes": {"availableModes": [{"id": "default", "name": "Default"}]}
            }}),
        )
        .await;
        for (method, failure) in [
            ("session/set_mode", "Mode unavailable"),
            ("session/set_model", "Model unavailable"),
            ("session/prompt", "Provider quota exhausted"),
        ] {
            let mode = read_frame(&mut lines).await;
            assert_eq!(mode["method"], "session/set_mode");
            write_frame(
                &mut writer,
                &json!({"method": "session/update", "params": {
                    "sessionId": "session", "update": {"sessionUpdate": "agent_thought_chunk",
                    "content": {"type": "text", "text": "Preparing turn"}}
                }}),
            )
            .await;
            let mut request = mode;
            for next in ["session/set_model", "session/prompt"] {
                if request["method"] == method {
                    break;
                }
                write_frame(&mut writer, &json!({"id": request["id"], "result": {}})).await;
                request = read_frame(&mut lines).await;
                assert_eq!(request["method"], next);
            }
            assert_eq!(request["method"], method);
            write_frame(
                &mut writer,
                &json!({"id": request["id"], "error": {"code": -32603, "message": failure}}),
            )
            .await;
        }
        assert_eq!(lines.next_line().await.unwrap(), None);
    });

    let mut config = base_config();
    config.model = Some("fixture".into());
    let mut handle = session::start_io(
        AcpProfile::agy(),
        config,
        client_w,
        BufReader::new(client_r),
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { .. })
    ));
    for expected in [
        "Mode unavailable",
        "Model unavailable",
        "Provider quota exhausted",
    ] {
        handle.send(DriverCommand::prompt("Hello"));
        assert!(
            matches!(handle.events.recv().await, Some(DriverEvent::Text { delta, .. })
            if delta == "Preparing turn")
        );
        assert!(
            matches!(handle.events.recv().await, Some(DriverEvent::TurnEnded {
            stop: StopReason::Failed, failure: Some((_, detail)), ..
        }) if detail == expected)
        );
    }
    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}

#[tokio::test]
async fn generic_policy_answers_permissions_by_runtime_mode() {
    let workspace = tempfile::tempdir().unwrap();
    let inside = workspace.path().join("notes.txt");
    let inside = inside.to_string_lossy().into_owned();
    let (client, server) = tokio::io::duplex(8192);
    let (client_r, client_w) = tokio::io::split(client);
    let (server_r, mut writer) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let init = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": init["id"], "result": {"protocolVersion": 1}}),
        )
        .await;
        let new = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": new["id"], "result": {"sessionId": "session"}}),
        )
        .await;
        let prompt = read_frame(&mut lines).await;
        let options = json!([
            {"optionId": "allow-once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"}
        ]);
        write_frame(
            &mut writer,
            &json!({"id": 7, "method": "session/request_permission", "params": {
                "sessionId": "session",
                "toolCall": {"toolCallId": "edit", "kind": "edit", "locations": [{"path": inside}]},
                "options": options
            }}),
        )
        .await;
        let allowed = read_frame(&mut lines).await;
        assert_eq!(allowed["id"], 7);
        assert_eq!(allowed["result"]["outcome"]["optionId"], "allow-once");
        write_frame(
            &mut writer,
            &json!({"id": 8, "method": "session/request_permission", "params": {
                "sessionId": "session",
                "toolCall": {"toolCallId": "run", "kind": "execute", "title": "rm -rf build"},
                "options": options
            }}),
        )
        .await;
        let answered = read_frame(&mut lines).await;
        assert_eq!(answered["id"], 8);
        assert_eq!(answered["result"]["outcome"]["optionId"], "reject-once");
        write_frame(
            &mut writer,
            &json!({"id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });

    let config = SessionConfig {
        cwd: workspace.path().to_path_buf(),
        mode: PermissionMode::AutoAcceptEdits,
        ..base_config()
    };
    let mut handle = session::start_io(
        AcpProfile::generic(),
        config,
        client_w,
        BufReader::new(client_r),
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { .. })
    ));
    handle.send(DriverCommand::prompt("Hello"));
    let request_key = loop {
        match handle.events.recv().await {
            Some(DriverEvent::Approval(request)) => break request.request_key,
            Some(DriverEvent::TurnEnded { .. }) | None => panic!("execute should ask"),
            Some(_) => {}
        }
    };
    handle.send(DriverCommand::Answer {
        request_key,
        decision: Decision::Deny,
    });
    loop {
        match handle.events.recv().await {
            Some(DriverEvent::TurnEnded { stop, failure, .. }) => {
                assert_eq!(stop, StopReason::EndTurn);
                assert!(failure.is_none());
                break;
            }
            Some(DriverEvent::Approval(_)) => panic!("the in-workspace edit should be allowed"),
            Some(_) => {}
            None => panic!("session closed"),
        }
    }
    server.await.unwrap();
}

#[tokio::test]
async fn replays_a_generic_opencode_turn() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/opencode-turn.json")).unwrap();
    let (client, server) = tokio::io::duplex(8192);
    let (client_r, client_w) = tokio::io::split(client);
    let (server_r, mut writer) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let initialize = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": initialize["id"], "result": fixture["initialize"]}),
        )
        .await;
        let new = read_frame(&mut lines).await;
        assert_eq!(new["method"], "session/new");
        write_frame(
            &mut writer,
            &json!({"id": new["id"], "result": {"sessionId":"session"}}),
        )
        .await;
        let prompt = read_frame(&mut lines).await;
        for update in fixture["updates"].as_array().unwrap() {
            write_frame(
                &mut writer,
                &json!({"method":"session/update","params":{
                    "sessionId":"session","update":update
                }}),
            )
            .await;
        }
        write_frame(
            &mut writer,
            &json!({"id": prompt["id"], "result": fixture["prompt_result"]}),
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
        Some(DriverEvent::Ready { .. })
    ));
    handle.send(DriverCommand::prompt("Reply with READY"));
    assert!(
        matches!(handle.events.recv().await, Some(DriverEvent::Text { delta, .. }) if delta == "READY")
    );
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    server.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn probe_deletes_discovery_session_without_signing_in() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("deleted");
    let executable = dir.path().join("probe-agent");
    std::fs::write(
        &executable,
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then
    printf 'fixture 1.0\n'
    exit
fi
IFS= read -r hello
case "$hello" in *'"method":"initialize"'*'"protocolVersion":2'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"close":{},"delete":{}}}}}'
IFS= read -r session
case "$session" in *'"method":"session/new"'*'"mcpServers":[]'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"id":2,"result":{"sessionId":"probe-session"}}'
IFS= read -r delete
case "$delete" in *'"method":"session/delete"'*'"sessionId":"probe-session"'*) ;; *) exit 1 ;; esac
: >"$PROBE_DELETED"
printf '%s\n' '{"id":3,"result":{}}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
    let status = AcpProvider::generic()
        .probe(LaunchCommand {
            program: executable.to_string_lossy().into_owned(),
            args: vec![],
            env: [(
                "PROBE_DELETED".into(),
                marker.to_string_lossy().into_owned(),
            )]
            .into(),
        })
        .await;
    assert!(status.installed);
    assert_eq!(status.authenticated, None);
    assert!(marker.is_file());
}

#[test]
fn dsh_maps_runtime_modes_to_its_native_permission_presets() {
    let dsh = AcpProfile::dsh();
    assert_eq!(
        dsh.mode_env(PermissionMode::ApprovalRequired),
        Some(("DSH_PERMISSION_MODE", "read-only"))
    );
    assert_eq!(
        dsh.mode_env(PermissionMode::AutoAcceptEdits),
        Some(("DSH_PERMISSION_MODE", "workspace-write"))
    );
    assert_eq!(
        dsh.mode_env(PermissionMode::Auto),
        Some(("DSH_PERMISSION_MODE", "workspace-write"))
    );
    assert_eq!(
        dsh.mode_env(PermissionMode::FullAccess),
        Some(("DSH_PERMISSION_MODE", "danger-full-access"))
    );
    assert_eq!(
        AcpProfile::generic().mode_env(PermissionMode::FullAccess),
        None
    );
}

#[tokio::test]
async fn dsh_relaunches_when_a_mode_change_needs_another_preset() {
    let (client, server) = tokio::io::duplex(8192);
    let (client_r, client_w) = tokio::io::split(client);
    let (server_r, mut writer) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let init = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": init["id"], "result": {"protocolVersion": 1}}),
        )
        .await;
        let new = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": new["id"], "result": {"sessionId": "session"}}),
        )
        .await;
        while lines.next_line().await.ok().flatten().is_some() {}
    });
    let config = SessionConfig {
        mode: PermissionMode::AutoAcceptEdits,
        ..base_config()
    };
    let mut handle = session::start_io(
        AcpProfile::dsh(),
        config,
        client_w,
        BufReader::new(client_r),
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { .. })
    ));
    handle.send(DriverCommand::SetMode(PermissionMode::Auto));
    handle.send(DriverCommand::SetMode(PermissionMode::ApprovalRequired));
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), handle.events.recv()).await,
        Ok(Some(DriverEvent::Exited { .. }))
    ));
    drop(handle);
    server.await.unwrap();
}

#[tokio::test]
async fn advertised_compact_runs_unwrapped_and_reports_a_compaction_row() {
    let (client, server) = tokio::io::duplex(8192);
    let (client_r, client_w) = tokio::io::split(client);
    let (server_r, mut writer) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        let initialize = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"id": initialize["id"], "result": {"protocolVersion": 1, "agentCapabilities": {}}}),
        )
        .await;
        let new = read_frame(&mut lines).await;
        write_frame(
            &mut writer,
            &json!({"method": "session/update", "params": {"sessionId": "s", "update": {
                "sessionUpdate": "available_commands_update",
                "availableCommands": [{"name": "goal"}, {"name": "compact", "description": "Compact the conversation now"}]
            }}}),
        )
        .await;
        write_frame(
            &mut writer,
            &json!({"id": new["id"], "result": {"sessionId": "s", "models": {"currentModelId": "m-1"}}}),
        )
        .await;
        let prompt = read_frame(&mut lines).await;
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "/compact");
        write_frame(
            &mut writer,
            &json!({"id": prompt["id"], "result": {"stopReason": "end_turn"}}),
        )
        .await;
    });
    let config = SessionConfig {
        instructions: vec![Instruction {
            key: "s1code".into(),
            text: "Follow the plan.".into(),
        }],
        ..base_config()
    };
    let mut handle = session::start_io(
        AcpProfile::generic(),
        config,
        client_w,
        BufReader::new(client_r),
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { .. })
    ));
    handle.send(DriverCommand::prompt("/compact"));
    let mut compacted = false;
    loop {
        match handle.events.recv().await.unwrap() {
            DriverEvent::Tool {
                status: ItemStatus::Completed,
                body: ItemBody::Generic { tool, .. },
                ..
            } if tool == "context_compaction" => compacted = true,
            DriverEvent::TurnEnded { stop, usage, .. } => {
                assert_eq!(stop, StopReason::EndTurn);
                assert_eq!(usage.model_id.as_deref(), Some("m-1"));
                break;
            }
            _ => {}
        }
    }
    assert!(compacted);
    server.await.unwrap();
}
