use s1_protocol::event::{EnvEvent, StopReason, ThreadEvent, Usage};
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::{ActionCode, CommandOutput, ItemBody, ItemStatus};
use s1_protocol::model::{AgentKind, Capabilities, ThreadSummary, now_ms};
use s1_protocol::pull_request::{ThreadPullRequestLinkSource, visible_pull_requests};
use s1_protocol::rpc::EventFrame;
use s1_provider::{
    AgentSpec, BoxFuture, DriverCommand, DriverEvent, DriverHandle, LaunchCommand, Provider,
    ProviderStatus, SessionConfig, SubagentUpdate,
};
use tokio::sync::{broadcast, mpsc};

use super::*;
use crate::agent::launcher::Start;
use crate::store::{NewMessage, NewThread};

const CREATE: &str = "git push -u origin fix/parser && gh pr create --fill";

type Drivers = mpsc::UnboundedReceiver<mpsc::UnboundedSender<DriverEvent>>;

struct Scripted(mpsc::UnboundedSender<mpsc::UnboundedSender<DriverEvent>>);

impl Provider for Scripted {
    fn capabilities(&self) -> Capabilities {
        Capabilities::native()
    }

    fn start(&self, _config: SessionConfig) -> Start {
        let source = self.0.clone();
        Box::pin(async move {
            let (commands, mut received) = mpsc::unbounded_channel::<DriverCommand>();
            let (events, receiver) = mpsc::unbounded_channel();
            let _ = events.send(DriverEvent::Ready {
                native_id: "scripted".into(),
            });
            let _ = source.send(events);
            tokio::spawn(async move {
                while let Some(command) = received.recv().await {
                    if matches!(command, DriverCommand::Shutdown) {
                        break;
                    }
                }
            });
            Ok(DriverHandle {
                commands,
                events: receiver,
            })
        })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async { ProviderStatus::installed(None) })
    }
}

async fn scripted_engine(temp: &Path) -> (Arc<Engine>, Drivers, ThreadId) {
    let (source, drivers) = mpsc::unbounded_channel();
    let store = Arc::new(Store::open(&temp.join("created.db")).unwrap());
    let registry = AgentRegistry::empty().with(AgentSpec::new(
        "scripted",
        "Scripted",
        AgentKind::Claude,
        "scripted",
    ));
    let env = Env::from([("GH_TOKEN".to_owned(), TOKEN.to_owned())]);
    let launcher = Arc::new(
        Launcher::new(registry, env).with_provider(AgentKind::Claude, Arc::new(Scripted(source))),
    );
    let engine = Engine::new(store, launcher, "created-fixture");
    let refused = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = refused.local_addr().unwrap();
    drop(refused);
    assert!(
        engine
            .forge()
            .test_transport
            .set((address, crate::http::loopback().build().unwrap()))
            .is_ok()
    );
    engine.refresh_agents().await;
    let project = engine
        .store()
        .create_project(temp.to_str().unwrap(), "Created fixture", None, now_ms())
        .unwrap();
    let thread = engine
        .store()
        .create_thread(
            NewThread {
                project_id: project.project_id,
                parent_thread_id: None,
                title: "Created fixture".into(),
                agent_id: "scripted".into(),
                model_id: None,
                effort: None,
                service_tier: None,
                permission_mode: PermissionMode::FullAccess,
                interaction_mode: Default::default(),
                created_by: Default::default(),
                creation_source: Default::default(),
            },
            now_ms(),
        )
        .unwrap()
        .thread_id;
    (engine, drivers, thread)
}

async fn start_turn(
    engine: &Engine,
    drivers: &mut Drivers,
    thread: &ThreadId,
) -> mpsc::UnboundedSender<DriverEvent> {
    engine
        .enqueue_message(thread, &ClientMsgId::new(), NewMessage::text("open the PR"))
        .unwrap();
    engine.wake(thread);
    tokio::time::timeout(Duration::from_secs(10), drivers.recv())
        .await
        .unwrap()
        .unwrap()
}

fn exec(command: &str, output: &str) -> ItemBody {
    ItemBody::ExecCommand {
        command: command.into(),
        cwd: None,
        exit_code: Some(0),
        duration_ms: None,
        output: CommandOutput {
            head: output.into(),
            ..CommandOutput::default()
        },
    }
}

async fn marker(
    driver: &mpsc::UnboundedSender<DriverEvent>,
    frames: &mut broadcast::Receiver<EventFrame>,
    key: &str,
) {
    let command = format!("echo {key}");
    driver
        .send(DriverEvent::tool(
            key,
            ItemStatus::Completed,
            exec(&command, key),
        ))
        .unwrap();
    until_item(frames, &command).await;
}

