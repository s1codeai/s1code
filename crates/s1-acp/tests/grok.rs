use std::collections::{BTreeMap, HashMap};

use s1_acp::{AcpProfile, session};
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, SystemCode};
use s1_protocol::model::parse_timestamp;
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::InteractionMode;
use s1_provider::testing::{AgentEnd, next, pipe, ready, turn_ended, until, user_prompt};
use s1_provider::{
    ApprovalRequest, DriverCommand, DriverEvent, DriverHandle, JsonLines, McpServerConfig,
    SessionConfig, StartError, SubagentUpdate,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

fn recording(name: &str) -> Value {
    [
        include_str!("fixtures/grok-turns.json"),
        include_str!("fixtures/grok-background.json"),
        include_str!("fixtures/grok-subagents.json"),
    ]
    .iter()
    .find_map(|text| {
        let recorded: Value = serde_json::from_str(text).unwrap();
        recorded.get(name).cloned()
    })
    .unwrap_or_else(|| panic!("no recording {name}"))
}

fn hello(name: &str) -> Value {
    let recorded: Value = serde_json::from_str(include_str!("fixtures/grok-hello.json")).unwrap();
    recorded[name.rsplit('.').next().unwrap()].clone()
}

async fn respond(agent: &mut AgentEnd, request: &Value, result: Value) {
    agent
        .write(&json!({"jsonrpc": "2.0", "id": request["id"], "result": result}))
        .await;
}

async fn greet(agent: &mut AgentEnd, hello: &Value, session: &Value) -> Vec<Value> {
    let mut opened = hello["session"].clone();
    opened["sessionId"] = session.clone();
    let mut asked = Vec::new();
    for (method, result) in [
        ("initialize", hello["initialize"].clone()),
        ("authenticate", json!({})),
        ("session/new", opened),
    ] {
        let request = agent.read().await;
        assert_eq!(request["method"], method);
        respond(agent, &request, result).await;
        asked.push(request);
    }
    asked
}

async fn next_step(agent: &mut AgentEnd, wanted: &Value) -> Value {
    loop {
        let frame = agent.read().await;
        let setup = ["session/set_model", "session/set_mode"]
            .iter()
            .any(|method| frame["method"] == *method);
        if !setup || frame["method"] == *wanted {
            return frame;
        }
        respond(agent, &frame, json!({})).await;
    }
}

async fn play(mut agent: AgentEnd, name: String) -> Vec<Value> {
    let recorded = recording(&name);
    greet(&mut agent, &hello(&name), &recorded["session"]).await;
    let mut ids = HashMap::new();
    let mut sent = Vec::new();
    for step in recorded["steps"].as_array().unwrap() {
        if let Some(expected) = step.get("out") {
            let got = next_step(&mut agent, &expected["method"]).await;
            assert_eq!(got["method"], expected["method"], "{name}: {got}");
            assert_eq!(
                got["params"]["modeId"], expected["params"]["modeId"],
                "{name}"
            );
            if expected["method"].is_string() {
                ids.insert(expected["id"].to_string(), got["id"].clone());
            } else {
                assert_eq!(got["id"], expected["id"], "{name}");
            }
            sent.push(got);
        } else {
            let mut frame = step["in"].clone();
            if frame["method"].is_null() {
                frame["id"] = ids[&frame["id"].to_string()].clone();
            }
            agent.write(&frame).await;
        }
    }
    while let Some(frame) = agent.try_read().await {
        if frame["method"] == "session/close" {
            respond(&mut agent, &frame, json!({})).await;
        }
    }
    sent
}

async fn start(name: &str, mode: PermissionMode) -> (DriverHandle, JoinHandle<Vec<Value>>) {
    let (agent, writer, reader) = pipe();
    let agent = tokio::spawn(play(agent, name.to_owned()));
    let config = SessionConfig {
        mode,
        ..SessionConfig::new("t-1", "/workspace", "grok")
    };
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    ready(&mut handle).await;
    (handle, agent)
}

async fn run(
    name: &str,
    mode: PermissionMode,
    mut react: impl FnMut(&DriverHandle, &DriverEvent),
) -> (Vec<DriverEvent>, Vec<Value>) {
    let (mut handle, agent) = start(name, mode).await;
    handle.send(DriverCommand::prompt("go"));
    let mut events = Vec::new();
    loop {
        let event = next(&mut handle).await;
        react(&handle, &event);
        let ended = turn_ended(&event);
        events.push(event);
        if ended {
            break;
        }
    }
    drop(handle);
    (events, agent.await.unwrap())
}

fn unattended(_: &DriverHandle, event: &DriverEvent) {
    assert!(!matches!(event, DriverEvent::Approval(_)), "{event:?}");
}

fn rows(events: &[DriverEvent]) -> Vec<(String, ItemStatus, ItemBody)> {
    let mut rows: Vec<(String, ItemStatus, ItemBody)> = Vec::new();
    for event in events {
        let DriverEvent::Tool {
            key, status, body, ..
        } = event
        else {
            continue;
        };
        let row = (key.clone(), *status, body.clone());
        match rows.iter_mut().find(|(known, ..)| known == key) {
            Some(known) => *known = row,
            None => rows.push(row),
        }
    }
    rows
}

fn text(events: &[DriverEvent]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

fn child_events<'a>(events: &'a [DriverEvent], key: &str) -> Vec<&'a DriverEvent> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Subagent {
                key: owner,
                update: SubagentUpdate::Event(event),
            } if owner == key => Some(&**event),
            _ => None,
        })
        .collect()
}

