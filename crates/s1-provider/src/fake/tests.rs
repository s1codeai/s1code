use super::*;
use crate::SubagentUpdate;
use s1_protocol::task::BackgroundKind;

#[tokio::test]
async fn selected_model_drives_an_arbitrary_message() {
    let provider = FakeProvider::default();
    let models = provider.probe(LaunchCommand::default()).await.models;
    assert!(models.iter().any(|model| model.model_id == "profile"));
    let mut cfg = config();
    cfg.model = Some("profile".into());
    let mut session = provider.start(cfg).await.unwrap();
    session.send(DriverCommand::prompt("/exit is ordinary user text"));
    while let Some(event) = session.events.recv().await {
        if let DriverEvent::TextDone {
            text: Some(text), ..
        } = event
        {
            assert!(text.contains("capabilities"));
            return;
        }
    }
    panic!("profile response missing");
}

#[tokio::test]
async fn profiles_report_their_active_declaration() {
    for profile in AgentKind::ALL.iter().copied().map(Profile::of) {
        let provider = FakeProvider::default().with_profile(profile);
        let mut handle = provider.start(for_model("profile")).await.unwrap();
        handle.send(DriverCommand::prompt("Run this example"));
        let mut reported = None;
        while let Some(event) = handle.events.recv().await {
            match event {
                DriverEvent::TextDone {
                    text: Some(text), ..
                } => reported = Some(serde_json::from_str::<serde_json::Value>(&text).unwrap()),
                DriverEvent::TurnEnded { usage, .. } => {
                    assert_eq!(
                        usage.input_tokens.is_some(),
                        provider.capabilities().reports_usage
                    );
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(
            reported,
            Some(
                serde_json::json!({ "profile": profile.id(), "capabilities": provider.capabilities() })
            )
        );
    }
}

fn for_model(id: &str) -> SessionConfig {
    SessionConfig {
        model: Some(id.into()),
        ..config()
    }
}

fn config() -> SessionConfig {
    SessionConfig::new("thr_1", "/work/sandbox", "")
}

#[tokio::test]
async fn startup_fault_precedes_ready() {
    let mut config = config();
    config
        .env
        .insert("S1_FAKE_START_FAILURE".into(), "1".into());
    assert!(matches!(
        FakeProvider::default().start(config).await,
        Err(StartError::Failed(_))
    ));
}

#[tokio::test]
async fn catalog_scripts_settle_each_item_and_end_as_advertised() {
    use std::collections::{HashMap, HashSet};
    for model in scenario_names() {
        let (scenario, _) = scenarios::select(model).unwrap();
        let mut handle = FakeProvider::default()
            .start(for_model(model))
            .await
            .unwrap();
        assert!(matches!(
            handle.events.recv().await,
            Some(DriverEvent::Ready { .. })
        ));
        handle.send(DriverCommand::prompt("Test this model"));
        let mut items = HashMap::new();
        let mut background: Vec<String> = Vec::new();
        let mut streams = HashMap::<String, String>::new();
        let mut actions = HashSet::new();
        let mut awaiting = HashSet::new();
        let mut rejected = false;
        loop {
            let event = tokio::time::timeout(Duration::from_secs(5), handle.events.recv())
                .await
                .unwrap_or_else(|_| panic!("{} stalled", scenario.name))
                .unwrap();
            let event = match event {
                DriverEvent::Subagent {
                    update: crate::SubagentUpdate::Event(inner),
                    ..
                } if !matches!(*inner, DriverEvent::TurnEnded { .. }) => *inner,
                DriverEvent::Subagent { .. } => continue,
                other => other,
            };
            match event {
                DriverEvent::BackgroundTasks(tasks) => {
                    background = tasks.into_iter().filter_map(|task| task.tool_key).collect();
                }
                DriverEvent::Tool { key, status, .. } => {
                    let last: Option<ItemStatus> = items.insert(key, status);
                    assert!(!last.is_some_and(|s| s.is_terminal()), "{}", scenario.name);
                }
                DriverEvent::Text { key, delta, .. } => {
                    streams.entry(key).or_default().push_str(&delta)
                }
                DriverEvent::TextDone { key, text, .. } => {
                    if let Some(streamed) = streams.remove(&key) {
                        assert_eq!(Some(streamed), text);
                    } else if scenario.name == "steer" {
                        handle.send(DriverCommand::prompt("Check the tests"));
                    }
                }
                DriverEvent::Question {
                    request_key,
                    questions,
                    ..
                } => {
                    if scenario.name == "withdraw" {
                        awaiting.insert(request_key);
                    } else {
                        handle.send(DriverCommand::prompt("Save for later"));
                        handle.send(DriverCommand::AnswerQuestion {
                            request_key,
                            answers: questions
                                .into_iter()
                                .map(|q| (q.id, vec!["Whitespace".into()]))
                                .collect(),
                        });
                    }
                }
                DriverEvent::Approval(req) => {
                    assert_eq!(
                        items.get(req.tool_key.as_ref().unwrap()),
                        Some(&ItemStatus::Pending)
                    );
                    assert!(actions.insert(req.action));
                    if scenario.name == "withdraw" {
                        awaiting.insert(req.request_key);
                    } else {
                        let decision = match req.action {
                            ActionCode::Delete => Decision::Deny,
                            ActionCode::Call => Decision::AllowSession,
                            _ => Decision::AllowOnce,
                        };
                        handle.send(DriverCommand::Answer {
                            request_key: req.request_key,
                            decision,
                        });
                    }
                }
                DriverEvent::QuestionWithdrawn { request_key }
                | DriverEvent::ApprovalWithdrawn { request_key } => {
                    assert!(awaiting.remove(&request_key))
                }
                DriverEvent::SteerRejected(prompt) => {
                    assert_eq!(prompt.text, "Save for later");
                    rejected = true;
                }
                DriverEvent::TurnEnded {
                    stop,
                    failure,
                    usage,
                } => {
                    let expected = match scenario.name {
                        "error" | "rate-limit" | "auth" | "cloud-refused" => StopReason::Failed,
                        "max-requests" => StopReason::MaxTurnRequests,
                        "max-tokens" => StopReason::MaxTokens,
                        "refusal" => StopReason::Refusal,
                        "exit" => panic!("exit must terminate the session"),
                        _ => StopReason::EndTurn,
                    };
                    assert_eq!(stop, expected, "{}", scenario.name);
                    assert_eq!(failure.is_some(), stop == StopReason::Failed);
                    if scenario.name == "stress" {
                        assert!(items.len() >= 120);
                        assert_eq!(usage.context_tokens, Some(FAKE_CONTEXT_WINDOW - 512));
                    }
                    break;
                }
                DriverEvent::Exited { .. } => {
                    assert_eq!(scenario.name, "exit");
                    break;
                }
                _ => {}
            }
        }
        assert!(streams.is_empty() && awaiting.is_empty());
        assert!(
            items
                .iter()
                .all(|(key, s)| s.is_terminal() || background.contains(key)),
            "{}",
            scenario.name
        );
        if scenario.name == "approvals" {
            assert_eq!(actions.len(), 11);
            assert!(items.values().any(|s| *s == ItemStatus::Cancelled));
        }
        if matches!(scenario.name, "question" | "tour") {
            assert!(rejected);
        }
    }
}

#[tokio::test]
async fn changing_interaction_mode_changes_the_next_ordinary_turn() {
    let mut config = config();
    config.interaction_mode = InteractionMode::Plan;
    let mut handle = FakeProvider::default().start(config).await.unwrap();
    handle.events.recv().await.unwrap();
    handle.send(DriverCommand::prompt("Fix the parser"));
    let mut proposed = false;
    loop {
        match handle.events.recv().await.unwrap() {
            DriverEvent::Tool {
                body: ItemBody::ProposedPlan { .. },
                ..
            } => proposed = true,
            DriverEvent::TurnEnded { .. } => break,
            DriverEvent::Approval(_) => panic!("unexpected approval in plan mode"),
            _ => {}
        }
    }
    assert!(proposed);
    handle.send(DriverCommand::SetInteractionMode(InteractionMode::Default));
    handle.send(DriverCommand::prompt("Fix the parser"));
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Text {
            channel: DeltaChannel::Thought,
            ..
        })
    ));
}

