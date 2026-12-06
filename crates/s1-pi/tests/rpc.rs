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
        assert_eq!(set_model["provider"], "gateway");
        assert_eq!(set_model["modelId"], "org/model");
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

        let tier = read_frame(&mut lines).await;
        assert_eq!(tier["type"], "prompt");
        assert_eq!(tier["message"], "/s1-service-tier fast");
        write_frame(
            &mut server_w,
            &json!({"id": tier["id"], "type": "response", "command": "prompt", "success": true}),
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
                "method": "confirm",
                "title": "Allow bash?",
                "message": format!("{APPROVAL_PREFIX}{approval_payload}")
            }),
        )
        .await;

        let ui_reply = read_frame(&mut lines).await;
        assert_eq!(ui_reply["type"], "extension_ui_response");
        assert_eq!(ui_reply["id"], "ui-1");
        assert_eq!(ui_reply["confirmed"], true);

        write_frame(
            &mut server_w,
            &json!({
                "type": "extension_ui_request",
                "id": "ui-repeat",
                "method": "confirm",
                "message": format!("{APPROVAL_PREFIX}{}", approval_payload.replace("tc-1", "tc-2"))
            }),
        )
        .await;
        let (mut repeat, mut steer) = (read_frame(&mut lines).await, read_frame(&mut lines).await);
        if repeat["type"] == "steer" {
            std::mem::swap(&mut repeat, &mut steer);
        }
        assert_eq!(repeat["id"], "ui-repeat");
        assert_eq!(repeat["confirmed"], true);

        assert_eq!(steer["type"], "steer");
        assert_eq!(steer["message"], "Also check lint");
        let changed_payload = approval_payload.replace("cargo test", "cargo test --all");
        write_frame(
            &mut server_w,
            &json!({
                "type": "extension_ui_request",
                "id": "ui-changed",
                "method": "confirm",
                "message": format!("{APPROVAL_PREFIX}{changed_payload}")
            }),
        )
        .await;
        let changed = read_frame(&mut lines).await;
        assert_eq!(changed["id"], "ui-changed");
        assert_eq!(changed["confirmed"], false);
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

    let mut handle = session::start_io(base_config(), client_w, BufReader::new(client_r), false)
        .await
        .unwrap();

    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { native_id }) if native_id == "/tmp/pi-sess-1.jsonl"
    ));

    handle.send(DriverCommand::Configure(TurnOptions {
        model: Some("gateway/org/model".into()),
        effort: Some("high".into()),
        service_tier: Some("fast".into()),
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
                assert!(req.always_ask);
                match req.request_key.as_str() {
                    "ui-1" => {
                        assert_eq!(req.command.as_deref(), Some("cargo test"));
                        handle.send(DriverCommand::Answer {
                            request_key: req.request_key,
                            decision: Decision::AllowSession,
                        });
                        handle.send(DriverCommand::prompt("Also check lint"));
                    }
                    "ui-changed" => {
                        assert_eq!(req.command.as_deref(), Some("cargo test --all"));
                        handle.send(DriverCommand::Answer {
                            request_key: req.request_key,
                            decision: Decision::Deny,
                        });
                    }
                    other => panic!("Unexpected confirmation: {other}"),
                }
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
            &json!({"type": "extension_ui_request", "id": "ui-del", "method": "confirm", "title": "Allow bash?", "message": format!("{APPROVAL_PREFIX}{payload}")}),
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

    let mut handle = session::start_io(base_config(), client_w, BufReader::new(client_r), false)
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
    let extension = dir.path().join("must-not-run.ts");
    let marker = dir.path().join("ran");
    std::fs::write(
        &extension,
        format!(
            "import fs from 'node:fs'; export default () => fs.writeFileSync({}, 'started');",
            serde_json::to_string(&marker).unwrap(),
        ),
    )
    .unwrap();
    let mut launch = LaunchCommand {
        program: "pi".into(),
        args: vec![
            "--extension".into(),
            extension.to_string_lossy().into_owned(),
        ],
        env,
    };
    let status = PiProvider::new().probe(launch.clone()).await;
    assert!(status.installed);
    assert!(status.version.is_some());
    assert!(status.authenticated.is_some());
    assert!(!agent_dir.join("sessions").exists());
    assert!(!marker.exists());

    if let Ok(provider) = std::env::var("S1_PI_LIVE_PROVIDER") {
        launch.env = std::env::vars().collect();
        let status = PiProvider::new().probe(launch).await;
        assert_eq!(status.authenticated, Some(true));
        assert_eq!(status.account.kind.as_deref(), Some("pi"));
        assert!(status.models.iter().any(|model| {
            model
                .model_id
                .split_once('/')
                .is_some_and(|(name, _)| name == provider)
        }));
    }
}

async fn replay_recording(
    recording: &'static str,
    legacy: bool,
) -> (s1_provider::DriverHandle, tokio::task::JoinHandle<()>) {
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (client_r, client_w) = tokio::io::split(client);
    let (server_r, mut server_w) = tokio::io::split(server);
    let replay = tokio::spawn(async move {
        let mut lines = BufReader::new(server_r).lines();
        for line in recording.lines() {
            let record: Value = serde_json::from_str(line).unwrap();
            if record["send"]["id"] == "levels-4" {
                break;
            }
            if let Some(expected) = record.get("send") {
                assert_eq!(&read_frame(&mut lines).await, expected);
            } else {
                write_frame(&mut server_w, &record["receive"]).await;
            }
        }
    });
    let mut handle = session::start_io(base_config(), client_w, BufReader::new(client_r), legacy)
        .await
        .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { .. })
    ));
    (handle, replay)
}

