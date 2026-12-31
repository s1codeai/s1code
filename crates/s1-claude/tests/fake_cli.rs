#![cfg(unix)]

use s1_protocol::platform::canonicalize;

use std::path::{Path, PathBuf};

use s1_claude::ClaudeProvider;
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, Question, QuestionOption};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::testing::{Lifelines, next, shutdown, turn_ended, until, user_prompt};
use s1_provider::{
    ApprovalRequest, DriverCommand, DriverEvent, Provider, SessionConfig, SubagentUpdate,
    TurnOptions,
};
use serde_json::Value;

#[path = "support/config.rs"]
mod config;

struct Harness {
    dir: tempfile::TempDir,
    logs: PathBuf,
    work: PathBuf,
    groups: Lifelines,
}

impl Harness {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        Self {
            groups: Lifelines::bind(&dir.path().join("groups")),
            dir,
            logs,
            work,
        }
    }

    fn config(&self, resume: Option<&str>) -> SessionConfig {
        config::config(
            &self.work,
            &self.logs,
            &self.dir.path().join("groups"),
            resume,
        )
    }

    fn gate(&self, config: &mut SessionConfig) -> Lifelines {
        let path = self.dir.path().join("gate");
        config
            .env
            .insert("FAKE_CLAUDE_GATE".into(), path.display().to_string());
        Lifelines::bind(&path)
    }

    fn log(&self, name: &str) -> Vec<Value> {
        self.raw_log(name)
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn raw_log(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.logs.join(name))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn canonical(path: &Path) -> PathBuf {
    canonicalize(path).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn drives_a_fake_cli_through_text_approval_interrupt_and_mode_change() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    config.extra_roots = vec![
        harness.dir.path().join("shared"),
        harness.dir.path().join("more docs"),
    ];
    for root in &config.extra_roots {
        std::fs::create_dir(root).unwrap();
    }
    let expected_dirs = std::iter::once(&harness.work)
        .chain(&config.extra_roots)
        .map(|path| format!("--add-dir={}", path.display()))
        .collect::<Vec<_>>();
    let mut handle = ClaudeProvider::new().start(config).await.expect("start");

    let DriverEvent::Ready { native_id } = next(&mut handle).await else {
        panic!("first event is Ready");
    };
    assert_eq!(native_id.len(), 36);

    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 1);
    let spawn = &spawns[0];
    let argv: Vec<String> = serde_json::from_value(spawn["argv"].clone()).unwrap();
    assert_eq!(
        &argv[..5],
        &[
            "--output-format",
            "stream-json",
            "--verbose",
            "--input-format",
            "stream-json"
        ]
    );
    assert!(argv.contains(&format!("--session-id={native_id}")));
    assert!(argv.contains(&"--permission-mode=default".to_owned()));
    assert!(argv.contains(&"--permission-prompt-tool=stdio".to_owned()));
    let added = argv
        .iter()
        .filter(|arg| arg.starts_with("--add-dir="))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(added, expected_dirs);
    assert_eq!(
        canonical(Path::new(spawn["cwd"].as_str().unwrap())),
        canonical(&harness.work)
    );
    assert_eq!(spawn["pid"], spawn["pgid"]);
    assert_eq!(spawn["fd3"], false);
    assert_eq!(spawn["fd4"], false);
    assert!(
        spawn["group"].as_i64().unwrap() >= 2,
        "watcher shares the group"
    );
    assert_eq!(spawn["entrypoint"], "s1code");
    assert_eq!(spawn["sdk"], "0.3.321");
    assert_eq!(spawn["reads_state"], "1");
    assert_eq!(spawn["claudecode"], Value::Null);
    assert_eq!(spawn["nonblocking"], Value::Null);
    let first_group = harness.groups.next().await;

    let stdin = harness.raw_log("stdin.jsonl");
    let init: Value = serde_json::from_str(&stdin[0]).unwrap();
    assert_eq!(init["type"], "control_request");
    let mut request = init["request"].clone();
    let append = request
        .as_object_mut()
        .unwrap()
        .remove("appendSystemPrompt")
        .unwrap();
    assert_eq!(
        append,
        s1_provider::RuntimeInfo {
            harness: "Claude Code",
            ..Default::default()
        }
        .text()
    );
    assert_eq!(
        request,
        serde_json::json!({"subtype": "initialize", "title": "Fake thread", "promptSuggestions": false, "hooks":{"Stop":[{"hookCallbackIds":["s1-stop"]}]}})
    );

    handle.send(DriverCommand::prompt("hello"));
    let events = until(&mut handle, turn_ended).await;
    let deltas: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => Some(delta.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec!["Hel", "lo"]);
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { key, text: Some(t), .. } if key == "msg_1:text:0" && t == "Hello"
    )));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            ..
        })
    ));
    let prompt: Value = serde_json::from_str(&harness.raw_log("stdin.jsonl")[1]).unwrap();
    assert_eq!(prompt["type"], "user");
    assert_eq!(
        prompt["message"],
        serde_json::json!({"role": "user", "content": "hello"})
    );
    assert_eq!(prompt["parent_tool_use_id"], Value::Null);
    assert_eq!(prompt["uuid"].as_str().unwrap().len(), 36);

    handle.send(DriverCommand::prompt("run"));
    let events = until(&mut handle, |e| matches!(e, DriverEvent::Approval(_))).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool { key, status: ItemStatus::Running, body: ItemBody::ExecCommand { command, .. }, .. }
            if key == "toolu_1" && command == "echo hi"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool {
            status: ItemStatus::Pending,
            ..
        }
    )));
    let Some(DriverEvent::Approval(approval)) = events.last() else {
        unreachable!()
    };
    assert_eq!(approval.request_key, "req-1");
    assert_eq!(approval.tool_key.as_deref(), Some("toolu_1"));
    assert_eq!(approval.action, ActionCode::Execute);
    assert_eq!(approval.command.as_deref(), Some("echo hi"));
    assert!(approval.offers_session);
    assert!(!approval.always_ask);

    handle.send(DriverCommand::Answer {
        request_key: "req-1".into(),
        decision: Decision::AllowOnce,
    });
    let events = until(&mut handle, turn_ended).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool { status: ItemStatus::Completed, body: ItemBody::ExecCommand { output, exit_code: Some(0), .. }, .. }
            if output.head == "hi\n"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { text: Some(t), .. } if t == "done"
    )));
    assert_eq!(
        harness.raw_log("responses.jsonl")[0],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-1","response":{"behavior":"allow","updatedInput":{"command":"echo hi","description":"say hi"},"toolUseID":"toolu_1","decisionClassification":"user_temporary"}}}"#
    );

    handle.send(DriverCommand::prompt("wait"));
    until(
        &mut handle,
        |e| matches!(e, DriverEvent::Text { delta, .. } if delta == "working"),
    )
    .await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::Cancelled,
            failure: None,
            ..
        })
    ));
    let interrupt: Vec<Value> = harness
        .log("stdin.jsonl")
        .into_iter()
        .filter(|m| m["request"]["subtype"] == "interrupt")
        .collect();
    assert_eq!(interrupt.len(), 1);
    assert_eq!(
        interrupt[0]["request"],
        serde_json::json!({"subtype": "interrupt"})
    );

    first_group.ended().await;

    handle.send(DriverCommand::SetMode(PermissionMode::FullAccess));
    handle.send(DriverCommand::prompt("hello"));
    let events = until(&mut handle, turn_ended).await;
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 2);
    let argv: Vec<String> = serde_json::from_value(spawns[1]["argv"].clone()).unwrap();
    assert!(argv.contains(&format!("--resume={native_id}")));
    assert!(!argv.iter().any(|a| a.starts_with("--session-id")));
    assert!(argv.contains(&"--permission-mode=bypassPermissions".to_owned()));
    assert!(argv.contains(&"--allow-dangerously-skip-permissions".to_owned()));
    assert_eq!(spawns[1]["nonblocking"], "0");
    let second_group = harness.groups.next().await;

    shutdown(handle).await;
    second_group.ended().await;
}