fn stop(events: &[DriverEvent]) -> StopReason {
    match events.last() {
        Some(DriverEvent::TurnEnded { stop, .. }) => *stop,
        other => panic!("expected the turn to end, got {other:?}"),
    }
}

#[tokio::test]
async fn supervised_edits_and_commands_ask_and_keep_their_output() {
    let mut asked: Vec<ApprovalRequest> = Vec::new();
    let (events, _) = run(
        "ask.2",
        PermissionMode::ApprovalRequired,
        |handle, event| {
            if let DriverEvent::Approval(request) = event {
                asked.push(request.clone());
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowOnce,
                });
            }
        },
    )
    .await;
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0].action, ActionCode::Edit);
    assert_eq!(asked[0].path.as_deref(), Some("/workspace/a.txt"));
    assert!(asked[0].offers_session && asked[0].session_covers_kind);
    assert_eq!(
        asked[2].command.as_deref(),
        Some("echo hi > b.txt; cat a.txt")
    );
    assert!(!asked[2].offers_session);

    let rows = rows(&events);
    assert_eq!(rows.len(), 3);
    assert!(matches!(
        &rows[1],
        (
            _,
            ItemStatus::Completed,
            ItemBody::EditDiff {
                added: 1,
                removed: 1,
                ..
            }
        )
    ));
    let (
        _,
        ItemStatus::Completed,
        ItemBody::ExecCommand {
            exit_code, output, ..
        },
    ) = &rows[2]
    else {
        panic!("{rows:?}");
    };
    assert_eq!((*exit_code, output.head.as_str()), (Some(0), "two\n"));
    assert_eq!(text(&events), "finished");

    let Some(DriverEvent::TurnEnded { stop, usage, .. }) = events.last() else {
        panic!("{events:?}");
    };
    assert_eq!(*stop, StopReason::EndTurn);
    assert_eq!(usage.model_id.as_deref(), Some("grok-4.6"));
    assert_eq!(usage.input_tokens, Some(4800));
    assert_eq!(usage.cache_read_tokens, Some(4000));
    assert_eq!(usage.context_tokens, Some(1234));
    assert_eq!(usage.context_window, Some(500_000));
}

#[tokio::test]
async fn a_running_command_reports_no_exit_code_before_it_settles() {
    let (events, _) = run(
        "ask.2",
        PermissionMode::ApprovalRequired,
        |handle, event| {
            if let DriverEvent::Approval(request) = event {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowOnce,
                });
            }
        },
    )
    .await;
    for event in &events {
        if let DriverEvent::Tool {
            status: ItemStatus::Running,
            body: ItemBody::ExecCommand {
                exit_code, output, ..
            },
            ..
        } = event
        {
            assert_eq!(*exit_code, None);
            assert_ne!(output.head, "run it");
        }
    }
}

#[tokio::test]
async fn session_grants_only_use_the_edit_grant_that_ends_with_the_session() {
    let mut decided = 0;
    let (_, sent) = run(
        "ask.2",
        PermissionMode::ApprovalRequired,
        |handle, event| {
            if let DriverEvent::Approval(request) = event {
                decided += 1;
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowSession,
                });
            }
        },
    )
    .await;
    assert_eq!(decided, 3);
    let chosen: Vec<_> = sent
        .iter()
        .filter_map(|frame| frame["result"]["outcome"]["optionId"].as_str())
        .collect();
    assert_eq!(
        chosen,
        ["allow-edits-session", "allow-edits-session", "allow-once"]
    );
}

#[tokio::test]
async fn an_unasked_tool_runs_without_an_approval_through_the_relay() {
    let mcp = McpServerConfig {
        name: "s1code".into(),
        direct_name: "s1code-direct".into(),
        url: "http://127.0.0.1:9/mcp".into(),
        authorization: "Bearer fixture".into(),
        direct_tools: vec![],
        unasked_tools: vec!["project_memory".into()],
        timeout: std::time::Duration::from_secs(1),
    };
    let relayed = |name: &str| ("s1code__tool_call".to_owned(), json!({"name": name}));
    for ((tool_name, tool_input), asks) in [
        (("s1code__tool_search".to_owned(), json!({})), false),
        (relayed("project_memory"), false),
        (relayed("delegate_task"), true),
        (("other__project_memory".to_owned(), json!({})), true),
    ] {
        let request = json!({"id": 9, "method": "session/request_permission", "params": {
            "sessionId": "s",
            "toolCall": {
                "toolCallId": "c", "kind": "other", "title": tool_name,
                "_meta": {"x.ai/tool": {"name": "use_tool", "kind": "use_tool"}},
                "rawInput": {"variant": "MCPTool", "tool_name": tool_name, "tool_input": tool_input}
            },
            "options": [
                {"optionId": "always-allow", "kind": "allow_always"},
                {"optionId": "allow-once", "kind": "allow_once"}
            ]
        }});
        let config = SessionConfig {
            mode: PermissionMode::ApprovalRequired,
            mcp: Some(mcp.clone()),
            ..SessionConfig::new("t-1", "/workspace", "grok")
        };
        let (asked, answer) = asked_for(request, config).await;
        assert_eq!(asked, asks, "{tool_name} {tool_input}");
        assert_eq!(answer["result"]["outcome"]["optionId"], "allow-once");
    }
}

