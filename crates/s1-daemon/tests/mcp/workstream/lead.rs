use s1_daemon::agent::launcher::{Launcher, Start};
use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::ActionCode;
use s1_protocol::message::MessagePhase;
use s1_protocol::model::{AgentKind, Capabilities, ModelInfo};
use s1_protocol::ops::{QueueAction, QueueUpdateParams};
use s1_provider::{
    AgentRegistry, AgentSpec, ApprovalRequest, BoxFuture, DriverCommand, DriverEvent, DriverHandle,
    Env, LaunchCommand, Provider, ProviderStatus, SessionConfig,
};
use tokio::sync::mpsc;

use super::*;

struct Capture {
    sessions: mpsc::UnboundedSender<Session>,
    steer: bool,
}

pub(super) struct Session {
    pub(super) instructions: String,
    pub(super) extra_roots: Vec<std::path::PathBuf>,
    pub(super) leads: bool,
    pub(super) instructions_change: bool,
    commands: mpsc::UnboundedReceiver<DriverCommand>,
    events: mpsc::UnboundedSender<DriverEvent>,
}

impl Provider for Capture {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            steer: self.steer,
            ..Capabilities::native()
        }
    }

    fn start(&self, config: SessionConfig) -> Start {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        let texts: Vec<_> = config
            .instructions
            .iter()
            .map(|i| i.text.as_str())
            .collect();
        let session = Session {
            instructions: texts.join("\n\n"),
            extra_roots: config.extra_roots,
            leads: config.leads,
            instructions_change: config.instructions_change,
            commands: command_rx,
            events: event_tx,
        };
        self.sessions.send(session).ok().unwrap();
        Box::pin(async move { Ok(DriverHandle { commands, events }) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async {
            ProviderStatus {
                authenticated: Some(true),
                models: ["small", "large"]
                    .map(|id| ModelInfo {
                        efforts: ["low", "medium", "high", "xhigh"].map(str::to_owned).into(),
                        ..ModelInfo::new(id, id)
                    })
                    .into(),
                ..ProviderStatus::installed(None)
            }
        })
    }
}

impl Session {
    pub(super) async fn prompted(&mut self) -> String {
        tokio::time::timeout(EVENT_WAIT, async {
            loop {
                if let DriverCommand::Prompt(prompt) = self.commands.recv().await.unwrap() {
                    return prompt.text;
                }
            }
        })
        .await
        .unwrap()
    }

    fn compacts(&self) {
        let done = DriverEvent::Tool {
            key: "compact".into(),
            status: ItemStatus::Completed,
            body: ItemBody::compaction(),
            urgent: true,
        };
        self.events.send(done).unwrap();
    }

    pub(super) fn asks(&self, question: &str) {
        let asked = DriverEvent::Question {
            request_key: "ask".into(),
            tool_key: None,
            questions: vec![s1_protocol::item::Question {
                id: "week".into(),
                header: "Week".into(),
                question: question.into(),
                options: Vec::new(),
                multi_select: false,
            }],
        };
        self.events.send(asked).unwrap();
    }

    pub(super) fn can_go_back(&self) {
        for event in [
            DriverEvent::Ready {
                native_id: "session".into(),
            },
            DriverEvent::TurnCursor {
                native_id: "turn".into(),
            },
        ] {
            self.events.send(event).unwrap();
        }
    }

    pub(super) fn wants_to_run(&self, command: &str) {
        let request = ApprovalRequest {
            command: Some(command.into()),
            offers_session: true,
            ..ApprovalRequest::new(command, ActionCode::Execute)
        };
        self.events.send(DriverEvent::Approval(request)).unwrap();
    }

    fn streams(&self, key: &str, text: &str) {
        let delta = DriverEvent::Text {
            key: key.into(),
            channel: DeltaChannel::Message,
            delta: text.into(),
        };
        self.events.send(delta).unwrap();
    }

    pub(super) fn says(&self, key: &str, text: &str) {
        self.streams(key, text);
        let done = DriverEvent::TextDone {
            key: key.into(),
            channel: DeltaChannel::Message,
            text: None,
        };
        self.events.send(done).unwrap();
    }