fn context_used(event: &DriverEvent) -> Option<u64> {
    match event {
        DriverEvent::Context(report) => Some(report.used),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn context_is_read_after_each_request_and_compaction_and_before_a_stop() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    handle.send(DriverCommand::prompt("meter"));
    let events = until(&mut handle, turn_ended).await;
    let used: Vec<_> = events.iter().filter_map(context_used).collect();
    assert_eq!(used, [1000, 300], "{events:?}");

    handle.send(DriverCommand::prompt("meter-stop"));
    until(&mut handle, |event| {
        matches!(event, DriverEvent::Text { .. })
    })
    .await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;
    let used: Vec<_> = events.iter().filter_map(context_used).collect();
    assert_eq!(used, [700], "{events:?}");
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn prompt_during_an_interrupt_is_rejected_not_dropped() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    let gate = harness.gate(&mut config);
    let mut handle = ClaudeProvider::new().start(config).await.expect("start");
    next(&mut handle).await;
    handle.send(DriverCommand::prompt("wait"));
    until(
        &mut handle,
        |e| matches!(e, DriverEvent::Text { delta, .. } if delta == "working"),
    )
    .await;
    handle.send(DriverCommand::Interrupt);
    let held = gate.next().await;
    let late = user_prompt("late");
    handle.send(DriverCommand::Prompt(late.clone()));
    let events = until(&mut handle, |e| {
        *e == DriverEvent::SteerRejected(late.clone())
    })
    .await;
    assert!(!events.iter().any(turn_ended), "{events:?}");
    drop(held);
    let events = until(&mut handle, turn_ended).await;
    assert!(
        matches!(
            events.last(),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::Cancelled,
                ..
            })
        ),
        "{events:?}"
    );

    handle.send(DriverCommand::prompt("hello"));
    let events = until(&mut handle, turn_ended).await;
    assert!(
        matches!(
            events.last(),
            Some(DriverEvent::TurnEnded {
                stop: StopReason::EndTurn,
                ..
            })
        ),
        "{events:?}"
    );
    let prompts: Vec<Value> = harness
        .log("stdin.jsonl")
        .into_iter()
        .filter(|m| m["type"] == "user")
        .map(|m| m["message"]["content"].clone())
        .collect();
    assert_eq!(prompts, ["wait", "hello"]);
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn withdrawn_approval_is_answered_with_the_cancel_body() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("cancel"));
    let events = until(&mut handle, turn_ended).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DriverEvent::Approval(a) if a.request_key == "req-2"))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::ApprovalWithdrawn { request_key } if request_key == "req-2"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool {
            status: ItemStatus::Failed,
            ..
        }
    )));
    assert_eq!(
        harness.raw_log("responses.jsonl")[0],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-2","response":{"behavior":"deny","message":"User cancelled tool execution.","toolUseID":"toolu_1","decisionClassification":"user_reject","interrupt":true}}}"#
    );
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_user_question_round_trips_the_answers() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("ask"));
    let events = until(&mut handle, |e| matches!(e, DriverEvent::Question { .. })).await;
    let Some(DriverEvent::Question {
        request_key,
        questions,
        ..
    }) = events.last()
    else {
        panic!("question event");
    };
    assert_eq!(request_key, "req-ask");
    assert_eq!(
        questions,
        &vec![Question {
            id: "Which database?".into(),
            header: "Storage".into(),
            question: "Which database?".into(),
            options: vec![
                QuestionOption {
                    label: "SQLite".into(),
                    description: "Local file".into(),
                },
                QuestionOption {
                    label: "Postgres".into(),
                    description: "Postgres".into(),
                },
            ],
            multi_select: false,
        }]
    );
    handle.send(DriverCommand::AnswerQuestion {
        request_key: request_key.clone(),
        answers: [("Which database?".to_owned(), vec!["SQLite".to_owned()])].into(),
    });
    until(&mut handle, turn_ended).await;
    let response = &harness.log("responses.jsonl")[0]["response"]["response"];
    assert_eq!(response["behavior"], "allow");
    assert_eq!(response["toolUseID"], "toolu_ask");
    assert_eq!(
        response["updatedInput"]["answers"]["Which database?"],
        "SQLite"
    );
    assert_eq!(
        response["updatedInput"]["questions"][0]["header"],
        "Storage"
    );
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_resume_falls_back_to_a_fresh_session() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(Some("missing-session")))
        .await
        .expect("start");
    let DriverEvent::ResumeFailed { detail } = next(&mut handle).await else {
        panic!("resume failure is reported first");
    };
    assert_eq!(
        detail,
        "No conversation found with session ID: missing-session"
    );
    let DriverEvent::Ready { native_id } = next(&mut handle).await else {
        panic!("fresh session is ready");
    };
    assert_ne!(native_id, "missing-session");
    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 2);
    let first: Vec<String> = serde_json::from_value(spawns[0]["argv"].clone()).unwrap();
    assert!(first.contains(&"--resume=missing-session".to_owned()));
    assert_eq!(spawns[0]["nonblocking"], "0");
    let second: Vec<String> = serde_json::from_value(spawns[1]["argv"].clone()).unwrap();
    assert!(second.contains(&format!("--session-id={native_id}")));
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_program_is_not_installed() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    config.program = "claude-binary-that-does-not-exist".into();
    let error = ClaudeProvider::new().start(config).await.err().unwrap();
    assert!(
        matches!(error, s1_provider::StartError::NotInstalled(_)),
        "{error:?}"
    );
}

