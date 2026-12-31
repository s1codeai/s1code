use std::time::Duration;

use s1_acp::{AcpProfile, AcpProvider, session};
use s1_protocol::attachment::{Attachment, AttachmentKind};
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::instructions::{
    ACP_DEFAULT_MODE_INSTRUCTIONS, ACP_DEFERRED_PROXY_INSTRUCTIONS, ACP_PLAN_MODE_INSTRUCTIONS,
};
#[cfg(unix)]
use s1_provider::testing::install_script;
use s1_provider::testing::{AgentEnd, pipe, ready, turn_ended, until, user_prompt};
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, Env, Instruction, JsonLines, LaunchCommand,
    McpServerConfig, Prompt, Provider, SavedAttachment, SessionConfig,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

fn base_config() -> SessionConfig {
    SessionConfig::new("t-1", "/tmp", "fake-acp")
}

async fn respond(agent: &mut AgentEnd, request: &Value, result: Value) {
    let response = json!({"jsonrpc": "2.0", "id": request["id"], "result": result});
    agent.write(&response).await;
}

async fn handshake(agent: &mut AgentEnd, hello: Value, session: Value) {
    let initialize = agent.read().await;
    respond(agent, &initialize, hello).await;
    let new = agent.read().await;
    respond(agent, &new, session).await;
}

#[tokio::test]
async fn additional_directories_follow_agent_capabilities_on_session_setup() {
    let recording = |text: &str| serde_json::from_str::<Value>(text).unwrap()["initialize"].clone();
    let advertised = recording(include_str!("fixtures/opencode-turn.json"));
    let mut load_only = advertised.clone();
    load_only["agentCapabilities"]["sessionCapabilities"]
        .as_object_mut()
        .unwrap()
        .remove("resume");
    let agy = recording(include_str!("fixtures/agy-discovery.json"));
    let dsh = recording(include_str!("fixtures/dsh-discovery.json"));
    for (hello, profile, previous, method, supported) in [
        (
            advertised.clone(),
            AcpProfile::generic(),
            None,
            "session/new",
            true,
        ),
        (
            advertised.clone(),
            AcpProfile::generic(),
            Some("previous"),
            "session/resume",
            true,
        ),
        (
            load_only,
            AcpProfile::generic(),
            Some("previous"),
            "session/load",
            true,
        ),
        (
            agy,
            AcpProfile::agy(),
            Some("previous"),
            "session/resume",
            false,
        ),
        (
            dsh,
            AcpProfile::dsh(),
            Some("previous"),
            "session/resume",
            false,
        ),
    ] {
        let (mut agent, w, r) = pipe();
        let mut config = base_config();
        config.extra_roots = vec![std::env::temp_dir().join("shared folder")];
        config.resume = previous.map(str::to_owned);
        let expected = supported.then(|| json!(config.extra_roots));
        let (handle, ()) = tokio::join!(session::start_io(profile, config, w, r), async {
            let initialize = agent.read().await;
            respond(&mut agent, &initialize, hello).await;
            let setup = agent.read().await;
            assert_eq!(setup["method"], method);
            assert_eq!(
                setup["params"].get("additionalDirectories"),
                expected.as_ref()
            );
            respond(&mut agent, &setup, json!({"sessionId":"current"})).await;
        });
        handle.unwrap();
    }
}

#[tokio::test]
async fn attachments_are_named_by_path_and_shown_only_as_media_the_agent_accepts() {
    let dir = tempfile::tempdir().unwrap();
    let saved = |kind, name: &str, mime: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        SavedAttachment {
            attachment: Attachment {
                kind,
                id: name.into(),
                name: name.into(),
                mime_type: mime.into(),
                size_bytes: bytes.len() as u64,
                source: None,
            },
            path: Some(path),
            text: None,
        }
    };
    let attachments = vec![
        saved(AttachmentKind::Image, "shot.png", "image/png", b"GIF89a"),
        saved(AttachmentKind::File, "data.zip", "application/zip", b"PK"),
    ];
    let legacy = json!({"agentCapabilities": {"promptCapabilities": {"image": true}}});
    let current =
        json!({"info": {"name": "v2"}, "capabilities": {"session": {"prompt": {"image": {}}}}});
    for (hello, sees) in [(legacy, true), (current, true), (json!({}), false)] {
        let (mut agent, w, r) = pipe();
        let (handle, ()) = tokio::join!(
            session::start_io(AcpProfile::generic(), base_config(), w, r),
            handshake(&mut agent, hello, json!({"sessionId": "s-1"}))
        );
        let handle = handle.unwrap();
        handle.send(DriverCommand::Prompt(Prompt {
            text: "Look".into(),
            attachments: attachments.clone(),
            ..Prompt::default()
        }));
        let request = agent.read().await;
        let blocks = request["params"]["prompt"].as_array().unwrap();
        let text = blocks[0]["text"].as_str().unwrap();
        for saved in &attachments {
            let path = saved.path.as_ref().unwrap().display().to_string();
            assert!(text.contains(&format!("is saved at: {path}]")), "{text}");
        }
        let images: Vec<_> = blocks.iter().filter(|b| b["type"] == "image").collect();
        if sees {
            assert_eq!(
                images,
                [&json!({"type": "image", "data": "R0lGODlh", "mimeType": "image/gif"})]
            );
        } else {
            assert!(images.is_empty());
        }
    }
}

#[tokio::test]
async fn negotiates_legacy_and_v2_responses_in_one_initialize() {
    for is_v2 in [false, true] {
        assert_negotiated_turn(is_v2).await;
    }
}