    fn phase(&self, key: &str, phase: MessagePhase) {
        let key = key.into();
        self.events.send(DriverEvent::Phase { key, phase }).unwrap();
    }

    pub(super) fn end(&self, stop: StopReason, reply: Option<&str>) {
        self.end_with(stop, reply, Usage::default());
    }

    pub(super) fn end_with(&self, stop: StopReason, reply: Option<&str>, usage: Usage) {
        for part in reply.into_iter().flat_map(|text| text.split_inclusive('_')) {
            let delta = DriverEvent::Text {
                key: "reply".into(),
                channel: DeltaChannel::Message,
                delta: part.into(),
            };
            self.events.send(delta).unwrap();
        }
        self.events
            .send(DriverEvent::TurnEnded {
                stop,
                failure: None,
                usage,
            })
            .unwrap();
    }

    pub(super) fn fails(&self, detail: &str) {
        let (stop, failure) = (StopReason::Failed, Some(detail.to_owned()));
        let ended = DriverEvent::turn_ended(stop, failure, Usage::default());
        self.events.send(ended).unwrap();
    }

    pub(super) async fn turn(&mut self) -> String {
        let text = self.prompted().await;
        self.end(StopReason::EndTurn, None);
        text
    }
}

fn capturing(steer: bool) -> (Arc<Launcher>, mpsc::UnboundedReceiver<Session>) {
    let (sessions, started) = mpsc::unbounded_channel();
    let launcher = Launcher::new(
        AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake")),
        Env::new(),
    )
    .with_provider(AgentKind::Fake, Arc::new(Capture { sessions, steer }));
    (Arc::new(launcher), started)
}

pub(super) async fn captured() -> (Harness, mpsc::UnboundedReceiver<Session>) {
    captured_with(true).await
}

pub(super) async fn captured_with(steer: bool) -> (Harness, mpsc::UnboundedReceiver<Session>) {
    let (launcher, started) = capturing(steer);
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store.clone(), launcher, "test");
    let dir = tempfile::tempdir().unwrap();
    let project = store
        .create_project(&dir.path().display().to_string(), "repo", None, now_ms())
        .unwrap();
    let endpoint = engine.start_mcp().await.unwrap();
    engine.refresh_agents().await;
    let h = Harness {
        thread: store
            .create_thread(
                NewThread {
                    project_id: project.project_id,
                    parent_thread_id: None,
                    title: "Other".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: PermissionMode::Auto,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                now_ms(),
            )
            .unwrap(),
        endpoint,
        engine,
        _dir: dir,
    };
    (h, started)
}

pub(super) struct Led {
    pub(super) h: Harness,
    pub(super) token: String,
    pub(super) lead: Session,
    started: mpsc::UnboundedReceiver<Session>,
    _home: tempfile::TempDir,
}

impl Led {
    pub(super) async fn new() -> Self {
        let (mut h, mut started) = captured().await;
        let home = with_project_home(&h);
        h.thread = create(&h, PermissionMode::Auto, "one").await.unwrap();
        say(&h, "Look after launch speed").await;
        let mut lead = started.recv().await.unwrap();
        lead.prompted().await;
        let token = token(&h);
        h.engine.gather_results_for(Duration::ZERO);
        Self {
            h,
            token,
            lead,
            started,
            _home: home,
        }
    }

    pub(super) async fn restart(&mut self) {
        self.h.engine.shutdown().await;
        let (launcher, started) = capturing(true);
        let engine = Engine::new(self.h.engine.store().clone(), launcher, "test");
        engine.refresh_agents().await;
        engine.gather_results_for(Duration::ZERO);
        engine.recover().unwrap();
        self.h.endpoint = engine.start_mcp().await.unwrap();
        self.h.engine = engine;
        self.started = started;
    }

    pub(super) async fn started(&mut self) -> Session {
        self.started.recv().await.unwrap()
    }

    pub(super) async fn next_chat(&mut self) -> Session {
        let mut chat = self.started.recv().await.unwrap();
        chat.prompted().await;
        chat
    }

