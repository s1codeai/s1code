use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use s1_codex::CodexProvider;
use s1_protocol::event::StopReason;
use s1_protocol::item::{ItemBody, ItemStatus, SystemCode};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, LaunchCommand, SessionConfig, StartError,
    SubagentUpdate,
};
use serde_json::{Value, json};
use tempfile::TempDir;

const SCRIPT: &str = include_str!("support/fake_app_server.py");
const WAIT: Duration = Duration::from_secs(15);

static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| install_script("fake-codex", SCRIPT));

fn install_script(name: &str, contents: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(name);
    let current = std::fs::read_to_string(&path).ok();
    let executable =
        std::fs::metadata(&path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0);
    if current.as_deref() == Some(contents) && executable {
        return path;
    }
    let staging = dir.join(format!("{name}.{}", std::process::id()));
    std::fs::write(&staging, contents).unwrap();
    std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::rename(&staging, &path).unwrap();
    path
}

struct Fake {
    dir: TempDir,
    program: String,
    log: PathBuf,
}

fn fake() -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log.jsonl");
    Fake {
        program: PROGRAM.display().to_string(),
        log,
        dir,
    }
}

impl Fake {
    fn env(&self) -> s1_provider::Env {
        let mut env = s1_provider::shell_env::inherited();
        env.remove("CODEX_INTERNAL_ORIGINATOR_OVERRIDE");
        env.remove("CODEX_HOME");
        env.insert("FAKE_LOG".into(), self.log.display().to_string());
        env
    }

    fn config(&self, mode: PermissionMode, resume: Option<&str>) -> SessionConfig {
        SessionConfig {
            thread_key: "thr_test".into(),
            cwd: self.dir.path().to_path_buf(),
            env: self.env(),
            program: self.program.clone(),
            args: Vec::new(),
            effort: None,
            service_tier: None,
            mode,
            resume: resume.map(str::to_owned),
            resume_at: None,
            model: None,
            title: None,
            client_name: "s1code".into(),
            client_version: "9.9.9".into(),
            mcp: None,
            instructions: Vec::new(),
            interaction_mode: Default::default(),
            auto_compact: true,
        }
    }

    fn entries(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn received(&self, method: &str) -> Vec<Value> {
        self.entries()
            .into_iter()
            .filter(|e| e["kind"] == "recv" && e["payload"]["method"] == method)
            .map(|e| e["payload"].clone())
            .collect()
    }

    fn of_kind(&self, kind: &str) -> Vec<Value> {
        self.entries()
            .into_iter()
            .filter(|e| e["kind"] == kind)
            .map(|e| e["payload"].clone())
            .collect()
    }

    async fn eventually<F: Fn(&Fake) -> bool>(&self, check: F) -> bool {
        for _ in 0..100 {
            if check(self) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }
}

async fn next(handle: &mut DriverHandle) -> DriverEvent {
    tokio::time::timeout(WAIT, handle.events.recv())
        .await
        .expect("timed out waiting for an event")
        .expect("event channel closed")
}

async fn until<F: Fn(&DriverEvent) -> bool>(
    handle: &mut DriverHandle,
    done: F,
) -> Vec<DriverEvent> {
    let mut seen = Vec::new();
    loop {
        let event = next(handle).await;
        let stop = done(&event);
        seen.push(event);
        if stop {
            return seen;
        }
    }
}

fn is_turn_end(event: &DriverEvent) -> bool {
    matches!(event, DriverEvent::TurnEnded { .. })
}

async fn ready(handle: &mut DriverHandle) -> String {
    match next(handle).await {
        DriverEvent::Ready { native_id } => native_id,
        other => panic!("expected Ready, got {other:?}"),
    }
}

#[tokio::test]
async fn handshake_prompt_approval_and_completion() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    assert_eq!(ready(&mut handle).await, "thr-1");

    let spawns = fake.of_kind("spawn");
    assert_eq!(spawns.len(), 1);
    assert_eq!(
        spawns[0]["argv"],
        json!(["app-server", "-c", "thread_unload_delay_secs=0"])
    );
    assert_eq!(spawns[0]["originator"], "s1code");
    assert_eq!(spawns[0]["codex_home"], Value::Null);
    let initialize = fake.received("initialize");
    assert_eq!(
        initialize,
        vec![json!({
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": { "name": "s1code", "title": "s1code", "version": "9.9.9" },
                "capabilities": {
                    "experimentalApi": true,
                    "optOutNotificationMethods": ["turn/diff/updated"]
                }
            }
        })]
    );
    assert_eq!(
        fake.received("initialized"),
        vec![json!({ "method": "initialized" })]
    );
    assert_eq!(fake.received("model/list")[0]["params"], json!({}));
    let cwd = fake.dir.path().display().to_string();
    assert_eq!(
        fake.received("thread/start")[0]["params"],
        json!({
            "cwd": cwd,
            "model": "gpt-6-luna",
            "config": {
                "tools.update_plan.enabled": true,
                "mcp_optional_startup_grace_ms": 10000,
                "features.concurrent_reasoning_summaries": true
            }
        })
    );