fn child_ended(event: &DriverEvent) -> bool {
    matches!(
        event,
        DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. }
            if matches!(**inner, DriverEvent::TurnEnded { .. })
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn background_agent_mirrors_into_a_subagent_that_outlives_the_turn() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("delegate"));
    let turn = until(&mut handle, turn_ended).await;
    let started = turn.iter().position(|e| {
        matches!(
            e,
            DriverEvent::Subagent { key, update: SubagentUpdate::Started { title: Some(title), .. } }
                if key == "toolu_agent" && title == "Say pong"
        )
    });
    let tool = turn.iter().position(|e| {
        matches!(e, DriverEvent::Tool { key, body: ItemBody::Generic { action: ActionCode::Delegate, .. }, .. } if key == "toolu_agent")
    });
    assert!(tool.is_some() && tool < started, "{turn:?}");
    assert!(turn.iter().any(|e| matches!(
        e,
        DriverEvent::Subagent { update: SubagentUpdate::Prompt(prompt), .. } if prompt == "Reply with pong."
    )));
    assert!(!turn.iter().any(child_ended), "{turn:?}");
    assert!(!turn.iter().any(|e| matches!(
        e,
        DriverEvent::Text { delta, .. } if delta.contains("thinking it over")
    )));
    let after = until(&mut handle, child_ended).await;
    assert!(
        after
            .iter()
            .all(|e| matches!(e, DriverEvent::Subagent { key, .. } if key == "toolu_agent")),
        "{after:?}"
    );
    assert!(after.iter().any(|e| matches!(
        e,
        DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. }
            if matches!(&**inner, DriverEvent::TextDone { text: Some(t), .. } if t == "pong")
    )));
    assert!(matches!(
        after.last(),
        Some(DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. })
            if matches!(**inner, DriverEvent::TurnEnded { stop: StopReason::EndTurn, .. })
    ));
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_waking_after_a_background_agent_opens_its_own_turn() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("delegate"));
    until(&mut handle, turn_ended).await;
    until(&mut handle, child_ended).await;
    let wake = until(&mut handle, turn_ended).await;
    assert!(
        matches!(wake.first(), Some(DriverEvent::WakeStarted)),
        "{wake:?}"
    );
    assert!(wake.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { channel: DeltaChannel::Message, text: Some(t), .. } if t == "Child said pong"
    )), "{wake:?}");
    assert!(matches!(
        wake.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_tool_approval_is_asked_in_the_child_and_its_reply_closes_the_child() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("delegate-sync"));
    let asked = until(&mut handle, |e| {
        matches!(e, DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. } if matches!(**inner, DriverEvent::Approval(_)))
    })
    .await;
    assert!(
        !asked.iter().any(|e| matches!(e, DriverEvent::Tool { key, .. } | DriverEvent::Approval(ApprovalRequest { tool_key: Some(key), .. }) if key == "toolu_sub")),
        "{asked:?}"
    );
    let Some(DriverEvent::Subagent {
        key,
        update: SubagentUpdate::Event(inner),
    }) = asked.last()
    else {
        panic!("{asked:?}")
    };
    let DriverEvent::Approval(request) = &**inner else {
        panic!("{inner:?}")
    };
    assert_eq!(key, "toolu_agent");
    assert_eq!(request.tool_key.as_deref(), Some("toolu_sub"));
    assert!(asked.iter().any(|e| matches!(
        e,
        DriverEvent::Subagent { key, update: SubagentUpdate::Event(inner) }
            if key == "toolu_agent" && matches!(&**inner, DriverEvent::Tool { key, status: ItemStatus::Pending, .. } if key == "toolu_sub")
    )));
    handle.send(DriverCommand::Answer {
        request_key: request.request_key.clone(),
        decision: Decision::AllowOnce,
    });
    let rest = until(&mut handle, turn_ended).await;
    let child: Vec<&DriverEvent> = rest
        .iter()
        .filter_map(|e| match e {
            DriverEvent::Subagent {
                update: SubagentUpdate::Event(inner),
                ..
            } => Some(&**inner),
            _ => None,
        })
        .collect();
    assert!(child.iter().any(|e| matches!(e, DriverEvent::Tool { key, status: ItemStatus::Completed, .. } if key == "toolu_sub")));
    let reply = child
        .iter()
        .position(
            |e| matches!(e, DriverEvent::TextDone { text: Some(t), .. } if t == "files: a.txt"),
        )
        .expect("child reply");
    let ended = child
        .iter()
        .position(|e| {
            matches!(
                e,
                DriverEvent::TurnEnded {
                    stop: StopReason::EndTurn,
                    ..
                }
            )
        })
        .expect("child ended");
    assert!(reply < ended, "{child:?}");
    shutdown(handle).await;
}

