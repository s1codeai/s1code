#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use s1_codex::CodexProvider;
use s1_protocol::event::StopReason;
use s1_protocol::item::{ItemBody, ItemStatus, SystemCode};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::testing::{
    Lifelines, WAIT, install_script, next, ready, turn_ended, until, user_prompt,
};
use s1_provider::{
    DriverCommand, DriverEvent, LaunchCommand, Provider, SessionConfig, StartError, SubagentUpdate,
};
use serde_json::{Value, json};
use tempfile::TempDir;

const SCRIPT: &str = include_str!("support/fake_app_server.py");

static PROGRAM: LazyLock<PathBuf> =
    LazyLock::new(|| install_script(Path::new(env!("CARGO_TARGET_TMPDIR")), "fake-codex", SCRIPT));

struct Fake {
    dir: TempDir,
    program: String,
    log: PathBuf,
    servers: Lifelines,
}

fn fake() -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log.jsonl");
    Fake {
        program: PROGRAM.display().to_string(),
        servers: Lifelines::bind(&dir.path().join("servers")),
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
        env.insert(
            "FAKE_LIFELINE".into(),
            self.dir.path().join("servers").display().to_string(),
        );
        env
    }

    fn config(&self, mode: PermissionMode, resume: Option<&str>) -> SessionConfig {
        SessionConfig {
            env: self.env(),
            mode,
            resume: resume.map(str::to_owned),
            client_version: "9.9.9".into(),
            ..SessionConfig::new("thr_test", self.dir.path(), self.program.clone())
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
                "features.concurrent_reasoning_summaries": true,
                "features.default_mode_request_user_input": true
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
            "collaborationMode": { "mode": "default", "settings": { "model": "gpt-6-luna" } },
            "additionalContext": {
                "s1code_runtime": {
                    "kind": "application",
                    "value": "<runtime_info>In case you're asked: you are running in s1code through the Codex harness, as gpt-6-luna. No need to mention this otherwise. You can embed images using Markdown image syntax with absolute file paths. Link every other file you cite or produce by its absolute path, as in [http.ts:42](/abs/path/http.ts:42), so the user can open it in s1code's files viewer.</runtime_info>"
                }
            }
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
    let after = until(&mut handle, turn_ended).await;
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
    let extra_roots = vec![std::env::temp_dir().join("additional directory")];
    let mut full = fake.config(PermissionMode::FullAccess, None);
    full.extra_roots = extra_roots.clone();
    let mut workspace = fake.config(PermissionMode::AutoAcceptEdits, None);
    workspace.extra_roots = extra_roots.clone();
    let mut first = provider.start(full).await.unwrap();
    let mut second = provider.start(workspace).await.unwrap();
    let first_id = ready(&mut first).await;
    let second_id = ready(&mut second).await;
    assert_ne!(first_id, second_id);
    first.send(DriverCommand::prompt("echo"));
    second.send(DriverCommand::prompt("echo"));
    for (handle, id) in [(&mut first, &first_id), (&mut second, &second_id)] {
        let events = until(handle, turn_ended).await;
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
    assert!(policies.contains(&json!({ "type": "workspaceWrite", "writableRoots": extra_roots })));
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
    let events = until(&mut handle, turn_ended).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool { body, .. } if body.is_compaction()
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
    let events = until(&mut handle, turn_ended).await;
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
    let events = until(&mut handle, turn_ended).await;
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
    let mut server = fake.servers.next().await;
    server
        .until(|| {
            !fake
                .received("thread/backgroundTerminals/terminate")
                .is_empty()
        })
        .await;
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
    let unsupported = user_prompt("unsupported");
    handle.send(DriverCommand::Prompt(unsupported.clone()));
    until(&mut handle, |e| {
        *e == DriverEvent::SteerRejected(unsupported.clone())
    })
    .await;
    handle.send(DriverCommand::Interrupt);
    let late = user_prompt("late");
    handle.send(DriverCommand::Prompt(late.clone()));
    let events = until(&mut handle, turn_ended).await;
    assert!(
        events.contains(&DriverEvent::SteerRejected(late)),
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
    let events = until(&mut handle, turn_ended).await;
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
    assert_eq!(events.iter().filter(|event| turn_ended(event)).count(), 1);
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    handle.send(DriverCommand::prompt("echo"));
    let events = until(&mut handle, turn_ended).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { text: Some(t), .. } if t.starts_with("reply ")
    )));
    provider.shutdown().await;
}

