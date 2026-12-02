mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use s1_client_core::fixture::{self, Fixture, FixtureFrame};
use s1_client_core::{EnvState, ThreadState};
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::store::{NewMessage, NewThread, Store};
use s1_protocol::attachment::{Attachment, AttachmentKind};
use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::model::{ThreadStatus, now_ms};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::rpc::{EventFrame, ServerMessage};
use s1_protocol::task::InteractionMode;
use s1_provider::fake::scenario_names;
use serde_json::Value;
use tokio::sync::broadcast;

const RERECORD: &str = "cargo xtask record-scenarios";

fn names() -> impl Iterator<Item = &'static str> {
    scenario_names().map(|name| name.strip_prefix('/').unwrap())
}

fn inputs(name: &str) -> Vec<String> {
    match name {
        "context" => ["/context", "/context", "/context compact", "/context reset"]
            .map(str::to_owned)
            .to_vec(),
        "plan" => ["/plan", "Implement the proposed plan"]
            .map(str::to_owned)
            .to_vec(),
        "commit" => ["/edit", "/commit"].map(str::to_owned).to_vec(),
        "push" => ["/edit", "/commit", "/push", "/push rejected"]
            .map(str::to_owned)
            .to_vec(),
        "attach" => vec!["/attach @src/parser.rs".into()],
        _ => vec![format!("/{name}")],
    }
}

struct Recording {
    engine: Arc<Engine>,
    root: tempfile::TempDir,
    workspace: PathBuf,
    main: ThreadId,
    events: broadcast::Receiver<EventFrame>,
    fixture: Fixture,
}

