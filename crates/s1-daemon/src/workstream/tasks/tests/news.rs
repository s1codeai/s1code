use std::num::NonZeroU32;
use std::time::Duration;

use s1_protocol::event::DeltaChannel;
use s1_protocol::model::{AgentKind, Capabilities};
use s1_protocol::ops::MessageSendParams;
use s1_protocol::pull_request::panel::PullRequestPanelActionResult;
use s1_protocol::pull_request::{PullRequestIdentity, ThreadPullRequestLink};
use s1_protocol::settings::Settings;
use s1_protocol::task::BackgroundKind;
use s1_protocol::workstream::task::{TaskNews, TaskNewsKind, TaskStuck, TaskTrouble};
use s1_provider::{
    AgentSpec, BackgroundTask, BoxFuture, DriverCommand, DriverEvent, DriverHandle, LaunchCommand,
    Provider, ProviderStatus, SessionConfig, StartError,
};
use tokio::sync::mpsc;

use super::*;
use crate::forge::pull_requests::{Repository, timestamp};
use crate::settings::SettingsStore;

const WAIT: Duration = Duration::from_secs(10);

struct Scripted(mpsc::UnboundedSender<Session>);

struct Session {
    commands: mpsc::UnboundedReceiver<DriverCommand>,
    events: mpsc::UnboundedSender<DriverEvent>,
}

impl Provider for Scripted {
    fn capabilities(&self) -> Capabilities {
        Capabilities::native()
    }

    fn start(&self, _config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        let session = Session {
            commands: command_rx,
            events: event_tx,
        };
        self.0.send(session).ok().unwrap();
        Box::pin(async move { Ok(DriverHandle { commands, events }) })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async {
            ProviderStatus {
                authenticated: Some(true),
                ..ProviderStatus::installed(None)
            }
        })
    }
}

impl Session {
    async fn prompted(&mut self) -> String {
        let asked = async {
            loop {
                if let DriverCommand::Prompt(prompt) = self.commands.recv().await.unwrap() {
                    return prompt.text;
                }
            }
        };
        tokio::time::timeout(WAIT, asked).await.unwrap()
    }

    fn sends(&self, event: DriverEvent) {
        self.events.send(event).unwrap();
    }

    fn runs(&self, command: &str) {
        self.sends(DriverEvent::Tool {
            key: command.into(),
            status: ItemStatus::Completed,
            body: ItemBody::ExecCommand {
                command: command.into(),
                cwd: None,
                exit_code: Some(0),
                duration_ms: None,
                output: CommandOutput::default(),
            },
            urgent: true,
        });
    }

    fn ends(&self, reply: Option<&str>) {
        if let Some(reply) = reply {
            self.sends(DriverEvent::Text {
                key: "reply".into(),
                channel: DeltaChannel::Message,
                delta: reply.into(),
            });
        }
        self.sends(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            usage: Usage::default(),
        });
    }
}

struct Desk {
    engine: Arc<Engine>,
    store: Arc<Store>,
    lead: ThreadId,
    started: mpsc::UnboundedReceiver<Session>,
    home: tempfile::TempDir,
    root: tempfile::TempDir,
}

async fn daemon(
    store: &Arc<Store>,
    goes_on: bool,
) -> (Arc<Engine>, mpsc::UnboundedReceiver<Session>) {
    let (sessions, started) = mpsc::unbounded_channel();
    let registry =
        AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake"));
    let mut settings = Settings::default();
    settings.defaults.continue_after_restart = Some(goes_on);
    let launcher = Launcher::new(registry, Env::new())
        .with_settings(Arc::new(SettingsStore::in_memory(settings)))
        .with_provider(AgentKind::Fake, Arc::new(Scripted(sessions)));
    let engine = Engine::new(store.clone(), Arc::new(launcher), "news");
    engine.refresh_agents().await;
    engine.gather_results_for(Duration::ZERO);
    (engine, started)
}

fn identity(number: u32) -> PullRequestIdentity {
    Repository::new("github.com", "s1-test/demo")
        .unwrap()
        .identity(NonZeroU32::new(number).unwrap())
}