#[tokio::test]
async fn scripted_turn_asks_once_and_finishes() {
    let mut handle = FakeProvider::default().start(config()).await.unwrap();
    let Some(DriverEvent::Ready { native_id }) = handle.events.recv().await else {
        panic!("the session reports ready first");
    };
    assert!(native_id.starts_with("fake-thr_1-"));
    handle.send(DriverCommand::prompt("go"));
    let mut kinds = Vec::new();
    loop {
        let event = handle.events.recv().await.unwrap();
        if let DriverEvent::Approval(request) = &event {
            assert_eq!(request.command.as_deref(), Some("cargo test"));
            handle.send(DriverCommand::Answer {
                request_key: request.request_key.clone(),
                decision: Decision::AllowOnce,
            });
        }
        if let DriverEvent::TurnEnded { usage, .. } = &event {
            assert_eq!(usage.context_window, Some(FAKE_CONTEXT_WINDOW));
            assert_eq!(usage.context_tokens, Some(context_tokens(1)));
        }
        let done = matches!(event, DriverEvent::TurnEnded { .. });
        if let DriverEvent::Tool { body, status, .. } = &event {
            kinds.push((body.kind(), *status));
        }
        if done {
            break;
        }
    }
    assert!(kinds.contains(&("exec_command", ItemStatus::Completed)));
    assert!(kinds.contains(&("edit_diff", ItemStatus::Completed)));
}

