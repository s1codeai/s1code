use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_client_core::branch_picker::local_checkout_drift;
use s1_client_core::net::DaemonClient;
use s1_daemon::agent::launcher::{Launcher, Start};
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::ErrorCode;
use s1_protocol::event::{DeltaChannel, StopReason, ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::{ItemBody, SystemCode};
use s1_protocol::model::{AgentKind, CreationSource, GitStatus, ThreadSummary};
use s1_protocol::ops::{
    MessageDispatch, MessageDispatchParams, MessageSend, MessageSendParams, ProjectCreate,
    ProjectCreateParams, RunCancel, ThreadCreate, ThreadCreateParams, ThreadDelete, ThreadFork,
    ThreadRef, ThreadSubscribe, ThreadSubscribeParams, ThreadSubscription, ThreadUpdate,
    ThreadUpdateParams,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::rpc::EventFrame;
use s1_protocol::workbench::ThreadForkParams;
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverCommand, DriverEvent, DriverHandle, Env,
    LaunchCommand, Provider, ProviderStatus, SessionConfig,
};
use s1_transport::Connection;
use tokio::sync::{RwLock, mpsc};

struct Driver {
    commands: mpsc::UnboundedReceiver<DriverCommand>,
    events: mpsc::UnboundedSender<DriverEvent>,
}

impl Driver {
    async fn next(&mut self) -> DriverCommand {
        tokio::time::timeout(Duration::from_secs(10), self.commands.recv())
            .await
            .expect("timed out waiting for a driver command")
            .expect("driver closed")
    }

    async fn prompt(&mut self) -> String {
        loop {
            if let DriverCommand::Prompt(prompt) = self.next().await {
                return prompt.text;
            }
        }
    }

    fn reply(&self, text: &str) {
        let send = |event| self.events.send(event).unwrap();
        send(DriverEvent::Text {
            key: "reply".into(),
            channel: DeltaChannel::Message,
            delta: text.into(),
        });
        send(DriverEvent::TextDone {
            key: "reply".into(),
            channel: DeltaChannel::Message,
            text: Some(text.into()),
        });
        send(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            usage: Usage::default(),
        });
    }
}

fn message(thread_id: &ThreadId, text: &str) -> MessageSendParams {
    MessageSendParams {
        follow_up: None,
        title_seed: Some(text.into()),
        thread_id: thread_id.clone(),
        client_msg_id: ClientMsgId::new(),
        text: text.into(),
        fresh_context: false,
        context: None,
        attachments: Vec::new(),
    }
}

struct ManualProvider {
    drivers: Mutex<mpsc::UnboundedSender<Driver>>,
    starts: Arc<RwLock<()>>,
}

impl Provider for ManualProvider {
    fn capabilities(&self) -> s1_protocol::model::Capabilities {
        s1_protocol::model::Capabilities::native()
    }

    fn start(&self, _config: SessionConfig) -> Start {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        let _ = self.drivers.lock().unwrap().send(Driver {
            commands: command_rx,
            events: event_tx,
        });
        let starts = self.starts.clone();
        Box::pin(async move {
            drop(starts.read_owned().await);
            Ok(DriverHandle { commands, events })
        })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async { ProviderStatus::default() })
    }
}

struct Harness {
    engine: Arc<Engine>,
    store: Arc<Store>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    drivers: mpsc::UnboundedReceiver<Driver>,
    starts: Arc<RwLock<()>>,
    parent: ThreadSummary,
    _dir: tempfile::TempDir,
}

async fn harness() -> Harness {
    let (driver_tx, drivers) = mpsc::unbounded_channel();
    let starts = Arc::new(RwLock::new(()));
    let launcher = Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("man", "Manual", AgentKind::Fake, "man")),
            Env::new(),
        )
        .with_provider(
            AgentKind::Fake,
            Arc::new(ManualProvider {
                drivers: Mutex::new(driver_tx),
                starts: starts.clone(),
            }),
        ),
    );
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store.clone(), launcher, "test");
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("side-chat").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: dir.path().display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let parent = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id,
            agent_id: "man".into(),
            title: Some("main".into()),
            permission_mode: Some(PermissionMode::AutoAcceptEdits),
            model_id: Some("model-x".into()),
            effort: Some("high".into()),
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap();
    Harness {
        engine,
        store,
        client,
        events,
        drivers,
        starts,
        parent,
        _dir: dir,
    }
}