#[derive(Debug, PartialEq)]
enum Told {
    Words(String),
    Card(Vec<TaskNews>),
}

impl Told {
    fn card(&self) -> &[TaskNews] {
        match self {
            Self::Card(news) => news,
            Self::Words(words) => panic!("the lead said {words}"),
        }
    }
}

impl Desk {
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let (engine, started) = daemon(&store, true).await;
        let place = store
            .create_project(root.path().to_str().unwrap(), "Demo", None, 1)
            .unwrap();
        let lead = store
            .create_thread(new_thread(place.project_id), 1)
            .unwrap();
        make_project(&store, &lead.thread_id);
        let desk = Self {
            engine,
            store,
            lead: lead.thread_id,
            started,
            home,
            root,
        };
        desk.opens();
        desk
    }

    fn opens(&self) {
        self.engine.set_paths(crate::engine::DaemonPaths {
            home: self.home.path().to_path_buf(),
            ..Default::default()
        });
        crate::mcp::wake::spawn(self.engine.clone());
    }

    async fn restarts(&mut self, goes_on: bool) {
        self.engine.shutdown().await;
        (self.engine, self.started) = daemon(&self.store, goes_on).await;
        self.engine.recover_store().unwrap();
        self.opens();
        self.engine.resume_recovered_work().unwrap();
    }

    async fn sees(&self, reached: impl Fn(&Self) -> bool) {
        let mut events = self.engine.hub().subscribe_thread(&self.lead);
        let wait = async {
            while !reached(self) {
                events.recv().await.unwrap();
            }
        };
        tokio::time::timeout(WAIT, wait).await.unwrap();
    }

    async fn session(&mut self) -> Session {
        tokio::time::timeout(WAIT, self.started.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn until(&self, reached: impl Fn(&Store) -> bool) {
        let mut changes = self.engine.notices().subscribe();
        let wait = async {
            loop {
                changes.borrow_and_update();
                if reached(&self.store) {
                    return;
                }
                changes.changed().await.unwrap();
            }
        };
        tokio::time::timeout(WAIT, wait).await.unwrap();
    }

    async fn settles(&self) {
        let lead = self.lead.clone();
        self.until(|store| store.open_turn(&lead).unwrap().is_none())
            .await;
        turn_ended(&self.engine, &self.lead, StopReason::EndTurn)
            .await
            .unwrap();
        advance(&self.engine, &self.lead).await.unwrap();
    }

    async fn hand_in(&self, chat: &ThreadId, args: Value) {
        let registry = &self.engine.mcp().registry;
        let (scope, _) = registry.issue(chat, "fake", false, Default::default());
        tools::call(
            &tools::Context::new(&self.engine, &scope),
            ToolName::ProjectReport,
            args.as_object().unwrap().clone(),
        )
        .await
        .unwrap();
    }

    fn chat_of(&self, task: &ProjectTaskId, review: bool) -> ThreadId {
        let runs = self.store.task_runs(task).unwrap();
        let run = runs.iter().rev().find(|run| run.review == review);
        run.unwrap().thread_id.clone()
    }

    fn put(&self, title: &str, body: &str) -> ProjectTaskId {
        let mut row = fresh(ProjectTaskId::new(), title.into(), 1, 1);
        row.body = body.into();
        row.area = vec![title.into()];
        let id = row.id.clone();
        self.store
            .save_tasks(&self.lead, &[(row, Vec::new())], 1)
            .unwrap();
        id
    }

    async fn works_on(&mut self, task: &ProjectTaskId, proof: &str) {
        changed(&self.engine, &self.lead).unwrap();
        let mut worker = self.session().await;
        worker.prompted().await;
        let met = json!([
            { "n": 1, "met": true, "proof": "ran it" }, { "n": 2, "met": true, "proof": proof }
        ]);
        let done = json!({ "outcome": "done", "summary": "The page turns.", "checks": met });
        self.hand_in(&self.chat_of(task, false), done).await;
        worker.ends(None);
    }

    async fn passes(&mut self, task: &ProjectTaskId) {
        let mut reviewer = self.session().await;
        reviewer.prompted().await;
        let met = json!([{ "n": 1, "met": true, "proof": "ran it too" }]);
        let done = json!({ "outcome": "done", "checks": met });
        self.hand_in(&self.chat_of(task, true), done).await;
        reviewer.ends(None);
        let (lead, task) = (self.lead.clone(), task.clone());
        self.until(|store| {
            let row = store.task_row(&lead, &task).unwrap().unwrap();
            row.stage == TaskStage::Ready
        })
        .await;
    }

    fn pull(&self, task: &ProjectTaskId, number: u32, state: &str, checks: &str) {
        let chat = self.chat_of(task, false);
        let identity = identity(number);
        self.engine
            .repair_failed_checks(&chat, identity.clone())
            .unwrap();
        let changed = self.store.update_pull_requests(&chat, |thread| {
            let link = thread.pull_requests.iter_mut();
            let link = link.into_iter().find(|link| link.identity == identity);
            link.unwrap().snapshot = serde_json::from_value(json!({
                "state": state, "title": "PR", "head_branch": "topic", "base_branch": "main",
                "is_draft": false, "synced_at": "now", "checks_state": checks,
                "merged_at": (state == "merged").then(|| timestamp(now_ms()))
            }))
            .unwrap();
        });
        let (_, thread) = changed.unwrap();
        self.engine.pull_requests_changed(&thread.unwrap());
    }

    fn link(&self, task: &ProjectTaskId, change: impl Fn(&mut ThreadPullRequestLink)) {
        let chat = self.chat_of(task, false);
        let changed = self.store.update_pull_requests(&chat, |thread| {
            thread.pull_requests.iter_mut().for_each(change);
        });
        if let Some(thread) = changed.unwrap().1 {
            self.engine.pull_requests_changed(&thread);
        }
    }

    fn told(&self) -> Vec<Told> {
        let items = self.store.timeline(&self.lead).unwrap();
        items
            .into_iter()
            .filter_map(|item| match item.body {
                ItemBody::AgentMsg { text } => Some(Told::Words(text)),
                ItemBody::TaskNews { news } => Some(Told::Card(news)),
                _ => None,
            })
            .collect()
    }

    fn turns(&self) -> usize {
        self.store.runs(&self.lead).unwrap().len()
    }

    async fn says(&self, text: &str) {
        let message = MessageSendParams {
            follow_up: None,
            thread_id: self.lead.clone(),
            client_msg_id: ClientMsgId::new(),
            text: text.into(),
            title_seed: None,
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        };
        self.engine.accept_message(message).await.unwrap();
    }

    async fn ready(&mut self, title: &str, number: u32) -> ProjectTaskId {
        let task = self.put(title, TWO);
        self.works_on(&task, "look at it").await;
        self.pull(&task, number, "open", "pending");
        self.passes(&task).await;
        task
    }

    async fn heard(&mut self, title: &str, number: u32) -> (ProjectTaskId, Session) {
        let task = self.ready(title, number).await;
        self.pull(&task, number, "open", "passing");
        let mut lead = self.session().await;
        lead.prompted().await;
        lead.ends(Some("Ready to merge."));
        self.settles().await;
        assert_eq!(self.told().len(), 1);
        (task, lead)
    }

    fn lead_merges(&self, number: u32) {
        let merged = PullRequestPanelActionResult {
            state: PullRequestState::Merged,
            is_draft: false,
        };
        let key = identity(number).key;
        self.engine
            .publish_pull_request_action(&key, merged, Some(&self.lead));
    }
}

const TWO: &str = "- [ ] every page turns\n- [ ] @you it feels calm";
const PULL: &str = "https://github.com/s1-test/demo/pull/5";

#[tokio::test]
async fn the_user_hears_once_what_waits_for_them_also_when_the_model_stays_silent() {
    for reply in ["NO_REPLY", "The book turns its pages. Merge it?"] {
        let mut desk = Desk::new().await;
        let picture = desk.root.path().join("turned page.png");
        std::fs::write(&picture, "png").unwrap();
        let picture = picture.to_string_lossy().into_owned();
        let shown = s1_protocol::asset::embedded(&picture);
        let task = desk.put("Turn the page", TWO);
        desk.works_on(&task, "turned page.png, look at the left")
            .await;
        desk.pull(&task, 5, "open", "pending");
        desk.passes(&task).await;
        advance(&desk.engine, &desk.lead).await.unwrap();
        assert_eq!((desk.turns(), desk.told()), (0, Vec::new()));

        desk.pull(&task, 5, "open", "passing");
        let mut lead = desk.session().await;
        let asked = lead.prompted().await;
        for part in [
            "waits for the user to merge",
            PULL,
            "it feels calm",
            &shown,
            "never `NO_REPLY`",
        ] {
            assert!(asked.contains(part), "{part} in {asked}");
        }
        lead.ends(Some(reply));
        desk.settles().await;
        let told = desk.told();
        assert_eq!(told.len(), 1, "{told:?}");
        match &told[0] {
            Told::Words(words) => {
                assert!(
                    words.starts_with(reply) && words.contains(&shown),
                    "{words}"
                );
            }
            Told::Card(news) => {
                assert_eq!((news.len(), news[0].kind), (1, TaskNewsKind::Yours));
                assert_eq!(news[0].task_id, task);
                assert_eq!(news[0].yours[0].text, "it feels calm");
                assert_eq!(news[0].files, [picture]);
                assert_eq!(news[0].pull_requests, [PULL]);
            }
        }
        assert_eq!(matches!(told[0], Told::Card(_)), reply == "NO_REPLY");

        desk.pull(&task, 5, "open", "pending");
        desk.pull(&task, 5, "open", "passing");
        desk.settles().await;
        desk.restarts(true).await;
        desk.settles().await;
        assert_eq!((desk.told(), desk.turns()), (told, 1));
    }
}

#[tokio::test]
async fn a_picture_is_added_only_to_a_message_that_does_not_show_it() {
    for (mark, added) in [("!", false), ("", true)] {
        let mut desk = Desk::new().await;
        let picture = desk.root.path().join("page.png");
        std::fs::write(&picture, "png").unwrap();
        let picture = picture.to_string_lossy().into_owned();
        let task = desk.put("Turn the page", TWO);
        desk.works_on(&task, "page.png").await;
        desk.pull(&task, 5, "open", "pending");
        desk.passes(&task).await;
        desk.pull(&task, 5, "open", "passing");
        let mut lead = desk.session().await;
        lead.prompted().await;
        let reply = format!("Review {mark}[page]({picture}) then merge.");
        lead.ends(Some(&reply));
        desk.settles().await;
        let shown = s1_protocol::asset::embedded(&picture);
        let whole = if added {
            format!("{reply}\n\n{shown}")
        } else {
            reply
        };
        assert_eq!(desk.told(), [Told::Words(whole)]);
    }
}

#[tokio::test]
async fn nothing_is_said_before_the_checks_of_a_pull_request_are_known() {
    let mut desk = Desk::new().await;
    let task = desk.put("Turn the page", TWO);
    desk.works_on(&task, "look at it").await;
    let chat = desk.chat_of(&task, false);
    desk.engine
        .repair_failed_checks(&chat, identity(5))
        .unwrap();
    desk.passes(&task).await;
    let quiet = async |desk: &Desk, when: &str| {
        advance(&desk.engine, &desk.lead).await.unwrap();
        let list = list(&desk.store, &desk.lead).unwrap();
        assert!(list.tasks[0].waits_for_checks, "{when}");
        assert_eq!((desk.turns(), desk.told()), (0, Vec::new()), "{when}");
    };
    quiet(&desk, "before the first read").await;
    desk.pull(&task, 5, "open", "pending");
    desk.link(&task, |link| {
        link.snapshot.as_mut().unwrap().checks_state = None;
        link.watch.as_mut().unwrap().checks_pending = Some(true);
    });
    quiet(&desk, "before the checks are registered").await;
    desk.pull(&task, 5, "open", "pending");
    quiet(&desk, "while they run").await;
    desk.pull(&task, 5, "open", "passing");
    let mut lead = desk.session().await;
    lead.prompted().await;
    lead.ends(Some("NO_REPLY"));
    desk.settles().await;
    let told = desk.told();
    assert_eq!((told.len(), desk.turns()), (1, 1), "{told:?}");
    assert_eq!(told[0].card()[0].pull_requests, [PULL]);
}

#[tokio::test]
async fn a_pull_request_nobody_can_read_does_not_keep_its_task_quiet() {
    for (failing, kind) in [(false, TaskNewsKind::Yours), (true, TaskNewsKind::Stuck)] {
        let mut desk = Desk::new().await;
        let task = desk.put("Turn the page", TWO);
        desk.works_on(&task, "look at it").await;
        let chat = desk.chat_of(&task, false);
        desk.engine
            .repair_failed_checks(&chat, identity(5))
            .unwrap();
        if failing {
            desk.pull(&task, 5, "open", "failing");
        }
        desk.passes(&task).await;
        advance(&desk.engine, &desk.lead).await.unwrap();
        assert_eq!(desk.turns(), 0);
        desk.link(&task, |link| link.ended_watch = link.watch.take());
        let mut lead = desk.session().await;
        lead.prompted().await;
        lead.ends(None);
        desk.settles().await;
        let told = desk.told();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].card()[0].kind, kind);
    }
}