    async fn delegate(&self, title: &str, after: &[&str]) -> String {
        let task = json!({ "task": title, "title": title, "role": "research", "after": after });
        let sent = call(&self.h, &self.token, "delegate_task", task).await;
        assert!(sent["childThreadId"].is_string(), "{sent}");
        sent["taskId"].as_str().unwrap().to_owned()
    }

    pub(super) async fn send_out(&mut self, title: &str) -> Session {
        self.delegate(title, &[]).await;
        self.next_chat().await
    }

    pub(super) async fn until(&self, reached: impl Fn(&Store) -> bool) {
        let mut changes = self.h.engine.notices().subscribe();
        let store = self.h.engine.store().clone();
        until_noticed(&mut changes, || reached(&store)).await;
    }

    async fn until_queued(&self, text: &str) {
        let id = self.h.thread.thread_id.clone();
        self.until(|store| {
            let queued = store.queued(&id).unwrap();
            queued.iter().any(|entry| entry.text.contains(text))
        })
        .await;
    }

    fn said(&self) -> Vec<(String, Option<MessagePhase>)> {
        said_in(self.h.engine.store(), &self.h.thread.thread_id)
    }

    pub(super) async fn until_said(&self, text: &str) {
        let thread = &self.h.thread.thread_id;
        let mut frames = self.h.engine.hub().subscribe_thread(thread);
        let store = self.h.engine.store().clone();
        until_published(&mut frames, || {
            said_in(&store, thread).iter().any(|(said, _)| said == text)
        })
        .await;
    }

    fn replies(&self) -> Vec<String> {
        self.said().into_iter().map(|(text, _)| text).collect()
    }
}

fn said_in(store: &Store, thread: &ThreadId) -> Vec<(String, Option<MessagePhase>)> {
    let items = store.timeline(thread).unwrap();
    items
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::AgentMsg { text } => Some((text, item.phase)),
            _ => None,
        })
        .collect()
}

pub(super) async fn say(h: &Harness, text: &str) {
    ask::<MessageSend>(&h.engine, &message(&h.thread.thread_id, text))
        .await
        .unwrap();
}

#[tokio::test]
async fn the_lead_hears_how_its_chats_stand_when_that_changes() {
    let mut p = Led::new().await;
    let chat = p.send_out("Measure startup").await;
    p.lead.end(StopReason::EndTurn, None);
    say(&p.h, "How is it going?").await;
    let told = p.lead.turn().await;
    assert!(told.starts_with("[s1code, not the user]\nNow: "), "{told}");
    assert!(told.contains(" The user last wrote just now.\n"), "{told}");
    assert!(
        told.contains("\nWaiting for the user: none\nThe list: none\nOther chats:\n"),
        "{told}"
    );
    assert!(told.contains("“Measure startup” thr_"), "{told}");
    assert!(told.contains(": working\n"), "{told}");
    until_run_ended(&p.h, &p.h.thread.thread_id).await;

    say(&p.h, "Thanks").await;
    let told = p.lead.turn().await;
    assert!(told.ends_with(" just now.\n\nThanks"), "{told}");
    assert!(!told.contains("Other chats:"), "{told}");
    chat.end(StopReason::Failed, None);
    let woken = p.lead.turn().await;
    assert!(woken.contains("“Measure startup” thr_"), "{woken}");
    assert!(woken.contains(": failed\n"), "{woken}");
}

#[tokio::test]
async fn a_wake_with_nothing_new_leaves_no_reply() {
    let mut p = Led::new().await;
    let first = p.send_out("Measure startup").await;
    let second = p.send_out("Read the logs").await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    first.end(StopReason::EndTurn, Some("250 ms"));
    p.lead.prompted().await;
    p.lead.end(StopReason::EndTurn, Some("NO_REPLY"));
    second.end(StopReason::EndTurn, Some("Nothing odd"));
    p.lead.prompted().await;
    p.lead.end(StopReason::EndTurn, Some("NO_LOGS are kept."));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    assert_eq!(p.replies(), ["On it.", "NO_LOGS are kept."]);

    say(&p.h, "Say NO_REPLY").await;
    p.lead.prompted().await;
    p.lead.end(StopReason::EndTurn, Some("NO_REPLY"));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    assert_eq!(p.replies().last().unwrap(), "NO_REPLY");
}