    handle.send(DriverCommand::prompt("approve"));
    let before = until(&mut handle, |e| matches!(e, DriverEvent::Approval(_))).await;
    let approval = match before.last() {
        Some(DriverEvent::Approval(request)) => request.clone(),
        _ => unreachable!(),
    };
    assert!(before.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { key, text: Some(t), .. } if key.ends_with(":summary:0") && t == "**Plan**"
    )));
    assert!(before.iter().any(|e| matches!(
        e,
        DriverEvent::Tool {
            status: ItemStatus::Pending,
            body: ItemBody::ExecCommand { .. },
            ..
        }
    )));
    assert_eq!(approval.request_key, "0");
    assert_eq!(approval.tool_key.as_deref(), Some("exec-turn-2"));
    assert_eq!(approval.command.as_deref(), Some("echo hello"));
    assert_eq!(approval.title.as_deref(), Some("Run echo?"));
    assert!(approval.offers_session && approval.session_covers_kind && !approval.always_ask);

    let turn_start = &fake.received("turn/start")[0]["params"];
    assert_eq!(
        *turn_start,
        json!({
            "threadId": "thr-1",
            "input": [{ "type": "text", "text": "approve" }],
            "cwd": cwd,
            "model": "gpt-6-luna",
            "summary": "auto",
            "approvalsReviewer": "user",
            "approvalPolicy": "untrusted",
            "sandboxPolicy": { "type": "readOnly" },
            "collaborationMode": { "mode": "default", "settings": { "model": "gpt-6-luna" } }
        })
    );
    assert_eq!(
        fake.received("config/read")[0]["params"],
        json!({ "cwd": cwd, "includeLayers": false })
    );

    handle.send(DriverCommand::Answer {
        request_key: "0".into(),
        decision: Decision::AllowOnce,
    });
    let after = until(&mut handle, is_turn_end).await;
    assert!(after.iter().any(|e| matches!(
        e,
        DriverEvent::Tool { urgent: false, body: ItemBody::ExecCommand { output, .. }, .. } if output.head == "hello\n"
    )));
    assert!(after.iter().any(|e| matches!(
        e,
        DriverEvent::Tool {
            status: ItemStatus::Completed,
            body: ItemBody::ExecCommand {
                exit_code: Some(0),
                ..
            },
            ..
        }
    )));
    assert!(after.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { text: Some(t), .. } if t == "done"
    )));
    match after.last() {
        Some(DriverEvent::TurnEnded {
            stop,
            failure,
            usage,
        }) => {
            assert_eq!(*stop, StopReason::EndTurn);
            assert_eq!(*failure, None);
            assert_eq!(usage.input_tokens, Some(150));
            assert_eq!(usage.cache_read_tokens, Some(75));
            assert_eq!(usage.cache_write_tokens, Some(15));
            assert_eq!(usage.output_tokens, Some(15));
            assert_eq!(usage.context_tokens, Some(50));
            assert_eq!(usage.context_window, Some(258400));
        }
        other => panic!("unexpected {other:?}"),
    }
    let responses = fake.of_kind("response");
    assert_eq!(
        responses,
        vec![json!({ "id": 0, "result": { "decision": "accept" } })]
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn two_sessions_share_one_process_and_route_by_thread() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut first = provider
        .start(fake.config(PermissionMode::FullAccess, None))
        .await
        .unwrap();
    let mut second = provider
        .start(fake.config(PermissionMode::AutoAcceptEdits, None))
        .await
        .unwrap();
    let first_id = ready(&mut first).await;
    let second_id = ready(&mut second).await;
    assert_ne!(first_id, second_id);
    first.send(DriverCommand::prompt("echo"));
    second.send(DriverCommand::prompt("echo"));
    for (handle, id) in [(&mut first, &first_id), (&mut second, &second_id)] {
        let events = until(handle, is_turn_end).await;
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                DriverEvent::Text { delta, .. } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, format!("reply {id}"));
        assert!(matches!(
            events.last(),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            })
        ));
    }
    assert_eq!(fake.of_kind("spawn").len(), 1);
    assert_eq!(fake.received("initialize").len(), 1);
    let policies: Vec<Value> = fake
        .received("turn/start")
        .iter()
        .map(|m| m["params"]["sandboxPolicy"].clone())
        .collect();
    assert!(policies.contains(&json!({ "type": "dangerFullAccess" })));
    assert!(policies.contains(&json!({ "type": "workspaceWrite" })));
    provider.shutdown().await;
}