async fn assert_negotiated_turn(is_v2: bool) {
    let (mut agent, client_w, client_r) = pipe();

    let server = tokio::spawn(async move {
        let init_v2 = agent.read().await;
        assert_eq!(init_v2["method"], "initialize");
        assert_eq!(init_v2["params"]["protocolVersion"], 2);
        assert_eq!(init_v2["params"]["info"]["name"], "s1code");
        assert_eq!(init_v2["params"]["clientInfo"], init_v2["params"]["info"]);
        let info = if is_v2 {
            json!({"protocolVersion": 2, "info": {"name": "Fixture", "version": "1"}})
        } else {
            json!({"protocolVersion": 2, "agentCapabilities": {}})
        };
        respond(&mut agent, &init_v2, json!(info)).await;

        let new_sess = agent.read().await;
        assert_eq!(new_sess["method"], "session/new");
        respond(&mut agent, &new_sess, json!({"sessionId": "s-1"})).await;

        let prompt = agent.read().await;
        assert_eq!(prompt["method"], "session/prompt");
        let sent = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
        assert!(sent.starts_with("<s1code_instructions>\n## s1code interaction mode: Default"));
        assert!(!sent.contains("tool_search"));
        assert!(sent.ends_with("</s1code_instructions>\n\n<user_request>\nHello\n</user_request>"));

        agent.write(&json!({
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
            agent.write(&json!({"method": "session/update", "params": {
                "sessionId": "s-1", "update": {"sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"}
            }})).await;
            json!({})
        } else {
            json!({"stopReason": "end_turn"})
        };
        respond(&mut agent, &prompt, json!(result)).await;
    });

    let mut handle = session::start_io(AcpProfile::generic(), base_config(), client_w, client_r)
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
    let (mut agent, client_w, client_r) = pipe();

    let fixture_init = turn["initialize"].clone();
    let fixture_sess = fixture["session_new"].clone();
    let server = tokio::spawn(async move {
        let init = agent.read().await;
        respond(&mut agent, &init, json!(fixture_init)).await;

        let resume = agent.read().await;
        assert_eq!(resume["method"], "session/resume");
        assert_eq!(resume["params"]["sessionId"], "prev-session");
        assert_eq!(resume["params"]["mcpServers"][0]["type"], "http");
        assert_eq!(resume["params"]["mcpServers"][0]["name"], "s1code");
        assert_eq!(
            resume["params"]["mcpServers"][0]["headers"],
            json!([
                {"name": "Authorization", "value": "Bearer secret"},
                {"name": "s1code-tool-exposure", "value": "deferred-proxy"}
            ])
        );
        respond(&mut agent, &resume, json!(fixture_sess.clone())).await;

        let set_model = agent.read().await;
        assert_eq!(set_model["method"], "session/set_config_option");
        assert_eq!(set_model["params"]["configId"], "model");
        assert_eq!(
            set_model["params"]["value"],
            "[\"deepseek-official\",\"deepseek-v4-flash\"]"
        );
        respond(
            &mut agent,
            &set_model,
            json!({"configOptions": fixture_sess["configOptions"]}),
        )
        .await;

        let set_effort = agent.read().await;
        assert_eq!(set_effort["method"], "session/set_config_option");
        assert_eq!(set_effort["params"]["configId"], "reasoning_effort");
        assert_eq!(set_effort["params"]["value"], "max");
        respond(&mut agent, &set_effort, json!({"configOptions": []})).await;

        let prompt = agent.read().await;
        assert_eq!(prompt["method"], "session/prompt");
        let sent = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
        assert_eq!(
            sent,
            format!(
                "<s1code_instructions>\n{ACP_DEFAULT_MODE_INSTRUCTIONS}\n\nUse tools wisely.\n\n{ACP_DEFERRED_PROXY_INSTRUCTIONS}\n</s1code_instructions>\n\n<user_request>\nDo work\n</user_request>"
            )
        );
        for update in turn["updates"].as_array().unwrap() {
            agent
                .write(&json!({"method": "session/update", "params": {
                    "sessionId": "prev-session", "update": update
                }}))
                .await;
        }
        respond(&mut agent, &prompt, json!(turn["prompt_result"])).await;

        let close = agent.read().await;
        assert_eq!(close["method"], "session/close");
        respond(&mut agent, &close, json!({})).await;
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
        unasked_tools: vec![],
        timeout: Duration::from_secs(60),
    });
    cfg.instructions = vec![Instruction {
        key: "orch".into(),
        text: "Use tools wisely.".into(),
    }];

    let mut handle = session::start_io(AcpProfile::dsh(), cfg, client_w, client_r)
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
    let (mut agent, client_w, client_r) = pipe();

    let server = tokio::spawn(async move {
        let init = agent.read().await;
        respond(
            &mut agent,
            &init,
            json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
        )
        .await;

        let load = agent.read().await;
        assert_eq!(load["method"], "session/load");
        agent.write(&json!({"jsonrpc": "2.0", "id": load["id"], "error": {"code": -32000, "message": "not found"}}),
        )
        .await;

        let new_sess = agent.read().await;
        assert_eq!(new_sess["method"], "session/new");
        respond(&mut agent, &new_sess, json!({"sessionId": "s-2"})).await;

        let prompt = agent.read().await;
        agent.write(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s-2", "update": edits[0]}}),
        )
        .await;
        agent
            .write(&json!({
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
            }))
            .await;

        let reply = agent.read().await;
        assert_eq!(reply["id"], 99);
        assert_eq!(reply["result"]["outcome"]["optionId"], "allow-once");

        agent.write(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s-2", "update": edits.last().unwrap()}}),
        )
        .await;
        respond(&mut agent, &prompt, json!({"stopReason": "end_turn"})).await;

        let prompt2 = agent.read().await;
        agent
            .write(&json!({
                "jsonrpc": "2.0",
                "id": 100,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "s-2",
                    "toolCall": {"toolCallId": "del-1", "kind": "delete", "title": "rm file"},
                    "options": [{"optionId": "allow-once", "kind": "allow_once"}]
                }
            }))
            .await;

        let cancel = agent.read().await;
        assert_eq!(cancel["method"], "session/cancel");
        let cancelled_perm = agent.read().await;
        assert_eq!(cancelled_perm["id"], 100);
        assert_eq!(cancelled_perm["result"]["outcome"]["outcome"], "cancelled");
        respond(&mut agent, &prompt2, json!({"stopReason": "cancelled"})).await;
    });

    let mut cfg = base_config();
    cfg.resume = Some("missing-id".into());
    let mut handle = session::start_io(AcpProfile::generic(), cfg, client_w, client_r)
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
    let steer = user_prompt("mid-turn steer");
    let mut rejected = false;
    let mut withdrew = false;
    while let Some(event) = handle.events.recv().await {
        match event {
            DriverEvent::Approval(_) => {
                handle.send(DriverCommand::Prompt(steer.clone()));
                handle.send(DriverCommand::Interrupt);
            }
            DriverEvent::SteerRejected(prompt) => {
                assert_eq!(prompt, steer);
                rejected = true;
            }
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
    assert!(withdrew && rejected);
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
    let (mut agent, client_w, client_r) = pipe();
    let server = tokio::spawn(async move {
        handshake(
            &mut agent,
            json!({"protocolVersion": 1}),
            json!({
                "sessionId": "session",
                "models": {"availableModels": [{"modelId": "fixture", "name": "Fixture"}]},
                "modes": {"availableModes": [{"id": "default", "name": "Default"}]}
            }),
        )
        .await;
        for (method, failure) in [
            ("session/set_mode", "Mode unavailable"),
            ("session/set_model", "Model unavailable"),
            ("session/prompt", "Provider quota exhausted"),
        ] {
            let mode = agent.read().await;
            assert_eq!(mode["method"], "session/set_mode");
            agent
                .write(&json!({"method": "session/update", "params": {
                    "sessionId": "session", "update": {"sessionUpdate": "agent_thought_chunk",
                    "content": {"type": "text", "text": "Preparing turn"}}
                }}))
                .await;
            let mut request = mode;
            for next in ["session/set_model", "session/prompt"] {
                if request["method"] == method {
                    break;
                }
                respond(&mut agent, &request, json!({})).await;
                request = agent.read().await;
                assert_eq!(request["method"], next);
            }
            assert_eq!(request["method"], method);
            agent
                .write(&json!({"id": request["id"], "error": {"code": -32603, "message": failure}}))
                .await;
        }
        assert_eq!(agent.try_read().await, None);
    });

    let mut config = base_config();
    config.model = Some("fixture".into());
    let mut handle = session::start_io(AcpProfile::agy(), config, client_w, client_r)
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
    let (mut agent, client_w, client_r) = pipe();
    let server =
        tokio::spawn(async move {
            handshake(
                &mut agent,
                json!({"protocolVersion": 1}),
                json!({"sessionId": "session"}),
            )
            .await;
            let prompt = agent.read().await;
            let options = json!([
                {"optionId": "allow-once", "name": "Allow once", "kind": "allow_once"},
                {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"}
            ]);
            agent.write(&json!({"id": 7, "method": "session/request_permission", "params": {
                "sessionId": "session",
                "toolCall": {"toolCallId": "edit", "kind": "edit", "locations": [{"path": inside}]},
                "options": options
            }}),
        )
        .await;
            let allowed = agent.read().await;
            assert_eq!(allowed["id"], 7);
            assert_eq!(allowed["result"]["outcome"]["optionId"], "allow-once");
            agent.write(&json!({"id": 8, "method": "session/request_permission", "params": {
                "sessionId": "session",
                "toolCall": {"toolCallId": "run", "kind": "execute", "title": "rm -rf build"},
                "options": options
            }}),
        )
        .await;
            let answered = agent.read().await;
            assert_eq!(answered["id"], 8);
            assert_eq!(answered["result"]["outcome"]["optionId"], "reject-once");
            respond(&mut agent, &prompt, json!({"stopReason": "end_turn"})).await;
        });

    let config = SessionConfig {
        cwd: workspace.path().to_path_buf(),
        mode: PermissionMode::AutoAcceptEdits,
        ..base_config()
    };
    let mut handle = session::start_io(AcpProfile::generic(), config, client_w, client_r)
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
    let (mut agent, client_w, client_r) = pipe();
    let server = tokio::spawn(async move {
        let initialize = agent.read().await;
        respond(&mut agent, &initialize, json!(fixture["initialize"])).await;
        let new = agent.read().await;
        assert_eq!(new["method"], "session/new");
        respond(&mut agent, &new, json!({"sessionId":"session"})).await;
        let prompt = agent.read().await;
        for update in fixture["updates"].as_array().unwrap() {
            agent
                .write(&json!({"method":"session/update","params":{
                    "sessionId":"session","update":update
                }}))
                .await;
        }
        respond(&mut agent, &prompt, json!(fixture["prompt_result"])).await;
    });
    let mut handle = session::start_io(AcpProfile::generic(), base_config(), client_w, client_r)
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
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("deleted");
    let executable = install_script(
        dir.path(),
        "probe-agent",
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
    );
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
        dsh.launch(PermissionMode::ApprovalRequired).env,
        Some(("DSH_PERMISSION_MODE", "read-only"))
    );
    assert_eq!(
        dsh.launch(PermissionMode::AutoAcceptEdits).env,
        Some(("DSH_PERMISSION_MODE", "workspace-write"))
    );
    assert_eq!(
        dsh.launch(PermissionMode::Auto).env,
        Some(("DSH_PERMISSION_MODE", "workspace-write"))
    );
    assert_eq!(
        dsh.launch(PermissionMode::FullAccess).env,
        Some(("DSH_PERMISSION_MODE", "danger-full-access"))
    );
    assert_eq!(
        AcpProfile::generic().launch(PermissionMode::FullAccess).env,
        None
    );
}

#[tokio::test]
async fn dsh_reopens_for_a_mode_change_without_losing_the_next_prompt() {
    for in_turn in [false, true] {
        let (mut before, old_writer, old_reader) = pipe();
        let (mut after, writer, reader) = pipe();
        let mut pipes = vec![(writer, reader), (old_writer, old_reader)];
        let (launched, mut launches) = mpsc::unbounded_channel();
        let launch = move |config: &SessionConfig| {
            launched.send((config.mode, config.resume.clone())).unwrap();
            let (writer, reader) = pipes.pop().expect("only one relaunch");
            Ok((JsonLines::new(writer, reader), None))
        };
        let config = SessionConfig {
            mode: PermissionMode::AutoAcceptEdits,
            ..base_config()
        };
        let hello = json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}});
        let (opened, ()) = tokio::join!(
            session::start_with(AcpProfile::dsh(), config, launch),
            handshake(&mut before, hello.clone(), json!({"sessionId": "session"}))
        );
        let mut handle = opened.unwrap();
        ready(&mut handle).await;

        let mut running = None;
        if in_turn {
            handle.send(DriverCommand::prompt("First"));
            running = Some(before.read().await);
        }
        handle.send(DriverCommand::SetMode(PermissionMode::Auto));
        handle.send(DriverCommand::SetMode(PermissionMode::ApprovalRequired));
        if let Some(prompt) = running {
            let steer = user_prompt("Steer");
            handle.send(DriverCommand::Prompt(steer.clone()));
            until(&mut handle, |event| {
                *event == DriverEvent::SteerRejected(steer.clone())
            })
            .await;
            respond(&mut before, &prompt, json!({"stopReason": "end_turn"})).await;
            until(&mut handle, turn_ended).await;
        }
        handle.send(DriverCommand::prompt("Next"));

        let initialize = after.read().await;
        respond(&mut after, &initialize, hello).await;
        let session = after.read().await;
        let method = ["session/new", "session/load"][usize::from(in_turn)];
        assert_eq!(session["method"], method);
        respond(&mut after, &session, json!({"sessionId": "session"})).await;
        let prompt = after.read().await;
        assert_eq!(prompt["method"], "session/prompt");
        let sent = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
        assert!(sent.contains("Next"), "{sent}");
        respond(&mut after, &prompt, json!({"stopReason": "end_turn"})).await;
        let events = until(&mut handle, turn_ended).await;
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, DriverEvent::Exited { .. })),
            "{events:?}"
        );
        assert_eq!(before.try_read().await, None);
        let resumed = in_turn.then(|| "session".to_owned());
        for launch in [
            (PermissionMode::AutoAcceptEdits, None),
            (PermissionMode::ApprovalRequired, resumed),
        ] {
            assert_eq!(launches.recv().await, Some(launch));
        }
    }
}