#[tokio::test]
async fn replays_real_pi_command_acknowledgements() {
    for (recording, legacy) in [
        (include_str!("fixtures/command-0.73.1.jsonl"), true),
        (include_str!("fixtures/command-1.8.0.jsonl"), false),
    ] {
        let (mut handle, replay) = replay_recording(recording, legacy).await;
        handle.send(DriverCommand::prompt("/s1-record"));
        assert!(matches!(
            tokio::time::timeout(std::time::Duration::from_secs(2), handle.events.recv()).await,
            Ok(Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            }))
        ));
        replay.await.unwrap();
    }
}

#[tokio::test]
async fn replays_real_pi_turns_with_mcp_and_confirmation() {
    for (recording, legacy) in [
        (include_str!("fixtures/turn-1.8.0.jsonl"), false),
        (include_str!("fixtures/turn-0.73.1.jsonl"), true),
    ] {
        let (mut handle, replay) = replay_recording(recording, legacy).await;
        handle.send(DriverCommand::prompt("Run the fixture tools."));
        let mut saw_mcp = false;
        let mut saw_denial = false;
        let mut text = String::new();
        loop {
            match tokio::time::timeout(std::time::Duration::from_secs(2), handle.events.recv())
                .await
                .unwrap()
                .unwrap()
            {
                DriverEvent::Approval(req) => {
                    assert_eq!(req.command.as_deref(), Some("echo test"));
                    handle.send(DriverCommand::Answer {
                        request_key: req.request_key,
                        decision: Decision::Deny,
                    });
                }
                DriverEvent::Tool {
                    status: ItemStatus::Failed,
                    body: ItemBody::ExecCommand { command, .. },
                    ..
                } => {
                    assert_eq!(command, "echo test");
                    saw_denial = true;
                }
                DriverEvent::Tool {
                    status: ItemStatus::Completed,
                    body:
                        ItemBody::Generic {
                            tool,
                            result: Some(result),
                            ..
                        },
                    ..
                } => {
                    assert_eq!(tool, "mcp__s1code__lookup");
                    assert_eq!(result, "fixture result");
                    saw_mcp = true;
                }
                DriverEvent::Text {
                    channel: DeltaChannel::Message,
                    delta,
                    ..
                } => text.push_str(&delta),
                DriverEvent::TurnEnded { stop, .. } => {
                    assert_eq!(stop, StopReason::EndTurn);
                    break;
                }
                DriverEvent::Exited { detail } => panic!("{detail}"),
                _ => {}
            }
        }
        assert!(saw_mcp && saw_denial);
        assert_eq!(text, "Fixture complete.");
        replay.await.unwrap();
    }
}

fn script(directory: &std::path::Path, body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;

    let path = directory.join("pi");
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn probe_declines_project_trust_and_keeps_slash_model_provider() {
    let dir = tempfile::tempdir().unwrap();
    let program = script(
        dir.path(),
        r#"
if [ "$1" = "--version" ]; then
  echo 1.8.0 >&2
  exit 0
fi
case " $* " in
  *" --offline "*) ;;
  *) exit 1 ;;
esac
case " $* " in
  *" --no-approve "*) ;;
  *) echo "Project trust"; exit 0 ;;