async fn asked_for(request: Value, config: SessionConfig) -> (bool, Value) {
    let (mut agent, writer, reader) = pipe();
    let server = tokio::spawn(async move {
        greet(&mut agent, &hello("x.2"), &json!("s")).await;
        let prompt = next_step(&mut agent, &Value::Null).await;
        agent.write(&request).await;
        let answer = agent.read().await;
        respond(&mut agent, &prompt, json!({"stopReason": "end_turn"})).await;
        answer
    });
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    handle.send(DriverCommand::prompt("go"));
    let mut asked = false;
    loop {
        match next(&mut handle).await {
            DriverEvent::Approval(request) => {
                asked = true;
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key,
                    decision: Decision::AllowOnce,
                });
            }
            DriverEvent::TurnEnded { .. } => break,
            _ => {}
        }
    }
    (asked, server.await.unwrap())
}

#[tokio::test]
async fn auto_sends_every_request_to_the_user_while_supervised_answers_reads() {
    for (mode, asks) in [
        (PermissionMode::Auto, true),
        (PermissionMode::ApprovalRequired, false),
    ] {
        let request = json!({"id": 9, "method": "session/request_permission", "params": {
            "sessionId": "s",
            "toolCall": {"toolCallId": "c", "kind": "read", "title": "Read `/etc/hosts`"},
            "options": [{"optionId": "allow-once", "kind": "allow_once"}]
        }});
        let config = SessionConfig {
            mode,
            ..SessionConfig::new("t-1", "/workspace", "grok")
        };
        let (asked, answer) = asked_for(request, config).await;
        assert_eq!(asked, asks, "{mode:?}");
        assert_eq!(answer["result"]["outcome"]["optionId"], "allow-once");
    }
}

#[tokio::test]
async fn built_in_tools_name_their_action_and_target() {
    let (events, _) = run("read.2", PermissionMode::FullAccess, unattended).await;
    let shown: Vec<_> = rows(&events)
        .into_iter()
        .filter_map(|(_, status, body)| match body {
            ItemBody::Generic {
                action,
                tool,
                target,
                ..
            } => Some((status, action, tool, target.unwrap_or_default())),
            _ => None,
        })
        .collect();
    let row = |status, action, tool: &str, target: &str| {
        (status, action, tool.to_owned(), target.to_owned())
    };
    assert_eq!(
        shown,
        [
            row(
                ItemStatus::Completed,
                ActionCode::Read,
                "Read",
                "/workspace/a.txt"
            ),
            row(ItemStatus::Completed, ActionCode::Search, "Search", "beta"),
            row(
                ItemStatus::Completed,
                ActionCode::List,
                "List Files",
                "/workspace/*.txt"
            ),
            row(
                ItemStatus::Completed,
                ActionCode::Delete,
                "Delete",
                "/workspace/a.txt"
            ),
            row(
                ItemStatus::Failed,
                ActionCode::Read,
                "Read",
                "/workspace/none.txt"
            ),
        ]
    );
}

#[tokio::test]
async fn mcp_calls_carry_the_server_the_tool_and_their_result() {
    let (events, _) = run(
        "mcp.1",
        PermissionMode::ApprovalRequired,
        |handle, event| {
            if let DriverEvent::Approval(request) = event {
                assert_eq!(request.action, ActionCode::Call);
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowOnce,
                });
            }
        },
    )
    .await;
    let rows = rows(&events);
    let shown = |index: usize| match &rows[index] {
        (
            _,
            status,
            ItemBody::Generic {
                tool,
                server: Some(server),
                input,
                result,
                ..
            },
        ) => (
            *status,
            server.as_str(),
            tool.as_str(),
            input.clone(),
            result.as_ref().unwrap()[0]["content"]["text"]
                .as_str()
                .unwrap(),
        ),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        shown(0),
        (
            ItemStatus::Completed,
            "s1code",
            "echo",
            Some(json!({"text": "hi"})),
            r#"echoed {"text": "hi"}"#
        )
    );
    assert_eq!(
        shown(1),
        (ItemStatus::Failed, "s1code", "boom", None, "echoed {}")
    );
}

#[tokio::test]
async fn questions_reach_the_user_and_answer_by_question_text() {
    for (name, color) in [("question.1", "Which color?"), ("question.2", "color")] {
        let (events, sent) = run(name, PermissionMode::ApprovalRequired, |handle, event| {
            if let DriverEvent::Question {
                request_key,
                questions,
                ..
            } = event
            {
                assert_eq!(questions[0].id, color, "{name}");
                assert!(questions[1].multi_select);
                handle.send(DriverCommand::AnswerQuestion {
                    request_key: request_key.clone(),
                    answers: BTreeMap::from([
                        (questions[0].id.clone(), vec!["Red".to_owned()]),
                        (
                            questions[1].id.clone(),
                            vec!["S".to_owned(), "L".to_owned()],
                        ),
                    ]),
                });
            }
        })
        .await;
        assert_eq!(
            sent.last().unwrap()["result"],
            json!({"outcome": "accepted", "answers": {
                "Which color?": ["Red"], "Which sizes?": ["S", "L"]
            }}),
            "{name}"
        );
        assert!(rows(&events).is_empty(), "{name}: {events:?}");
        assert_eq!(text(&events), "thanks");
    }
}

async fn plan(name: &str) -> (Vec<DriverEvent>, Value) {
    let (mut handle, agent) = start(name, PermissionMode::ApprovalRequired).await;
    handle.send(DriverCommand::SetInteractionMode(InteractionMode::Plan));
    handle.send(DriverCommand::prompt("make a plan"));
    let events = until(&mut handle, turn_ended).await;
    drop(handle);
    let sent = agent.await.unwrap();
    (events, sent.last().unwrap()["result"].clone())
}