#[tokio::test]
async fn a_question_in_the_chat_can_be_the_whole_answer() {
    let mut p = Led::new().await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    say(&p.h, "Free some space").await;
    p.lead.prompted().await;
    let asks = json!({ "title": "Delete the old cache?" });
    let asked = call(&p.h, &p.token, "project_ask", asks).await;
    assert!(asked["id"].is_string(), "{asked}");
    p.lead.end(StopReason::EndTurn, Some("NO_REPLY"));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    assert_eq!(p.replies(), ["On it."]);

    say(&p.h, "And the logs?").await;
    let told = p.lead.prompted().await;
    assert!(
        told.contains(
            "Waiting for the user:\n- “Delete the old cache?” asked by you just now\nThe list: none\nOther chats: none\n"
        ),
        "{told}"
    );
    p.lead.end(StopReason::EndTurn, Some("NO_REPLY"));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    assert_eq!(p.replies().last().unwrap(), "NO_REPLY");
}

#[tokio::test]
async fn only_a_wake_that_says_something_counts_as_a_reply() {
    let mut p = Led::new().await;
    let id = p.h.thread.thread_id.clone();
    let first = p.send_out("Measure startup").await;
    let second = p.send_out("Read the logs").await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    until_run_ended(&p.h, &id).await;
    let times = |p: &Led| {
        let store = p.h.engine.store();
        let lead = store.thread(&id).unwrap();
        let runs = store.runs(&id).unwrap();
        let last = runs.last().unwrap();
        assert_eq!(lead.run_started_at, Some(last.started_at));
        (lead.replied_at, last.ended_at)
    };
    let (said, ended) = times(&p);
    assert_eq!(said, ended);

    first.end(StopReason::EndTurn, Some("250 ms"));
    p.lead.prompted().await;
    p.lead.end(StopReason::EndTurn, Some("NO_REPLY"));
    until_run_ended(&p.h, &id).await;
    assert_eq!(times(&p).0, said);

    second.end(StopReason::EndTurn, Some("Nothing odd"));
    p.lead.prompted().await;
    p.lead.end(StopReason::EndTurn, Some("Both are fine."));
    until_run_ended(&p.h, &id).await;
    let (said, ended) = times(&p);
    assert_eq!(said, ended);
}

#[tokio::test]
async fn a_queued_chat_does_not_count_as_running() {
    let mut p = Led::new().await;
    let first = p.send_out("Measure startup").await;
    let after =
        p.h.engine
            .store()
            .tasks_for_parent(&p.h.thread.thread_id)
            .unwrap()[0]
            .task_id
            .to_string();
    p.delegate("Compare the results", &[&after]).await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    let running = |p: &Led| -> Vec<bool> {
        let lead = p.h.engine.store().thread(&p.h.thread.thread_id).unwrap();
        lead.background
            .iter()
            .map(s1_protocol::task::BackgroundWork::runs_agent)
            .collect()
    };
    assert_eq!(running(&p), [true, false]);
    first.end(StopReason::EndTurn, Some("250 ms"));
    let mut next = p.started.recv().await.unwrap();
    next.prompted().await;
    assert_eq!(running(&p), [true]);
}

#[tokio::test]
async fn a_quiet_wake_sets_aside_what_it_said_on_the_way() {
    let mut p = Led::new().await;
    let first = p.send_out("Measure startup").await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    first.end(StopReason::EndTurn, Some("250 ms"));
    p.lead.prompted().await;
    p.lead.says("look", "Reading the numbers.");
    p.lead
        .says("found", "Two causes:\n- the cache\n- the fonts");
    p.lead.says("known", "Told already.");
    p.lead.phase("known", MessagePhase::Answer);
    p.lead.end(StopReason::EndTurn, Some("NO_REPLY"));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    let said = p.said();
    let said: Vec<_> = said
        .iter()
        .map(|(text, phase)| (text.lines().next().unwrap(), *phase))
        .collect();
    assert_eq!(
        said,
        [
            ("On it.", None),
            ("Reading the numbers.", Some(MessagePhase::Commentary)),
            ("Two causes:", None),
            ("Told already.", Some(MessagePhase::Answer)),
        ]
    );
}

