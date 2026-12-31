#![cfg(unix)]

use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;

use s1_acp::grok_cloud::{self, Pace};
use s1_acp::{AcpProfile, AcpProvider};
use s1_protocol::attachment::{Attachment, AttachmentKind};
use s1_protocol::event::StopReason;
use s1_protocol::item::{ItemStatus, SystemCode};
use s1_protocol::task::InteractionMode;
use s1_provider::testing::{
    AgentEnd, install_script, next, pipe, shutdown, turn_ended, until, user_prompt,
};
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, JsonLines, Prompt, Provider, SavedAttachment,
    SessionConfig, StartError, SubagentUpdate,
};
use serde_json::{Value, json};

const URL: &str = "https://cursor.com/agents/bc-1";
const CLI: &str = r#"#!/bin/sh
printf '%s %s\n' "${GROK_FOLDER_TRUST-asks}" "$*" >> "$CLOUD/calls"
case "$2" in
  send)
    [ -f "$CLOUD/refusal" ] && { cat "$CLOUD/refusal" >&2; exit 1; }
    printf 'Checking git status\nCreating cloud agent\nVerifying cloud agent\n'
    printf '{"bcId":"bc-1","url":"https://cursor.com/agents/bc-1","branch":"main","status":"RUNNING"}\n' ;;
  get) cat "$CLOUD/state" ;;
esac
"#;

fn recorded(part: &str) -> Vec<Value> {
    let recorded: Value = serde_json::from_str(include_str!("fixtures/grok-cloud.json")).unwrap();
    recorded[part].as_array().unwrap().clone()
}

fn hello() -> Value {
    let recorded: Value = serde_json::from_str(include_str!("fixtures/grok-hello.json")).unwrap();
    recorded
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()
        .get("initialize")
        .unwrap()
        .clone()
}

fn loaded() -> Value {
    let recorded: Value = serde_json::from_str(include_str!("fixtures/grok-cloud.json")).unwrap();
    recorded["result"].clone()
}

fn finished(prompt: &str, stop: &str) -> Value {
    json!({"method": "_x.ai/session/update", "params": {"sessionId": "bc-1", "update": {
        "sessionUpdate": "turn_completed", "prompt_id": prompt, "stop_reason": stop,
    }}})
}

fn update(session: &str, update: &Value, replay: bool) -> Value {
    let meta = if replay {
        json!({"isReplay": true})
    } else {
        json!({"promptId": "remote-turn-1"})
    };
    json!({"method": "session/update", "params": {
        "sessionId": session, "update": update, "_meta": meta,
    }})
}

struct Bench {
    dir: tempfile::TempDir,
}

struct Agent(AgentEnd);

impl Agent {
    async fn answer(&mut self, method: &str, result: Value) -> Value {
        let request = self.0.read().await;
        assert_eq!(request["method"], method, "{request}");
        self.0
            .write(&json!({"jsonrpc": "2.0", "id": request["id"], "result": result}))
            .await;
        request
    }

    async fn greet(&mut self) {
        self.answer("initialize", hello()).await;
        self.answer("authenticate", json!({})).await;
    }

    async fn play(&mut self, frames: &[Value]) {
        for frame in frames {
            self.0.write(frame).await;
        }
    }

    async fn open(&mut self, replay: &[Value]) {
        self.greet().await;
        let request = self.0.read().await;
        assert_eq!(request["method"], "session/load");
        assert_eq!(request["params"]["sessionId"], "bc-1");
        self.play(replay).await;
        self.0
            .write(&json!({"jsonrpc": "2.0", "id": request["id"], "result": loaded()}))
            .await;
    }

    async fn accept_prompt(&mut self) -> Value {
        self.answer("session/set_model", json!({})).await;
        let request = self.0.read().await;
        assert_eq!(request["method"], "session/prompt");
        request["params"]["prompt"].clone()
    }

    async fn left(&mut self) -> Vec<Value> {
        let mut said = Vec::new();
        while let Some(frame) = self.0.try_read().await {
            said.push(frame);
        }
        said
    }
}