#[tokio::test]
async fn a_finished_plan_becomes_a_plan_row_and_hands_the_turn_back() {
    let (events, reply) = plan("plan2.2").await;
    let rows = rows(&events);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        rows[0].2,
        ItemBody::ProposedPlan {
            text: "# Ship it\n\n1. do it\n2. test it".into()
        }
    );
    assert_eq!(rows[0].1, ItemStatus::Completed);
    assert_eq!(reply["outcome"], "cancelled");

    let (events, reply) = plan("plan2.1").await;
    assert!(
        rows_of_plans(&events).is_empty(),
        "an empty plan shows no row"
    );
    assert_eq!(reply["outcome"], "cancelled");
}

#[tokio::test]
async fn plan_mode_holds_edits_until_the_plan_is_put_to_work() {
    for name in ["planned.1", "planned.2"] {
        let (mut handle, agent) = start(name, PermissionMode::ApprovalRequired).await;
        handle.send(DriverCommand::SetInteractionMode(InteractionMode::Plan));
        handle.send(DriverCommand::prompt("make a plan"));
        let planning = until(&mut handle, turn_ended).await;
        assert_eq!(rows(&planning)[0].1, ItemStatus::Failed, "{name}");
        assert!(
            !planning
                .iter()
                .any(|event| matches!(event, DriverEvent::Approval(_))),
            "{name}: {planning:?}"
        );

        handle.send(DriverCommand::SetInteractionMode(InteractionMode::Default));
        handle.send(DriverCommand::prompt("now do it"));
        let mut working = Vec::new();
        loop {
            let event = next(&mut handle).await;
            if let DriverEvent::Approval(request) = &event {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowOnce,
                });
            }
            let ended = turn_ended(&event);
            working.push(event);
            if ended {
                break;
            }
        }
        let written = rows(&working).remove(0);
        assert_eq!(written.1, ItemStatus::Completed, "{name}");
        assert_eq!(text(&working), "did it", "{name}");
        drop(handle);
        agent.await.unwrap();
    }
}

fn rows_of_plans(events: &[DriverEvent]) -> Vec<ItemBody> {
    rows(events)
        .into_iter()
        .map(|(_, _, body)| body)
        .filter(|body| matches!(body, ItemBody::ProposedPlan { .. }))
        .collect()
}

#[tokio::test]
async fn a_message_during_a_turn_joins_it() {
    let mut steered = false;
    let (events, sent) = run(
        "interject.2",
        PermissionMode::FullAccess,
        |handle, event| {
            if !steered && matches!(event, DriverEvent::Tool { .. }) {
                steered = true;
                handle.send(DriverCommand::Prompt(user_prompt("also say PINEAPPLE")));
            }
        },
    )
    .await;
    assert_eq!(sent[1]["method"], "_x.ai/interject");
    assert_eq!(sent[1]["params"]["text"], "also say PINEAPPLE");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, DriverEvent::SteerRejected(_)))
    );
    assert_eq!(stop(&events), StopReason::EndTurn);
}

#[tokio::test]
async fn a_refused_interjection_comes_back_for_the_next_turn() {
    let (mut agent, writer, reader) = pipe();
    let server = tokio::spawn(async move {
        greet(&mut agent, &hello("x.2"), &json!("s")).await;
        let prompt = next_step(&mut agent, &Value::Null).await;
        let steer = agent.read().await;
        agent
            .write(&json!({"id": steer["id"], "error": {"code": -32601, "message": "unknown"}}))
            .await;
        respond(&mut agent, &prompt, json!({"stopReason": "end_turn"})).await;
    });
    let config = SessionConfig::new("t-1", "/workspace", "grok");
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    handle.send(DriverCommand::prompt("go"));
    let steer = user_prompt("one more thing");
    handle.send(DriverCommand::Prompt(steer.clone()));
    let events = until(&mut handle, turn_ended).await;
    assert!(events.contains(&DriverEvent::SteerRejected(steer)));
    server.await.unwrap();
}

#[tokio::test]
async fn stopping_a_command_ends_the_turn_and_holds_new_messages_for_the_next() {
    let (mut handle, agent) = start("cancel.1", PermissionMode::FullAccess).await;
    handle.send(DriverCommand::prompt("go"));
    until(&mut handle, |event| {
        matches!(event, DriverEvent::Tool { .. })
    })
    .await;
    let late = user_prompt("again");
    handle.send(DriverCommand::Interrupt);
    handle.send(DriverCommand::Prompt(late.clone()));
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(stop(&events), StopReason::Cancelled);
    let [
        (
            _,
            ItemStatus::Cancelled,
            ItemBody::ExecCommand {
                exit_code: None, ..
            },
        ),
    ] = rows(&events).as_slice()
    else {
        panic!("{events:?}");
    };
    assert!(events.contains(&DriverEvent::SteerRejected(late.clone())));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, DriverEvent::BackgroundTasks(_))),
        "{events:?}"
    );
    handle.send(DriverCommand::Prompt(late));
    assert_eq!(text(&until(&mut handle, turn_ended).await), "fresh");
    drop(handle);
    let sent = agent.await.unwrap();
    assert_eq!(sent[1]["params"]["_meta"]["cancelTrigger"], "ctrl_c");
}