#[tokio::test]
async fn advertised_compact_runs_unwrapped_and_reports_a_compaction_row() {
    let (mut agent, client_w, client_r) = pipe();
    let server = tokio::spawn(async move {
        let initialize = agent.read().await;
        respond(
            &mut agent,
            &initialize,
            json!({"protocolVersion": 1, "agentCapabilities": {}}),
        )
        .await;
        let new = agent.read().await;
        agent.write(&json!({"method": "session/update", "params": {"sessionId": "s", "update": {
                "sessionUpdate": "available_commands_update",
                "availableCommands": [{"name": "goal"}, {"name": "compact", "description": "Compact the conversation now"}]
            }}}),
        )
        .await;
        respond(
            &mut agent,
            &new,
            json!({"sessionId": "s", "models": {"currentModelId": "m-1"}}),
        )
        .await;
        let prompt = agent.read().await;
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "/compact");
        respond(&mut agent, &prompt, json!({"stopReason": "end_turn"})).await;
    });
    let config = SessionConfig {
        instructions: vec![Instruction {
            key: "s1code".into(),
            text: "Follow the plan.".into(),
        }],
        ..base_config()
    };
    let mut handle = session::start_io(AcpProfile::generic(), config, client_w, client_r)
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
                body,
                ..
            } if body.is_compaction() => compacted = true,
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