impl Bench {
    fn new(state: &str) -> Self {
        let bench = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        install_script(bench.path(), "grok", CLI);
        bench.write("calls", "");
        bench.status(state);
        bench
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, name: &str, text: &str) {
        let staged = self.path().join(format!("{name}.next"));
        std::fs::write(&staged, text).unwrap();
        std::fs::rename(staged, self.path().join(name)).unwrap();
    }

    fn status(&self, state: &str) {
        self.write("state", &format!(r#"{{"bcId":"bc-1","status":"{state}"}}"#));
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.path().join("calls"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn config(&self, resume: Option<&str>) -> SessionConfig {
        let mut config = SessionConfig::new(
            "thread",
            self.path(),
            self.path().join("grok").display().to_string(),
        );
        config.env = [
            ("PATH".to_owned(), std::env::var("PATH").unwrap()),
            ("CLOUD".to_owned(), self.path().display().to_string()),
        ]
        .into_iter()
        .collect();
        config.model = Some("grok-4.7".into());
        config.resume = resume.map(str::to_owned);
        config.cloud = true;
        config
    }

    fn start<const N: usize>(&self, resume: Option<&str>) -> (DriverHandle, [Agent; N]) {
        self.start_with(self.config(resume))
    }

    fn start_with<const N: usize>(&self, config: SessionConfig) -> (DriverHandle, [Agent; N]) {
        let mut links = VecDeque::new();
        let agents = std::array::from_fn(|_| {
            let (agent, writer, reader) = pipe();
            links.push_back(JsonLines::new(writer, reader));
            Agent(agent)
        });
        let pace = Pace {
            check: Duration::from_millis(20),
            retry: Duration::from_millis(1),
        };
        let handle = grok_cloud::start_with(AcpProfile::grok(), config, pace, move |_| match links
            .pop_front()
        {
            Some(io) => Ok((io, None)),
            None => Err(StartError::Failed("offline".into())),
        })
        .unwrap();
        (handle, agents)
    }
}

fn reattach() -> DriverCommand {
    DriverCommand::Prompt(Prompt {
        wake: true,
        ..Prompt::default()
    })
}

fn say(text: &str) -> DriverCommand {
    DriverCommand::Prompt(user_prompt(text))
}

fn ended(events: &[DriverEvent]) -> (StopReason, Option<(SystemCode, String)>) {
    match events.last() {
        Some(DriverEvent::TurnEnded { stop, failure, .. }) => (*stop, failure.clone()),
        other => panic!("the turn did not end: {other:?}"),
    }
}

fn text(events: &[DriverEvent], kind: &str) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Text { key, delta, .. } if key == kind => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

fn settled(events: &[DriverEvent]) -> Vec<(char, ItemStatus)> {
    events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Tool { key, status, .. } if status.is_terminal() => {
                Some((key.split("\nfc_").next()?.chars().last()?, *status))
            }
            _ => None,
        })
        .collect()
}

fn last_place(events: &[DriverEvent]) -> String {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            DriverEvent::Ready { native_id } => Some(native_id.clone()),
            _ => None,
        })
        .expect("the driver saved its place")
}

fn writes_message(event: &DriverEvent) -> bool {
    matches!(event, DriverEvent::Text { key, .. } if key == "agent_message_chunk")
}

fn runs(call: char) -> impl Fn(&DriverEvent) -> bool {
    move |event| {
        matches!(event, DriverEvent::Tool { key, status: ItemStatus::Running, .. }
            if key.split("\nfc_").next().is_some_and(|id| id.ends_with(call)))
    }
}

