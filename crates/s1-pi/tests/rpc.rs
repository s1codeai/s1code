use s1_pi::PiProvider;
use s1_pi::{Dialect, launch::APPROVAL_PREFIX, session};
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::permission::Decision;
#[cfg(unix)]
use s1_protocol::permission::PermissionMode;
#[cfg(unix)]
use s1_provider::testing::install_script;
use s1_provider::testing::{pipe, turn_ended, until, user_prompt};
use s1_provider::{DriverCommand, DriverEvent, SessionConfig, TurnOptions};
use s1_provider::{Env, LaunchCommand, Provider};
use serde_json::{Value, json};

fn base_config() -> SessionConfig {
    SessionConfig::new("pi-1", "/tmp", "pi")
}

#[tokio::test]
async fn streams_text_thinking_tools_approvals_and_steer() {
    let (mut agent, client_w, client_r) = pipe();

    let server = tokio::spawn(async move {
        let state = agent.read().await;
        assert_eq!(state["type"], "get_state");
        agent
            .write(&json!({
                "id": state["id"],
                "type": "response",
                "command": "get_state",
                "success": true,
                "data": {"sessionId": "pi-sess-1", "sessionFile": "/tmp/pi-sess-1.jsonl"}
            }))
            .await;

        let set_model = agent.read().await;
        assert_eq!(set_model["type"], "set_model");
        assert_eq!(set_model["provider"], "gateway");
        assert_eq!(set_model["modelId"], "org/model");
        agent.write(&json!({"id": set_model["id"], "type": "response", "command": "set_model", "success": true}),
        )
        .await;

        let set_think = agent.read().await;
        assert_eq!(set_think["type"], "set_thinking_level");
        assert_eq!(set_think["level"], "high");
        agent.write(&json!({"id": set_think["id"], "type": "response", "command": "set_thinking_level", "success": true}),
        )
        .await;

        let tier = agent.read().await;
        assert_eq!(tier["type"], "prompt");
        assert_eq!(tier["message"], "/s1-service-tier fast");
        agent.write(&json!({"id": tier["id"], "type": "response", "command": "prompt", "success": true}),
        )
        .await;

        let prompt = agent.read().await;
        assert_eq!(prompt["type"], "prompt");
        assert_eq!(prompt["message"], "Run tests");
        agent.write(&json!({"id": prompt["id"], "type": "response", "command": "prompt", "success": true, "data": {"disposition": "started"}}),
        )
        .await;

        agent.write(&json!({"type": "message_update", "usage": {"input": 100, "output": 5, "totalTokens": 105}, "assistantMessageEvent": {"type": "thinking_delta", "contentIndex": 0, "delta": "Checking..."}}),
        )
        .await;
        agent.write(&json!({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "thinking_end", "contentIndex": 0, "content": "Checking..."}}),
        )
        .await;

        let approval_payload =
            json!({"toolCallId": "tc-1", "toolName": "bash", "input": {"command": "cargo test"}})
                .to_string();
        agent
            .write(&json!({
                "type": "extension_ui_request",
                "id": "ui-1",
                "method": "confirm",
                "title": "Allow bash?",
                "message": format!("{APPROVAL_PREFIX}{approval_payload}")
            }))
            .await;

        let ui_reply = agent.read().await;
        assert_eq!(ui_reply["type"], "extension_ui_response");
        assert_eq!(ui_reply["id"], "ui-1");
        assert_eq!(ui_reply["confirmed"], true);

        agent
            .write(&json!({
                "type": "extension_ui_request",
                "id": "ui-repeat",
                "method": "confirm",
                "message": format!(
                    "{APPROVAL_PREFIX}{}",
                    approval_payload.replace("tc-1", "tc-2").replace("cargo test", "cargo test --all")
                )
            }))
            .await;
        let (mut repeat, mut steer) = (agent.read().await, agent.read().await);
        if repeat["type"] == "steer" {
            std::mem::swap(&mut repeat, &mut steer);
        }
        assert_eq!(repeat["id"], "ui-repeat");
        assert_eq!(repeat["confirmed"], true);

        assert_eq!(steer["type"], "steer");
        assert_eq!(steer["message"], "Also check lint");
        let changed_payload = approval_payload.replace("cargo test", "cargo publish");
        agent
            .write(&json!({
                "type": "extension_ui_request",
                "id": "ui-changed",
                "method": "confirm",
                "message": format!("{APPROVAL_PREFIX}{changed_payload}")
            }))
            .await;
        let changed = agent.read().await;
        assert_eq!(changed["id"], "ui-changed");
        assert_eq!(changed["confirmed"], false);
        agent.write(&json!({"id": steer["id"], "type": "response", "command": "steer", "success": false, "error": "queue full"}),
        )
        .await;

        agent.write(&json!({"type": "tool_execution_start", "toolCallId": "tc-1", "toolName": "bash", "args": {"command": "cargo test"}}),
        )
        .await;
        agent.write(&json!({"type": "tool_execution_end", "toolCallId": "tc-1", "toolName": "bash", "args": {"command": "cargo test"}, "result": {"content": [{"type": "text", "text": "ok"}]}, "isError": false}),
        )
        .await;
        agent.write(&json!({"type": "message_update", "usage": {"input": 120, "output": 15, "totalTokens": 135}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 1, "delta": "All green."}}),
        )
        .await;
        agent
            .write(&json!({"type": "message_end", "message": {"role": "assistant", "usage": {"input": 120, "output": 15, "totalTokens": 135}}}))
            .await;
        agent
            .write(&json!({"type": "agent_settled", "aborted": false}))
            .await;
    });

    let mut handle = session::start_io(base_config(), client_w, client_r, Dialect::Current)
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
    let steer = user_prompt("Also check lint");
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
                        handle.send(DriverCommand::Prompt(steer.clone()));
                    }
                    "ui-changed" => {
                        assert_eq!(req.command.as_deref(), Some("cargo publish"));
                        handle.send(DriverCommand::Answer {
                            request_key: req.request_key,
                            decision: Decision::Deny,
                        });
                    }
                    other => panic!("Unexpected confirmation: {other}"),
                }
            }
            DriverEvent::SteerRejected(prompt) => {
                assert_eq!(prompt, steer);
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

async fn answered(agent: &mut s1_provider::testing::AgentEnd, command: &str, data: Value) {
    let request = agent.read().await;
    assert_eq!(request["type"], command);
    agent
        .write(&json!({"id": request["id"], "type": "response", "command": command, "success": true, "data": data}))
        .await;
}

fn assistant_usage(input: u64, output: u64) -> Value {
    json!({"input": input, "output": output, "cacheRead": 1_000, "cacheWrite": 0, "totalTokens": input + output + 1_000})
}

#[tokio::test]
async fn usage_adds_up_across_requests_and_compaction_reports_its_progress() {
    let (mut agent, client_w, client_r) = pipe();
    let server = tokio::spawn(async move {
        answered(
            &mut agent,
            "get_state",
            json!({"sessionId": "s", "model": {"contextWindow": 200_000}}),
        )
        .await;
        answered(&mut agent, "prompt", json!({"disposition": "started"})).await;
        for (input, output) in [(39_000, 30), (41_000, 70)] {
            agent
                .write(&json!({"type": "message_start", "message": {"role": "assistant"}}))
                .await;
            agent
                .write(&json!({"type": "message_end", "message": {"role": "assistant", "provider": "p", "model": "m", "usage": assistant_usage(input, output)}}))
                .await;
        }
        agent
            .write(&json!({"type": "message_end", "message": {"role": "assistant", "stopReason": "error", "errorMessage": "context overflow"}}))
            .await;
        agent
            .write(&json!({"type": "compaction_start", "reason": "overflow"}))
            .await;
        agent
            .write(&json!({"type": "compaction_end", "reason": "overflow", "aborted": false, "willRetry": true, "result": {"summary": "s", "estimatedTokensAfter": 1_465}}))
            .await;
        agent
            .write(&json!({"type": "agent_settled", "aborted": false}))
            .await;

        let compact = agent.read().await;
        assert_eq!(compact["type"], "compact");
        agent
            .write(&json!({"type": "compaction_start", "reason": "manual"}))
            .await;
        agent
            .write(&json!({"type": "compaction_end", "reason": "manual", "aborted": false, "willRetry": false, "errorMessage": "Compaction failed: Nothing to compact"}))
            .await;
        agent
            .write(&json!({"id": compact["id"], "type": "response", "command": "compact", "success": false, "error": "Nothing to compact"}))
            .await;
    });
    let mut handle = session::start_io(base_config(), client_w, client_r, Dialect::Current)
        .await
        .unwrap();
    let rows = |events: &[DriverEvent]| {
        events
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Tool { body, status, .. } => Some((*status, body.clone())),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    handle.send(DriverCommand::prompt("Go"));
    let events = until(&mut handle, turn_ended).await;
    let context: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Context(report) => Some((report.used, report.window)),
            _ => None,
        })
        .collect();
    assert_eq!(
        context,
        [(40_030, 200_000), (42_070, 200_000), (1_465, 200_000)]
    );
    assert_eq!(
        rows(&events),
        [
            (ItemStatus::Running, ItemBody::compaction()),
            (ItemStatus::Completed, ItemBody::compaction())
        ]
    );
    let Some(DriverEvent::TurnEnded {
        usage,
        failure: None,
        ..
    }) = events.last()
    else {
        panic!("{events:?}");
    };
    assert_eq!(
        (
            usage.input_tokens,
            usage.output_tokens,
            usage.cache_read_tokens
        ),
        (Some(82_000), Some(100), Some(2_000))
    );

    handle.send(DriverCommand::prompt("/compact"));
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(
        rows(&events),
        [
            (ItemStatus::Running, ItemBody::compaction()),
            (
                ItemStatus::Failed,
                ItemBody::compaction_failed(Some("Compaction failed: Nothing to compact"))
            )
        ]
    );
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            ..
        })
    ));
    handle.send(DriverCommand::Shutdown);
    server.await.unwrap();
}