#[tokio::test]
async fn the_phase_of_a_message_travels_with_its_first_words() {
    let p = Led::new().await;
    let id = p.h.thread.thread_id.clone();
    let mut changes = p.h.engine.hub().subscribe_thread(&id);
    let mut next = async || {
        loop {
            let event = changes.recv().await.unwrap().event;
            if matches!(event["type"].as_str(), Some("agent_msg" | "agent_delta")) {
                let item = &event["item"];
                let text = event["text"].as_str().or(item["text"].as_str()).unwrap();
                return (
                    text.to_owned(),
                    item["status"].as_str().map(str::to_owned),
                    item["phase"].as_str().map(str::to_owned),
                );
            }
        }
    };
    let whole = |text: &str, status: &str, phase: &str| {
        (text.to_owned(), Some(status.into()), Some(phase.into()))
    };
    p.lead.phase("done", MessagePhase::Answer);
    p.lead.streams("done", "It is");
    assert_eq!(next().await, whole("It is", "running", "answer"));
    p.lead.streams("done", " faster.");
    assert_eq!(next().await, (" faster.".into(), None, None));
    p.lead.phase("done", MessagePhase::Commentary);
    assert_eq!(
        next().await,
        whole("It is faster.", "running", "commentary")
    );
    p.lead.says("done", "");
    assert_eq!(
        next().await,
        whole("It is faster.", "completed", "commentary")
    );
    p.lead.phase("done", MessagePhase::Answer);
    assert_eq!(next().await, whole("It is faster.", "completed", "answer"));
}

#[tokio::test]
async fn results_that_wait_together_wake_the_lead_once() {
    let mut p = Led::new().await;
    let first = p.send_out("Measure startup").await;
    let second = p.send_out("Read the logs").await;
    first.end(StopReason::EndTurn, Some("250 ms"));
    p.until_queued("250 ms").await;
    second.end(StopReason::EndTurn, Some("Nothing odd"));
    p.until_queued("Nothing odd").await;
    let id = p.h.thread.thread_id.clone();
    assert_eq!(p.h.engine.store().queued(&id).unwrap().len(), 1);
    p.lead.end(StopReason::EndTurn, None);
    let told = p.lead.turn().await;
    assert!(
        told.contains("250 ms") && told.contains("Nothing odd"),
        "{told}"
    );
}

#[tokio::test]
async fn results_close_together_reach_the_lead_in_one_wake() {
    let mut p = Led::new().await;
    p.h.engine.gather_results_for(Duration::from_secs(3600));
    let first = p.send_out("Measure startup").await;
    let second = p.send_out("Read the logs").await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    first.end(StopReason::EndTurn, Some("250 ms"));
    let id = p.h.thread.thread_id.clone();
    let finished = |store: &Store| {
        let tasks = store.tasks_for_parent(&id).unwrap();
        tasks.iter().any(|task| task.status.is_terminal())
    };
    p.until(finished).await;
    assert!(p.h.engine.store().queued(&id).unwrap().is_empty());
    second.end(StopReason::EndTurn, Some("Nothing odd"));
    let told = p.lead.turn().await;
    assert!(
        told.contains("250 ms") && told.contains("Nothing odd"),
        "{told}"
    );
}

#[tokio::test]
async fn a_result_waits_for_the_chat_that_takes_its_place() {
    let mut p = Led::new().await;
    p.h.engine.gather_results_for(Duration::from_secs(3600));
    let first = p.send_out("Read the logs").await;
    let second = p.send_out("Measure startup").await;
    let third = p.send_out("Check the tables").await;
    p.delegate("Tidy the build output", &[]).await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    for (chat, question) in [(&first, "Which week?"), (&second, "Which laptop?")] {
        chat.asks(question);
        let told = p.lead.turn().await;
        assert!(told.contains("blocked on a question"), "{told}");
    }
    third.end(StopReason::EndTurn, Some("Nothing odd"));
    let mut last = p.started.recv().await.unwrap();
    assert!(last.prompted().await.contains("Tidy the build output"));
    last.end(StopReason::EndTurn, Some("640 MB"));
    let told = p.lead.turn().await;
    assert!(
        told.contains("Nothing odd") && told.contains("640 MB"),
        "{told}"
    );
}