#[tokio::test]
async fn a_new_cloud_agent_is_followed_live_until_it_is_stopped() {
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut agent]) = bench.start(None);
    handle.send(say("- Check the build on macOS."));
    agent.open(&recorded("replay")).await;
    agent.play(&recorded("live")).await;
    let mut events = until(&mut handle, runs('5')).await;
    assert_eq!(events[0], DriverEvent::CloudAgent { url: URL.into() });
    assert!(bench.calls()[0].contains(
        "cloud send --format json --message=- Check the build on macOS. --model grok-4.7"
    ));
    assert_eq!(
        settled(&events),
        ['0', '1', '2', '3', '4'].map(|call| (call, ItemStatus::Completed))
    );
    assert!(text(&events, "agent_message_chunk").contains("A clear sky is blue."));
    let thoughts = text(&events, "agent_thought_chunk");
    assert_eq!(thoughts.matches("Wait - I didn't write a short").count(), 1);

    handle.send(DriverCommand::Interrupt);
    let cancel = agent.0.read().await;
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], "bc-1");
    let cancelled = recorded("cancelled");
    agent.play(&cancelled[..2]).await;
    events = until(&mut handle, turn_ended).await;
    assert_eq!(ended(&events), (StopReason::Cancelled, None));

    handle.send(say("Answer in one word."));
    agent.play(&cancelled[2..]).await;
    agent.accept_prompt().await;
    agent.play(&[finished("remote-turn-2", "end_turn")]).await;
    drop(agent);
    bench.status("FINISHED");
    events = until(&mut handle, |event| {
        turn_ended(event) || matches!(event, DriverEvent::Tool { .. })
    })
    .await;
    assert!(events.last().is_some_and(turn_ended), "{events:?}");
}

#[tokio::test]
async fn a_message_reaches_the_cloud_agent_while_it_works() {
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut agent]) = bench.start(None);
    handle.send(say("Check the build on macOS."));
    handle.send(say("Look at the linker first."));
    agent.open(&recorded("replay")).await;
    let queued = json!({"result": {"status": "queued"}});
    let steered = agent.answer("_x.ai/interject", queued.clone()).await;
    assert_eq!(steered["params"]["text"], "Look at the linker first.");
    agent.play(&recorded("live")).await;
    until(&mut handle, runs('5')).await;

    handle.send(say("Then stop."));
    let steered = agent.answer("_x.ai/interject", queued).await;
    assert_eq!(
        steered["params"],
        json!({"sessionId": "bc-1", "text": "Then stop."})
    );
    agent.play(&[finished("remote-turn-1", "end_turn")]).await;
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(ended(&events), (StopReason::EndTurn, None));
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, DriverEvent::SteerRejected(_)))
    );
}

#[tokio::test]
async fn a_follow_up_goes_to_the_same_agent_and_is_then_only_watched() {
    let bench = Bench::new("FINISHED");
    let (mut handle, [mut asking, mut watching]) =
        bench.start(Some(r#"{"agent":"bc-1","texts":0}"#));
    handle.send(say("And on Windows?"));
    asking.open(&recorded("after")).await;
    let prompt = asking.accept_prompt().await;
    assert_eq!(prompt, json!([{"type": "text", "text": "And on Windows?"}]));
    asking.play(&recorded("prompted")[..3]).await;
    assert_eq!(asking.left().await, Vec::<Value>::new());

    let mut replay = recorded("after");
    let started = json!({"sessionUpdate": "agent_thought_chunk", "content": {
        "type": "text", "text": "The user sent a follow-up. The original instructions said more.",
    }});
    replay.push(update("bc-1", &started, false));
    watching.open(&replay).await;
    let running = recorded("live").remove(0);
    let answer = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Two plus two is four."}});
    watching
        .play(&[
            running,
            update("bc-1", &answer, false),
            finished("remote-turn-1", "end_turn"),
        ])
        .await;
    let events = until(&mut handle, turn_ended).await;

    assert_eq!(ended(&events), (StopReason::EndTurn, None));
    assert_eq!(
        text(&events, "agent_thought_chunk"),
        "The user sent a follow-up. The original instructions said more."
    );
    assert_eq!(
        text(&events, "agent_message_chunk"),
        "Two plus two is four."
    );
    assert_eq!(settled(&events), []);
    assert!(bench.calls().iter().all(|call| !call.contains("send")));
}

#[tokio::test]
async fn a_restarted_daemon_continues_after_what_it_already_showed() {
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut agent]) = bench.start(None);
    handle.send(say("Check the build on macOS."));
    agent.open(&recorded("replay")[..10]).await;
    agent.play(&recorded("live")[..1]).await;
    let shown = until(
        &mut handle,
        |event| matches!(event, DriverEvent::Ready { native_id } if native_id.contains("0234019d")),
    )
    .await;
    let place = last_place(&shown);
    handle.send(DriverCommand::Shutdown);
    assert_eq!(agent.left().await, Vec::<Value>::new());

    bench.status("FINISHED");
    let (mut handle, [mut agent]) = bench.start(Some(&place));
    handle.send(reattach());
    agent.open(&recorded("after")).await;
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(ended(&events), (StopReason::EndTurn, None));
    let calls: String = settled(&events).iter().map(|(call, _)| *call).collect();
    assert_eq!(calls, "3456");
    let thoughts = text(&events, "agent_thought_chunk");
    assert!(
        thoughts.starts_with("The second sleep completed."),
        "{thoughts}"
    );
    assert_eq!(
        text(&events, "agent_message_chunk"),
        "Two plus two is four."
    );
}