#[tokio::test]
async fn a_resume_point_pins_the_session_head() {
    let harness = Harness::new();
    let mut config = harness.config(Some("11111111-2222-4333-8444-555555555555"));
    config.resume_at = Some("assistant-uuid-1".into());
    let mut handle = ClaudeProvider::new().start(config).await.expect("start");
    let DriverEvent::Ready { .. } = next(&mut handle).await else {
        panic!("first event is Ready");
    };
    let spawns = harness.log("spawns.jsonl");
    let argv: Vec<String> = serde_json::from_value(spawns[0]["argv"].clone()).unwrap();
    let resume = argv
        .iter()
        .position(|arg| arg == "--resume=11111111-2222-4333-8444-555555555555");
    let at = argv
        .iter()
        .position(|arg| arg == "--resume-session-at=assistant-uuid-1");
    assert!(resume.is_some());
    assert_eq!(at, resume.map(|index| index + 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn service_tier_is_applied_on_launch_and_cleared_on_resume() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    config.service_tier = Some("fast".into());
    let mut handle = ClaudeProvider::new().start(config).await.unwrap();

    let DriverEvent::Ready { native_id } = next(&mut handle).await else {
        panic!("first event is Ready");
    };
    handle.send(DriverCommand::prompt("hello"));
    until(&mut handle, turn_ended).await;
    handle.send(DriverCommand::Configure(s1_provider::TurnOptions {
        service_tier: Some("default".into()),
        ..Default::default()
    }));
    handle.send(DriverCommand::prompt("hello"));
    until(&mut handle, turn_ended).await;

    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 2);
    let settings = |index: usize| {
        let args: Vec<String> = serde_json::from_value(spawns[index]["argv"].clone()).unwrap();
        let value = &args[args.iter().position(|arg| arg == "--settings").unwrap() + 1];
        serde_json::from_str::<Value>(value).unwrap()
    };
    assert_eq!(settings(0)["fastMode"], true);
    assert_eq!(settings(1)["fastMode"], false);
    assert!(
        spawns[1]["argv"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(format!("--resume={native_id}")))
    );
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_wakeup_clears_on_idle_stop_and_on_a_cli_wake() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .unwrap();
    for prompt in ["schedule", "schedule-and-fire"] {
        handle.send(DriverCommand::prompt(prompt));
        let events = until(&mut handle, turn_ended).await;
        assert!(events.iter().any(|event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.iter().any(|task| task.task_id == "claude-scheduled-wakeup"))), "{events:?}");
        if prompt == "schedule" {
            handle.send(DriverCommand::Interrupt);
        }
        until(
            &mut handle,
            |event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()),
        )
        .await;
    }
    let wake = until(&mut handle, turn_ended).await;
    assert!(
        wake.iter()
            .any(|event| matches!(event, DriverEvent::WakeStarted))
    );
    assert_eq!(harness.log("spawns.jsonl").len(), 2);
    shutdown(handle).await;
}