#[tokio::test]
async fn a_failure_or_a_question_never_waits_for_other_results() {
    let mut p = Led::new().await;
    p.h.engine.gather_results_for(Duration::from_secs(3600));
    let first = p.send_out("Measure startup").await;
    let _second = p.send_out("Read the logs").await;
    p.lead.end(StopReason::EndTurn, None);
    first.end(StopReason::Failed, None);
    assert!(p.lead.turn().await.contains("[failed]"));
}

#[tokio::test]
async fn a_result_never_waits_for_a_chat_that_needs_the_user() {
    let mut p = Led::new().await;
    p.h.engine.gather_results_for(Duration::from_secs(3600));
    let first = p.send_out("Measure startup").await;
    let second = p.send_out("Read the logs").await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    second.asks("Which week?");
    let told = p.lead.turn().await;
    assert!(told.contains("blocked on a question"), "{told}");
    first.end(StopReason::EndTurn, Some("250 ms"));
    let told = p.lead.turn().await;
    assert!(told.contains("250 ms"), "{told}");
}

#[tokio::test]
async fn a_chat_that_needs_another_starts_with_its_result_and_without_the_lead() {
    let mut p = Led::new().await;
    let unknown = json!({ "task": "Check", "after": ["tsk_nope"] });
    let refused = call(&p.h, &p.token, "delegate_task", unknown).await;
    assert!(refused.to_string().contains("tsk_nope"), "{refused}");

    let before = p.delegate("Merge the cache", &[]).await;
    let mut cache = p.started.recv().await.unwrap();
    cache.prompted().await;
    p.delegate("Check the release", &[&before]).await;
    p.lead.end(StopReason::EndTurn, Some("Two pieces."));
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    let id = p.h.thread.thread_id.clone();
    let store = p.h.engine.store().clone();
    let waiting = store.tasks_for_parent(&id).unwrap().pop().unwrap();
    let waiting = store.thread(&waiting.child_thread_id.unwrap()).unwrap();
    assert!(waiting.awaiting_slot);
    assert_eq!(waiting.project_chat.unwrap().after.len(), 1);

    let long = format!("Start is faster.{}Tests pass.", " more".repeat(2_000));
    cache.end(StopReason::EndTurn, Some(&long));
    let mut check = p.started.recv().await.unwrap();
    let brief = check.prompted().await;
    assert!(brief.contains("Act as the research"), "{brief}");
    assert!(brief.contains("Check the release") && brief.contains("## Results it builds on"));
    assert!(brief.contains("Start is faster.") && brief.ends_with("Tests pass."));
    assert!(brief.chars().count() < 4_000);
    assert!(store.queued(&id).unwrap().is_empty());
    assert_eq!(store.runs(&id).unwrap().len(), 1);

    check.end(StopReason::EndTurn, Some("All passed."));
    let told = p.lead.turn().await;
    assert!(
        told.contains("Merge the cache") && told.contains("All passed."),
        "{told}"
    );
}