#[tokio::test]
async fn a_lost_connection_is_reopened_without_repeating_anything() {
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut first, mut second]) = bench.start(None);
    handle.send(say("Check the build on macOS."));
    first.open(&recorded("replay")).await;
    first.play(&recorded("live")).await;
    let mut events = until(&mut handle, runs('5')).await;
    drop(first);

    bench.status("FINISHED");
    second.open(&recorded("after")).await;
    events.extend(until(&mut handle, turn_ended).await);
    assert_eq!(ended(&events), (StopReason::EndTurn, None));
    let whole = |kind: &str| -> String {
        recorded("after")
            .iter()
            .map(|frame| &frame["params"]["update"])
            .filter(|update| update["sessionUpdate"] == kind)
            .map(|update| update["content"]["text"].as_str().unwrap().to_owned())
            .collect()
    };
    for kind in ["agent_thought_chunk", "agent_message_chunk"] {
        assert_eq!(text(&events, kind), whole(kind));
    }
    let calls: String = settled(&events).iter().map(|(call, _)| *call).collect();
    assert_eq!(calls, "0123456");
    assert!(settled(&events).contains(&('5', ItemStatus::Failed)));
}

#[tokio::test]
async fn quitting_leaves_the_cloud_agent_running() {
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut agent]) = bench.start(None);
    handle.send(say("Check the build on macOS."));
    agent.open(&recorded("replay")).await;
    agent.play(&recorded("live")).await;
    until(&mut handle, runs('5')).await;
    shutdown(handle).await;
    assert_eq!(agent.left().await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_stop_during_launch_reaches_the_new_agent() {
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut agent]) = bench.start(None);
    handle.send(say("Check the build on macOS."));
    handle.send(DriverCommand::Interrupt);
    agent.open(&[]).await;
    assert_eq!(agent.0.read().await["method"], "session/cancel");
    bench.status("FINISHED");
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(ended(&events), (StopReason::Cancelled, None));
}