#[tokio::test]
async fn stuck_work_is_told_with_its_reason_also_when_checks_stay_red() {
    let mut desk = Desk::new().await;
    let task = desk.ready("Turn the page", 5).await;
    desk.pull(&task, 5, "open", "failing");
    let chat = desk.chat_of(&task, false);
    let given_up = desk.store.update_pull_requests(&chat, |thread| {
        let link = &mut thread.pull_requests[0];
        let mut watch = link.watch.take().unwrap();
        watch.repairs = Some(crate::workstream::checks::REPAIRS);
        watch.failed_checks = vec!["linux".into()];
        link.ended_watch = Some(watch);
    });
    desk.engine
        .pull_requests_changed(&given_up.unwrap().1.unwrap());
    let mut lead = desk.session().await;
    let asked = lead.prompted().await;
    assert!(
        asked.contains("is stuck (needs):") && asked.contains("linux"),
        "{asked}"
    );
    lead.ends(Some("NO_REPLY"));
    desk.settles().await;
    let told = desk.told();
    assert_eq!(told.len(), 1, "{told:?}");
    let news = &told[0].card()[0];
    let why = news.stuck.as_ref().unwrap().text.as_deref().unwrap();
    assert_eq!(news.kind, TaskNewsKind::Stuck);
    assert!(why.contains(PULL) && why.contains("linux"), "{why}");
}