#[tokio::test]
async fn compact_command_starts_native_compaction_instead_of_a_turn() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    let thread = ready(&mut handle).await;
    handle.send(DriverCommand::prompt(" /Compact "));
    let events = until(&mut handle, is_turn_end).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool { body: ItemBody::Generic { tool, .. }, .. } if tool == "context_compaction"
    )));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    assert!(fake.received("turn/start").is_empty());
    assert_eq!(
        fake.received("thread/compact/start")[0]["params"],
        json!({ "threadId": thread })
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn full_access_auto_accepts_command_approvals() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::SetMode(PermissionMode::FullAccess));
    handle.send(DriverCommand::prompt("approve"));
    let events = until(&mut handle, is_turn_end).await;
    assert!(!events.iter().any(|e| matches!(e, DriverEvent::Approval(_))));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    assert_eq!(
        fake.of_kind("response"),
        vec![json!({ "id": 0, "result": { "decision": "accept" } })]
    );
    let params = &fake.received("turn/start")[0]["params"];
    assert_eq!(
        params["approvalPolicy"]["granular"]["mcp_elicitations"],
        true
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn interrupt_sends_turn_interrupt_and_reports_cancelled() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    let thread = ready(&mut handle).await;
    handle.send(DriverCommand::prompt("hang"));
    until(&mut handle, |e| {
        matches!(
            e,
            DriverEvent::Tool {
                status: ItemStatus::Running,
                ..
            }
        )
    })
    .await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, is_turn_end).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool {
            status: ItemStatus::Cancelled,
            ..
        }
    )));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::Cancelled,
            failure: None,
            ..
        })
    ));
    let interrupts = fake.received("turn/interrupt");
    assert_eq!(
        interrupts[0]["params"],
        json!({ "threadId": thread, "turnId": "turn-2" })
    );
    assert!(
        fake.eventually(|f| !f
            .received("thread/backgroundTerminals/terminate")
            .is_empty())
            .await
    );
    assert_eq!(
        fake.received("thread/backgroundTerminals/terminate")[0]["params"],
        json!({ "threadId": thread, "processId": "4242" })
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn failed_and_interrupted_steers_are_rejected_not_dropped() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::Prompt {
        wake: false,
        text: "hang".into(),
        attachments: Vec::new(),
    });
    until(&mut handle, |e| {
        matches!(
            e,
            DriverEvent::Tool {
                status: ItemStatus::Running,
                ..
            }
        )
    })
    .await;
    handle.send(DriverCommand::Prompt {
        wake: false,
        text: "unsupported".into(),
        attachments: Vec::new(),
    });
    until(
        &mut handle,
        |e| matches!(e, DriverEvent::SteerRejected { text, .. } if text == "unsupported"),
    )
    .await;
    handle.send(DriverCommand::Interrupt);
    handle.send(DriverCommand::Prompt {
        wake: false,
        text: "late".into(),
        attachments: Vec::new(),
    });
    let events = until(&mut handle, is_turn_end).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DriverEvent::SteerRejected { text, .. } if text == "late")),
        "{events:?}"
    );
    assert_eq!(fake.received("turn/steer").len(), 1);
    provider.shutdown().await;
}