#[tokio::test]
async fn the_agents_own_machines_show_as_subagents() {
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut agent]) = bench.start(None);
    let call = json!({"sessionUpdate": "tool_call", "toolCallId": "call-1", "title": "Windows test",
        "status": "completed", "rawInput": {"variant": "Task", "description": "Windows test", "prompt": "Test on Windows."},
        "_meta": {"x.ai/tool": {"name": "spawn_subagent", "kind": "task", "label": "Subagent"}}});
    let spawned = json!({"method": "_x.ai/session/update", "params": {
    "sessionId": "bc-1", "_meta": {"isReplay": true}, "update": {
        "sessionUpdate": "subagent_spawned", "child_session_id": "bc-2",
        "description": "Windows test", "model": "grok-4.7",
    }}});
    handle.send(say("Check the build everywhere."));
    agent.open(&[spawned, update("bc-1", &call, true)]).await;
    let step = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Windows is ready."}});
    agent
        .play(&[
            update("bc-2", &step, true),
            json!({"method": "_x.ai/session/update", "params": {"sessionId": "bc-1", "update": {
                "sessionUpdate": "subagent_finished", "child_session_id": "bc-2", "status": "completed",
            }}}),
            finished("remote-turn-1", "end_turn"),
        ])
        .await;
    let events = until(&mut handle, turn_ended).await;
    let of_child: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Subagent { key, update } if key == "call-1" => Some(update),
            _ => None,
        })
        .collect();
    assert!(
        matches!(of_child[0], SubagentUpdate::Started { title: Some(title), .. } if title == "Windows test"),
        "{of_child:?}"
    );
    assert_eq!(
        *of_child[1],
        SubagentUpdate::Prompt("Test on Windows.".into())
    );
    assert_eq!(of_child.len(), 4, "{of_child:?}");
}

#[tokio::test]
async fn an_agent_that_ended_elsewhere_ends_the_turn() {
    for (state, stop, detail) in [
        ("FINISHED", StopReason::EndTurn, None),
        (
            "ERROR",
            StopReason::Failed,
            Some("The cloud agent ended with status ERROR"),
        ),
        ("KILLED", StopReason::Cancelled, None),
    ] {
        let bench = Bench::new(state);
        if state == "KILLED" {
            bench.write(
                "state",
                r#"{"bcId":"bc-1","status":"FINISHED","isKilled":true}"#,
            );
        }
        let (mut handle, [mut agent]) = bench.start(None);
        handle.send(say("Check the build on macOS."));
        agent.open(&recorded("after")).await;
        let events = until(&mut handle, turn_ended).await;
        assert!(events.iter().any(writes_message));
        let (stopped, failure) = ended(&events);
        assert_eq!(
            (stopped, failure.map(|(_, detail)| detail)),
            (stop, detail.map(str::to_owned))
        );
    }
}

#[tokio::test]
async fn a_refused_launch_says_why() {
    for (refusal, code, detail) in [
        (
            "Checking git status\nError: branch \"main\" is not on origin; push it first or pass --push",
            SystemCode::CloudAgentNotStarted,
            "branch \"main\" is not on origin; push it first or pass --push",
        ),
        (
            "Checking git status\nError: couldn't read branch \"main\" from origin: fatal: not found\n\nPlease make sure you have the correct access rights\nand the repository exists.\n",
            SystemCode::CloudAgentNotStarted,
            "couldn't read branch \"main\" from origin: fatal: not found\n\nPlease make sure you have the correct access rights\nand the repository exists.",
        ),
        (
            "Creating cloud agent\nError: the connection was reset",
            SystemCode::AgentError,
            "the connection was reset",
        ),
        (
            "Error: Not logged in. Run `grok login`.",
            SystemCode::AgentAuthRequired,
            "Not logged in. Run `grok login`.",
        ),
    ] {
        let bench = Bench::new("RUNNING");
        bench.write("refusal", refusal);
        let (mut handle, []) = bench.start(None);
        handle.send(say("Check the build on macOS."));
        let event = next(&mut handle).await;
        assert_eq!(
            ended(&[event]),
            (StopReason::Failed, Some((code, detail.to_owned())))
        );
    }
}