#[tokio::test]
async fn a_merge_on_github_is_told_once_and_wakes_nobody() {
    let mut desk = Desk::new().await;
    let (task, _lead) = desk.heard("Turn the page", 5).await;
    desk.pull(&task, 5, "merged", "passing");
    desk.settles().await;
    desk.settles().await;
    let told = desk.told();
    assert_eq!((told.len(), desk.turns()), (2, 1), "{told:?}");
    let news = &told[1].card()[0];
    assert_eq!(news.kind, TaskNewsKind::Merged);
    assert_eq!(news.summary.as_deref(), Some("The page turns."));
    assert_eq!(news.pull_requests, [PULL]);
}

#[tokio::test]
async fn merges_that_come_together_share_one_message_and_a_restart_neither_loses_nor_repeats_it() {
    let mut desk = Desk::new().await;
    let (first, mut lead) = desk.heard("Turn the page", 5).await;
    let second = desk.ready("Ring the bell", 6).await;
    desk.pull(&second, 6, "open", "passing");
    lead.prompted().await;
    lead.ends(Some("The bell is ready too."));
    desk.settles().await;
    desk.engine.gather_results_for(Duration::from_secs(3600));
    desk.pull(&first, 5, "merged", "passing");
    desk.pull(&second, 6, "merged", "passing");
    desk.settles().await;
    assert_eq!(desk.told().len(), 2);

    for _ in 0..2 {
        desk.restarts(true).await;
        desk.settles().await;
        let told = desk.told();
        assert_eq!(told.len(), 3, "{told:?}");
        let titles: Vec<&str> = told[2].card().iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Turn the page", "Ring the bell"]);
    }
    assert_eq!(desk.turns(), 2);
}