fn child_events(events: &[DriverEvent]) -> Vec<(String, SubagentUpdate)> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Subagent { key, update } => Some((key.clone(), update.clone())),
            _ => None,
        })
        .collect()
}

fn child_event(update: &SubagentUpdate) -> Option<&DriverEvent> {
    match update {
        SubagentUpdate::Event(event) => Some(event),
        _ => None,
    }
}

#[tokio::test]
async fn native_subagent_streams_into_its_own_child_events() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("subagent"));
    let events = until(&mut handle, is_turn_end).await;
    let delegation = |event: &DriverEvent| match event {
        DriverEvent::Tool {
            key,
            status,
            body: ItemBody::Generic { result, .. },
            ..
        } if key.starts_with("subagent:") => Some((*status, result.clone())),
        _ => None,
    };
    assert_eq!(
        events.iter().rev().find_map(delegation),
        Some((ItemStatus::Completed, Some(json!("Hello."))))
    );
    let children = child_events(&events);
    assert!(
        children
            .iter()
            .all(|(key, _)| key.starts_with("subagent:child-"))
    );
    assert!(matches!(
        &children[0].1,
        SubagentUpdate::Started { title: Some(title), model: Some(model) }
            if title == "say hello" && model == "gpt-child"
    ));
    assert!(
        children.iter().any(
            |(_, update)| matches!(update, SubagentUpdate::Prompt(text) if text == "say hello")
        )
    );
    assert!(
        children
            .iter()
            .filter_map(|(_, u)| child_event(u))
            .any(|event| matches!(
                event,
                DriverEvent::Tool { key, status: ItemStatus::Completed, .. } if key == "child-exec"
            ))
    );
    assert!(
        children
            .iter()
            .filter_map(|(_, u)| child_event(u))
            .any(|event| matches!(
                event,
                DriverEvent::TextDone { text: Some(text), .. } if text == "Hello."
            ))
    );
    assert!(matches!(
        children.last().and_then(|(_, u)| child_event(u)),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    assert!(!events.iter().any(|event| matches!(
        event,
        DriverEvent::Tool { key, .. } if key == "child-exec"
    )));
    assert!(!events.iter().any(|event| matches!(
        event,
        DriverEvent::TextDone { text: Some(text), .. } if text == "Hello."
    )));
    assert_eq!(events.iter().filter(|event| is_turn_end(event)).count(), 1);
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    handle.send(DriverCommand::prompt("echo"));
    let events = until(&mut handle, is_turn_end).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { text: Some(t), .. } if t.starts_with("reply ")
    )));
    provider.shutdown().await;
}

#[tokio::test]
async fn native_subagent_approval_is_asked_on_the_child_and_answered() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("subagent-approve"));
    let events = until(&mut handle, |event| {
        matches!(event, DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. } if matches!(**inner, DriverEvent::Approval(_)))
    })
    .await;
    assert!(!events.iter().any(|e| matches!(e, DriverEvent::Approval(_))));
    let Some(DriverEvent::Subagent {
        update: SubagentUpdate::Event(inner),
        ..
    }) = events.last()
    else {
        unreachable!()
    };
    let DriverEvent::Approval(request) = inner.as_ref() else {
        unreachable!()
    };
    assert_eq!(request.tool_key.as_deref(), Some("child-exec"));
    handle.send(DriverCommand::Answer {
        request_key: request.request_key.clone(),
        decision: Decision::AllowOnce,
    });
    let events = until(&mut handle, is_turn_end).await;
    assert!(
        child_events(&events)
            .iter()
            .filter_map(|(_, u)| child_event(u))
            .any(|event| matches!(
                event,
                DriverEvent::Tool { key, status: ItemStatus::Completed, .. } if key == "child-exec"
            ))
    );
    assert_eq!(
        fake.of_kind("response")
            .iter()
            .filter_map(|r| r["result"]["decision"].as_str().map(str::to_owned))
            .collect::<Vec<_>>(),
        vec!["accept".to_owned()]
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn events_before_turn_start_response_are_handled() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("early"));
    let events = until(&mut handle, is_turn_end).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { text: Some(t), .. } if t == "early bird"
    )));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    handle.send(DriverCommand::prompt("echo"));
    let events = until(&mut handle, is_turn_end).await;
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    provider.shutdown().await;
}