impl Recording {
    async fn new(name: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let workspace = if matches!(name, "edit" | "commit" | "push" | "worktree") {
            let script =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/sandbox-repo.sh");
            let output = std::process::Command::new(script)
                .arg(root.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            PathBuf::from(std::str::from_utf8(&output.stdout).unwrap().trim())
        } else {
            let workspace = root.path().join("workspace");
            std::fs::create_dir(&workspace).unwrap();
            workspace
        };
        let store = Arc::new(Store::open_in_memory().unwrap());
        let engine = Engine::new(
            store.clone(),
            common::fake_launcher(Duration::ZERO),
            "fixture",
        );
        engine.set_paths(DaemonPaths {
            home: root.path().join("home"),
            ..DaemonPaths::default()
        });
        if matches!(name, "delegate" | "inbox" | "worktree") {
            engine.refresh_agents().await;
            engine.start_mcp().await.unwrap();
        }
        let events = engine.hub().subscribe_recording();
        let project = store
            .create_project(workspace.to_str().unwrap(), "Sandbox", None, now_ms())
            .unwrap();
        let thread = store
            .create_thread(
                NewThread {
                    project_id: project.project_id.clone(),
                    parent_thread_id: None,
                    title: name.into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    permission_mode: PermissionMode::ApprovalRequired,
                    interaction_mode: if name == "plan" {
                        InteractionMode::Plan
                    } else {
                        Default::default()
                    },
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                now_ms(),
            )
            .unwrap();
        let recording = Self {
            engine,
            root,
            workspace,
            main: thread.thread_id.clone(),
            events,
            fixture: Fixture::default(),
        };
        recording
            .engine
            .hub()
            .publish_env(&EnvEvent::ProjectUpserted { project });
        recording
            .engine
            .hub()
            .publish_env(&EnvEvent::ThreadUpserted { thread });
        recording
    }

    fn send(&self, text: &str, serial: usize, attachments: Vec<Attachment>) {
        self.engine
            .send_message(
                &self.main,
                &ClientMsgId::from_raw(format!("cm_fixture_{serial}")),
                NewMessage {
                    text: text.into(),
                    attachments,
                    ..Default::default()
                },
            )
            .unwrap();
    }

    async fn run_turns(&mut self, name: &str) {
        let mut attachments = if name == "attach" {
            self.attachments()
        } else {
            vec![]
        };
        for (index, input) in inputs(name).into_iter().enumerate() {
            if name == "plan" && index == 1 {
                self.engine
                    .update_thread(&ThreadUpdateParams {
                        thread_id: self.main.clone(),
                        title: None,
                        permission_mode: None,
                        model_id: None,
                        effort: None,
                        agent_id: None,
                        archived: None,
                        pinned: None,
                        interaction_mode: Some(InteractionMode::Default),
                    })
                    .await
                    .unwrap();
            }
            self.send(&input, index, std::mem::take(&mut attachments));
            self.record_turn(
                input
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_start_matches('/'),
            )
            .await;
        }
    }

    fn attachments(&self) -> Vec<Attachment> {
        let file = Attachment {
            kind: AttachmentKind::File,
            id: "fixture-00000000-0000-4000-8000-000000000001-md".into(),
            name: "notes.md".into(),
            mime_type: "text/markdown".into(),
            size_bytes: 12,
            source: None,
        };
        let directory = self.engine.home().join("attachments");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            s1_daemon::attachments::path_of(&directory, &file).unwrap(),
            b"Parser notes",
        )
        .unwrap();
        vec![file]
    }

    async fn record_turn(&mut self, name: &str) {
        let mut finished = HashMap::new();
        let mut terminal = HashMap::new();
        let mut main_turns = 0;
        let mut steered = false;
        let mut concurrent = vec![];
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(15), self.events.recv())
                .await.unwrap_or_else(|_| {
                    let sample = self.fixture.frames.iter().rev().take(8).collect::<Vec<_>>();
                    panic!("{name} did not settle, turns: {main_turns}, finished: {finished:?}, terminal: {terminal:?}, last events: {sample:?}")
                }).unwrap();
            if let Some(event) = frame.env_event() {
                match event {
                    EnvEvent::ThreadUpserted { thread } => {
                        if !thread.status.is_busy() && thread.status != ThreadStatus::Idle {
                            terminal.insert(thread.thread_id, thread.last_seq);
                        }
                    }
                    EnvEvent::PermissionPending { permission } if name != "withdraw" => {
                        let decision =
                            if name == "approvals" && permission.action == ActionCode::Delete {
                                Decision::Deny
                            } else {
                                Decision::AllowOnce
                            };
                        concurrent.push(Response::Approval(permission.request_id, decision));
                    }
                    _ => {}
                }
            }
            if let Some((thread, event)) = frame.thread_event() {
                if let ThreadEvent::TurnEnded { .. } = event {
                    if thread == self.main {
                        main_turns += 1;
                    }
                    finished.insert(thread.clone(), frame.seq);
                }
                if name != "withdraw"
                    && let Some(item) = event.item()
                    && item.status == ItemStatus::Pending
                    && let ItemBody::Question {
                        request_id,
                        questions,
                        ..
                    } = &item.body
                {
                    let answers = questions
                        .iter()
                        .map(|question| {
                            let answer = question
                                .options
                                .first()
                                .map_or("No extra cases", |option| &option.label);
                            (question.id.clone(), vec![answer.to_owned()])
                        })
                        .collect();
                    concurrent.push(Response::Question(thread, request_id.clone(), answers));
                }
            }
            let steer = name == "steer"
                && !steered
                && frame.thread_event().is_some_and(|(thread, event)| {
                    thread == self.main && matches!(event, ThreadEvent::AgentMsg { .. })
                });
            self.fixture.frames.push(FixtureFrame {
                t_ms: 0,
                msg: ServerMessage::Event(frame),
            });
            if steer {
                steered = true;
                self.send("Add a whitespace regression test", 100, vec![]);
                let queued = self
                    .engine
                    .store()
                    .next_queued(&self.main)
                    .unwrap()
                    .unwrap();
                self.engine.steer_queued(&self.main, &queued.turn_id);
            }
            let pending = match name {
                "inbox" => 3,
                _ => 1,
            };
            if concurrent.len() >= pending {
                for response in concurrent.drain(..) {
                    match response {
                        Response::Approval(request_id, decision) => {
                            self.engine
                                .resolve_permission(request_id, decision, None)
                                .await
                                .unwrap();
                        }
                        Response::Question(thread, request_id, answers) => {
                            self.engine
                                .answer_question(&thread, request_id, answers)
                                .await
                                .unwrap();
                        }
                    }
                }
            }
            if main_turns
                >= match name {
                    "delegate" | "worktree" => 3,
                    "inbox" => 2,
                    _ => 1,
                }
                && finished.len()
                    >= if matches!(name, "delegate" | "worktree" | "inbox") {
                        3
                    } else {
                        1
                    }
                && finished.keys().all(|thread| {
                    finished
                        .get(thread)
                        .zip(terminal.get(thread))
                        .is_some_and(|(ended, last)| ended <= last)
                })
            {
                break;
            }
        }
    }
}

enum Response {
    Approval(s1_protocol::RequestId, Decision),
    Question(
        ThreadId,
        s1_protocol::RequestId,
        BTreeMap<String, Vec<String>>,
    ),
}