#[test]
fn agy_profile_exposes_full_access_mapped_to_default_mode() {
    let agy = AcpProfile::agy();
    assert_eq!(
        agy.capabilities.permission_modes,
        vec![
            PermissionMode::ApprovalRequired,
            PermissionMode::AutoAcceptEdits,
            PermissionMode::Auto,
            PermissionMode::FullAccess,
        ]
    );
    assert_eq!(
        agy.mode_id(PermissionMode::ApprovalRequired),
        Some("default")
    );
    assert_eq!(
        agy.mode_id(PermissionMode::AutoAcceptEdits),
        Some("accept-edits")
    );
    assert_eq!(agy.mode_id(PermissionMode::Auto), Some("auto"));
    assert_eq!(agy.mode_id(PermissionMode::FullAccess), Some("default"));
    assert_eq!(agy.launch(PermissionMode::FullAccess).env, None);
}

#[tokio::test]
async fn agy_full_access_auto_approves_and_switches_modes_without_restarting() {
    let (mut agent, client_w, client_r) = pipe();
    let server = tokio::spawn(async move {
        handshake(
            &mut agent,
            json!({"protocolVersion": 1}),
            json!({
                "sessionId": "agy-s1",
                "modes": {
                    "availableModes": [
                        {"id": "default", "name": "Default"},
                        {"id": "accept-edits", "name": "Accept Edits"},
                        {"id": "auto", "name": "Auto"},
                        {"id": "plan", "name": "Plan"}
                    ]
                }
            }),
        )
        .await;

        let options = json!([
            {"optionId": "allow-once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "reject-once", "name": "Reject", "kind": "reject_once"}
        ]);

        let set_mode = agent.read().await;
        assert_eq!(set_mode["method"], "session/set_mode");
        assert_eq!(set_mode["params"]["modeId"], "default");
        respond(&mut agent, &set_mode, json!({})).await;

        let prompt1 = agent.read().await;
        assert_eq!(prompt1["method"], "session/prompt");
        assert!(
            prompt1["params"]["prompt"][1]["text"]
                .as_str()
                .unwrap()
                .starts_with("<runtime_info>In case you're asked: you are running in s1code through the Antigravity harness")
        );
        agent
            .write(&json!({
                "id": 21,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "agy-s1",
                    "toolCall": {"toolCallId": "cmd-1", "kind": "execute", "title": "cargo test"},
                    "options": options
                }
            }))
            .await;
        let auto_reply = agent.read().await;
        assert_eq!(auto_reply["id"], 21);
        assert_eq!(auto_reply["result"]["outcome"]["outcome"], "selected");
        assert_eq!(auto_reply["result"]["outcome"]["optionId"], "allow-once");
        respond(&mut agent, &prompt1, json!({"stopReason": "end_turn"})).await;

        let set_auto = agent.read().await;
        assert_eq!(set_auto["method"], "session/set_mode");
        assert_eq!(set_auto["params"]["modeId"], "auto");
        respond(&mut agent, &set_auto, json!({})).await;

        let prompt2 = agent.read().await;
        assert_eq!(prompt2["method"], "session/prompt");
        assert_eq!(prompt2["params"]["prompt"].as_array().unwrap().len(), 1);
        agent
            .write(&json!({
                "id": 22,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "agy-s1",
                    "toolCall": {"toolCallId": "cmd-2", "kind": "execute", "title": "rm -rf target"},
                    "options": options
                }
            }))
            .await;
        let denied = agent.read().await;
        assert_eq!(denied["id"], 22);
        assert_eq!(denied["result"]["outcome"]["optionId"], "reject-once");

        let mid_turn_mode = agent.read().await;
        assert_eq!(mid_turn_mode["method"], "session/set_mode");
        assert_eq!(mid_turn_mode["params"]["modeId"], "default");
        respond(&mut agent, &mid_turn_mode, json!({})).await;

        agent
            .write(&json!({
                "id": 23,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "agy-s1",
                    "toolCall": {"toolCallId": "cmd-3", "kind": "execute", "title": "echo ok"},
                    "options": options
                }
            }))
            .await;
        let mid_turn_auto = agent.read().await;
        assert_eq!(mid_turn_auto["id"], 23);
        assert_eq!(mid_turn_auto["result"]["outcome"]["optionId"], "allow-once");
        respond(&mut agent, &prompt2, json!({"stopReason": "end_turn"})).await;

        let set_approval = agent.read().await;
        assert_eq!(set_approval["method"], "session/set_mode");
        assert_eq!(set_approval["params"]["modeId"], "default");
        respond(&mut agent, &set_approval, json!({})).await;

        let prompt3 = agent.read().await;
        assert_eq!(prompt3["method"], "session/prompt");
        agent
            .write(&json!({
                "id": 24,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "agy-s1",
                    "toolCall": {"toolCallId": "edit-1", "kind": "edit", "title": "Edit lib.rs"},
                    "options": options
                }
            }))
            .await;
        let approved = agent.read().await;
        assert_eq!(approved["id"], 24);
        assert_eq!(approved["result"]["outcome"]["optionId"], "allow-once");
        respond(&mut agent, &prompt3, json!({"stopReason": "end_turn"})).await;
    });

    let config = SessionConfig {
        mode: PermissionMode::FullAccess,
        ..base_config()
    };
    let mut handle = session::start_io(AcpProfile::agy(), config, client_w, client_r)
        .await
        .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { native_id }) if native_id == "agy-s1"
    ));

    handle.send(DriverCommand::prompt("Turn 1"));
    loop {
        match handle.events.recv().await {
            Some(DriverEvent::Approval(_)) => panic!("full access should auto-approve"),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                failure: None,
                ..
            }) => break,
            Some(DriverEvent::Exited { detail }) => panic!("unexpected exit: {detail}"),
            Some(_) => {}
            None => panic!("session closed"),
        }
    }

    handle.send(DriverCommand::SetMode(PermissionMode::Auto));
    handle.send(DriverCommand::prompt("Turn 2"));
    let mut saw_auto_approval = false;
    loop {
        match handle.events.recv().await {
            Some(DriverEvent::Approval(req)) => {
                assert!(
                    !saw_auto_approval,
                    "mid-turn full access should auto-approve"
                );
                assert_eq!(req.request_key, "22");
                saw_auto_approval = true;
                handle.send(DriverCommand::Answer {
                    request_key: req.request_key,
                    decision: Decision::Deny,
                });
                handle.send(DriverCommand::SetMode(PermissionMode::FullAccess));
            }
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                failure: None,
                ..
            }) => break,
            Some(DriverEvent::Exited { detail }) => panic!("unexpected exit: {detail}"),
            Some(_) => {}
            None => panic!("session closed"),
        }
    }
    assert!(saw_auto_approval);

    handle.send(DriverCommand::SetMode(PermissionMode::ApprovalRequired));
    handle.send(DriverCommand::prompt("Turn 3"));
    let mut saw_approval_required = false;
    loop {
        match handle.events.recv().await {
            Some(DriverEvent::Approval(req)) => {
                assert_eq!(req.request_key, "24");
                saw_approval_required = true;
                handle.send(DriverCommand::Answer {
                    request_key: req.request_key,
                    decision: Decision::AllowOnce,
                });
            }
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                failure: None,
                ..
            }) => break,
            Some(DriverEvent::Exited { detail }) => panic!("unexpected exit: {detail}"),
            Some(_) => {}
            None => panic!("session closed"),
        }
    }
    assert!(saw_approval_required);

    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}