#[tokio::test]
async fn failed_turn_maps_auth_errors() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("fail"));
    let events = until(&mut handle, is_turn_end).await;
    match events.last() {
        Some(DriverEvent::TurnEnded {
            stop: StopReason::Failed,
            failure: Some((code, detail)),
            ..
        }) => {
            assert_eq!(*code, SystemCode::AgentAuthRequired);
            assert_eq!(detail, "Your session expired. Sign in again.");
        }
        other => panic!("unexpected {other:?}"),
    }
    provider.shutdown().await;
}

#[tokio::test]
async fn resolved_request_withdraws_approval_and_sends_nothing() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("withdraw"));
    let events = until(&mut handle, is_turn_end).await;
    let approval = events
        .iter()
        .position(|e| matches!(e, DriverEvent::Approval(_)));
    let withdrawn = events.iter().position(
        |e| matches!(e, DriverEvent::ApprovalWithdrawn { request_key } if request_key == "0"),
    );
    assert!(approval.is_some() && withdrawn > approval);
    handle.send(DriverCommand::Answer {
        request_key: "0".into(),
        decision: Decision::AllowOnce,
    });
    handle.send(DriverCommand::prompt("echo"));
    until(&mut handle, is_turn_end).await;
    assert!(fake.of_kind("response").is_empty());
    provider.shutdown().await;
}

#[tokio::test]
async fn process_crash_ends_turn_then_exits_and_next_start_respawns() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("crash"));
    let events = until(&mut handle, |e| matches!(e, DriverEvent::Exited { .. })).await;
    let turn_end = events.iter().find_map(|e| match e {
        DriverEvent::TurnEnded {
            stop,
            failure: Some((code, detail)),
            ..
        } => Some((*stop, *code, detail.clone())),
        _ => None,
    });
    let (stop, code, detail) = turn_end.expect("turn ended before exit");
    assert_eq!(stop, StopReason::Failed);
    assert_eq!(code, SystemCode::AgentExited);
    assert_eq!(
        detail,
        "Codex App Server process exited with code 3: error: boom"
    );
    assert!(matches!(
        events.last(),
        Some(DriverEvent::Exited { detail: d }) if *d == detail
    ));
    assert!(
        tokio::time::timeout(WAIT, handle.events.recv())
            .await
            .unwrap()
            .is_none()
    );
    let mut again = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut again).await;
    assert_eq!(fake.of_kind("spawn").len(), 2);
    assert_eq!(fake.received("initialize").len(), 2);
    provider.shutdown().await;
}

#[tokio::test]
async fn a_resume_point_reverts_the_turns_after_it_like_t3() {
    let fake = fake();
    let provider = CodexProvider::new();
    let start = |kept: &str| {
        let mut config = fake.config(PermissionMode::ApprovalRequired, Some("thr-old"));
        config.resume_at = Some(kept.to_owned());
        provider.start(config)
    };
    let mut handle = start("turn-1").await.unwrap();
    assert_eq!(ready(&mut handle).await, "thr-old");
    let reverts = fake.received("thread/revert");
    assert_eq!(reverts.len(), 1);
    assert_eq!(
        reverts[0]["params"],
        json!({ "threadId": "thr-old", "beforeTurnId": "turn-2" })
    );
    assert_eq!(fake.received("thread/turns/list").len(), 2);

    let mut newest = start("turn-3").await.unwrap();
    assert_eq!(ready(&mut newest).await, "thr-old");
    assert_eq!(fake.received("thread/revert").len(), 1);

    let mut unknown = start("turn-9").await.unwrap();
    assert!(matches!(
        next(&mut unknown).await,
        DriverEvent::ResumeFailed { .. }
    ));
    assert_ne!(ready(&mut unknown).await, "thr-old");
    assert_eq!(fake.received("thread/revert").len(), 1);
    provider.shutdown().await;
}