fn compactions(events: &[DriverEvent]) -> Vec<(String, ItemStatus)> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Tool {
                key, status, body, ..
            } if body.is_compaction() => Some((key.clone(), *status)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn compaction_shows_one_row_from_start_to_finish() {
    for (name, prompt, end, stopped) in [
        (
            "compact.2",
            "/compact",
            ItemStatus::Completed,
            StopReason::EndTurn,
        ),
        (
            "compact_fail.1",
            "/compact",
            ItemStatus::Failed,
            StopReason::Failed,
        ),
        (
            "compact_cancel.1",
            "/compact keep the API notes",
            ItemStatus::Cancelled,
            StopReason::Cancelled,
        ),
    ] {
        let (mut handle, agent) = start(name, PermissionMode::ApprovalRequired).await;
        handle.send(DriverCommand::prompt("go"));
        until(&mut handle, turn_ended).await;
        handle.send(DriverCommand::prompt(prompt));
        if stopped == StopReason::Cancelled {
            handle.send(DriverCommand::Interrupt);
        }
        let events = until(&mut handle, turn_ended).await;
        let states = compactions(&events);
        assert_eq!(states.len(), 2, "{name}: {states:?}");
        assert_eq!(states[0].0, states[1].0, "{name}");
        assert_eq!(states[0].1, ItemStatus::Running, "{name}");
        assert_eq!(states[1].1, end, "{name}");
        assert_eq!(stop(&events), stopped, "{name}");
        if stopped != StopReason::EndTurn {
            handle.send(DriverCommand::prompt("after"));
            let next = until(&mut handle, turn_ended).await;
            assert!(compactions(&next).is_empty(), "{name}: {next:?}");
        }
        drop(handle);
        agent.await.unwrap();
    }
}

struct Scripted {
    agent: AgentEnd,
}

impl Scripted {
    async fn answer(&mut self, method: &str, result: Value) -> Value {
        let request = self.agent.read().await;
        assert_eq!(request["method"], method, "{request}");
        respond(&mut self.agent, &request, result).await;
        request["params"].clone()
    }

    async fn turn(&mut self) -> Value {
        self.answer("session/set_mode", json!({})).await;
        self.answer("session/set_model", json!({})).await;
        self.answer("session/prompt", json!({"stopReason": "end_turn"}))
            .await["prompt"]
            .clone()
    }
}

fn opened(commands: &[&str]) -> Value {
    let commands: Vec<_> = commands.iter().map(|name| json!({"name": name})).collect();
    json!({"method": "session/update", "params": {"sessionId": "s-1", "update": {
        "sessionUpdate": "available_commands_update", "availableCommands": commands
    }}})
}

#[tokio::test]
async fn a_skill_gets_only_the_words_typed_after_it() {
    let (mut agent, writer, reader) = pipe();
    let server = tokio::spawn(async move {
        greet(&mut agent, &hello("x.2"), &json!("s-1")).await;
        agent.write(&opened(&["compact", "ship"])).await;
        let mut agent = Scripted { agent };
        [agent.turn().await, agent.turn().await, agent.turn().await]
    });
    let config = SessionConfig::new("t-1", "/workspace", "grok");
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    ready(&mut handle).await;
    for prompt in ["/ship fix it", "and test it", "/ship again"] {
        handle.send(DriverCommand::prompt(prompt));
        until(&mut handle, turn_ended).await;
    }
    let [skill, plain, again] = server.await.unwrap();
    assert_eq!(skill, json!([{"type": "text", "text": "/ship fix it"}]));
    assert!(
        plain[1]["text"]
            .as_str()
            .unwrap()
            .starts_with("<runtime_info>"),
        "{plain}"
    );
    assert_eq!(again, json!([{"type": "text", "text": "/ship again"}]));
}

#[tokio::test]
async fn a_command_sent_while_grok_works_waits_for_its_own_turn() {
    let (mut agent, writer, reader) = pipe();
    let server = tokio::spawn(async move {
        greet(&mut agent, &hello("x.2"), &json!("s-1")).await;
        agent.write(&opened(&["ship"])).await;
        let mut agent = Scripted { agent };
        agent.answer("session/set_mode", json!({})).await;
        agent.answer("session/set_model", json!({})).await;
        let prompt = agent.agent.read().await;
        assert_eq!(prompt["method"], "session/prompt");
        let steered = agent
            .answer("_x.ai/interject", json!({"result": {"status": "queued"}}))
            .await;
        respond(&mut agent.agent, &prompt, json!({"stopReason": "end_turn"})).await;
        steered
    });
    let config = SessionConfig::new("t-1", "/workspace", "grok");
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("go"));
    handle.send(DriverCommand::prompt("/ship it"));
    handle.send(DriverCommand::prompt("/srv/app is the folder"));
    let events = until(&mut handle, turn_ended).await;
    let held: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::SteerRejected(prompt) => Some(prompt.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(held, ["/ship it"]);
    assert_eq!(server.await.unwrap()["text"], "/srv/app is the folder");
}

#[tokio::test]
async fn text_written_after_a_message_joins_the_turn_is_a_part_of_its_own() {
    let (mut agent, writer, reader) = pipe();
    let said = |text: &str| {
        json!({"method": "session/update", "params": {"sessionId": "s-1", "update": {
            "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}
        }}})
    };
    let server = tokio::spawn(async move {
        greet(&mut agent, &hello("x.2"), &json!("s-1")).await;
        let mut agent = Scripted { agent };
        agent.answer("session/set_mode", json!({})).await;
        agent.answer("session/set_model", json!({})).await;
        let prompt = agent.agent.read().await;
        agent.agent.write(&said("The parser is fixed.")).await;
        agent
            .answer("_x.ai/interject", json!({"result": {"status": "queued"}}))
            .await;
        agent.agent.write(&said("The tests pass too.")).await;
        respond(&mut agent.agent, &prompt, json!({"stopReason": "end_turn"})).await;
    });
    let config = SessionConfig::new("t-1", "/workspace", "grok");
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("go"));
    let mut events = until(&mut handle, |event| {
        matches!(event, DriverEvent::Text { .. })
    })
    .await;
    handle.send(DriverCommand::prompt("and the tests"));
    events.extend(until(&mut handle, turn_ended).await);
    let mut parts = vec![String::new()];
    for event in &events {
        match event {
            DriverEvent::Text { delta, .. } => parts.last_mut().unwrap().push_str(delta),
            DriverEvent::TextDone {
                channel: DeltaChannel::Message,
                ..
            } => parts.push(String::new()),
            _ => {}
        }
    }
    assert_eq!(parts, ["The parser is fixed.", "The tests pass too."]);
    server.await.unwrap();
}