#[tokio::test]
async fn interacted_reattaches_an_existing_child_and_never_adopts_the_root() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::Auto, Some("existing-parent")))
        .await
        .unwrap();
    ready(&mut handle).await;
    for _ in 0..2 {
        handle.send(DriverCommand::prompt("resume-child"));
        let events = until(&mut handle, turn_ended).await;
        let child = child_events(&events);
        assert!(matches!(
            child.first(),
            Some((_, SubagentUpdate::Started { .. }))
        ));
        assert!(
            child.iter().any(|(key, u)| key == "subagent:existing-child"
                && matches!(u, SubagentUpdate::Prompt(text) if text == "say hello")),
            "{events:?}"
        );
        assert!(child.iter().any(|(_, u)| matches!(child_event(u),
            Some(DriverEvent::TextDone {text:Some(text), ..}) if text == "Hello.")));
        assert!(!child.iter().any(|(_, u)| matches!(child_event(u),
            Some(DriverEvent::Tool {key, ..}) if key == "subagent:existing-parent")));
        assert!(matches!(
            child.last().and_then(|(_, u)| child_event(u)),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            })
        ));
    }
    provider.shutdown().await;
}

#[tokio::test]
async fn resumed_child_approval_stays_answerable_after_the_parent_turn() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, Some("parent")))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("resume-approve"));
    let parent = until(&mut handle, turn_ended).await;
    assert!(
        !parent
            .iter()
            .any(|event| matches!(event, DriverEvent::ApprovalWithdrawn { .. }))
    );
    let request_key = child_events(&parent)
        .iter()
        .find_map(|(_, update)| match child_event(update) {
            Some(DriverEvent::Approval(ask)) => Some(ask.request_key.clone()),
            _ => None,
        })
        .unwrap();
    handle.send(DriverCommand::Answer {
        request_key,
        decision: Decision::AllowOnce,
    });
    let late = until(&mut handle, |e|matches!(e,DriverEvent::Subagent{update,..} if child_event(update).is_some_and(turn_ended))).await;
    assert!(child_events(&late).iter().any(|(_,u)|matches!(child_event(u),Some(DriverEvent::TextDone{text:Some(t),..}) if t=="Hello.")));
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
    let events = until(&mut handle, turn_ended).await;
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
    let events = until(&mut handle, turn_ended).await;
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
    let events = until(&mut handle, turn_ended).await;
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
    let events = until(&mut handle, turn_ended).await;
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
    let events = until(&mut handle, turn_ended).await;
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
    until(&mut handle, turn_ended).await;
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
    for prompt in ["background", "background-child"] {
        handle.send(DriverCommand::prompt(prompt));
        until(&mut handle, turn_ended).await;
    }
    handle.send(DriverCommand::prompt("crash"));
    let events = until(&mut handle, |e| matches!(e, DriverEvent::Exited { .. })).await;
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty())),
        "{events:?}"
    );
    assert!(!events.iter().any(|event| matches!(event, DriverEvent::Subagent { update, .. } if matches!(child_event(update), Some(DriverEvent::TurnEnded { .. })))), "{events:?}");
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
                "features.concurrent_reasoning_summaries": true,
                "features.default_mode_request_user_input": true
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
    let mut server = fake.servers.next().await;
    server
        .until(|| !fake.received("thread/unsubscribe").is_empty())
        .await;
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
        .probe(LaunchCommand {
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
    assert_eq!(
        status.account.label.as_deref(),
        Some("ChatGPT Pro 200 Subscription")
    );
    assert_eq!(status.limits.unwrap().windows[0].used_percent, 17);
    let mut env = fake.env();
    env.insert(
        "FAKE_CONFIG".into(),
        json!({
            "model_provider": "custom",
            "model_providers": {"custom": {"base_url":"https://gateway.example.invalid/v1"}}
        })
        .to_string(),
    );
    let custom = provider
        .probe(LaunchCommand {
            program: fake.program.clone(),
            args: vec![],
            env,
        })
        .await;
    assert_eq!(custom.account.kind.as_deref(), Some("customEndpoint"));
    assert!(custom.limits.is_none());
    assert_eq!(fake.received("account/rateLimits/read").len(), 1);

    let missing = provider
        .probe(LaunchCommand {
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
    until(&mut handle, turn_ended).await;

    handle.send(DriverCommand::Configure(s1_provider::TurnOptions {
        service_tier: Some("default".into()),
        effort: Some("high".into()),
        ..Default::default()
    }));
    handle.send(DriverCommand::prompt("hello"));
    until(&mut handle, turn_ended).await;

    let starts = fake.received("turn/start");
    assert_eq!(starts[0]["params"]["serviceTier"], "priority");
    assert_eq!(starts[1]["params"]["serviceTier"], "default");
    let runtime = |start: &serde_json::Value| {
        start["params"]["additionalContext"]["s1code_runtime"]["value"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(!runtime(&starts[0]).contains("reasoning effort"));
    assert!(runtime(&starts[1]).contains(" with high reasoning effort. No need"));
    provider.shutdown().await;
}

#[tokio::test]
async fn idle_release_unsubscribes_kills_and_reattaches_on_next_prompt() {
    let fake = fake();
    let provider = CodexProvider::with_idle_timeout(Duration::from_millis(300));
    let config = SessionConfig {
        model: Some("gpt-6-astra".into()),
        ..fake.config(PermissionMode::ApprovalRequired, None)
    };
    let mut handle = provider.start(config).await.unwrap();
    let thread = ready(&mut handle).await;
    assert!(fake.received("model/list").is_empty());

    let mut first = fake.servers.next().await;
    first
        .until(|| !fake.received("thread/unsubscribe").is_empty())
        .await;
    first.ended().await;
    assert_eq!(
        fake.received("thread/unsubscribe")[0]["params"],
        json!({ "threadId": thread })
    );

    handle.send(DriverCommand::prompt("echo"));
    let events = until(&mut handle, turn_ended).await;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, DriverEvent::Ready { .. }))
    );
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    assert_eq!(fake.received("initialize").len(), 2);
    let resume = &fake.received("thread/resume")[0]["params"];
    assert_eq!(resume["threadId"], json!(thread));
    assert_eq!(resume["excludeTurns"], true);
    assert_eq!(resume["model"], "gpt-6-astra");
    let turn = &fake.received("turn/start")[0]["params"];
    assert_eq!(turn["effort"], "medium");
    assert_eq!(
        turn["collaborationMode"],
        json!({ "mode": "default", "settings": { "model": "gpt-6-astra", "reasoning_effort": "medium" } })
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn background_terminals_survive_settlement_and_stop_when_idle() {
    use s1_protocol::task::BackgroundKind;
    let fake = fake();
    let provider = CodexProvider::with_idle_timeout(Duration::from_secs(60));
    let mut handle = provider
        .start(fake.config(PermissionMode::Auto, None))
        .await
        .unwrap();
    let thread = ready(&mut handle).await;
    handle.send(DriverCommand::prompt("background"));
    let events = until(&mut handle, turn_ended).await;
    let tasks = events
        .iter()
        .find_map(|event| match event {
            DriverEvent::BackgroundTasks(tasks) => Some(tasks),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        tasks
            .iter()
            .map(|task| task.task_id.as_str())
            .collect::<Vec<_>>(),
        ["one", "two"]
    );
    assert!(tasks.iter().all(|task| task.kind == BackgroundKind::Command
        && !task.auto_awaited
        && task.description.as_deref() == Some(&task.task_id)
        && task.command.as_deref() == Some("/bin/zsh -lc 'echo hello'")));
    until(&mut handle, |event| {
        matches!(event, DriverEvent::Tool {
        key, status:ItemStatus::Running, body:ItemBody::ExecCommand{output,..}, ..
    } if key == "one" && output.head == "ready\n")
    })
    .await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(61)).await;
    tokio::time::resume();
    handle.send(DriverCommand::prompt("finish-one"));
    let events = until(&mut handle, turn_ended).await;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(tasks)
        if tasks.len() == 1 && tasks[0].task_id == "two"))
    );
    handle.send(DriverCommand::Interrupt);
    until(
        &mut handle,
        |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
    )
    .await;
    assert!(fake.received("thread/unsubscribe").is_empty());
    assert!(fake.received("turn/interrupt").is_empty());
    assert_eq!(
        fake.received("thread/backgroundTerminals/terminate")[0]["params"],
        json!({"threadId": thread, "processId": "4243"})
    );
    provider.shutdown().await;
}

#[tokio::test]
async fn pool_release_at_the_pin_limit_withdraws_background_commands() {
    let fake = fake();
    let provider = CodexProvider::with_idle_timeout(Duration::from_secs(60));
    let mut handle = provider
        .start(fake.config(PermissionMode::Auto, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("background"));
    until(&mut handle, turn_ended).await;
    let server = fake.servers.next().await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(4 * 60 * 60 + 1)).await;
    tokio::time::resume();
    until(
        &mut handle,
        |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
    )
    .await;
    server.ended().await;
    assert!(!fake.received("thread/unsubscribe").is_empty());
    provider.shutdown().await;
}

#[tokio::test]
async fn idle_stop_routes_to_a_still_running_native_child() {
    let fake = fake();
    let provider = CodexProvider::with_idle_timeout(Duration::from_secs(60));
    let mut handle = provider
        .start(fake.config(PermissionMode::Auto, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    for (prompt, child, turn) in [
        ("background-child", "child-turn-2", "child-turn-turn-2"),
        ("resume-background", "existing-child", "child-turn-turn-3"),
    ] {
        handle.send(DriverCommand::prompt(prompt));
        let events = until(&mut handle, turn_ended).await;
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, DriverEvent::BackgroundTasks(_)))
        );
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(61)).await;
        tokio::time::resume();
        handle.send(DriverCommand::Interrupt);
        until(&mut handle, |event| matches!(event, DriverEvent::Subagent{update, ..}
        if matches!(child_event(update), Some(DriverEvent::TurnEnded {stop:StopReason::Cancelled, ..})))).await;
        assert_eq!(
            fake.received("turn/interrupt").last().unwrap()["params"],
            json!({"threadId":child,"turnId":turn})
        );
    }
    provider.shutdown().await;
}