#[tokio::test]
async fn what_the_lead_merged_and_answered_is_not_told_again() {
    for answer in [Some("Merged."), None] {
        let mut desk = Desk::new().await;
        let (task, mut lead) = desk.heard("Turn the page", 5).await;
        desk.says("Merge it").await;
        lead.prompted().await;
        desk.lead_merges(5);
        advance(&desk.engine, &desk.lead).await.unwrap();
        assert_eq!(desk.told().len(), 1);
        lead.ends(answer);
        desk.settles().await;
        desk.pull(&task, 5, "merged", "passing");
        desk.restarts(true).await;
        desk.settles().await;
        let told = desk.told();
        assert_eq!(told.len(), 2, "{told:?}");
        match answer {
            Some(answer) => assert_eq!(told[1], Told::Words(answer.into())),
            None => assert_eq!(told[1].card()[0].kind, TaskNewsKind::Merged),
        }
    }
}

#[tokio::test]
async fn a_merge_from_the_leads_shell_is_recognized_when_it_is_noticed_later() {
    let mut desk = Desk::new().await;
    let (task, mut lead) = desk.heard("Turn the page", 5).await;
    desk.says("Merge it").await;
    lead.prompted().await;
    lead.runs("gh pr merge 5 -R s1-test/demo --squash");
    lead.ends(Some("Merged."));
    desk.settles().await;
    desk.pull(&task, 5, "merged", "passing");
    desk.settles().await;
    assert_eq!(desk.told()[1..], [Told::Words("Merged.".into())]);
    let row = desk.store.task_row(&desk.lead, &task).unwrap().unwrap();
    assert_eq!(
        (row.stage, row.passed),
        (TaskStage::Done, Some(Passed::Said))
    );
}