fn fixture_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../s1-client-core/fixtures")
}

async fn record(name: &str) -> Fixture {
    eprintln!("recording {name}");
    let mut recording = Recording::new(name).await;
    recording.run_turns(name).await;
    recording.engine.shutdown().await;
    normalize(
        &recording.fixture,
        recording.root.path(),
        &recording.workspace,
    )
}

fn normalize(fixture: &Fixture, root: &Path, workspace: &Path) -> Fixture {
    let workspace_canonical = workspace.canonicalize().unwrap();
    let root_canonical = root.canonicalize().unwrap();
    let mut paths = [
        (workspace_canonical.as_path(), "/work/sandbox"),
        (workspace, "/work/sandbox"),
        (root_canonical.as_path(), "/work/fixture"),
        (root, "/work/fixture"),
    ]
    .map(|(path, replacement)| (path.to_str().unwrap().to_owned(), replacement.to_owned()))
    .to_vec();
    let mut ids = HashMap::new();
    let mut values: Vec<Value> = fixture
        .frames
        .iter()
        .map(|frame| serde_json::to_value(&frame.msg).unwrap())
        .collect();

    let mut ranks = HashMap::new();
    for frame in &values {
        if let Some(thread) = frame.pointer("/event/thread")
            && let Some(id) = thread["thread_id"].as_str()
            && !ranks.contains_key(id)
        {
            let rank = ranks.len() + 1;
            ranks.insert(id.to_owned(), rank);
            if let Some(branch) = thread["branch"]
                .as_str()
                .filter(|branch| branch.starts_with("s1code/"))
                && let Some(worktree) = thread["worktree_path"].as_str()
                && let Some(directory) = Path::new(worktree)
                    .file_name()
                    .and_then(|name| name.to_str())
            {
                paths.push((branch.into(), format!("s1code/recorded-{rank}")));
                paths.push((directory.into(), format!("recorded-{rank}")));
            }
        }
    }
    let mut order: Vec<_> = (0..values.len()).collect();
    order.sort_by_key(|&index| {
        let frame = &values[index];
        let stream = frame["stream"].as_str().unwrap();
        let thread = stream
            .strip_prefix("thread:")
            .or_else(|| env_thread(&frame["event"]));
        (
            thread.map_or(0, |id| ranks[id]),
            stream != "env",
            frame["seq"].as_u64().unwrap(),
        )
    });
    for index in order {
        normalize_value(&mut values[index], &mut ids, &paths);
    }
    let mut t_ms = 0;
    let mut created = HashMap::new();
    Fixture {
        frames: values
            .into_iter()
            .map(|mut value| {
                let previous = t_ms;
                t_ms += if value.pointer("/event/type").and_then(Value::as_str)
                    == Some("permission_pending")
                {
                    1_000
                } else {
                    20
                };
                timestamps(&mut value, 1_796_026_551_750 + previous, &mut created);
                FixtureFrame {
                    t_ms: previous,
                    msg: serde_json::from_value(value).unwrap(),
                }
            })
            .collect(),
    }
}

fn normalize_value(
    value: &mut Value,
    ids: &mut HashMap<String, String>,
    paths: &[(String, String)],
) {
    match value {
        Value::Object(object) => {
            for value in object.values_mut() {
                normalize_value(value, ids, paths);
            }
        }
        Value::Array(values) => {
            for value in values {
                normalize_value(value, ids, paths);
            }
        }
        Value::String(text) => {
            for (path, replacement) in paths {
                if text.contains(path) {
                    *text = text.replace(path, replacement);
                }
            }
            for part in text
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map(str::to_owned)
                .collect::<Vec<_>>()
            {
                let Some((prefix, suffix)) = part.split_once('_') else {
                    continue;
                };
                if matches!(prefix, "prj" | "thr" | "itm" | "trn" | "prq" | "tsk" | "cm")
                    && suffix.len() == 26
                    && suffix
                        .bytes()
                        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
                {
                    let index = ids.len();
                    let id = ids
                        .entry(part.clone())
                        .or_insert_with(|| format!("{prefix}_{index}"));
                    *text = text.replace(&part, id);
                }
            }
        }
        _ => {}
    }
}