#[tokio::test]
async fn a_message_sent_while_grok_compacts_by_itself_still_joins_the_turn() {
    let (mut agent, writer, reader) = pipe();
    let server = tokio::spawn(async move {
        greet(&mut agent, &hello("x.2"), &json!("s-1")).await;
        let mut agent = Scripted { agent };
        agent.answer("session/set_mode", json!({})).await;
        agent.answer("session/set_model", json!({})).await;
        let prompt = agent.agent.read().await;
        agent
            .agent
            .write(&json!({"method": "_x.ai/session_notification", "params": {
                "sessionId": "s-1", "update": {"sessionUpdate": "auto_compact_started"}
            }}))
            .await;
        let steered = agent
            .answer("_x.ai/interject", json!({"result": {"status": "queued"}}))
            .await;
        agent
            .agent
            .write(
                &json!({"method": "_x.ai/session_notification", "params": {
                    "sessionId": "s-1", "update": {"sessionUpdate": "auto_compact_completed", "tokens_after": 900}
                }}),
            )
            .await;
        respond(&mut agent.agent, &prompt, json!({"stopReason": "end_turn"})).await;
        steered
    });
    let config = SessionConfig::new("t-1", "/workspace", "grok");
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("go"));
    let mut events = until(
        &mut handle,
        |event| matches!(event, DriverEvent::Tool { body, .. } if body.is_compaction()),
    )
    .await;
    handle.send(DriverCommand::prompt("also this"));
    events.extend(until(&mut handle, turn_ended).await);
    let states: Vec<_> = compactions(&events).into_iter().map(|row| row.1).collect();
    assert_eq!(states, [ItemStatus::Running, ItemStatus::Completed]);
    assert_eq!(server.await.unwrap()["text"], "also this");
}

async fn reopen(points: Value, rewound: Option<Value>) -> (Vec<DriverEvent>, Option<Value>) {
    let (agent, writer, reader) = pipe();
    let server = tokio::spawn(async move {
        let hello = hello("x.2");
        let mut agent = Scripted { agent };
        agent
            .answer("initialize", hello["initialize"].clone())
            .await;
        agent.answer("authenticate", json!({})).await;
        agent
            .answer("session/resume", hello["session"].clone())
            .await;
        agent.answer("_x.ai/rewind/points", points).await;
        let rewound = rewound?;
        let failed = rewound["success"] == false;
        let asked = agent.answer("_x.ai/rewind/execute", rewound).await;
        if failed {
            let mut opened = hello["session"].clone();
            opened["sessionId"] = json!("s-2");
            agent.answer("session/new", opened).await;
        }
        Some(asked)
    });
    let config = SessionConfig {
        resume: Some("s-1".into()),
        resume_at: Some(
            parse_timestamp("2026-12-23T03:25:07.000Z")
                .unwrap()
                .to_string(),
        ),
        ..SessionConfig::new("t-1", "/workspace", "grok")
    };
    let mut handle = session::start_io(AcpProfile::grok(), config, writer, reader)
        .await
        .unwrap();
    let events = until(&mut handle, |event| {
        matches!(event, DriverEvent::Ready { .. })
    })
    .await;
    (events, server.await.unwrap())
}

#[tokio::test]
async fn reopening_after_a_rollback_drops_every_prompt_sent_later() {
    let points = json!({"rewind_points": [
        {"prompt_index": 0, "created_at": "2026-12-23T03:25:05.704597+00:00"},
        {"prompt_index": 2, "created_at": "2026-12-23T03:25:07.356644+00:00"},
        {"prompt_index": 3, "created_at": "2026-12-23T03:25:09.356644+00:00"}
    ]});
    let (events, asked) = reopen(points.clone(), Some(json!({"success": true}))).await;
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(
        asked.unwrap(),
        json!({"sessionId": "s-1", "targetPromptIndex": 2, "mode": "conversation_only", "force": true})
    );

    let (events, _) = reopen(
        points,
        Some(json!({"success": false, "error": "Cannot rewind to prompt #2"})),
    )
    .await;
    assert!(
        matches!(&events[0], DriverEvent::ResumeFailed { detail } if detail == "Cannot rewind to prompt #2"),
        "{events:?}"
    );

    let kept = json!({"rewind_points": [
        {"prompt_index": 0, "created_at": "2026-12-23T03:25:05.704597+00:00"}
    ]});
    let (events, asked) = reopen(kept, None).await;
    assert_eq!((events.len(), asked), (1, None));
}

#[tokio::test]
async fn every_turn_records_where_a_rollback_would_cut() {
    let (events, _) = run(
        "ask.2",
        PermissionMode::ApprovalRequired,
        |handle, event| {
            if let DriverEvent::Approval(request) = event {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowOnce,
                });
            }
        },
    )
    .await;
    let cursors: Vec<i64> = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::TurnCursor { native_id } => Some(native_id.parse().unwrap()),
            _ => None,
        })
        .collect();
    assert_eq!(cursors.len(), 2);
    assert!(cursors[0] <= cursors[1]);
    assert!(matches!(
        events[events.len() - 2],
        DriverEvent::TurnCursor { .. }
    ));
}