#[tokio::test]
async fn bash_notifications_and_bare_monitor_wakes_each_accept_one_steer() {
    for prompt in ["wake-bash", "wake-monitor"] {
        let harness = Harness::new();
        let mut handle = ClaudeProvider::new()
            .start(harness.config(None))
            .await
            .unwrap();
        handle.send(DriverCommand::prompt(prompt));
        until(&mut handle, turn_ended).await;
        let opened = until(&mut handle, |event| {
            matches!(event, DriverEvent::WakeStarted)
        })
        .await;
        let cleared = opened
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()));
        assert_eq!(cleared, prompt == "wake-bash");
        handle.send(DriverCommand::prompt("follow the log"));
        let wake = until(&mut handle, turn_ended).await;
        assert!(wake.iter().any(|event| matches!(event, DriverEvent::TextDone { text: Some(text), .. } if text == "steer received")), "{wake:?}");
        assert!(!wake.iter().any(|event| matches!(
            event,
            DriverEvent::WakeStarted | DriverEvent::SteerRejected(_)
        )));
        handle.send(DriverCommand::prompt("hello"));
        let next = until(&mut handle, turn_ended).await;
        assert!(next.iter().any(|event| matches!(event, DriverEvent::TextDone { text: Some(text), .. } if text == "Hello")));
        let input = harness.log("stdin.jsonl");
        let steer: Vec<_> = input
            .iter()
            .filter(|frame| frame["message"]["content"] == "follow the log")
            .collect();
        assert_eq!(steer.len(), 1);
        assert_eq!(steer[0]["priority"], "next");
        shutdown(handle).await;
    }
}