fn timestamps(value: &mut Value, at: u64, created: &mut HashMap<String, u64>) {
    match value {
        Value::Object(object) => {
            let thought = object.get("kind").and_then(Value::as_str) == Some("thought");
            let started = ["item_id", "thread_id", "project_id", "request_id"]
                .iter()
                .find_map(|key| object.get(*key)?.as_str())
                .map_or(at, |id| *created.entry(id.to_owned()).or_insert(at));
            for (key, value) in object {
                if !value.is_number() {
                    timestamps(value, at, created);
                } else if key == "created_at" {
                    *value = Value::from(started);
                } else if key == "at" || key.ends_with("_at") || key.ends_with("At") {
                    *value = Value::from(at);
                } else if thought && key == "duration_ms" {
                    *value = Value::from(at - started);
                }
            }
        }
        Value::Array(values) => {
            for value in values {
                timestamps(value, at, created);
            }
        }
        _ => {}
    }
}

fn env_thread(event: &Value) -> Option<&str> {
    ["/thread/thread_id", "/permission/thread_id", "/thread_id"]
        .iter()
        .find_map(|path| event.pointer(path).and_then(Value::as_str))
}

fn grouped(fixture: &Fixture) -> BTreeMap<String, Vec<EventFrame>> {
    let mut streams = BTreeMap::<String, Vec<_>>::new();
    let mut created = HashMap::new();
    for frame in &fixture.frames {
        let ServerMessage::Event(event) = &frame.msg else {
            panic!("expected event frame")
        };
        let mut event = event.clone();
        timestamps(&mut event.event, 0, &mut created);
        let stream = event.stream.to_string();
        let events = streams
            .entry(match env_thread(&event.event) {
                Some(thread) if stream == "env" => format!("env:{thread}"),
                _ => stream,
            })
            .or_default();
        if event.stream == s1_protocol::rpc::StreamId::Env {
            event.seq = events.len() as u64 + 1;
        }
        events.push(event);
    }
    streams
}

fn validate(name: &str, fixture: &Fixture) {
    let mut env = EnvState::default();
    let mut threads = HashMap::new();
    let mut max_pending_threads = 0;
    assert!(
        fixture
            .frames
            .windows(2)
            .all(|pair| pair[0].t_ms <= pair[1].t_ms),
        "{name}: playback timestamps must be in order"
    );
    for frame in &fixture.frames {
        let ServerMessage::Event(event) = &frame.msg else {
            panic!("{name}: expected a daemon event")
        };
        if let Some(payload) = event.env_event() {
            env.apply(event.seq, payload);
        } else {
            let (id, payload) = event
                .thread_event()
                .unwrap_or_else(|| panic!("{name}: invalid event {event:?}"));
            threads
                .entry(id.clone())
                .or_insert_with(|| ThreadState::new(id))
                .apply(event.seq, payload);
        }
        if name == "inbox" {
            let pending = env
                .permissions()
                .map(|permission| &permission.thread_id)
                .chain(threads.iter().filter_map(|(id, thread)| {
                    thread
                        .items()
                        .any(|item| {
                            matches!(item.body, ItemBody::Question { .. })
                                && item.status == ItemStatus::Pending
                        })
                        .then_some(id)
                }))
                .collect::<BTreeSet<_>>();
            max_pending_threads = max_pending_threads.max(pending.len());
        }
    }
    if name == "inbox" {
        assert_eq!(
            max_pending_threads, 3,
            "inbox: expected three simultaneous pending threads"
        );
    }
    assert!(!threads.is_empty(), "{name}: fixture has no thread");
    assert_eq!(
        env.permissions().count(),
        0,
        "{name}: fixture has pending approval"
    );
    for (id, thread) in threads {
        assert!(
            thread.settled_status().is_some(),
            "{name}: {id} did not settle"
        );
        assert!(
            thread.pending_permissions().is_empty(),
            "{name}: {id} has pending approval"
        );
        assert!(
            thread
                .items()
                .all(|item| !matches!(item.body, ItemBody::Question { .. })
                    || item.status != ItemStatus::Pending),
            "{name}: {id} has a pending question"
        );
    }
}

#[tokio::test]
async fn scenarios_match_recordings() {
    validate(
        "approval",
        &Fixture::parse(fixture::named("approval").unwrap()).unwrap(),
    );
    for name in names() {
        let checked_in = fixture::named(name)
            .unwrap_or_else(|| panic!("{name}: missing fixture. Run `{RERECORD}`."));
        let checked_in = Fixture::parse(checked_in).unwrap();
        assert_matches_recording(name, &checked_in).await;
    }
}