async fn until_item(frames: &mut broadcast::Receiver<EventFrame>, command: &str) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let frame = frames.recv().await.unwrap();
            if let Some((_, ThreadEvent::Item { item })) = frame.thread_event()
                && matches!(&item.body, ItemBody::ExecCommand { command: ran, .. } if ran == command)
            {
                return;
            }
        }
    })
    .await
    .unwrap();
}

async fn until_linked(
    engine: &Engine,
    events: &mut broadcast::Receiver<EventFrame>,
    matches: impl Fn(&ThreadSummary) -> bool,
) -> ThreadSummary {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let frame = events.recv().await.unwrap();
            if !matches!(frame.env_event(), Some(EnvEvent::ThreadUpserted { .. })) {
                continue;
            }
            let found = engine
                .store()
                .threads()
                .unwrap()
                .into_iter()
                .find(|thread| matches(thread) && !visible_pull_requests(thread).is_empty());
            if let Some(thread) = found {
                return thread;
            }
        }
    })
    .await
    .unwrap()
}

fn linked(engine: &Engine, thread: &ThreadId) -> Vec<(u32, ThreadPullRequestLinkSource)> {
    visible_pull_requests(&engine.store().thread(thread).unwrap())
        .into_iter()
        .map(|link| (link.identity.key.number.get(), link.source))
        .collect()
}

#[tokio::test]
async fn a_shell_create_links_its_pull_request_once_the_command_settles() {
    let temp = tempfile::tempdir().unwrap();
    let (engine, mut drivers, thread) = scripted_engine(temp.path()).await;
    let mut frames = engine.hub().subscribe_thread(&thread);
    let driver = start_turn(&engine, &mut drivers, &thread).await;
    driver
        .send(DriverEvent::tool(
            "create",
            ItemStatus::Running,
            exec(CREATE, ""),
        ))
        .unwrap();
    driver
        .send(DriverEvent::tool_progress(
            "create",
            exec(CREATE, "https://github.com/s1-test/demo/pull/124\n"),
        ))
        .unwrap();
    driver
        .send(DriverEvent::tool(
            "view",
            ItemStatus::Completed,
            exec(
                "gh pr view 120 --json url --jq .url",
                "https://github.com/s1-test/demo/pull/120",
            ),
        ))
        .unwrap();
    marker(&driver, &mut frames, "running").await;
    assert_eq!(linked(&engine, &thread), []);

    driver
        .send(DriverEvent::tool(
            "create",
            ItemStatus::Completed,
            exec(CREATE, "https://github.com/s1-test/demo/pull/124\n"),
        ))
        .unwrap();
    marker(&driver, &mut frames, "settled").await;
    assert_eq!(
        linked(&engine, &thread),
        [(124, ThreadPullRequestLinkSource::Created)]
    );

    let key = visible_pull_requests(&engine.store().thread(&thread).unwrap())[0]
        .identity
        .key
        .clone();
    assert!(engine.unlink_pull_request(&thread, &key).unwrap());
    driver
        .send(DriverEvent::tool(
            "create",
            ItemStatus::Completed,
            exec(CREATE, "https://github.com/s1-test/demo/pull/124\n"),
        ))
        .unwrap();
    marker(&driver, &mut frames, "repeated").await;
    assert_eq!(linked(&engine, &thread), []);
    driver
        .send(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            usage: Usage::default(),
        })
        .unwrap();
}

#[tokio::test]
async fn a_native_subagent_create_links_to_the_subagent_thread() {
    let temp = tempfile::tempdir().unwrap();
    let (engine, mut drivers, parent) = scripted_engine(temp.path()).await;
    let mut events = engine.hub().subscribe_env();
    let driver = start_turn(&engine, &mut drivers, &parent).await;
    for event in [
        DriverEvent::tool(
            "sub",
            ItemStatus::Running,
            ItemBody::Generic {
                viewed_image_path: None,
                action: ActionCode::Delegate,
                tool: "Task".into(),
                target: Some("Open the PR".into()),
                result: None,
            },
        ),
        DriverEvent::Subagent {
            key: "sub".into(),
            update: SubagentUpdate::Started {
                title: Some("Open the PR".into()),
                model: None,
            },
        },
        DriverEvent::Subagent {
            key: "sub".into(),
            update: SubagentUpdate::Prompt("open the PR".into()),
        },
        DriverEvent::subagent(
            "sub",
            DriverEvent::tool(
                "child-create",
                ItemStatus::Completed,
                exec(CREATE, "https://github.com/s1-test/demo/pull/125\n"),
            ),
        ),
    ] {
        driver.send(event).unwrap();
    }
    let child = until_linked(&engine, &mut events, |thread| {
        thread.parent_thread_id.as_ref() == Some(&parent)
    })
    .await;
    assert_eq!(
        linked(&engine, &child.thread_id),
        [(125, ThreadPullRequestLinkSource::Created)]
    );
    assert_eq!(linked(&engine, &parent), []);
}