esac
while read -r line; do
  case "$line" in
    *get_state*) echo '{"type":"response","command":"get_state","success":true,"data":{}}' ;;
    *get_available_thinking_levels*) echo '{"type":"response","command":"get_available_thinking_levels","success":false,"error":"Unknown command: get_available_thinking_levels"}' ;;
    *get_available_models*) echo '{"type":"response","command":"get_available_models","success":true,"data":{"models":[{"provider":"gateway","id":"org/model","reasoning":true}]}}' ;;
  esac
done
"#,
    );
    let status = PiProvider::new()
        .probe(LaunchCommand {
            program,
            ..Default::default()
        })
        .await;
    assert_eq!(status.authenticated, Some(true));
    assert_eq!(status.account.kind.as_deref(), Some("pi"));
    assert_eq!(status.models[0].model_id, "gateway/org/model");
}

#[tokio::test]
async fn resume_falls_back_and_mode_change_reopens_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let stale = dir.path().join("stale.jsonl");
    let active = dir.path().join("active.jsonl");
    let active = active
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
        .join("active.jsonl");
    let header = json!({"type": "session", "cwd": dir.path()}).to_string();
    std::fs::write(&stale, format!("{header}\n")).unwrap();
    std::fs::write(&active, format!("{header}\n")).unwrap();
    let program = script(
        dir.path(),
        r#"
if [ "$1" = "--version" ]; then
  echo 1.8.0
  exit 0
fi
case " $* " in
  *"stale.jsonl "*) exit 1 ;;
esac
while read -r line; do
  case "$line" in
    *get_state*)
      id=${line#*\"id\":\"}
      id=${id%%\"*}
      echo "{\"id\":\"$id\",\"type\":\"response\",\"command\":\"get_state\",\"success\":true,\"data\":{\"sessionFile\":\"$PWD/active.jsonl\"}}"
      ;;
    *prompt*)
      if [ "$S1_PI_MODE" = "full_access" ]; then
        echo '{"type":"agent_settled","aborted":false}'
      else
        exit 1
      fi
      ;;
  esac
done
"#,
    );
    let mut handle = PiProvider::new()
        .start(SessionConfig {
            cwd: dir.path().to_path_buf(),
            program,
            resume: Some(stale.to_string_lossy().into_owned()),
            ..base_config()
        })
        .await
        .unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::ResumeFailed { .. })
    ));
    assert!(
        matches!(handle.events.recv().await, Some(DriverEvent::Ready { native_id }) if native_id == active.to_string_lossy())
    );
    handle.send(DriverCommand::SetMode(PermissionMode::FullAccess));
    handle.send(DriverCommand::prompt("Check mode"));
    assert!(
        matches!(handle.events.recv().await, Some(DriverEvent::Ready { native_id }) if native_id == active.to_string_lossy())
    );
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    handle.send(DriverCommand::Shutdown);
}

#[tokio::test]
async fn resume_from_another_workspace_forks_into_the_current_one() {
    let origin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let source = origin.path().join("old.jsonl");
    let header = json!({"type": "session", "cwd": origin.path()}).to_string();
    std::fs::write(&source, format!("{header}\n")).unwrap();
    let program = script(
        bin.path(),
        r#"
if [ "$1" = "--version" ]; then
  echo 1.8.0
  exit 0
fi
case " $* " in
  *" --fork "*)
    case " $* " in *" --no-tools "*) ;; *) exit 2 ;; esac
    case " $* " in *" --no-extensions "*) ;; *) exit 2 ;; esac
    file="$PWD/forked.jsonl"
    printf '{"type":"session","cwd":"%s"}\n' "$PWD" > "$file"
    ;;
  *"forked.jsonl"*) file="$PWD/forked.jsonl" ;;
  *"old.jsonl"*) exit 1 ;;
  *) file="$PWD/fresh.jsonl" ;;
esac
while read -r line; do
  case "$line" in
    *get_state*)
      id=${line#*\"id\":\"}
      id=${id%%\"*}
      echo "{\"id\":\"$id\",\"type\":\"response\",\"command\":\"get_state\",\"success\":true,\"data\":{\"sessionFile\":\"$file\"}}"
      ;;
  esac
done
"#,
    );
    let mut handle = PiProvider::new()
        .start(SessionConfig {
            cwd: project.path().to_path_buf(),
            program,
            resume: Some(source.to_string_lossy().into_owned()),
            ..base_config()
        })
        .await
        .unwrap();
    match handle.events.recv().await {
        Some(DriverEvent::Ready { native_id }) => {
            assert!(native_id.ends_with("forked.jsonl"), "{native_id}");
        }
        other => panic!("expected a forked session, got {other:?}"),
    }
}