#[tokio::test]
async fn work_pi_starts_by_itself_continues_the_chat_unless_the_user_stopped_it() {
    let (mut agent, client_w, client_r) = pipe();
    let speak = |text: &str| {
        [
            json!({"type": "agent_start"}),
            json!({"type": "message_update", "usage": {}, "assistantMessageEvent": {"type": "text_end", "contentIndex": 0, "content": text}}),
            json!({"type": "agent_settled", "aborted": false}),
        ]
    };
    let (quiet, mut quieted) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        let state = agent.read().await;
        agent.write(&json!({"id": state["id"], "type": "response", "command": "get_state", "success": true, "data": {"sessionId": "s-wake"}})).await;
        for run in ["asked", "stopped"] {
            let prompt = agent.read().await;
            assert_eq!(prompt["type"], "prompt");
            agent.write(&json!({"id": prompt["id"], "type": "response", "command": "prompt", "success": true, "data": {"disposition": "started"}})).await;
            for frame in speak(run) {
                agent.write(&frame).await;
            }
            if run == "asked" {
                for frame in speak("The helper finished") {
                    agent.write(&frame).await;
                }
            }
            for expected in ["clear_queue", "abort"] {
                assert_eq!(agent.read().await["type"], expected);
            }
            agent.write(&json!({"type": "agent_start"})).await;
            assert_eq!(agent.read().await["type"], "abort");
            agent
                .write(&json!({"type": "agent_settled", "aborted": true}))
                .await;
            quiet.send(()).unwrap();
        }
    });

    let mut handle = session::start_io(base_config(), client_w, client_r, Dialect::Current)
        .await
        .unwrap();
    let _ = handle.events.recv().await;
    let spoke = |events: &[DriverEvent], expected: &str| {
        events.iter().any(|event| {
            matches!(event, DriverEvent::TextDone { text: Some(text), .. } if text == expected)
        })
    };
    handle.send(DriverCommand::prompt("Start a helper"));
    let asked = until(&mut handle, turn_ended).await;
    assert!(!asked.contains(&DriverEvent::WakeStarted), "{asked:?}");
    let woken = until(&mut handle, turn_ended).await;
    assert_eq!(woken.first(), Some(&DriverEvent::WakeStarted));
    assert!(spoke(&woken, "The helper finished"), "{woken:?}");
    handle.send(DriverCommand::Interrupt);
    quieted.recv().await.unwrap();
    handle.send(DriverCommand::prompt("Again"));
    let again = until(&mut handle, turn_ended).await;
    assert!(!again.contains(&DriverEvent::WakeStarted), "{again:?}");
    assert!(spoke(&again, "stopped"), "{again:?}");
    handle.send(DriverCommand::Interrupt);
    server.await.unwrap();
}