impl Harness {
    async fn subscribe(&self, thread_id: &ThreadId) {
        self.client
            .request::<ThreadSubscribe>(&ThreadSubscribeParams {
                thread_id: thread_id.clone(),
                after_seq: None,
            })
            .await
            .unwrap();
    }

    async fn send(&self, thread_id: &ThreadId, text: &str) {
        self.client
            .request::<MessageSend>(&message(thread_id, text))
            .await
            .unwrap();
    }

    async fn driver(&mut self) -> Driver {
        tokio::time::timeout(Duration::from_secs(10), self.drivers.recv())
            .await
            .expect("timed out waiting for a driver")
            .expect("provider dropped")
    }

    async fn turn_ended(&mut self, thread_id: &ThreadId) {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let frame = self.events.recv().await.expect("stream closed");
                if let Some((id, ThreadEvent::TurnEnded { .. })) = frame.thread_event()
                    && id == *thread_id
                {
                    return;
                }
            }
        })
        .await
        .expect("timed out waiting for the turn to end");
    }

    async fn fork(&self, parent: &ThreadId) -> Result<ThreadSummary, s1_protocol::RpcError> {
        self.client
            .request::<ThreadFork>(&ThreadForkParams {
                parent_thread_id: parent.clone(),
                title: None,
            })
            .await
    }

    async fn archive(&self, thread_id: &ThreadId, archived: bool) {
        self.client
            .request::<ThreadUpdate>(&ThreadUpdateParams {
                archived: Some(archived),
                ..ThreadUpdateParams::new(thread_id.clone())
            })
            .await
            .unwrap();
    }

    async fn answered_parent(&mut self) -> ThreadId {
        let parent = self.parent.thread_id.clone();
        self.subscribe(&parent).await;
        self.send(&parent, "Refactor the parser module").await;
        let mut driver = self.driver().await;
        assert_eq!(driver.prompt().await, "Refactor the parser module");
        driver.reply("I split parse_line into two helpers.");
        self.turn_ended(&parent).await;
        parent
    }
}

#[tokio::test]
async fn fork_needs_a_user_message_and_inherits_the_parent() {
    let mut h = harness().await;
    let empty = h.fork(&h.parent.thread_id).await.unwrap_err();
    assert_eq!(empty.code, ErrorCode::InvalidParams);
    assert_eq!(empty.params["reason"], "no_user_message");

    let parent_id = h.answered_parent().await;
    h.store
        .set_worktree(&parent_id, "/tmp/s1-side-chat-wt", Some("feat/side"))
        .unwrap();
    let side = h.fork(&parent_id).await.unwrap();
    assert_eq!(side.parent_thread_id.as_ref(), Some(&parent_id));
    assert_eq!(side.creation_source, CreationSource::SideChat);
    assert_eq!(side.project_id, h.parent.project_id);
    assert_eq!(side.agent_id, "man");
    assert_eq!(side.model_id.as_deref(), Some("model-x"));
    assert_eq!(side.effort.as_deref(), Some("high"));
    assert_eq!(side.permission_mode, PermissionMode::AutoAcceptEdits);
    assert_eq!(side.interaction_mode, h.parent.interaction_mode);
    assert_eq!(side.worktree_path.as_deref(), Some("/tmp/s1-side-chat-wt"));
    assert_eq!(side.branch.as_deref(), Some("feat/side"));

    let nested = h.fork(&side.thread_id).await.unwrap_err();
    assert_eq!(nested.code, ErrorCode::InvalidParams);
    assert_eq!(nested.params["reason"], "side_chat_parent");
}

#[tokio::test]
async fn a_new_side_chat_does_not_report_the_branch_its_parent_started_on() {
    let mut h = harness().await;
    let parent_id = h.answered_parent().await;
    h.store.set_branch(&parent_id, Some("main")).unwrap();
    let mut side = h.fork(&parent_id).await.unwrap();
    assert_eq!(side.branch.as_deref(), Some("main"));
    side.git_status = Some(GitStatus {
        branch: Some("feature".into()),
        ..Default::default()
    });
    assert_eq!(local_checkout_drift(&side), None);
}