async fn background_session(profile: AcpProfile, hello: Value) -> (AgentEnd, DriverHandle) {
    let (mut agent, writer, reader) = pipe();
    let (opened, ()) = tokio::join!(
        session::start_io(profile, base_config(), writer, reader),
        handshake(&mut agent, hello, json!({"sessionId":"s1"}))
    );
    let mut handle = opened.unwrap();
    ready(&mut handle).await;
    (agent, handle)
}

#[tokio::test]
async fn recorded_dsh_job_tools_complete_without_publishing_a_controllable_task() {
    let discovery: Value =
        serde_json::from_str(include_str!("fixtures/dsh-discovery.json")).unwrap();
    let turns: [Value; 2] =
        serde_json::from_str(include_str!("fixtures/dsh-background.json")).unwrap();
    for profile in [AcpProfile::dsh(), AcpProfile::generic(), AcpProfile::agy()] {
        let (mut agent, mut handle) =
            background_session(profile, discovery["initialize"].clone()).await;
        for (turn, text) in turns
            .iter()
            .zip(["Start a job", "List, read, stop and list it"])
        {
            handle.send(DriverCommand::prompt(text));
            let prompt = agent.read().await;
            assert_eq!(prompt["method"], "session/prompt");
            let updates = turn["updates"].as_array().unwrap();
            for update in updates {
                let params = json!({"sessionId":"s1","update":update});
                agent
                    .write(&json!({"method":"session/update","params":params}))
                    .await;
            }
            respond(&mut agent, &prompt, turn["prompt_result"].clone()).await;
            let events = until(&mut handle, turn_ended).await;
            let (end, tools) = events.split_last().unwrap();
            assert!(matches!(
                end,
                DriverEvent::TurnEnded {
                    stop: StopReason::EndTurn,
                    ..
                }
            ));
            assert_eq!(tools.len(), updates.len(), "{events:?}");
            for (event, update) in tools.iter().zip(updates) {
                let DriverEvent::Tool {
                    key, status, body, ..
                } = event
                else {
                    panic!("expected only ACP tool events, got {event:?}");
                };
                assert_eq!(key, &update["toolCallId"]);
                if let Some(content) = update.get("content") {
                    assert_eq!(*status, ItemStatus::Completed);
                    assert!(
                        matches!(body, ItemBody::Generic {result: Some(result), ..} if result == content)
                    );
                } else {
                    assert_eq!(*status, ItemStatus::Running);
                }
            }
        }
        handle.send(DriverCommand::Shutdown);
        let close = agent.read().await;
        assert_eq!(close["method"], "session/close");
        respond(&mut agent, &close, json!({})).await;
    }
}