#[tokio::test]
async fn failures_carry_the_reason_grok_gives() {
    for (name, code, reason) in [
        ("err.1", SystemCode::AgentAuthRequired, "Unauthorized (401)"),
        ("rate.2", SystemCode::AgentError, "429 Too Many Requests"),
    ] {
        let (events, _) = run(name, PermissionMode::ApprovalRequired, unattended).await;
        let Some(DriverEvent::TurnEnded {
            stop: StopReason::Failed,
            failure: Some((got, detail)),
            ..
        }) = events.last()
        else {
            panic!("{name}: {events:?}");
        };
        assert_eq!(*got, code, "{name}");
        assert!(detail.contains(reason), "{name}: {detail}");
    }
}

#[tokio::test]
async fn a_background_command_stays_open_until_grok_reports_its_end_and_wakes() {
    for name in ["bg.1", "bg.2"] {
        let (mut handle, agent) = start(name, PermissionMode::FullAccess).await;
        handle.send(DriverCommand::prompt("go"));
        let first = until(&mut handle, turn_ended).await;
        let shell = rows(&first).remove(0);
        assert_eq!(shell.1, ItemStatus::Running, "{name}");
        let Some(DriverEvent::BackgroundTasks(tasks)) = first
            .iter()
            .rev()
            .find(|event| matches!(event, DriverEvent::BackgroundTasks(_)))
        else {
            panic!("{name}: {first:?}");
        };
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].tool_key.as_ref(), Some(&shell.0));
        assert_eq!(tasks[0].command.as_deref(), Some("sleep 3; echo BGDONE"));

        let woken = until(&mut handle, |event| *event == DriverEvent::WakeStarted).await;
        let (_, status, body) = rows(&woken).remove(0);
        assert_eq!(status, ItemStatus::Completed, "{name}");
        let ItemBody::ExecCommand {
            exit_code, output, ..
        } = body
        else {
            panic!("{name}: {body:?}");
        };
        assert_eq!((exit_code, output.head.as_str()), (Some(0), "BGDONE\n"));
        assert!(woken.contains(&DriverEvent::BackgroundTasks(Vec::new())));
        let wake = until(&mut handle, turn_ended).await;
        assert_eq!(text(&wake), "it finished");
        assert_eq!(stop(&wake), StopReason::EndTurn);
        drop(handle);
        agent.await.unwrap();
    }
}

#[tokio::test]
async fn stopping_a_woken_turn_ends_it() {
    let (mut handle, agent) = start("wake_cancel.2", PermissionMode::FullAccess).await;
    handle.send(DriverCommand::prompt("go"));
    until(&mut handle, turn_ended).await;
    until(&mut handle, |event| *event == DriverEvent::WakeStarted).await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(stop(&events), StopReason::Cancelled);
    drop(handle);
    agent.await.unwrap();
}

#[tokio::test]
async fn a_killed_background_command_ends_cancelled() {
    let (events, _) = run("kill.1", PermissionMode::FullAccess, unattended).await;
    let rows = rows(&events);
    assert_eq!(rows[0].1, ItemStatus::Cancelled, "{rows:?}");
    assert_eq!(text(&events), "killed it");
}

#[tokio::test]
async fn a_foreground_subagent_mirrors_its_thread_and_reports_back() {
    let (events, _) = run("sub.2", PermissionMode::FullAccess, unattended).await;
    let rows = rows(&events);
    let (
        key,
        status,
        ItemBody::Generic {
            action,
            target,
            result,
            ..
        },
    ) = &rows[0]
    else {
        panic!("{rows:?}");
    };
    assert_eq!(
        (*status, *action),
        (ItemStatus::Completed, ActionCode::Delegate)
    );
    assert_eq!(target.as_deref(), Some("Look around"));
    assert_eq!(result, &Some(json!("sub result")));
    let started = events.iter().find_map(|event| match event {
        DriverEvent::Subagent {
            key: owner,
            update: SubagentUpdate::Started { title, model },
        } if owner == key => Some((title.clone(), model.clone())),
        _ => None,
    });
    assert_eq!(
        started,
        Some((Some("Look around".into()), Some("grok-4.6".into())))
    );
    let prompts: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Subagent {
                update: SubagentUpdate::Prompt(text),
                ..
            } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(prompts, ["look around"]);
    let child = child_events(&events, key);
    assert!(matches!(child[0], DriverEvent::Text { delta, .. } if delta == "sub result"));
    assert!(matches!(
        child.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    assert_eq!(text(&events), "main result");
}

#[tokio::test]
async fn a_subagent_approval_belongs_to_its_own_thread() {
    let mut asked = Vec::new();
    let (events, _) = run(
        "subask.1",
        PermissionMode::ApprovalRequired,
        |handle, event| {
            let (owner, request) = match event {
                DriverEvent::Approval(request) => (None, request),
                DriverEvent::Subagent {
                    key,
                    update: SubagentUpdate::Event(event),
                } => match &**event {
                    DriverEvent::Approval(request) => (Some(key.clone()), request),
                    _ => return,
                },
                _ => return,
            };
            asked.push((owner, request.command.clone()));
            handle.send(DriverCommand::Answer {
                request_key: request.request_key.clone(),
                decision: Decision::AllowOnce,
            });
        },
    )
    .await;
    let launch = rows(&events)[0].0.clone();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0], (None, None));
    assert_eq!(
        asked[1],
        (Some(launch), Some("echo hi > child.txt".to_owned()))
    );
}