#[tokio::test]
async fn first_side_chat_prompt_carries_the_preamble_but_the_transcript_does_not() {
    let mut h = harness().await;
    let parent_id = h.answered_parent().await;
    let side = h.fork(&parent_id).await.unwrap();
    h.subscribe(&side.thread_id).await;
    h.send(&side.thread_id, "Why two helpers?").await;
    let mut driver = h.driver().await;
    let prompt = driver.prompt().await;
    assert!(prompt.starts_with("You are in a side chat beside the main thread. The main thread may still be running in the same worktree. Answer the user's questions; do not continue or redo the main thread's task."), "{prompt}");
    assert!(prompt.contains("do not continue"));
    assert!(prompt.contains("User: Refactor the parser module"));
    assert!(prompt.contains("Assistant: I split parse_line into two helpers."));
    assert!(prompt.ends_with("Side chat question:\n\nWhy two helpers?"));
    driver.reply("To keep trimming separate.");
    h.turn_ended(&side.thread_id).await;

    assert_eq!(
        h.store.thread(&side.thread_id).unwrap().title,
        "Why two helpers?"
    );
    assert_eq!(h.store.thread(&parent_id).unwrap().title, "main");
    let items = h.store.timeline(&side.thread_id).unwrap();
    let users: Vec<&str> = items
        .iter()
        .filter_map(|item| match &item.body {
            ItemBody::UserMsg { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(users, vec!["Why two helpers?"]);
    let markers = items
        .iter()
        .filter(|item| {
            matches!(
                item.body,
                ItemBody::System {
                    code: SystemCode::SideChatContext,
                    ..
                }
            )
        })
        .count();
    assert_eq!(markers, 1);

    h.send(&side.thread_id, "And the tests?").await;
    assert_eq!(driver.prompt().await, "And the tests?");
}

#[tokio::test]
async fn a_message_stopped_while_its_agent_starts_still_reaches_it() {
    let mut h = harness().await;
    let parent = h.answered_parent().await;
    let side = h.fork(&parent).await.unwrap().thread_id;
    let held = h.starts.clone().write_owned().await;
    h.send(&side, "Why two helpers?").await;
    let mut driver = h.driver().await;
    h.client
        .request::<RunCancel>(&ThreadRef {
            thread_id: side.clone(),
        })
        .await
        .unwrap();
    drop(held);
    let prompt = driver.prompt().await;
    assert!(
        prompt.contains("User: Refactor the parser module"),
        "{prompt}"
    );
    assert!(
        prompt.ends_with("Side chat question:\n\nWhy two helpers?"),
        "{prompt}"
    );
    assert_eq!(driver.next().await, DriverCommand::Interrupt);
}

#[tokio::test]
async fn a_refused_side_chat_message_leaves_the_context_to_the_next_one() {
    let mut h = harness().await;
    let parent = h.answered_parent().await;
    let side = h.fork(&parent).await.unwrap().thread_id;
    h.subscribe(&side).await;
    let held = h.starts.clone().write_owned().await;
    h.client
        .request::<MessageDispatch>(&MessageDispatchParams {
            transition: None,
            configuration: 0,
            message: message(&side, "Why two helpers?"),
        })
        .await
        .unwrap();
    let mut driver = h.driver().await;
    let patch = ThreadUpdateParams {
        permission_mode: Some(PermissionMode::FullAccess),
        ..ThreadUpdateParams::new(side.clone())
    };
    h.store
        .update_thread(&patch, Some("another device"), 1)
        .unwrap();
    drop(held);
    h.turn_ended(&side).await;
    h.send(&side, "Why not three?").await;
    let prompt = driver.prompt().await;
    assert!(
        prompt.contains("User: Refactor the parser module"),
        "{prompt}"
    );
    assert!(
        prompt.ends_with("Side chat question:\n\nWhy not three?"),
        "{prompt}"
    );
}

#[derive(serde::Deserialize)]
struct SideChatRecording {
    agent: String,
    parent_prompt: String,
    parent_reply: String,
    side_prompt: String,
    side_reply: String,
    forwarded_prompt: String,
}

#[tokio::test]
async fn recorded_side_chats_replay_in_separate_threads() {
    let recordings: Vec<SideChatRecording> =
        serde_json::from_str(include_str!("fixtures/side-chat-recordings.json")).unwrap();
    assert_eq!(
        recordings
            .iter()
            .map(|trace| trace.agent.as_str())
            .collect::<Vec<_>>(),
        ["claude", "codex", "agy"]
    );
    for trace in recordings {
        let mut h = harness().await;
        let parent = h.parent.thread_id.clone();
        h.subscribe(&parent).await;
        h.send(&parent, &trace.parent_prompt).await;
        let mut main = h.driver().await;
        assert_eq!(main.prompt().await, trace.parent_prompt);
        main.reply(&trace.parent_reply);
        h.turn_ended(&parent).await;

        let side = h.fork(&parent).await.unwrap();
        h.subscribe(&side.thread_id).await;
        h.send(&side.thread_id, &trace.side_prompt).await;
        let mut child = h.driver().await;
        assert_eq!(
            child.prompt().await,
            trace
                .forwarded_prompt
                .replace("<parent_id>", parent.as_str()),
            "{}",
            trace.agent
        );
        child.reply(&trace.side_reply);
        h.turn_ended(&side.thread_id).await;

        let runs = h.store.runs(&parent).unwrap();
        assert_eq!(runs.len(), 1);
        assert!(runs[0].ended_at.is_some());
        assert!(matches!(
            main.commands.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        let side_items = h.store.timeline(&side.thread_id).unwrap();
        assert!(side_items.iter().any(
            |item| matches!(&item.body, ItemBody::AgentMsg { text } if text == &trace.side_reply)
        ));
        assert!(side_items.iter().any(|item| matches!(&item.body, ItemBody::UserMsg { text, .. } if text == &trace.side_prompt)));
    }
}

#[tokio::test]
async fn a_side_chat_answer_does_not_interrupt_an_active_parent_turn() {
    let mut h = harness().await;
    let parent = h.parent.thread_id.clone();
    h.subscribe(&parent).await;
    h.send(&parent, "Review the parser").await;
    let mut main = h.driver().await;
    assert_eq!(main.prompt().await, "Review the parser");
    main.reply("The parser handles key-value pairs.");
    h.turn_ended(&parent).await;

    h.send(&parent, "Now inspect the tests").await;
    assert_eq!(main.prompt().await, "Now inspect the tests");
    let side = h.fork(&parent).await.unwrap();
    h.subscribe(&side.thread_id).await;
    h.send(&side.thread_id, "What does the parser handle?")
        .await;
    let mut separate = h.driver().await;
    let prompt = separate.prompt().await;
    assert!(prompt.contains("Assistant: The parser handles key-value pairs."));
    separate.reply("Key-value pairs.");
    h.turn_ended(&side.thread_id).await;

    assert_eq!(
        h.store.thread(&parent).unwrap().status,
        s1_protocol::model::ThreadStatus::Running
    );
    assert!(matches!(
        main.commands.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    main.reply("The tests cover empty values.");
    h.turn_ended(&parent).await;
}

#[tokio::test]
async fn side_chat_delivers_selection_to_fake_provider_and_replays_original_context() {
    let mut h = harness().await;
    let parent_id = h.answered_parent().await;
    let side = h.fork(&parent_id).await.unwrap();
    h.subscribe(&side.thread_id).await;
    let text = "Explain [parser.rs](s1-context://v1/mention/mention_parser) and [Example](s1-context://v1/result/result_example)";
    let context = s1_protocol::context::MessageContext::new(vec![
        s1_protocol::context::ContextRecord::Mention {
            version: 1,
            context_id: "mention_parser".into(),
            label: "parser.rs".into(),
            path: "src/parser.rs".into(),
        },
        s1_protocol::context::ContextRecord::Result {
            version: 1,
            context_id: "result_example".into(),
            label: "Example".into(),
            thread_id: Some("thr_source".into()),
            item_id: "itm_example".into(),
            format: s1_protocol::context::ResultFormat::Code,
            text: "parse_line(input)".into(),
        },
    ]);
    h.client
        .request::<MessageSend>(&MessageSendParams {
            follow_up: None,
            title_seed: None,
            thread_id: side.thread_id.clone(),
            client_msg_id: ClientMsgId::new(),
            text: text.into(),
            fresh_context: false,
            context: Some(context.clone()),
            attachments: Vec::new(),
        })
        .await
        .unwrap();
    let mut driver = h.driver().await;
    let prompt = driver.prompt().await;
    assert!(
        prompt.ends_with(concat!(
            "Explain [Mention: parser.rs; ref=mention_parser] and [Result: Example; ref=result_example]\n\n",
            "<s1_context version=\"1\">\n",
            "<context kind=\"mention\" id=\"mention_parser\">\n",
            "path: src/parser.rs\n</context>\n",
            "<context kind=\"result\" id=\"result_example\">\n",
            "threadId: thr_source\nitemId: itm_example\nformat: code\nQuoted result:\n  parse_line(input)\n",
            "</context>\n</s1_context>"
        )),
        "{prompt}"
    );
    driver.reply("It parses each line.");
    h.turn_ended(&side.thread_id).await;
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        h.engine.clone(),
        Connection::new(server_io),
    ));
    let (client, _events) = DaemonClient::over(Connection::new(client_io));
    let hello = client.hello("side-chat-reconnect").await.unwrap();
    assert!(hello.capabilities.result_context);
    let subscription = client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: side.thread_id,
            after_seq: None,
        })
        .await
        .unwrap();
    let ThreadSubscription::Snapshot { items, .. } = subscription else {
        panic!("expected a snapshot after reconnect");
    };
    assert!(items.iter().any(|item| matches!(&item.body,
        ItemBody::UserMsg { text: original, context: Some(saved), .. }
        if original == text && saved == &context
    )));
}

#[tokio::test]
async fn a_delayed_panel_close_only_discards_an_unused_side_chat() {
    use s1_protocol::ops::SideDiscard;
    let mut h = harness().await;
    let parent = h.answered_parent().await;
    let idle = h.fork(&parent).await.unwrap().thread_id;
    let active = h.fork(&parent).await.unwrap().thread_id;
    h.send(&active, "Keep this message").await;
    let mut driver = h.driver().await;
    assert!(driver.prompt().await.contains("Keep this message"));
    for thread_id in [idle.clone(), parent.clone(), active.clone()] {
        h.client
            .request::<SideDiscard>(&ThreadRef { thread_id })
            .await
            .unwrap();
    }
    assert!(h.store.thread(&idle).is_err());
    assert!(h.store.thread(&parent).is_ok());
    assert!(h.store.thread(&active).unwrap().status.is_busy());
    driver.reply("Kept");
}

#[tokio::test]
async fn archiving_and_deleting_the_parent_cascades_to_side_chats() {
    let mut h = harness().await;
    let parent_id = h.answered_parent().await;
    let side = h.fork(&parent_id).await.unwrap();
    let second = h.fork(&parent_id).await.unwrap();

    h.archive(&parent_id, true).await;
    assert!(h.store.thread(&side.thread_id).unwrap().archived);
    assert!(h.store.thread(&second.thread_id).unwrap().archived);
    assert!(h.store.thread(&parent_id).unwrap().archived_at.is_some());
    h.archive(&parent_id, false).await;
    assert!(!h.store.thread(&side.thread_id).unwrap().archived);

    h.client
        .request::<ThreadDelete>(&ThreadRef {
            thread_id: second.thread_id.clone(),
        })
        .await
        .unwrap();
    assert!(h.store.thread(&parent_id).is_ok());

    h.client
        .request::<ThreadDelete>(&ThreadRef {
            thread_id: parent_id.clone(),
        })
        .await
        .unwrap();
    assert!(h.store.thread(&side.thread_id).is_err());
    assert!(h.store.thread(&parent_id).is_err());
}