#[tokio::test]
async fn background_calls_outlive_settlement_and_cancel_on_idle_stop() {
    for profile in [AcpProfile::generic(), AcpProfile::agy(), AcpProfile::dsh()] {
        assert_detached_call_lifecycle(profile.clone(), false).await;
        assert_detached_call_lifecycle(profile, true).await;
    }
}

async fn assert_detached_call_lifecycle(profile: AcpProfile, can_close: bool) {
    use s1_protocol::task::BackgroundKind;
    let mut hello = json!({"protocolVersion":1});
    if can_close {
        hello["agentCapabilities"] = json!({"sessionCapabilities":{"close":{}}});
    }
    let (mut agent, mut handle) = background_session(profile, hello).await;
    handle.send(DriverCommand::prompt("Run checks"));
    let prompt = agent.read().await;
    for (id, status) in [
        ("a", "pending"),
        ("b", "in_progress"),
        ("c", "completed"),
        ("d", "requiresAction"),
    ] {
        agent.write(&json!({"method":"session/update","params":{"sessionId":"s1","update":{
            "sessionUpdate":"tool_call","toolCallId":id,"title":"Check","rawInput":{"command":"make"},
            "status":status}}})).await;
    }
    respond(&mut agent, &prompt, json!({"stopReason":"end_turn"})).await;
    let events = until(&mut handle, turn_ended).await;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(tasks)
        if tasks.iter().map(|t| &*t.task_id).collect::<Vec<_>>() == ["a","b"]
        && tasks.iter().all(|t| t.kind == BackgroundKind::Command && t.auto_awaited
            && t.description.as_deref() == Some("Check") && t.command.as_deref() == Some("make"))))
    );
    agent
        .write(
            &json!({"method":"session/update","params":{"sessionId":"s1","update":{
        "sessionUpdate":"tool_call_update","toolCallId":"b","kind":"execute",
        "content":[{"type":"content","content":{"type":"text","text":"ready"}}]}}}),
        )
        .await;
    let updates = until(
        &mut handle,
        |event| matches!(event, DriverEvent::Tool {key,..} if key == "b"),
    )
    .await;
    assert!(
        updates
            .iter()
            .any(|event| matches!(event, DriverEvent::Tool {
        body:s1_protocol::item::ItemBody::ExecCommand {command, output,..},
        status:s1_protocol::item::ItemStatus::Running, ..
    } if command == "make" && output.head == "ready")),
        "{updates:?}"
    );
    handle.send(DriverCommand::prompt("Continue while both checks run"));
    let follow = agent.read().await;
    assert_eq!(follow["method"], "session/prompt");
    agent
        .write(
            &json!({"method":"session/update","params":{"sessionId":"s1","update":{
        "sessionUpdate":"tool_call_update","toolCallId":"b","status":"completed"}}}),
        )
        .await;
    until(&mut handle, |event| {
        matches!(event, DriverEvent::BackgroundTasks(tasks)
        if tasks.len() == 1 && tasks[0].task_id == "a")
    })
    .await;
    respond(&mut agent, &follow, json!({"stopReason":"end_turn"})).await;
    let follow = until(&mut handle, turn_ended).await;
    assert!(
        !follow
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(_))),
        "{follow:?}"
    );
    handle.send(DriverCommand::Interrupt);
    let cancel = agent.read().await;
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], "s1");
    if can_close {
        let close = agent.read().await;
        assert_eq!(close["method"], "session/close");
        assert_eq!(close["params"]["sessionId"], "s1");
        respond(&mut agent, &close, json!({})).await;
    }
    until(
        &mut handle,
        |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
    )
    .await;
    assert!(agent.try_read().await.is_none());
}