async fn assert_matches_recording(name: &str, checked_in: &Fixture) {
    validate(name, checked_in);
    let recorded = record(name).await;
    let expected = grouped(checked_in);
    let actual = grouped(&recorded);
    assert_eq!(
        expected.keys().collect::<Vec<_>>(),
        actual.keys().collect::<Vec<_>>(),
        "{name}: thread streams drifted. Run `{RERECORD}`."
    );
    for (stream, expected) in expected {
        let actual = &actual[&stream];
        assert_eq!(
            expected.len(),
            actual.len(),
            "{name}: {stream} event count drifted. Run `{RERECORD}`."
        );
        for (expected, actual) in expected.into_iter().zip(actual) {
            assert!(
                &expected == actual,
                "{name}: {stream} event {} drifted at {}. Run `{RERECORD}`.",
                expected.seq,
                first_difference(&expected.event, &actual.event)
            );
        }
    }
}

#[tokio::test]
#[should_panic(expected = "drifted at /thread/git_status")]
async fn checked_in_fixture_cannot_drop_git_status() {
    let mut fixture = Fixture::parse(fixture::named("edit").unwrap()).unwrap();
    for frame in &mut fixture.frames {
        if let ServerMessage::Event(event) = &mut frame.msg
            && let Some(thread) = event.event.get_mut("thread").and_then(Value::as_object_mut)
        {
            thread.remove("git_status");
        }
    }
    assert_matches_recording("edit", &fixture).await;
}

#[tokio::test]
#[should_panic(expected = "drifted at /text")]
async fn checked_in_fixture_cannot_drift_from_live_agent_text() {
    let mut fixture = Fixture::parse(fixture::named("profile").unwrap()).unwrap();
    let changed = fixture
        .frames
        .iter_mut()
        .find_map(|frame| {
            let ServerMessage::Event(event) = &mut frame.msg else {
                return None;
            };
            event.event.get_mut("text")
        })
        .unwrap();
    *changed = Value::String("stale capabilities".into());
    assert_matches_recording("profile", &fixture).await;
}

#[test]
#[should_panic(expected = "parser: invalid event")]
fn checked_in_fixture_requires_a_thread_status() {
    let mut fixture = Fixture::parse(fixture::named("parser").unwrap()).unwrap();
    let mut threads = fixture.frames.iter_mut().filter_map(|frame| {
        let ServerMessage::Event(event) = &mut frame.msg else {
            return None;
        };
        event.event.get_mut("thread")?.as_object_mut()
    });
    threads.next().unwrap().remove("status");
    validate("parser", &fixture);
}

fn first_difference(expected: &Value, actual: &Value) -> String {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            for key in expected.keys().chain(actual.keys()) {
                match (expected.get(key), actual.get(key)) {
                    (Some(expected), Some(actual)) if expected != actual => {
                        return format!("/{key}{}", first_difference(expected, actual));
                    }
                    (None, _) | (_, None) => return format!("/{key}"),
                    _ => {}
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

#[tokio::test]
#[ignore = "regenerates the client fixture directory"]
async fn record_scenarios() {
    let mut fixtures = Vec::new();
    for name in names() {
        let fixture = record(name).await;
        validate(name, &fixture);
        fixtures.push((name, fixture.to_jsonl()));
    }
    let directory = fixture_directory();
    for (name, jsonl) in fixtures {
        let mut output = tempfile::NamedTempFile::new_in(&directory).unwrap();
        output.write_all(jsonl.as_bytes()).unwrap();
        output
            .persist(directory.join(format!("{name}.jsonl")))
            .unwrap();
    }
}

#[test]
fn help_catalog_matches_named_fixtures() {
    let help = fixture::named("help").expect("missing help fixture");
    let help = Fixture::parse(help).unwrap();
    let catalog = help
        .frames
        .iter()
        .find_map(|frame| {
            let ServerMessage::Event(event) = &frame.msg else {
                return None;
            };
            match event.thread_event()?.1 {
                ThreadEvent::AgentMsg { item } => match item.body {
                    ItemBody::AgentMsg { text } => Some(text),
                    _ => None,
                },
                _ => None,
            }
        })
        .unwrap();
    let commands = catalog
        .lines()
        .filter_map(|line| line.strip_prefix("- `/"))
        .map(|line| line.split_once('`').unwrap().0);
    let mut actual = commands.chain(["approval"]).collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(
        actual,
        fixture::names().collect::<Vec<_>>(),
        "Run `{RERECORD}`."
    );
}