#[tokio::test]
async fn a_background_subagent_outlives_the_launch_and_wakes_its_parent() {
    for name in ["subbg.1", "subbg.2"] {
        let (mut handle, agent) = start(name, PermissionMode::FullAccess).await;
        handle.send(DriverCommand::prompt("go"));
        let first = until(&mut handle, turn_ended).await;
        let (key, status, body) = rows(&first).remove(0);
        assert_eq!(status, ItemStatus::Completed, "{name}");
        assert!(matches!(body, ItemBody::Generic { result: None, .. }));
        let child = child_events(&first, &key);
        assert!(
            matches!(child[0], DriverEvent::Text { delta, .. } if delta == "parent moves on"),
            "{name}: {child:?}"
        );
        assert!(child.iter().any(|event| turn_ended(event)), "{name}");
        assert_eq!(text(&first), "child report", "{name}");
        drop(handle);
        agent.await.unwrap();
    }
}

#[tokio::test]
async fn a_subagent_stopped_with_its_turn_settles_after_the_reply() {
    let (mut handle, agent) = start("sub_cancel.1", PermissionMode::FullAccess).await;
    handle.send(DriverCommand::prompt("go"));
    until(&mut handle, |event| {
        matches!(
            event,
            DriverEvent::Subagent {
                update: SubagentUpdate::Started { .. },
                ..
            }
        )
    })
    .await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(stop(&events), StopReason::Cancelled);
    let settled = until(&mut handle, |event| {
        matches!(event, DriverEvent::Subagent { update: SubagentUpdate::Event(event), .. } if turn_ended(event))
    })
    .await;
    assert!(settled.iter().any(|event| matches!(
        event,
        DriverEvent::Subagent { update: SubagentUpdate::Event(event), .. }
            if matches!(**event, DriverEvent::TurnEnded { stop: StopReason::Cancelled, .. })
    )));
    drop(handle);
    agent.await.unwrap();
}

#[tokio::test]
async fn a_continued_subagent_reopens_the_thread_it_started_in() {
    let (events, _) = run("subresume.1", PermissionMode::FullAccess, unattended).await;
    let launches: Vec<_> = rows(&events).into_iter().map(|(key, ..)| key).collect();
    let resumed = events.iter().find_map(|event| match event {
        DriverEvent::Subagent {
            key,
            update: SubagentUpdate::Resumed { launch_key },
        } => Some((key.clone(), launch_key.clone())),
        _ => None,
    });
    assert_eq!(
        resumed,
        Some((launches[1].clone(), launches[0].clone())),
        "{events:?}"
    );
}

#[tokio::test]
async fn signed_out_grok_fails_to_start_with_a_sign_in_error() {
    let (mut agent, writer, reader) = pipe();
    let server = tokio::spawn(async move {
        let mut signed_out = hello("x.2")["initialize"].clone();
        signed_out["authMethods"] = json!([{"id": "grok.com", "name": "Grok Build"}]);
        let request = agent.read().await;
        assert_eq!(
            request["params"]["_meta"],
            json!({"clientType": "extension"})
        );
        respond(&mut agent, &request, signed_out).await;
        assert_eq!(agent.try_read().await, None);
    });
    let config = SessionConfig::new("t-1", "/workspace", "grok");
    let started = session::start_io(AcpProfile::grok(), config, writer, reader).await;
    assert!(matches!(started, Err(StartError::AuthRequired(_))));
    server.await.unwrap();
}

#[tokio::test]
async fn a_mode_change_restarts_grok_and_resumes_the_session() {
    let (mut before, old_writer, old_reader) = pipe();
    let (mut after, writer, reader) = pipe();
    let mut pipes = vec![(writer, reader), (old_writer, old_reader)];
    let (launched, mut launches) = mpsc::unbounded_channel();
    let launch = move |config: &SessionConfig| {
        let args = AcpProfile::grok().launch(config.mode).args;
        launched.send((args, config.resume.clone())).unwrap();
        let (writer, reader) = pipes.pop().expect("only one relaunch");
        Ok((JsonLines::new(writer, reader), None))
    };
    let hello = hello("x.2");
    let session = json!("s");
    let config = SessionConfig::new("t-1", "/workspace", "grok");
    let (started, _) = tokio::join!(
        session::start_with(AcpProfile::grok(), config, launch),
        greet(&mut before, &hello, &session)
    );
    let mut handle = started.unwrap();
    ready(&mut handle).await;
    handle.send(DriverCommand::prompt("first"));
    let prompt = next_step(&mut before, &Value::Null).await;
    respond(&mut before, &prompt, json!({"stopReason": "end_turn"})).await;
    until(&mut handle, turn_ended).await;

    handle.send(DriverCommand::SetMode(PermissionMode::FullAccess));
    let close = before.read().await;
    assert_eq!(close["method"], "session/close");
    respond(&mut before, &close, json!({})).await;
    for (method, result) in [
        ("initialize", hello["initialize"].clone()),
        ("authenticate", json!({})),
        ("session/resume", hello["session"].clone()),
    ] {
        let request = after.read().await;
        assert_eq!(request["method"], method);
        respond(&mut after, &request, result).await;
    }
    ready(&mut handle).await;
    let args = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
    assert_eq!(
        launches.recv().await,
        Some((
            args(&["--permission-mode", "default", "agent", "stdio"]),
            None
        ))
    );
    assert_eq!(
        launches.recv().await,
        Some((
            args(&["agent", "--always-approve", "stdio"]),
            Some("s".to_owned())
        ))
    );
}