#[tokio::test]
async fn v2_process_exit_preserves_detached_tools_for_the_loss_note() {
    let hello = json!({"protocolVersion":2,"info":{"name":"fixture","version":"1"}});
    let (mut agent, mut handle) = background_session(AcpProfile::generic(), hello).await;
    handle.send(DriverCommand::prompt("Run"));
    let prompt = agent.read().await;
    respond(&mut agent, &prompt, json!({})).await;
    for update in [
        json!({"sessionUpdate":"tool_call","toolCallId":"work","status":"in_progress"}),
        json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
    ] {
        agent
            .write(&json!({"method":"session/update","params":{"sessionId":"s1","update":update}}))
            .await;
    }
    let settled = until(&mut handle, turn_ended).await;
    assert!(settled.iter().any(
        |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks[0].task_id == "work")
    ));
    drop(agent);
    let closed = until(&mut handle, |event| {
        matches!(event, DriverEvent::Exited { .. })
    })
    .await;
    assert!(
        !closed
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty())),
        "{closed:?}"
    );
}

fn mounted(config: SessionConfig) -> SessionConfig {
    SessionConfig {
        mcp: Some(McpServerConfig {
            name: "s1code".into(),
            direct_name: "s1code-direct".into(),
            url: "http://127.0.0.1:9999/mcp".into(),
            authorization: "Bearer secret".into(),
            direct_tools: vec![],
            unasked_tools: vec![],
            timeout: Duration::from_secs(60),
        }),
        instructions: vec![Instruction {
            key: "orch".into(),
            text: "Use tools wisely.".into(),
        }],
        ..config
    }
}

async fn run_prompt(handle: &mut DriverHandle, text: &str) -> StopReason {
    handle.send(DriverCommand::prompt(text));
    loop {
        if let DriverEvent::TurnEnded { stop, .. } = handle.events.recv().await.unwrap() {
            return stop;
        }
    }
}

#[tokio::test]
async fn agy_reaches_mcp_through_the_stdio_bridge_in_proxy_mode() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/agy-discovery.json")).unwrap();
    let (mut agent, client_w, client_r) = pipe();
    let server = tokio::spawn(async move {
        let init = agent.read().await;
        respond(&mut agent, &init, fixture["initialize"].clone()).await;
        let new = agent.read().await;
        let bridge = &new["params"]["mcpServers"][0];
        assert_eq!(bridge["args"], json!(["acp-mcp-stdio"]));
        assert!(
            bridge["env"]
                .as_array()
                .unwrap()
                .contains(&json!({"name": "S1_ACP_MCP_TOOL_EXPOSURE", "value": "deferred-proxy"}))
        );
        respond(&mut agent, &new, json!({"sessionId": "agy"})).await;
    });
    let handle = session::start_io(
        AcpProfile::agy(),
        mounted(base_config()),
        client_w,
        client_r,
    )
    .await
    .unwrap();
    server.await.unwrap();
    handle.send(DriverCommand::Shutdown);
}