#[tokio::test]
async fn resume_uses_exclude_turns_and_falls_back_like_t3() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, Some("thr-old")))
        .await
        .unwrap();
    assert_eq!(ready(&mut handle).await, "thr-old");
    let cwd = fake.dir.path().display().to_string();
    assert_eq!(
        fake.received("thread/resume")[0]["params"],
        json!({
            "threadId": "thr-old",
            "excludeTurns": true,
            "cwd": cwd,
            "model": "gpt-6-luna",
            "config": {
                "tools.update_plan.enabled": true,
                "mcp_optional_startup_grace_ms": 10000,
                "features.concurrent_reasoning_summaries": true
            }
        })
    );

    let mut missing = provider
        .start(fake.config(PermissionMode::ApprovalRequired, Some("missing")))
        .await
        .unwrap();
    assert_eq!(
        next(&mut missing).await,
        DriverEvent::ResumeFailed {
            detail: "thread not found: missing".into()
        }
    );
    let fresh = ready(&mut missing).await;
    assert!(fresh.starts_with("thr-"));

    let mut archived = provider
        .start(fake.config(PermissionMode::ApprovalRequired, Some("archived")))
        .await
        .unwrap();
    assert_eq!(ready(&mut archived).await, "archived");
    assert_eq!(
        fake.received("thread/unarchive")[0]["params"],
        json!({ "threadId": "archived" })
    );

    let busy = provider
        .start(fake.config(PermissionMode::ApprovalRequired, Some("busy")))
        .await;
    match busy {
        Err(StartError::Failed(detail)) => {
            assert!(detail.starts_with("This conversation is open in another Codex client"))
        }
        Err(other) => panic!("unexpected {other:?}"),
        Ok(_) => panic!("busy thread should not start"),
    }
    provider.shutdown().await;
}

#[tokio::test]
async fn shutdown_unsubscribes_and_closes_events() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    let thread = ready(&mut handle).await;
    handle.send(DriverCommand::Shutdown);
    assert!(
        tokio::time::timeout(WAIT, handle.events.recv())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        fake.eventually(|f| !f.received("thread/unsubscribe").is_empty())
            .await
    );
    assert_eq!(
        fake.received("thread/unsubscribe")[0]["params"],
        json!({ "threadId": thread })
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn probe_reads_version_and_account() {
    let fake = fake();
    let provider = CodexProvider::new();
    let status = provider
        .probe(&LaunchCommand {
            program: fake.program.clone(),
            args: vec!["-c".into(), "model=o9-mini".into()],
            env: fake.env(),
        })
        .await;
    assert!(status.installed);
    assert_eq!(status.version.as_deref(), Some("0.172.0"));
    assert_eq!(status.authenticated, Some(true));
    let spawn = &fake.of_kind("spawn")[0];
    let argv: Vec<String> = serde_json::from_value(spawn["argv"].clone()).unwrap();
    assert!(
        argv.windows(2).any(|w| w == ["-c", "model=o9-mini"]),
        "{argv:?}"
    );
    assert_eq!(spawn["mise"], "1");
    assert_eq!(spawn["originator"], "s1code");
    assert_eq!(
        fake.received("initialize")[0]["params"]["capabilities"],
        json!({ "experimentalApi": true })
    );
    assert_eq!(fake.received("account/read")[0]["params"], json!({}));

    let missing = provider
        .probe(&LaunchCommand {
            program: "/definitely/not/here/codex".into(),
            args: Vec::new(),
            env: fake.env(),
        })
        .await;
    assert!(!missing.installed);
    assert_eq!(missing.version, None);

    let not_found = provider
        .start(SessionConfig {
            program: "/definitely/not/here/codex".into(),
            args: Vec::new(),
            effort: None,
            service_tier: None,
            ..fake.config(PermissionMode::ApprovalRequired, None)
        })
        .await;
    assert!(matches!(not_found, Err(StartError::NotInstalled(_))));
}

#[tokio::test]
async fn service_tier_updates_each_turn_on_a_shared_app_server() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut config = fake.config(PermissionMode::ApprovalRequired, None);
    config.service_tier = Some("priority".into());
    let mut handle = provider.start(config).await.unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("hello"));
    until(&mut handle, is_turn_end).await;

    handle.send(DriverCommand::Configure(s1_provider::TurnOptions {
        service_tier: Some("default".into()),
        ..Default::default()
    }));
    handle.send(DriverCommand::prompt("hello"));
    until(&mut handle, is_turn_end).await;

    let starts = fake.received("turn/start");
    assert_eq!(starts[0]["params"]["serviceTier"], "priority");
    assert_eq!(starts[1]["params"]["serviceTier"], "default");
    provider.shutdown().await;
}