#[tokio::test]
async fn news_the_lead_was_reading_when_the_daemon_stopped_still_reaches_the_user_once() {
    for (helper, goes_on) in [(false, true), (true, true), (true, false)] {
        let mut desk = Desk::new().await;
        let task = desk.ready("Turn the page", 5).await;
        desk.pull(&task, 5, "open", "passing");
        let mut lead = desk.session().await;
        lead.prompted().await;
        lead.sends(DriverEvent::Ready {
            native_id: "lead".into(),
        });
        if helper {
            lead.sends(DriverEvent::BackgroundTasks(vec![BackgroundTask {
                task_id: "helper".into(),
                tool_key: None,
                kind: BackgroundKind::Subagent,
                description: Some("Look".into()),
                command: None,
                auto_awaited: false,
                scheduled_at: None,
            }]));
        }
        lead.runs("git status");
        desk.sees(|desk| {
            let items = desk.store.timeline(&desk.lead).unwrap();
            let ran = |item: &Item| matches!(item.body, ItemBody::ExecCommand { .. });
            items.iter().any(ran)
        })
        .await;
        assert!(desk.store.agent_session(&desk.lead).unwrap().is_some());
        assert_eq!(desk.told(), []);
        desk.restarts(goes_on).await;
        if helper && goes_on {
            let mut lead = desk.session().await;
            lead.prompted().await;
            assert_eq!(desk.told(), []);
            lead.ends(None);
        }
        desk.sees(|desk| !desk.told().is_empty()).await;
        for _ in 0..2 {
            let told = desk.told();
            assert_eq!(told.len(), 1, "{told:?}");
            assert_eq!(told[0].card()[0].task_id, task);
            desk.restarts(goes_on).await;
            desk.settles().await;
        }
        assert_eq!(desk.told().len(), 1);
    }
}