#[tokio::test]
async fn instructions_return_after_a_mode_change_a_failed_turn_or_a_compaction() {
    let (mut agent, client_w, client_r) = pipe();
    let server = tokio::spawn(async move {
        let initialize = agent.read().await;
        respond(
            &mut agent,
            &initialize,
            json!({"protocolVersion": 1, "agentCapabilities": {"mcpCapabilities": {"http": true}}}),
        )
        .await;
        let new = agent.read().await;
        agent
            .write(
                &json!({"method": "session/update", "params": {"sessionId": "s", "update": {
                    "sessionUpdate": "available_commands_update",
                    "availableCommands": [{"name": "compact", "description": "Compact"}]
                }}}),
            )
            .await;
        respond(&mut agent, &new, json!({"sessionId": "s"})).await;
        let mut sent = Vec::new();
        for outcome in [
            json!({"stopReason": "end_turn"}),
            json!({"stopReason": "end_turn"}),
            json!({"stopReason": "end_turn"}),
            json!({"stopReason": "end_turn"}),
            json!({"stopReason": "cancelled"}),
            json!({"stopReason": "end_turn"}),
            json!({"stopReason": "end_turn"}),
            json!({"stopReason": "end_turn"}),
        ] {
            let prompt = agent.read().await;
            assert_eq!(prompt["method"], "session/prompt");
            sent.push(
                prompt["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
            respond(&mut agent, &prompt, outcome).await;
        }
        sent
    });
    let mut handle = session::start_io(
        AcpProfile::generic(),
        mounted(base_config()),
        client_w,
        client_r,
    )
    .await
    .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { .. })
    ));
    for text in ["First", "Second", "/goal next"] {
        run_prompt(&mut handle, text).await;
    }
    handle.send(DriverCommand::SetInteractionMode(
        s1_protocol::task::InteractionMode::Plan,
    ));
    assert_eq!(
        run_prompt(&mut handle, "Plan it").await,
        StopReason::EndTurn
    );
    handle.send(DriverCommand::SetInteractionMode(
        s1_protocol::task::InteractionMode::Default,
    ));
    assert_eq!(
        run_prompt(&mut handle, "Build it").await,
        StopReason::Cancelled
    );
    run_prompt(&mut handle, "Build it again").await;
    run_prompt(&mut handle, "/compact").await;
    run_prompt(&mut handle, "After compaction").await;
    handle.send(DriverCommand::Shutdown);
    let sent = server.await.unwrap();

    let wrapped = |mode: &str, text: &str| {
        format!(
            "<s1code_instructions>\n{mode}\n\nUse tools wisely.\n\n{ACP_DEFERRED_PROXY_INSTRUCTIONS}\n</s1code_instructions>\n\n<user_request>\n{text}\n</user_request>"
        )
    };
    assert_eq!(
        sent,
        vec![
            wrapped(ACP_DEFAULT_MODE_INSTRUCTIONS, "First"),
            "Second".to_owned(),
            "/goal next".to_owned(),
            wrapped(ACP_PLAN_MODE_INSTRUCTIONS, "Plan it"),
            wrapped(ACP_DEFAULT_MODE_INSTRUCTIONS, "Build it"),
            wrapped(ACP_DEFAULT_MODE_INSTRUCTIONS, "Build it again"),
            "/compact".to_owned(),
            wrapped(ACP_DEFAULT_MODE_INSTRUCTIONS, "After compaction"),
        ]
    );
}

#[tokio::test]
async fn replays_agy_questions_through_elicitation_forms() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/agy-question.json")).unwrap();
    let (mut agent, client_w, client_r) = pipe();
    let recorded = fixture.clone();
    let server = tokio::spawn(async move {
        let init = agent.read().await;
        assert_eq!(
            init["params"]["clientCapabilities"]["elicitation"],
            json!({"form": {}})
        );
        assert_eq!(
            init["params"]["capabilities"]["elicitation"],
            json!({"form": {}})
        );
        respond(&mut agent, &init, json!({"protocolVersion": 1})).await;
        let new = agent.read().await;
        respond(&mut agent, &new, json!({"sessionId": "s-q"})).await;

        let elicit = |id: u64, params: Value| json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": params});
        let mut params = recorded["elicitation"].clone();
        params["sessionId"] = json!("s-q");
        let prompt = agent.read().await;
        for update in recorded["updates"].as_array().unwrap().iter().take(2) {
            agent.write(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s-q", "update": update}})).await;
        }
        agent.write(&elicit(7, params.clone())).await;
        let reply = agent.read().await;
        assert_eq!(reply["id"], 7);
        assert_eq!(reply["result"], recorded["recordedReply"]);
        respond(&mut agent, &prompt, json!({"stopReason": "end_turn"})).await;

        let prompt = agent.read().await;
        let url = json!({"sessionId": "s-q", "mode": "url", "message": "Sign in", "url": "https://x", "elicitationId": "e"});
        agent.write(&elicit(8, url)).await;
        assert_eq!(agent.read().await["result"], json!({"action": "decline"}));
        agent.write(&elicit(9, params)).await;
        let cancel = agent.read().await;
        assert_eq!(cancel["method"], "session/cancel");
        let withdrawn = agent.read().await;
        assert_eq!(withdrawn["id"], 9);
        assert_eq!(withdrawn["result"], json!({"action": "cancel"}));
        respond(&mut agent, &prompt, json!({"stopReason": "cancelled"})).await;
    });

    let mut handle = session::start_io(AcpProfile::agy(), base_config(), client_w, client_r)
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("Ask me"));
    let events = until(&mut handle, |event| {
        matches!(event, DriverEvent::Question { .. })
    })
    .await;
    let Some(DriverEvent::Question {
        request_key,
        tool_key,
        questions,
    }) = events.last()
    else {
        unreachable!()
    };
    assert_eq!(request_key, "7");
    assert_eq!(tool_key.as_deref(), Some("call_11197770700097723741"));
    assert_eq!(questions[0].question, "Which color do you want?");
    handle.send(DriverCommand::AnswerQuestion {
        request_key: request_key.clone(),
        answers: [
            ("q1".to_owned(), vec!["Blue".to_owned()]),
            ("q2".to_owned(), vec!["Small".to_owned()]),
        ]
        .into(),
    });
    until(&mut handle, turn_ended).await;

    handle.send(DriverCommand::prompt("Ask again"));
    until(&mut handle, |event| {
        matches!(event, DriverEvent::Question { .. })
    })
    .await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;
    assert!(events.contains(&DriverEvent::QuestionWithdrawn {
        request_key: "9".into()
    }));
    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}