#[tokio::test]
async fn a_file_is_handed_over_once_and_before_the_step_that_shows_it() {
    let path = "/opt/cursor/artifacts/report.md";
    let writing = |kind: &str, status: Option<&str>| {
        json!({
            "sessionUpdate": kind, "toolCallId": "call-write", "kind": "edit", "title": "Write",
            "status": status, "rawInput": {"path": path, "variant": "Write"},
            "content": [{"type": "diff", "path": path, "oldText": null, "newText": "# Report\n"}],
        })
    };
    let handed_over = |events: &[DriverEvent]| -> Vec<bool> {
        events
            .iter()
            .filter_map(|event| match event {
                DriverEvent::CloudFile { path: at, bytes } => {
                    assert_eq!((at.as_str(), bytes.as_slice()), (path, &b"# Report\n"[..]));
                    Some(true)
                }
                DriverEvent::Tool { status, .. } if status.is_terminal() => Some(false),
                _ => None,
            })
            .collect()
    };
    let bench = Bench::new("RUNNING");
    let (mut handle, [mut first, mut second]) = bench.start(None);
    handle.send(say("Write the report."));
    first.open(&[]).await;
    let live = [
        writing("tool_call", None),
        writing("tool_call_update", Some("completed")),
    ];
    first
        .play(&live.map(|step| update("bc-1", &step, false)))
        .await;
    let shown = until(
        &mut handle,
        |event| matches!(event, DriverEvent::Tool { status, .. } if status.is_terminal()),
    )
    .await;
    assert_eq!(handed_over(&shown), [true, false]);
    drop(first);

    bench.status("FINISHED");
    let replayed = writing("tool_call", Some("completed"));
    second.open(&[update("bc-1", &replayed, true)]).await;
    let after = until(&mut handle, turn_ended).await;
    assert_eq!(handed_over(&after), Vec::<bool>::new());
}

#[tokio::test]
async fn a_launch_needs_no_trusted_folder_and_leaves_none_behind() {
    let bench = Bench::new("FINISHED");
    let (mut handle, [mut agent]) = bench.start(None);
    handle.send(say("Check the build on macOS."));
    agent.open(&recorded("after")).await;
    until(&mut handle, turn_ended).await;
    let calls = bench.calls();
    assert!(calls[0].starts_with("0 cloud send "), "{calls:?}");
    assert!(
        calls[1..]
            .iter()
            .all(|call| call.starts_with("asks cloud get"))
    );
}

#[tokio::test]
async fn a_deleted_agent_a_local_file_and_plan_mode_are_refused_at_once() {
    let bench = Bench::new("FINISHED");
    let place = r#"{"agent":"bc-1","texts":0}"#;
    let (mut handle, [mut agent]) = bench.start(Some(place));
    handle.send(reattach());
    agent.greet().await;
    let request = agent.0.read().await;
    let gone = "No cloud agent lists as 'bc-1'";
    agent
        .0
        .write(&json!({"id": request["id"], "error": {
            "code": -32002, "message": "Resource not found", "data": gone,
        }}))
        .await;
    let events = until(&mut handle, turn_ended).await;
    assert_eq!(
        ended(&events),
        (
            StopReason::Failed,
            Some((SystemCode::AgentError, gone.to_owned()))
        )
    );

    let (mut handle, [mut agent]) = bench.start(Some(place));
    let mut prompt = user_prompt("Read this.");
    prompt.attachments.push(SavedAttachment {
        attachment: Attachment {
            kind: AttachmentKind::File,
            id: "a".into(),
            name: "notes.pdf".into(),
            mime_type: "application/pdf".into(),
            size_bytes: 1,
            source: None,
        },
        path: None,
        text: None,
    });
    handle.send(DriverCommand::Prompt(prompt));
    agent.open(&recorded("after")).await;
    agent.answer("session/set_model", json!({})).await;
    let (stop, failure) = ended(&until(&mut handle, turn_ended).await);
    assert_eq!(stop, StopReason::Failed);
    assert!(failure.unwrap().1.contains("no other files"));

    handle.send(DriverCommand::SetInteractionMode(InteractionMode::Plan));
    handle.send(say("Plan the next step."));
    agent.answer("session/set_model", json!({})).await;
    let (stop, failure) = ended(&until(&mut handle, turn_ended).await);
    assert_eq!(stop, StopReason::Failed);
    assert!(failure.unwrap().1.contains("plan mode"));
}

#[tokio::test]
async fn an_unreadable_place_is_an_error() {
    let bench = Bench::new("FINISHED");
    let started = AcpProvider::grok()
        .start(bench.config(Some("bc-1@7")))
        .await;
    assert!(matches!(started, Err(StartError::Failed(detail)) if detail.contains("unreadable")));
}