#[tokio::test]
async fn interrupt_settles_the_tool_waiting_for_approval() {
    let mut handle = FakeProvider::default()
        .start(for_model("approvals"))
        .await
        .unwrap();
    handle.send(DriverCommand::prompt("approvals"));
    let key = loop {
        if let DriverEvent::Approval(request) = handle.events.recv().await.unwrap() {
            break request.tool_key.unwrap();
        }
    };
    handle.send(DriverCommand::Interrupt);
    assert!(
        matches!(handle.events.recv().await, Some(DriverEvent::Tool { key: cancelled, status: ItemStatus::Cancelled, .. }) if cancelled == key)
    );
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Context(_))
    ));
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::Limits(_))
    ));
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::TurnCursor { native_id }) if native_id == "fake-turn-1"
    ));
    assert!(matches!(
        handle.events.recv().await,
        Some(DriverEvent::TurnEnded {
            stop: StopReason::Cancelled,
            ..
        })
    ));
}

async fn until_turn_ends(handle: &mut DriverHandle) -> Vec<DriverEvent> {
    let mut seen = Vec::new();
    while let Some(event) = handle.events.recv().await {
        let ended = matches!(event, DriverEvent::TurnEnded { .. });
        seen.push(event);
        if ended {
            return seen;
        }
    }
    panic!("turn never ended: {seen:?}");
}

#[tokio::test]
async fn a_background_subagent_outlives_the_turn_until_an_idle_stop() {
    let mut handle = FakeProvider::default()
        .start(for_model("background-subagent"))
        .await
        .unwrap();
    handle.send(DriverCommand::prompt("Review the parser in the background"));
    let turn = until_turn_ends(&mut handle).await;
    let key = turn
        .iter()
        .find_map(|event| match event {
            DriverEvent::Subagent {
                key,
                update:
                    SubagentUpdate::Started {
                        title: Some(title), ..
                    },
            } if title == "Parser reviewer" => Some(key.clone()),
            _ => None,
        })
        .expect("subagent started");
    assert!(turn.iter().any(|event| matches!(
        event,
        DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. }
            if matches!(&**inner, DriverEvent::TextDone { text: Some(text), .. } if text == "Reading the parser change.")
    )));
    assert!(!turn.iter().any(|event| matches!(
        event,
        DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. }
            if matches!(**inner, DriverEvent::TurnEnded { .. })
    )));
    handle.send(DriverCommand::Interrupt);
    let mut cancelled = false;
    while let Some(event) = handle.events.recv().await {
        match event {
            DriverEvent::Subagent {
                key: ended,
                update: SubagentUpdate::Event(inner),
            } if ended == key => {
                cancelled = matches!(
                    *inner,
                    DriverEvent::TurnEnded {
                        stop: StopReason::Cancelled,
                        ..
                    }
                );
            }
            DriverEvent::BackgroundTasks(tasks) => {
                assert!(tasks.is_empty());
                break;
            }
            _ => {}
        }
    }
    assert!(cancelled);
}

#[tokio::test]
async fn a_dev_server_alone_is_background_work_that_does_not_hold() {
    let mut handle = FakeProvider::default()
        .start(for_model("background-server"))
        .await
        .unwrap();
    handle.send(DriverCommand::prompt("Start the dev server"));
    let turn = until_turn_ends(&mut handle).await;
    let tasks = turn
        .iter()
        .find_map(|event| match event {
            DriverEvent::BackgroundTasks(tasks) => Some(tasks.clone()),
            _ => None,
        })
        .expect("background tasks");
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].kind, BackgroundKind::Command);
    assert_eq!(tasks[0].command.as_deref(), Some("npm run dev"));
    assert!(!tasks[0].auto_awaited);
    assert!(
        matches!(handle.events.recv().await, Some(DriverEvent::Tool {
        key, status:ItemStatus::Running, body: ItemBody::ExecCommand {output,..}, ..
    }) if tasks[0].tool_key.as_ref() == Some(&key) && output.head.contains("Server ready"))
    );
}