#[tokio::test]
async fn interrupt_cancels_pending_approval_and_aborts_turn() {
    let (mut agent, client_w, client_r) = pipe();

    let server = tokio::spawn(async move {
        let state = agent.read().await;
        agent.write(&json!({"id": state["id"], "type": "response", "command": "get_state", "success": true, "data": {"sessionId": "s-abort"}}),
        )
        .await;
        let prompt = agent.read().await;
        agent.write(&json!({"id": prompt["id"], "type": "response", "command": "prompt", "success": true, "data": {"disposition": "started"}}),
        )
        .await;
        let payload = json!({"toolCallId": "tc-del", "toolName": "bash", "input": {"command": "rm -rf build"}}).to_string();
        agent.write(&json!({"type": "extension_ui_request", "id": "ui-del", "method": "confirm", "title": "Allow bash?", "message": format!("{APPROVAL_PREFIX}{payload}")}),
        )
        .await;
        let clear = agent.read().await;
        assert_eq!(clear["type"], "clear_queue");
        let ui_cancel = agent.read().await;
        assert_eq!(ui_cancel["type"], "extension_ui_response");
        assert_eq!(ui_cancel["cancelled"], true);
        let abort = agent.read().await;
        assert_eq!(abort["type"], "abort");
        agent
            .write(&json!({"type": "agent_settled", "aborted": true}))
            .await;
    });

    let mut handle = session::start_io(base_config(), client_w, client_r, Dialect::Current)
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
    dialect: Dialect,
) -> (s1_provider::DriverHandle, tokio::task::JoinHandle<()>) {
    let (mut agent, client_w, client_r) = pipe();
    let replay = tokio::spawn(async move {
        for line in recording.lines() {
            let record: Value = serde_json::from_str(line).unwrap();
            if record["send"]["id"] == "levels-4" {
                break;
            }
            if let Some(expected) = record.get("send") {
                assert_eq!(&agent.read().await, expected);
            } else {
                agent.write(&record["receive"]).await;
            }
        }
    });
    let mut handle = session::start_io(base_config(), client_w, client_r, dialect)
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
    for (recording, dialect) in [
        (
            include_str!("fixtures/command-0.73.1.jsonl"),
            Dialect::Legacy,
        ),
        (
            include_str!("fixtures/command-1.8.0.jsonl"),
            Dialect::Current,
        ),
    ] {
        let (mut handle, replay) = replay_recording(recording, dialect).await;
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
    for (recording, dialect) in [
        (include_str!("fixtures/turn-1.8.0.jsonl"), Dialect::Current),
        (include_str!("fixtures/turn-0.73.1.jsonl"), Dialect::Legacy),
    ] {
        let (mut handle, replay) = replay_recording(recording, dialect).await;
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
                            server: Some(server),
                            result: Some(result),
                            ..
                        },
                    ..
                } => {
                    assert_eq!((server.as_str(), tool.as_str()), ("s1code", "lookup"));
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

#[cfg(unix)]
fn script(directory: &std::path::Path, body: &str) -> String {
    install_script(directory, "pi", &format!("#!/bin/sh\n{body}"))
        .to_string_lossy()
        .into_owned()
}

#[cfg(unix)]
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

#[cfg(unix)]
#[tokio::test]
async fn resume_falls_back_and_mode_change_reopens_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let stale = dir.path().join("stale.jsonl");
    let active = dir.path().join("active.jsonl");
    let active = s1_protocol::platform::canonicalize(active.parent().unwrap())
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

#[cfg(unix)]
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

#[cfg(unix)]
#[tokio::test]
async fn mcp_bridge_lists_direct_tools_and_defers_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let program = script(
        dir.path(),
        r#"
if [ "$1" = "--version" ]; then
  echo 1.8.0
  exit 0
fi
[ "$S1_PI_MCP_DIRECT" = "orchestrator_capabilities,delegate_task,task_status" ] || exit 1
[ "$S1_PI_MCP_UNASKED" = "project_memory,project_watch" ] || exit 1
[ "$S1_PI_MCP_URL" = "http://127.0.0.1:9/mcp" ] || exit 1
while read -r line; do
  case "$line" in
    *get_state*)
      id=${line#*\"id\":\"}
      id=${id%%\"*}
      echo "{\"id\":\"$id\",\"type\":\"response\",\"command\":\"get_state\",\"success\":true,\"data\":{\"sessionFile\":\"$PWD/direct.jsonl\"}}"
      ;;
  esac
done
"#,
    );
    let handle = PiProvider::new()
        .start(SessionConfig {
            cwd: dir.path().to_path_buf(),
            program,
            mcp: Some(s1_provider::McpServerConfig {
                name: "s1code".into(),
                direct_name: "s1code-direct".into(),
                url: "http://127.0.0.1:9/mcp".into(),
                authorization: "Bearer fixture".into(),
                direct_tools: vec!["s1_thread_wait".into(), "delegate_task".into()],
                unasked_tools: vec!["project_memory".into(), "project_watch".into()],
                timeout: std::time::Duration::from_secs(1),
            }),
            ..base_config()
        })
        .await;
    let mut handle = handle.unwrap();
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Ready { .. })
    ));
    handle.send(DriverCommand::Shutdown);
}