impl Desk {
    fn sets(&self, task: &ProjectTaskId, change: impl FnOnce(&mut TaskRow)) {
        let mut row = self.store.task_row(&self.lead, task).unwrap().unwrap();
        change(&mut row);
        self.store
            .save_tasks(&self.lead, &[(row, Vec::new())], now_ms())
            .unwrap();
    }

    fn passed(&self, task: &ProjectTaskId) {
        self.sets(task, |row| {
            row.stage = TaskStage::Ready;
            row.stuck = None;
            row.passed = Some(Passed::Untold);
        });
    }

    fn waiting(&self) -> String {
        let queued = self.store.queued(&self.lead).unwrap();
        let texts: Vec<String> = queued.into_iter().map(|entry| entry.text).collect();
        texts.join("\n")
    }
}

const SLOW: &str = "The settings page is slow.";

#[tokio::test]
async fn a_note_the_lead_never_read_comes_with_the_next_result() {
    let mut desk = Desk::new().await;
    desk.says("Wait a moment").await;
    let mut lead = desk.session().await;
    lead.prompted().await;
    let first = desk.put("Turn the page", TWO);
    let second = desk.put("Ring the bell", TWO);
    desk.sets(&first, |row| row.note_found(SLOW, now_ms()));
    desk.passed(&first);
    tell::news(&desk.engine, &desk.lead).await.unwrap();
    assert!(desk.waiting().contains(SLOW));

    desk.sets(&first, |row| {
        row.stage = TaskStage::Work;
        row.passed = None;
    });
    desk.passed(&second);
    tell::news(&desk.engine, &desk.lead).await.unwrap();
    assert!(!desk.waiting().contains(SLOW));

    desk.passed(&first);
    tell::news(&desk.engine, &desk.lead).await.unwrap();
    lead.ends(Some("Yes?"));
    let told = lead.prompted().await;
    assert_eq!(told.matches(SLOW).count(), 1, "{told}");
}

#[tokio::test]
async fn a_note_of_stuck_work_is_kept_when_other_work_is_done_in_the_same_news() {
    let mut desk = Desk::new().await;
    let first = desk.put("Turn the page", TWO);
    let second = desk.put("Ring the bell", TWO);
    desk.sets(&first, |row| {
        row.note_found(SLOW, now_ms());
        row.stage = TaskStage::Review;
        row.stuck = Some(TaskStuck {
            trouble: TaskTrouble::Needs,
            text: Some("a phone".into()),
        });
        row.passed = Some(Passed::Untold);
    });
    desk.passed(&second);
    tell::news(&desk.engine, &desk.lead).await.unwrap();
    let mut lead = desk.session().await;
    let told = lead.prompted().await;
    assert!(
        told.contains("a phone") && told.contains("Ring the bell") && !told.contains(SLOW),
        "{told}"
    );
    lead.ends(Some("One is stuck, one is ready."));
    desk.settles().await;
    assert_eq!(desk.told().len(), 1);
    for expected in [1, 0] {
        desk.passed(&first);
        tell::news(&desk.engine, &desk.lead).await.unwrap();
        let told = lead.prompted().await;
        assert_eq!(told.matches(SLOW).count(), expected, "{told}");
        lead.ends(Some("Ready."));
        desk.settles().await;
    }
}

#[tokio::test]
async fn a_project_without_checks_is_not_kept_waiting() {
    let mut desk = Desk::new().await;
    let task = desk.ready("Turn the page", 5).await;
    desk.link(&task, |link| {
        link.snapshot.as_mut().unwrap().checks_state = None;
        link.watch.as_mut().unwrap().checks_pending = Some(false);
    });
    let mut lead = desk.session().await;
    lead.prompted().await;
    lead.ends(None);
    desk.settles().await;
    assert_eq!(desk.told().len(), 1);
}