#[tokio::test]
async fn a_steer_moves_the_running_turn_to_the_model_chosen_with_it() {
    for (model, spawns) in [("second", 1), ("refused", 2)] {
        let harness = Harness::new();
        let mut handle = ClaudeProvider::new()
            .start(harness.config(None))
            .await
            .unwrap();
        handle.send(DriverCommand::prompt("wake-monitor"));
        until(&mut handle, |event| {
            matches!(event, DriverEvent::WakeStarted)
        })
        .await;
        handle.send(DriverCommand::Configure(TurnOptions {
            model: Some(model.into()),
            effort: Some("low".into()),
            service_tier: None,
        }));
        handle.send(DriverCommand::prompt("follow the log"));
        until(&mut handle, turn_ended).await;
        let sent = harness.log("stdin.jsonl");
        let steer = sent
            .iter()
            .position(|frame| frame["message"]["content"] == "follow the log")
            .unwrap();
        assert_eq!(
            sent[steer - 2]["request"],
            serde_json::json!({"subtype":"set_model","model":model})
        );
        assert_eq!(
            sent[steer - 1]["request"],
            serde_json::json!({
                "subtype":"apply_flag_settings",
                "settings":{"effortLevel":"low","fastMode":null}
            })
        );
        handle.send(DriverCommand::prompt("hello"));
        until(&mut handle, turn_ended).await;
        assert_eq!(harness.log("spawns.jsonl").len(), spawns, "{model}");
        shutdown(handle).await;
    }
}

#[tokio::test]
async fn idle_stop_releases_each_pinned_cli_and_a_second_stop_is_harmless() {
    for kind in ["bash", "timer", "monitor", "agent", "cron"] {
        let harness = Harness::new();
        let mut config = harness.config(None);
        let gate = harness.gate(&mut config);
        let mut handle = ClaudeProvider::new().start(config).await.unwrap();
        handle.send(DriverCommand::prompt(format!("hold-{kind}")));
        until(&mut handle, turn_ended).await;
        let blocked = gate.next().await;
        handle.send(DriverCommand::Interrupt);
        handle.send(DriverCommand::Interrupt);
        handle.send(DriverCommand::prompt("hello"));
        let events = until(&mut handle, turn_ended).await;
        assert!(
            matches!(
                events.last(),
                Some(DriverEvent::TurnEnded {
                    stop: StopReason::EndTurn,
                    ..
                })
            ),
            "{events:?}"
        );
        match kind {
            "cron" => assert!(!events.iter().any(|e| matches!(e, DriverEvent::BackgroundTasks(_)))),
            "agent" => assert!(events.iter().any(|e| matches!(e, DriverEvent::Subagent {update:SubagentUpdate::Event(child),..} if matches!(**child, DriverEvent::TurnEnded { stop:StopReason::Cancelled,.. })))),
            _ => assert!(events.iter().any(|e| matches!(e, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty()))),
        }
        assert_eq!(harness.log("spawns.jsonl").len(), 2, "{kind}");
        drop(blocked);
        shutdown(handle).await;
    }
}