#[tokio::test]
async fn a_chat_stays_queued_when_the_one_it_needs_fails() {
    let mut p = Led::new().await;
    let before = p.delegate("Merge the cache", &[]).await;
    let mut cache = p.started.recv().await.unwrap();
    cache.prompted().await;
    p.delegate("Check the release", &[&before]).await;
    p.lead.end(StopReason::EndTurn, None);
    cache.end(StopReason::Failed, None);
    let told = p.lead.turn().await;
    assert!(told.contains("[failed]"), "{told}");
    let id = p.h.thread.thread_id.clone();
    let store = p.h.engine.store().clone();
    let waiting = store.tasks_for_parent(&id).unwrap().remove(1);
    assert_eq!(waiting.status, DelegationStatus::Queued);

    let chat = waiting.child_thread_id.unwrap();
    let (_, shown, _) = store.snapshot(&chat, 10).unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].status, ItemStatus::Pending);
    let start = QueueUpdateParams {
        item_id: store.queued(&chat).unwrap()[0].item_id.clone(),
        thread_id: chat,
        action: QueueAction::Send,
        text: None,
        target: None,
    };
    p.h.engine.update_queued(start).await.unwrap();
    let mut check = p.started.recv().await.unwrap();
    assert!(check.prompted().await.contains("Check the release"));
}

#[tokio::test]
async fn a_silent_chat_is_reported_once() {
    let mut p = Led::new().await;
    let _chat = p.send_out("Measure startup").await;
    p.lead.end(StopReason::EndTurn, None);
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    let minutes = |count: i64| now_ms() + count * 60_000;
    p.h.engine.look_after_projects(minutes(19)).await.unwrap();
    let id = p.h.thread.thread_id.clone();
    let store = p.h.engine.store().clone();
    assert_eq!(store.runs(&id).unwrap().len(), 1);
    p.h.engine.look_after_projects(minutes(21)).await.unwrap();
    let told = p.lead.turn().await;
    assert!(told.contains("No output for 2"), "{told}");
    until_run_ended(&p.h, &id).await;
    let child = store.tasks_for_parent(&id).unwrap()[0]
        .child_thread_id
        .clone();
    let chat = store.thread(&child.unwrap()).unwrap();
    assert!(chat.project_chat.unwrap().quiet);
    p.h.engine.look_after_projects(minutes(40)).await.unwrap();
    assert_eq!(store.runs(&id).unwrap().len(), 2);
}

#[tokio::test]
async fn a_long_chat_is_compacted_once_while_its_cache_is_warm() {
    let mut p = Led::new().await;
    let id = p.h.thread.thread_id.clone();
    let long = Usage {
        context_tokens: Some(120_000),
        ..Usage::default()
    };
    p.lead
        .end_with(StopReason::EndTurn, Some("Done."), long.clone());
    until_run_ended(&p.h, &id).await;
    let minutes = |count: i64| now_ms() + count * 60_000;
    for early_or_late in [3, 58] {
        p.h.engine
            .look_after_projects(minutes(early_or_late))
            .await
            .unwrap();
    }
    let store = p.h.engine.store().clone();
    assert_eq!(store.runs(&id).unwrap().len(), 1);
    p.h.engine.look_after_projects(minutes(5)).await.unwrap();
    assert_eq!(p.lead.prompted().await, "/compact");
    p.lead.compacts();
    p.lead.end_with(StopReason::EndTurn, None, long);
    until_run_ended(&p.h, &id).await;
    p.h.engine.look_after_projects(minutes(10)).await.unwrap();
    assert_eq!(store.runs(&id).unwrap().len(), 2);

    say(&p.h, "Go on").await;
    let told = p.lead.turn().await;
    assert!(told.ends_with(".\n\nGo on"), "{told}");
}

#[tokio::test]
async fn a_compacted_chat_reads_the_memory_again() {
    let mut p = Led::new().await;
    let id = p.h.thread.thread_id.clone();
    p.lead.end(StopReason::EndTurn, None);
    until_run_ended(&p.h, &id).await;
    shared::remember(&p.h, "Ship from main").await.unwrap();
    say(&p.h, "Next").await;
    let told = p.lead.prompted().await;
    assert!(told.contains("- Memory: Ship from main"), "{told}");
    p.lead.compacts();
    p.lead.end(StopReason::EndTurn, None);
    until_run_ended(&p.h, &id).await;
    say(&p.h, "And then").await;
    let mut fresh = p.started.recv().await.unwrap();
    assert!(fresh.instructions.contains("- Ship from main ("));
    let told = fresh.turn().await;
    assert!(told.ends_with(".\n\nAnd then"), "{told}");
    assert!(!told.contains("Changed since"), "{told}");
}