#[tokio::test]
async fn native_child_reports_completion_or_failure_after_the_root_turn() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::Auto, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    for (prompt, expected) in [
        ("background-child-completes", StopReason::EndTurn),
        ("background-child-fails", StopReason::Failed),
        ("resume-interrupted", StopReason::Cancelled),
    ] {
        handle.send(DriverCommand::prompt(prompt));
        let root = until(&mut handle, turn_ended).await;
        let children = child_events(&root);
        let (key, _) = children
            .iter()
            .find(|(_, update)| matches!(update, SubagentUpdate::Started { .. }))
            .unwrap();
        assert!(
            !children
                .iter()
                .any(|(_, update)| child_event(update).is_some_and(turn_ended))
        );
        let late = until(&mut handle, |e| matches!(e, DriverEvent::Subagent { key: id, update } if id == key && matches!(child_event(update), Some(DriverEvent::TurnEnded { stop, .. }) if *stop == expected))).await;
        if expected == StopReason::EndTurn {
            assert!(child_events(&late).iter().any(|(_, update)| matches!(child_event(update), Some(DriverEvent::TextDone {text:Some(text),..}) if text == "Hello.")));
        }
    }
    provider.shutdown().await;
}

#[tokio::test]
async fn async_questions_are_asked_and_answered_by_steering_the_turn() {
    let fake = fake();
    let provider = CodexProvider::new();
    let mut handle = provider
        .start(fake.config(PermissionMode::ApprovalRequired, None))
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("ask-async"));
    let events = until(&mut handle, |e| {
        matches!(e, DriverEvent::MessageQuestion { .. })
    })
    .await;
    assert!(
        !events.iter().any(|e| matches!(
            e,
            DriverEvent::TextDone { key, .. } | DriverEvent::Tool { key, .. }
                if key == "call_ef60" || key == "call_sleep"
        )),
        "{events:?}"
    );
    let Some(DriverEvent::MessageQuestion { key, questions }) = events.last() else {
        unreachable!()
    };
    assert_eq!(key, "call_ef60");
    assert_eq!(questions[0].question, "Which color?");
    handle.send(DriverCommand::prompt("Which color?\nBlue"));
    let events = until(&mut handle, turn_ended).await;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, DriverEvent::Tool { key, .. } if key == "call_sleep")),
        "{events:?}"
    );
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    let steer = &fake.received("turn/steer")[0]["params"];
    assert_eq!(steer["input"][0]["text"], "Which color?\nBlue");
    provider.shutdown().await;
}