#[tokio::test]
async fn unexpected_cli_exit_preserves_each_hold_for_daemon_recovery() {
    for kind in ["bash", "timer", "monitor", "agent", "wakeup", "cron"] {
        let harness = Harness::new();
        let mut config = harness.config(None);
        let gate = harness.gate(&mut config);
        config
            .env
            .insert("FAKE_CLAUDE_EXIT_ON_RELEASE".into(), "1".into());
        let mut handle = ClaudeProvider::new().start(config).await.unwrap();
        handle.send(DriverCommand::prompt(format!("hold-{kind}")));
        until(&mut handle, turn_ended).await;
        drop(gate.next().await);
        let lost = until(&mut handle, |e| matches!(e, DriverEvent::Exited { .. })).await;
        assert!(
            !lost.iter().any(|e| child_ended(e)
                || matches!(e, DriverEvent::BackgroundTasks(tasks) if tasks.is_empty())),
            "{kind}: {lost:?}"
        );
    }
}

#[tokio::test]
async fn a_steer_the_cli_never_read_comes_back_when_it_exits() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    let gate = harness.gate(&mut config);
    config
        .env
        .insert("FAKE_CLAUDE_EXIT_ON_RELEASE".into(), "1".into());
    let mut handle = ClaudeProvider::new().start(config).await.unwrap();
    next(&mut handle).await;
    handle.send(DriverCommand::prompt("wait"));
    until(
        &mut handle,
        |e| matches!(e, DriverEvent::Text { delta, .. } if delta == "working"),
    )
    .await;
    let unread = user_prompt("unread result");
    handle.send(DriverCommand::Prompt(unread.clone()));
    drop(gate.next().await);
    let events = until(&mut handle, |e| matches!(e, DriverEvent::Exited { .. })).await;
    let rejected = DriverEvent::SteerRejected(unread);
    let rejected = events.iter().position(|e| *e == rejected);
    let ended = events.iter().position(turn_ended);
    assert!(rejected.is_some() && rejected < ended, "{events:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_one_subagent_ends_it_alone_and_waits_for_its_task_id() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    let gate = harness.gate(&mut config);
    let mut handle = ClaudeProvider::new().start(config).await.expect("start");
    handle.send(DriverCommand::prompt("stop-agents"));
    let started = |name: &'static str| move |event: &DriverEvent| matches!(event, DriverEvent::Subagent { key, update: SubagentUpdate::Started { .. } } if key == name);
    until(&mut handle, started("early")).await;
    let unlisted = gate.next().await;
    let stop = |key: &str| DriverCommand::StopSubagent { key: key.into() };
    handle.send(stop("unknown"));
    handle.send(stop("early"));
    drop(unlisted);
    let first = until(&mut handle, child_ended).await;
    assert!(
        first.iter().any(started("late")) && !first.iter().any(turn_ended),
        "{first:?}"
    );
    handle.send(stop("late"));
    let rest = until(&mut handle, turn_ended).await;
    for (events, name) in [(&first, "early"), (&rest, "late")] {
        assert!(
            events.iter().any(|event| matches!(event, DriverEvent::Subagent { key, update: SubagentUpdate::Event(inner) }
                if key == name && matches!(**inner, DriverEvent::TurnEnded { stop: StopReason::Cancelled, .. }))),
            "{events:?}"
        );
    }
    assert!(rest.iter().any(|event| matches!(event, DriverEvent::Tool { key, status: ItemStatus::Cancelled, .. } if key == "late")));
    let requests: Vec<String> = harness
        .log("stdin.jsonl")
        .iter()
        .filter_map(|frame| match frame["request"]["subtype"].as_str() {
            Some("interrupt") => Some("interrupt".to_owned()),
            Some("stop_task") => frame["request"]["task_id"].as_str().map(str::to_owned),
            _ => None,
        })
        .collect();
    assert_eq!(requests, ["task-early", "task-late"]);
    shutdown(handle).await;
}
