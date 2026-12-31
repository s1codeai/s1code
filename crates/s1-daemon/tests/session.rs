use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[cfg(unix)]
use base64::Engine as _;
use s1_client_core::ClientStore;
#[cfg(unix)]
use s1_client_core::net::remote;
use s1_client_core::net::{
    Link, OfflineReason, SessionConfig, SessionHandle, Update, channel, run,
};
use s1_daemon::agent::launcher::Launcher;
#[cfg(unix)]
use s1_daemon::git::process::GitCommand;
use s1_daemon::settings::SettingsStore;
use s1_daemon::store::Store;
use s1_protocol::ErrorCode;
#[cfg(unix)]
use s1_protocol::attachment::{Attachment, AttachmentKind};
use s1_protocol::event::ThreadEvent;
use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId};
use s1_protocol::item::{Item, ItemBody, SystemCode};
use s1_protocol::model::{AgentKind, Capabilities, ServiceTier, ThreadStatus};
use s1_protocol::model_selection::{ModelMemoryUpdate, ModelOptions, ModelSelection};
#[cfg(unix)]
use s1_protocol::ops::{
    AttachmentDiscard, AttachmentDiscardParams, AttachmentImageParams, AttachmentImageRead,
    PairIssue,
};
use s1_protocol::ops::{
    MessageSend, MessageSendParams, ProjectCreate, ProjectCreateParams, SettingsUpdate,
    ThreadCreate, ThreadCreateParams, ThreadHistory, ThreadHistoryParams, ThreadUpdate,
    ThreadUpdateParams, ToolOutputImageParams, ToolOutputImageRead,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::settings::SettingsUpdateParams;
use s1_provider::fake::FakeProvider;
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus,
    SessionConfig as DriverConfig, StartError,
};
use tokio::sync::mpsc;

mod common;

#[path = "common/daemon.rs"]
mod daemon;

use daemon::Daemon;

#[cfg(any(unix, feature = "fake-agent"))]
#[path = "common/loopback.rs"]
mod loopback;

impl Daemon {
    fn start(db: &Path, socket: &Path) -> Self {
        Self::start_with(db, socket, common::fake_launcher(Duration::ZERO))
    }

    fn start_with(db: &Path, socket: &Path, launcher: Arc<Launcher>) -> Self {
        Self::start_configured(db, socket, launcher, None).0
    }

    #[cfg(unix)]
    fn start_remote(db: &Path, socket: &Path) -> (Self, std::net::SocketAddr) {
        let (daemon, address) = Self::start_configured(
            db,
            socket,
            common::fake_launcher(Duration::ZERO),
            Some((None, false)),
        );
        (daemon, address.unwrap())
    }
}

#[tokio::test]
async fn desktop_reconnects_to_an_existing_owner_once_its_socket_is_ready() {
    use s1_client_core::net::{DaemonLaunch, with_application_home};

    let home = tempfile::tempdir().unwrap();
    let _owner = s1_daemon::service::update::serve_lock(home.path(), false).unwrap();
    let socket = home.path().join("d.sock");
    let config = SessionConfig {
        socket: socket.clone(),
        launch: Some(DaemonLaunch::new(
            home.path().join("missing"),
            home.path().into(),
        )),
        client_name: "desktop".into(),
        client_version: "0".into(),
    };
    let (handle, inbox) = channel();
    let (tx, updates) = mpsc::channel(128);
    let session = tokio::spawn(with_application_home(
        home.path().into(),
        run(config, inbox, tx),
    ));
    let mut client = Client::with_updates(handle, updates);
    client
        .until("busy", |c| {
            c.link == Link::Offline(OfflineReason::DaemonBusy)
        })
        .await;
    let _daemon = Daemon::start(&home.path().join("db"), &socket);
    client.handle.retry_local();
    client.until("online", |c| c.link == Link::Online).await;
    assert!(
        client
            .store
            .env()
            .agents()
            .iter()
            .any(|agent| agent.agent_id == "fake")
    );
    drop(client);
    session.await.unwrap();
}

#[tokio::test]
async fn local_session_works_while_a_saved_remote_port_is_occupied() {
    let home = tempfile::tempdir().unwrap();
    let occupied = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = occupied.local_addr().unwrap().port().to_string();
    std::fs::write(home.path().join("remote-port"), port).unwrap();
    let socket = home.path().join("d.sock");
    let _daemon = Daemon::start(&home.path().join("db"), &socket);
    let mut client = Client::connect(&socket);
    client.until("online", |c| c.link == Link::Online).await;
}

struct Client {
    handle: SessionHandle,
    updates: mpsc::Receiver<Update>,
    store: ClientStore,
    link: Link,
    links: Vec<Link>,
    failed: Vec<(ThreadId, ErrorCode)>,
    active_route: Option<String>,
    switching: Vec<(String, String)>,
    connection_epoch: u64,
    full_listings: usize,
    resumed_listings: usize,
    remote_label: String,
    failure: Option<s1_client_core::net::remote::Failure>,
}

impl Client {
    fn connect(socket: &Path) -> Self {
        let (handle, inbox) = channel();
        let (tx, updates) = mpsc::channel(128);
        let config = SessionConfig {
            socket: socket.to_owned(),
            launch: None,
            client_name: "session-test".into(),
            client_version: "0".into(),
        };
        tokio::spawn(run(config, inbox, tx));
        Self::with_updates(handle, updates)
    }
    fn with_updates(handle: SessionHandle, updates: mpsc::Receiver<Update>) -> Self {
        Self {
            handle,
            updates,
            store: ClientStore::default(),
            link: Link::Connecting,
            links: Vec::new(),
            failed: Vec::new(),
            active_route: None,
            switching: Vec::new(),
            connection_epoch: 0,
            full_listings: 0,
            resumed_listings: 0,
            remote_label: String::new(),
            failure: None,
        }
    }

    async fn until(&mut self, what: &str, done: impl Fn(&Client) -> bool) {
        while !done(self) {
            let update = tokio::time::timeout(Duration::from_secs(10), self.updates.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
                .expect("session ended");
            match update {
                Update::Primary(_) | Update::PrimaryMismatch(_) | Update::Cached(_) => (),
                Update::Remote(status) => {
                    self.remote_label = status.label;
                    self.failure = status.failure;
                    self.active_route = status.active_route;
                    let first = status.routes.into_iter().next().map(|route| route.id);
                    self.switching.extend(first.zip(status.switching));
                    self.switching.dedup();
                    self.connection_epoch = status.connection_epoch;
                    use s1_client_core::net::remote::Phase;
                    self.link = match status.phase {
                        Phase::Available | Phase::Connecting => Link::Connecting,
                        Phase::Connected => Link::Online,
                        Phase::Offline | Phase::Backoff | Phase::Blocked => {
                            Link::Offline(OfflineReason::Disconnected)
                        }
                    };
                    self.links.push(self.link.clone());
                }
                Update::Link(link) => {
                    self.links.push(link.clone());
                    self.link = link;
                }
                Update::Snapshot(snapshot) => {
                    self.full_listings += 1;
                    self.store.reset_env(*snapshot);
                }
                Update::Refresh(snapshot, removed) => {
                    self.resumed_listings += 1;
                    self.store.refresh_env(*snapshot, removed);
                }
                Update::Event(frame) => {
                    self.store.apply_frame(&frame);
                }
                Update::Subscribed(thread, subscription) => {
                    self.store.apply_subscription(thread, subscription);
                }
                Update::SubscribeFailed(thread, error) => {
                    self.failed.push((thread, error.code));
                }
            }
        }
    }

    async fn send(&self, thread: &ThreadId, text: &str) -> s1_protocol::ops::MessageAccepted {
        self.handle
            .request::<MessageSend>(&MessageSendParams {
                follow_up: None,
                title_seed: None,
                thread_id: thread.clone(),
                client_msg_id: ClientMsgId::new(),
                text: text.into(),
                fresh_context: false,
                context: None,
                attachments: Vec::new(),
            })
            .await
            .unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_reconnects_and_catches_up_after_a_daemon_crash() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let db = dir.path().join("s1code.db");
    let socket = dir.path().join("d.sock");
    let daemon = Daemon::start(&db, &socket);
    let mut client = Client::connect(&socket);
    client.until("online", |c| c.link == Link::Online).await;

    let project = client
        .handle
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: workspace.path().display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let thread = client
        .handle
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Please investigate a regression in the parser".into()),
            permission_mode: Some(PermissionMode::ApprovalRequired),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap();
    let id = thread.thread_id.clone();
    client
        .until("thread listed", |c| c.store.env().thread(&id).is_some())
        .await;
    let initial = MessageSendParams {
        follow_up: None,
        title_seed: Some(thread.title.clone()),
        thread_id: id.clone(),
        client_msg_id: ClientMsgId::initial(&id),
        text: format!("{}\nFix the handling of escaped delimiters.", thread.title),
        fresh_context: false,
        context: None,
        attachments: Vec::new(),
    };
    let first = client
        .handle
        .request::<MessageSend>(&initial)
        .await
        .unwrap();
    assert!(!first.queued);
    client.handle.watch(id.clone(), None);
    client
        .until("thread snapshot", |c| c.store.thread(&id).is_some())
        .await;

    let held = client
        .handle
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Background CI".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: Some("background".into()),
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap()
        .thread_id;
    client.send(&held, "Watch CI").await;
    client
        .until("settled with CI still running", |c| {
            c.store.env().thread(&held).is_some_and(|thread| {
                thread.status == ThreadStatus::Completed && thread.background.len() == 2
            })
        })
        .await;
    let work = client.store.env().thread(&held).unwrap().background.clone();
    let mut fresh = Client::connect(&socket);
    fresh
        .until("fresh snapshot with both background tasks", |c| {
            c.store
                .env()
                .thread(&held)
                .is_some_and(|thread| thread.background == work)
        })
        .await;
    assert!(s1_client_core::background::waiting(&work));
    drop(fresh);

    client
        .until("generated thread title", |c| {
            c.store
                .env()
                .thread(&id)
                .is_some_and(|t| t.title == "Generated Title")
        })
        .await;
    assert!(
        client
            .handle
            .request::<MessageSend>(&initial)
            .await
            .unwrap()
            .duplicate
    );
    client
        .until("approval", |c| c.store.env().permissions().count() == 1)
        .await;
    let expired = client
        .store
        .env()
        .permissions()
        .next()
        .unwrap()
        .request_id
        .clone();
    client
        .until("pending in thread", |c| {
            c.store
                .thread(&id)
                .is_some_and(|t| t.pending_permissions().len() == 1)
        })
        .await;
    let queued = client.send(&id, "then add a test").await;
    assert!(queued.queued);
    client
        .until("queued follow-up before restart", |c| {
            c.store.thread(&id).is_some_and(|t| {
                t.queued_messages()
                    .iter()
                    .any(|item| item.item_id == queued.item_id)
                    && t.item(&queued.item_id).is_none()
            })
        })
        .await;
    let sent_at = client.store.thread(&id).unwrap().queued_messages()[0].created_at;
    client
        .until("follow-up visible in the sidebar", |c| {
            c.store
                .env()
                .thread(&id)
                .is_some_and(|t| t.latest_user_message_at == Some(sent_at))
        })
        .await;

    drop(daemon);
    client
        .until("offline", |c| matches!(c.link, Link::Offline(_)))
        .await;
    let restarted = Daemon::start(&db, &socket);
    client
        .until("back online", |c| {
            c.link == Link::Online && !c.store.env().permissions().any(|p| p.request_id == expired)
        })
        .await;
    client
        .until("recovered snapshot withdrew lost CI work", |c| {
            c.store
                .env()
                .thread(&held)
                .is_some_and(|thread| thread.background.is_empty())
        })
        .await;
    client
        .until("interrupted note", |c| {
            c.store.thread(&id).is_some_and(|t| {
                t.items().any(|i| {
                    matches!(
                        &i.body,
                        ItemBody::System {
                            code: SystemCode::Interrupted,
                            ..
                        }
                    )
                }) && !t
                    .pending_permissions()
                    .iter()
                    .any(|p| p.request_id == expired)
            })
        })
        .await;
    client
        .until("queued message delivered", |c| {
            c.store.thread(&id).is_some_and(|t| {
                t.item(&queued.item_id).is_some() && t.queued_messages().is_empty()
            })
        })
        .await;
    let history = client.store.thread(&id).unwrap();
    assert_eq!(
        client
            .store
            .env()
            .thread(&id)
            .unwrap()
            .latest_user_message_at,
        Some(sent_at)
    );
    assert_eq!(
        client.store.env().thread(&id).unwrap().title,
        "Generated Title"
    );
    let interrupted = &history.item(&first.item_id).unwrap().turn_id;
    assert!(
        history
            .turns()
            .iter()
            .any(|turn| &turn.turn_id == interrupted && turn.ended_at.is_some())
    );
    assert!(
        client.links.iter().any(|l| matches!(l, Link::Offline(_))),
        "{:?}",
        client.links
    );
    let status = client.store.env().thread(&id).unwrap().status;
    assert_ne!(status, ThreadStatus::Idle);
    client.handle.watch(held.clone(), None);
    client
        .until("automatic restart turn", |c| {
            c.store.thread(&held).is_some_and(|state| {
                state.turns().last().is_some_and(|turn| {
                    turn.trigger == s1_protocol::event::TurnTrigger::Restart
                        && turn.ended_at.is_some()
                })
            })
        })
        .await;
    let recovered = client.store.thread(&held).unwrap();
    assert_eq!(recovered.turns().len(), 2);
    assert!(recovered.items().any(|item| matches!(
        item.body,
        ItemBody::System {
            code: SystemCode::RestartContinuation,
            ..
        }
    )));
    assert_eq!(
        recovered
            .items()
            .filter(|item| matches!(item.body, ItemBody::UserMsg { .. }))
            .count(),
        1
    );
    drop(restarted);
    client
        .until("second disconnect", |c| matches!(c.link, Link::Offline(_)))
        .await;
    let _again = Daemon::start(&db, &socket);
    client
        .until("second restart", |c| c.link == Link::Online)
        .await;
    let after = client.send(&held, "Check progress").await;
    client
        .until("next user turn", |c| {
            c.store
                .thread(&held)
                .is_some_and(|state| state.item(&after.item_id).is_some())
        })
        .await;
    assert_eq!(client.store.thread(&held).unwrap().turns().len(), 3);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_reconnect_rebuilds_the_checkout_watch() {
    let home = tempfile::tempdir_in("/tmp").unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path();
    let git = |args: &[&str]| GitCommand::new(root).args(args).run();
    git(&["init", "-q", "-b", "main"]).await.unwrap();
    let socket = home.path().join("d.sock");
    let link_socket = home.path().join("link.sock");
    let _daemon = Daemon::start(&home.path().join("db"), &socket);
    let link = loopback::Loopback::start(&link_socket, socket);
    let mut client = Client::connect(&link_socket);
    client.until("online", |c| c.link == Link::Online).await;
    let project = client
        .handle
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: root.display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let thread = client
        .handle
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id,
            agent_id: "fake".into(),
            title: None,
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap();
    let id = thread.thread_id;
    client.handle.watch(id.clone(), None);
    let shows = |branch: &'static str| {
        let id = &id;
        move |c: &Client| {
            c.link == Link::Online
                && c.store.env().thread(id).is_some_and(|thread| {
                    thread.branch.as_deref() == Some(branch)
                        && thread
                            .git_status
                            .as_ref()
                            .and_then(|git| git.branch.as_deref())
                            == Some(branch)
                })
        }
    };
    client.until("main branch", shows("main")).await;
    link.set_online(false).await;
    client
        .until("offline", |c| matches!(c.link, Link::Offline(_)))
        .await;
    git(&["symbolic-ref", "HEAD", "refs/heads/alternate"])
        .await
        .unwrap();
    link.set_online(true).await;
    client
        .until("branch after reconnect", shows("alternate"))
        .await;
    git(&["symbolic-ref", "HEAD", "refs/heads/main"])
        .await
        .unwrap();
    client
        .until("live branch after reconnect", shows("main"))
        .await;
}

struct TierFixture(FakeProvider);

impl Provider for TierFixture {
    fn capabilities(&self) -> Capabilities {
        self.0.capabilities()
    }

    fn start(&self, config: DriverConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        self.0.start(config)
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        let status = self.0.probe(command);
        Box::pin(async move {
            let mut status = status.await;
            for model in &mut status.models {
                if model.model_id == "profile" {
                    model.add_effort("deep", Some("Think longer"), Some("Use more time"));
                    model.service_tiers.push(ServiceTier {
                        id: "fast".into(),
                        name: "Fast".into(),
                    });
                }
            }
            status
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn model_memory_and_independent_thread_tiers_survive_reconnect() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let db = dir.path().join("s1code.db");
    let socket = dir.path().join("d.sock");
    let settings = dir.path().join("settings.json");
    std::fs::write(
        &settings,
        r#"{"agents":[{"agent_id":"fake","default_model":"profile","service_tier":"fast"}]}"#,
    )
    .unwrap();
    let start = || {
        let launcher = Arc::try_unwrap(common::fake_launcher(Duration::ZERO))
            .ok()
            .unwrap()
            .with_settings(Arc::new(SettingsStore::load(&settings)))
            .with_provider(
                AgentKind::Fake,
                Arc::new(TierFixture(FakeProvider::new(Duration::ZERO))),
            );
        Daemon::start_with(&db, &socket, Arc::new(launcher))
    };
    let daemon = start();
    let mut client = Client::connect(&socket);
    let catalog_loaded = |c: &Client| {
        c.link == Link::Online
            && c.store
                .env()
                .agents()
                .iter()
                .filter(|agent| agent.agent_id == "fake")
                .flat_map(|agent| &agent.models)
                .any(|model| {
                    model.model_id == "profile"
                        && model.effort_names.get("deep").map(String::as_str)
                            == Some("Think longer")
                        && model.effort_descriptions.get("deep").map(String::as_str)
                            == Some("Use more time")
                })
    };
    client
        .until("online with model options", catalog_loaded)
        .await;
    let project = client
        .handle
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: workspace.path().display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    assert_eq!(
        client
            .store
            .env()
            .settings()
            .model_memory
            .options("fake", "profile")
            .unwrap()
            .service_tier
            .as_deref(),
        Some("fast")
    );
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert!(saved["agents"][0].get("service_tier").is_none());
    for tier in ["fast", "default"] {
        client
            .handle
            .request::<SettingsUpdate>(&SettingsUpdateParams {
                remember_model: Some(ModelMemoryUpdate {
                    selection: ModelSelection {
                        agent_id: "fake".into(),
                        model_id: "profile".into(),
                        options: ModelOptions {
                            service_tier: Some(tier.into()),
                            ..Default::default()
                        },
                    },
                    options_only: false,
                }),
                ..Default::default()
            })
            .await
            .unwrap();
    }
    let create = |tier: Option<&str>| ThreadCreateParams {
        workspace_strategy: None,
        project_id: project.project_id.clone(),
        agent_id: "fake".into(),
        title: None,
        permission_mode: None,
        model_id: Some("profile".into()),
        effort: None,
        service_tier: tier.map(str::to_owned),
        interaction_mode: None,
    };
    let fast = client
        .handle
        .request::<ThreadCreate>(&create(Some("fast")))
        .await
        .unwrap();
    let standard = client
        .handle
        .request::<ThreadCreate>(&create(Some("default")))
        .await
        .unwrap();
    let updated = client
        .handle
        .request::<ThreadUpdate>(&ThreadUpdateParams {
            thread_id: standard.thread_id.clone(),
            title: None,
            permission_mode: None,
            model_id: None,
            effort: Some("deep".into()),
            service_tier: Some("default".into()),
            agent_id: None,
            archived: None,
            interaction_mode: None,
            pinned: None,
            done: None,
        })
        .await
        .unwrap();
    assert_eq!(updated.service_tier.as_deref(), Some("default"));
    assert_eq!(updated.effort.as_deref(), Some("deep"));
    assert_eq!(fast.effort, None);
    assert_eq!(fast.service_tier.as_deref(), Some("fast"));
    drop(daemon);
    client
        .until("offline", |c| matches!(c.link, Link::Offline(_)))
        .await;
    let _restarted = start();
    client
        .until("online with model memory and both tiers", |c| {
            let env = c.store.env();
            catalog_loaded(c)
                && env
                    .thread(&standard.thread_id)
                    .and_then(|t| t.effort.as_deref())
                    == Some("deep")
                && env
                    .thread(&fast.thread_id)
                    .is_some_and(|t| t.effort.is_none())
                && env
                    .thread(&fast.thread_id)
                    .and_then(|thread| thread.service_tier.as_deref())
                    == Some("fast")
                && env
                    .thread(&standard.thread_id)
                    .and_then(|thread| thread.service_tier.as_deref())
                    == Some("default")
                && env.settings().model_memory.active_agent.as_deref() == Some("fake")
                && env
                    .settings()
                    .model_memory
                    .options("fake", "profile")
                    .is_some_and(|options| {
                        options.service_tier.as_deref() == Some("default")
                            && options.effort.as_deref() == Some("deep")
                    })
        })
        .await;
}

fn is_tool_image(item: &Item) -> bool {
    matches!(&item.body, ItemBody::Generic { tool, .. } if tool == "mcp__images__preview")
}

fn assert_image_markers(item: &Item, expected: &[&str]) {
    let ItemBody::Generic {
        result: Some(result),
        ..
    } = &item.body
    else {
        panic!("missing tool result");
    };
    let images: Vec<_> = s1_protocol::attachment::tool_output_images(result).collect();
    assert_eq!(
        images,
        expected
            .iter()
            .map(|mime| (*mime, None))
            .collect::<Vec<_>>()
    );
    assert!(serde_json::to_vec(item).unwrap().len() < 1024);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tool_images_are_loaded_separately_from_live_replay_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let db = dir.path().join("s1code.db");
    let socket = dir.path().join("d.sock");
    let daemon = Daemon::start(&db, &socket);
    let mut client = Client::connect(&socket);
    client.until("online", |c| c.link == Link::Online).await;

    let project = client
        .handle
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: workspace.path().display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let id = client
        .handle
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: project.project_id,
            agent_id: "fake".into(),
            title: Some("Inspect images".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: Some("tools-rich".into()),
            effort: None,
            service_tier: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .await
        .unwrap()
        .thread_id;
    client.handle.watch(id.clone(), None);
    client
        .until("initial snapshot", |c| c.store.thread(&id).is_some())
        .await;
    client.send(&id, "Inspect the parser").await;
    client
        .until("tool image and completed turn", |c| {
            c.store.thread(&id).is_some_and(|t| {
                t.items().any(is_tool_image)
                    && t.turns().last().is_some_and(|turn| turn.ended_at.is_some())
            })
        })
        .await;
    let item = client
        .store
        .thread(&id)
        .unwrap()
        .items()
        .find(|item| is_tool_image(item))
        .unwrap();
    assert_image_markers(item, &["image/png"]);
    let params = ToolOutputImageParams {
        thread_id: id.clone(),
        item_id: item.item_id.clone(),
        index: 0,
    };
    let image = client
        .handle
        .request::<ToolOutputImageRead>(&params)
        .await
        .unwrap();
    assert_eq!(image.mime_type, "image/png");
    assert!(image.data_base64.starts_with("iVBORw0KGgo"));
    assert_eq!(
        client
            .handle
            .request::<ToolOutputImageRead>(&ToolOutputImageParams {
                index: 1,
                ..params.clone()
            })
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        client
            .handle
            .request::<ToolOutputImageRead>(&ToolOutputImageParams {
                thread_id: ThreadId::new(),
                ..params.clone()
            })
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    drop(daemon);
    client
        .until("offline", |c| matches!(c.link, Link::Offline(_)))
        .await;
    let store = Store::open(&db).unwrap();
    let mut missed = store.item(&id, &params.item_id).unwrap().unwrap();
    missed.item_id = ItemId::new();
    let missed_id = missed.item_id.clone();
    let large_images = ["A".repeat(12 * 1024 * 1024), "B".repeat(12 * 1024 * 1024)];
    let ItemBody::Generic { result, .. } = &mut missed.body else {
        panic!("missing tool result");
    };
    *result = Some(serde_json::json!({"content": [
        {"type": "image", "mimeType": "image/png", "data": large_images[0]},
        {"type": "image", "mimeType": "image/webp", "data": large_images[1]},
    ]}));
    store
        .append(
            &id,
            &ThreadEvent::for_item(missed),
            s1_protocol::model::now_ms(),
        )
        .unwrap();
    drop(store);

    let _restarted = Daemon::start(&db, &socket);
    client
        .until("replayed image after restart", |c| {
            c.link == Link::Online
                && c.store
                    .thread(&id)
                    .is_some_and(|t| t.item(&missed_id).is_some())
        })
        .await;
    assert_image_markers(
        client.store.thread(&id).unwrap().item(&missed_id).unwrap(),
        &["image/png", "image/webp"],
    );
    assert_eq!(
        client
            .handle
            .request::<ToolOutputImageRead>(&params)
            .await
            .unwrap(),
        image
    );
    for (index, (mime, data)) in ["image/png", "image/webp"]
        .into_iter()
        .zip(&large_images)
        .enumerate()
    {
        let fetched = client
            .handle
            .request::<ToolOutputImageRead>(&ToolOutputImageParams {
                item_id: missed_id.clone(),
                index: index as u32,
                ..params.clone()
            })
            .await
            .unwrap();
        assert_eq!(fetched.mime_type, mime);
        assert!(&fetched.data_base64 == data);
    }
    let history = client
        .handle
        .request::<ThreadHistory>(&ThreadHistoryParams {
            thread_id: id.clone(),
            before_item: missed_id.clone(),
            limit: 100,
        })
        .await
        .unwrap();
    assert_image_markers(
        history
            .items
            .iter()
            .find(|item| item.item_id == params.item_id)
            .unwrap(),
        &["image/png"],
    );

    let mut fresh = Client::connect(&socket);
    fresh
        .until("fresh client online", |c| c.link == Link::Online)
        .await;
    fresh.handle.watch(id.clone(), None);
    fresh
        .until("snapshot with both tool items", |c| {
            c.store
                .thread(&id)
                .is_some_and(|t| t.item(&missed_id).is_some())
        })
        .await;
    let thread = fresh.store.thread(&id).unwrap();
    assert_image_markers(thread.item(&params.item_id).unwrap(), &["image/png"]);
    assert_image_markers(
        thread.item(&missed_id).unwrap(),
        &["image/png", "image/webp"],
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unreachable_daemon_reports_offline_and_requests_fail_fast() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = Client::connect(&dir.path().join("missing.sock"));
    client
        .until("offline", |c| {
            c.link == Link::Offline(OfflineReason::DaemonUnreachable)
        })
        .await;
    let result = client
        .handle
        .request::<s1_protocol::ops::AgentList>(&s1_protocol::ops::Empty {})
        .await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Disconnected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_thread_subscription_is_reported_and_can_be_retried() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("d.sock");
    let daemon = Daemon::start(&dir.path().join("s1code.db"), &socket);
    let mut client = Client::connect(&socket);
    client.until("online", |c| c.link == Link::Online).await;
    let missing = ThreadId::from_raw("thr_missing");
    client.handle.watch(missing.clone(), None);
    client
        .until("subscribe failure", |c| c.failed.len() == 1)
        .await;
    client.handle.watch(missing.clone(), None);
    client
        .until("second subscribe failure", |c| c.failed.len() == 2)
        .await;
    assert_eq!(
        client.failed,
        vec![
            (missing.clone(), ErrorCode::NotFound),
            (missing, ErrorCode::NotFound)
        ]
    );
    drop(daemon);
}

#[cfg(any(unix, feature = "fake-agent"))]
async fn assert_forwarding_route(handle: &SessionHandle) {
    use s1_client_core::net::forward::Forwarding;
    use std::{collections::BTreeSet, net::Ipv4Addr};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = server.local_addr().unwrap().port();
    let mut table = Forwarding::new(handle.clone());
    let local = table.sync(&BTreeSet::from([port]), &[]).await.unwrap()[&port];
    assert_ne!(local, port);
    tokio::time::timeout(Duration::from_secs(10), async {
        let mut page = TcpStream::connect((Ipv4Addr::LOCALHOST, local))
            .await
            .unwrap();
        page.write_all(b"ping").await.unwrap();
        let (mut peer, _) = server.accept().await.unwrap();
        let mut bytes = [0; 4];
        peer.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"ping");
        peer.write_all(b"pong").await.unwrap();
        page.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"pong");
        drop(table);
        assert_eq!(peer.read(&mut bytes).await.unwrap(), 0);
    })
    .await
    .unwrap();
}

#[cfg(unix)]
async fn assert_remote_asset(handle: &SessionHandle, thread: &ThreadId, workspace: &Path) {
    use s1_client_core::net::{asset, forward::Forwarding};
    use s1_protocol::asset::{AssetPurpose, AssetSubject, AssetUrlParams};
    let bytes = vec![37; 512 * 1024];
    std::fs::write(workspace.join("clip.mp4"), &bytes).unwrap();
    let mut location = handle
        .request::<s1_protocol::ops::AssetUrl>(&AssetUrlParams {
            subject: AssetSubject::Workspace {
                thread_id: thread.clone(),
                path: "clip.mp4".into(),
            },
            purpose: AssetPurpose::Download,
        })
        .await
        .unwrap();
    assert!(location.local_path.is_none());
    let stream = asset::request_stream(handle, &location.url, Some("bytes=-3"), None, false)
        .await
        .unwrap();
    let mut reply = Vec::new();
    loop {
        let chunk = stream.read().await.unwrap();
        if chunk.is_empty() {
            break;
        }
        reply.extend(chunk);
    }
    assert!(reply.starts_with(b"HTTP/1.1 206"));
    assert!(reply.ends_with(b"\r\n\r\n%%%"));
    let table = std::sync::Arc::new(tokio::sync::Mutex::new(Forwarding::new(handle.clone())));
    let local = asset::forwarded(&location, table.clone()).await.unwrap();
    assert_ne!(local, location.url);
    location.url = local;
    let saved = tempfile::tempdir().unwrap();
    let target = saved.path().join("movie.mp4");
    asset::save(&location, &target).await.unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    location.size_bytes += 1;
    assert!(asset::save(&location, &target).await.is_err());
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
}

#[cfg(unix)]
#[tokio::test]
async fn isolated_daemons_keep_running_across_a_loopback_cut() {
    if std::env::var_os("S1_TEST_REMOTE_CHILD").is_none() {
        let home = tempfile::tempdir().unwrap();
        let result = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "isolated_daemons_keep_running_across_a_loopback_cut",
                "--nocapture",
            ])
            .env("S1_HOME", home.path())
            .env_remove("S1_SOCKET")
            .env("S1_TEST_REMOTE_CHILD", "1")
            .output()
            .await
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }

    let local_home = tempfile::Builder::new()
        .prefix("s1a")
        .tempdir_in("/tmp")
        .unwrap();
    let peer_home = tempfile::Builder::new()
        .prefix("s1b")
        .tempdir_in("/tmp")
        .unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let local_socket = local_home.path().join("d.sock");
    let peer_socket = peer_home.path().join("d.sock");
    let loopback_socket = local_home.path().join("link.sock");
    let _local_daemon = Daemon::start(&local_home.path().join("s1.db"), &local_socket);
    let (_peer_daemon, peer_address) =
        Daemon::start_remote(&peer_home.path().join("s1.db"), &peer_socket);
    let (remote_link, address) = loopback::Loopback::tcp(peer_address).await;
    let health = format!("http://{address}/healthz");
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(http.get(&health).send().await.unwrap().status(), 204);
    let landing = http
        .get(format!("http://{address}/pair"))
        .send()
        .await
        .unwrap();
    assert_eq!(landing.status(), 200);
    assert_eq!(landing.headers()["referrer-policy"], "no-referrer");
    let landing = landing.text().await.unwrap();
    assert!(landing.contains("s1code://pair"));
    assert!(landing.contains("Continue in browser"));
    let ws = format!("ws://{address}/ws");
    assert!(s1_transport::websocket::connect(&ws).await.is_err());
    use s1_protocol::remote::{Exchange, RPC_TICKET, SessionToken, TOKEN, Ticket};
    let cli = |args: Vec<String>| {
        let socket = peer_socket.clone();
        async move {
            let out = tokio::process::Command::new(env!("CARGO_BIN_EXE_s1-daemon"))
                .arg("--home")
                .arg(socket.parent().unwrap())
                .arg("--socket")
                .arg(socket)
                .args(args)
                .output()
                .await
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        }
    };
    let printed = cli(vec![
        "pair".into(),
        "--label".into(),
        "Shared viewer".into(),
        "--ttl".into(),
        "5m".into(),
    ])
    .await;
    let field = |prefix: &str| {
        printed
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .unwrap()
            .to_owned()
    };
    let code = field("Token: ");
    let url = field("Pairing URL: ");
    assert!(url.ends_with(&format!("/pair#token={code}")));
    assert_eq!(
        url::Url::parse(&field("App link: "))
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "pairingUrl")
            .unwrap()
            .1,
        url
    );
    assert!(!field("Expires: ").is_empty());
    let exchange = Exchange::bootstrap(
        format!("{}-{} {}", &code[..4], &code[4..8], &code[8..]).to_lowercase(),
        "Session test".into(),
    );
    let bootstrap = http
        .post(format!("http://{address}{TOKEN}"))
        .form(&exchange);
    let token: SessionToken = bootstrap
        .try_clone()
        .unwrap()
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(bootstrap.send().await.unwrap().status(), 401);
    check_maintenance_admission(&http, &format!("http://{address}"), &token.access_token).await;
    let connect = || async {
        let ticket: Ticket = http
            .post(format!("http://{address}{RPC_TICKET}"))
            .bearer_auth(&token.access_token)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let wire = s1_transport::websocket::connect(&format!("{ws}?wsTicket={}", ticket.ticket))
            .await
            .unwrap();
        let (client, events) = s1_client_core::net::DaemonClient::over(wire);
        assert_eq!(client.hello("peer").await.unwrap().daemon_name, "test");
        (client, events)
    };
    let (viewer, mut events) = connect().await;
    assert!(
        viewer
            .request::<s1_protocol::ops::AccessGet>(&s1_protocol::ops::Empty {})
            .await
            .unwrap()
            .network_access
            .locked
    );
    assert_eq!(
        viewer
            .request::<s1_protocol::ops::NetworkAccessConfigure>(
                &s1_protocol::remote::NetworkAccessOptions { enabled: true }
            )
            .await
            .unwrap_err()
            .code,
        ErrorCode::LocalOwnerRequired
    );
    remote_link.set_online(false).await;
    assert!(events.recv().await.is_none());
    assert!(viewer.hello("peer").await.is_err());
    assert!(http.get(&health).send().await.is_err());
    remote_link.set_online(true).await;
    assert_eq!(http.get(&health).send().await.unwrap().status(), 204);
    let (_reconnected, mut stream) = connect().await;
    let (_second, mut second_stream) = connect().await;
    let delegated = _reconnected
        .request::<s1_protocol::ops::PairIssue>(&s1_protocol::remote::PairOptions::default())
        .await;
    let delegated = delegated.unwrap();
    use s1_protocol::ops::{AccessGet, Empty, PairRevoke, SessionRevoke};
    let snapshot = _reconnected.request::<AccessGet>(&Empty {}).await.unwrap();
    assert!(snapshot.links.iter().any(|g| g.id == delegated.id));
    let current = snapshot.clients.iter().find(|c| c.current).unwrap();
    assert!(current.connected);
    for target in [
        s1_protocol::remote::SessionRevocation::Device {
            id: current.id.clone(),
        },
        s1_protocol::remote::SessionRevocation::Session {
            session_id: current.id.clone(),
        },
    ] {
        assert!(
            _reconnected
                .request::<SessionRevoke>(&target)
                .await
                .is_err()
        );
    }
    _reconnected
        .request::<PairRevoke>(&s1_protocol::remote::DeviceRef { id: delegated.id })
        .await
        .unwrap();
    assert!(
        _reconnected
            .request::<AccessGet>(&Empty {})
            .await
            .unwrap()
            .links
            .is_empty()
    );
    let devices = cli(vec!["devices".into(), "list".into()]).await;
    let id = devices.split_whitespace().next().unwrap();
    cli(vec!["devices".into(), "revoke".into(), id.to_owned()]).await;
    assert!(stream.recv().await.is_none());
    assert!(second_stream.recv().await.is_none());
    assert_eq!(
        http.post(format!("http://{address}{RPC_TICKET}"))
            .bearer_auth(&token.access_token)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );

    let read_only = cli(vec![
        "pair".into(),
        "--scope".into(),
        "orchestration:read".into(),
    ])
    .await;
    let read_code = read_only
        .lines()
        .find_map(|line| line.strip_prefix("Token: "))
        .unwrap();
    let mut exchange = Exchange::bootstrap(read_code.into(), "Read-only viewer".into());
    exchange.scope = Some("settings:write".into());
    let endpoint = format!("http://{address}{TOKEN}");
    assert_eq!(
        http.post(&endpoint)
            .form(&exchange)
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    exchange.scope = None;
    let read_token: SessionToken = http
        .post(&endpoint)
        .form(&exchange)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(read_token.scope, "orchestration:read");
    let read_ticket: Ticket = http
        .post(format!("http://{address}{RPC_TICKET}"))
        .bearer_auth(&read_token.access_token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let read_wire =
        s1_transport::websocket::connect(&format!("{ws}?wsTicket={}", read_ticket.ticket))
            .await
            .unwrap();
    let (reader, _frames) = s1_client_core::net::DaemonClient::over(read_wire);
    let hello = reader.hello("viewer").await.unwrap();
    let permissions = hello.session_access.unwrap();
    assert_eq!(
        permissions.level,
        s1_protocol::remote::AccessLevel::ReadOnly
    );
    assert!(!permissions.access_write && !permissions.access_read && !permissions.relay_read);
    assert!(
        !hello.settings_write
            && !hello.capabilities.preview_forward
            && !hello.capabilities.agent_browser
    );
    assert_eq!(
        reader
            .request::<s1_protocol::ops::ForwardOpen>(&s1_protocol::browser::ForwardPort {
                port: 1,
                stream: 1
            })
            .await
            .unwrap_err()
            .code,
        ErrorCode::InsufficientScope
    );
    let access = hello.forge_access.unwrap();
    assert!(!access.manage_links && !access.source_control);
    let target = s1_protocol::forge_list::ForgeListTarget {
        project_id: s1_protocol::ProjectId::from_raw("p"),
        host: "github.com".into(),
        repository: "a/repo".into(),
        number: std::num::NonZeroU32::MIN,
    };
    let pr = s1_protocol::review::PullRequestWrite {
        target: target.clone(),
        expected_head_sha: "a".repeat(40),
        change: s1_protocol::review::RunAction {
            action: s1_protocol::review::ReviewAction::Close,
            merge_method: None,
            expected_version: None,
        },
    };
    assert_eq!(
        reader
            .request::<s1_protocol::ops::ForgePullRequestRunAction>(&pr)
            .await
            .unwrap_err()
            .code,
        ErrorCode::InsufficientScope
    );
    let issue = s1_protocol::review::IssueWrite {
        target,
        change: s1_protocol::review::IssueCommentInput {
            body: "read only".into(),
        },
    };
    assert_eq!(
        reader
            .request::<s1_protocol::ops::ForgeIssueComment>(&issue)
            .await
            .unwrap_err()
            .code,
        ErrorCode::InsufficientScope
    );
    let watch = s1_protocol::pull_request::ThreadWatchPullRequestParams {
        target: s1_protocol::pull_request::panel::PullRequestPanelTarget {
            thread_id: s1_protocol::ThreadId::from_raw("read-only"),
            key: s1_protocol::pull_request::ThreadPullRequestKey {
                host: "github.com".into(),
                repository: "a/repo".into(),
                number: std::num::NonZeroU32::MIN,
            },
        },
        watching: true,
    };
    assert_eq!(
        reader
            .request::<s1_protocol::ops::ThreadWatchPullRequest>(&watch)
            .await
            .unwrap_err()
            .code,
        ErrorCode::InsufficientScope
    );
    assert!(hello.capabilities.environment_name);
    assert_eq!(
        s1_client_core::net::remote::RenameAccess::connected(&hello),
        s1_client_core::net::remote::RenameAccess::NoSettingsWrite
    );
    let patch = s1_protocol::settings::SettingsUpdateParams {
        environment_name: Some("Read only".into()),
        ..Default::default()
    };
    assert_eq!(
        reader
            .request::<s1_protocol::ops::SettingsUpdate>(&patch)
            .await
            .unwrap_err()
            .code,
        ErrorCode::InsufficientScope
    );
    let snapshot = reader
        .request::<s1_protocol::ops::EnvSubscribe>(&s1_protocol::ops::Empty {})
        .await
        .unwrap();
    assert!(snapshot.settings.provider_instances.is_empty());
    let refused = reader
        .request::<s1_protocol::ops::WorktreeCleanup>(&s1_protocol::ops::Empty {})
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::InsufficientScope);
    assert_eq!(refused.params["required_scope"], "environment:maintain");
    assert_eq!(
        reader
            .request::<AccessGet>(&Empty {})
            .await
            .unwrap_err()
            .code,
        ErrorCode::InsufficientScope
    );
    let _local_link = loopback::Loopback::start(&loopback_socket, local_socket.clone());
    let mut local = Client::connect(&loopback_socket);
    let pair = cli(vec!["pair".into()]).await;
    let code = pair
        .lines()
        .find_map(|l| l.strip_prefix("Token: "))
        .unwrap();
    let invite =
        s1_client_core::net::remote::preview(&format!("http://{address}/pair#token={code}"))
            .await
            .unwrap();
    let mut saved = s1_client_core::net::remote::confirm(invite, "Viewer".into())
        .await
        .unwrap();
    assert!(serde_json::to_value(&saved).unwrap()["proof_expires_at"].is_number());
    let (alternate_link, alternate) = loopback::Loopback::tcp(peer_address).await;
    let alternate_origin = format!("http://{alternate}");
    let grant = cli(vec!["pair".into()]).await;
    let code = grant
        .lines()
        .find_map(|l| l.strip_prefix("Token: "))
        .unwrap();
    let invite =
        s1_client_core::net::remote::preview(&format!("{alternate_origin}/pair#token={code}"))
            .await
            .unwrap();
    saved
        .keep_pairing(
            s1_client_core::net::remote::confirm(invite, "Alternate".into())
                .await
                .unwrap(),
        )
        .unwrap();
    alternate_link.set_online(false).await;
    let (handle, inbox) = s1_client_core::net::remote_channel();
    let (tx, rx) = mpsc::channel(128);
    let (wake, signal) = tokio::sync::watch::channel(s1_client_core::net::remote::Wake::default());
    tokio::spawn(s1_client_core::net::remote::supervise(
        saved, inbox, tx, signal,
    ));
    let mut remote = Client::with_updates(handle, rx);
    let mut peer = Client::connect(&peer_socket);
    local
        .until("local online", |c| c.link == Link::Online)
        .await;
    remote
        .until("remote online", |c| c.link == Link::Online)
        .await;
    peer.until("peer online", |c| c.link == Link::Online).await;
    assert_forwarding_route(&remote.handle).await;

    let params = ProjectCreateParams {
        workspace_root: workspace.path().display().to_string(),
        name: Some("Peer project".to_owned()),
        default_agent_id: None,
        tracked_folders: Vec::new(),
    };
    let peer_project = peer.handle.request::<ProjectCreate>(&params).await.unwrap();
    let thread = peer
        .handle
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: peer_project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Peer approval".into()),
            permission_mode: Some(PermissionMode::ApprovalRequired),
            model_id: Some("remote".into()),
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap();
    let id = thread.thread_id;
    assert_remote_asset(&remote.handle, &id, workspace.path()).await;
    remote.handle.watch(id.clone(), None);
    remote
        .until("initial peer thread", |c| c.store.thread(&id).is_some())
        .await;

    peer.handle.watch(id.clone(), None);
    peer.until("host-side thread", |c| c.store.thread(&id).is_some())
        .await;
    let accepted = remote.send(&id, "Check the proposed tool actions").await;
    remote
        .until("remote turn barrier", |c| {
            c.store.env().permissions().count() == 1
        })
        .await;
    let barrier = remote
        .store
        .env()
        .permissions()
        .next()
        .unwrap()
        .request_id
        .clone();
    remote_link.set_online(false).await;
    remote
        .until("remote offline", |c| matches!(c.link, Link::Offline(_)))
        .await;

    let local_project = local
        .handle
        .request::<ProjectCreate>(&params)
        .await
        .unwrap();
    assert_ne!(peer_project.project_id, local_project.project_id);
    local
        .until("local project", |c| {
            c.store
                .env()
                .projects()
                .any(|project| project.project_id == local_project.project_id)
        })
        .await;
    assert_eq!(local.store.env().projects().count(), 1);

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(30)).await;
    tokio::time::resume();
    peer.handle
        .request::<s1_protocol::ops::PermissionResolve>(
            &s1_protocol::ops::PermissionResolveParams {
                request_id: barrier.clone(),
                decision: s1_protocol::permission::Decision::AllowOnce,
            },
        )
        .await
        .unwrap();
    peer.until("peer approval", |c| {
        c.store.env().permissions().any(|p| p.request_id != barrier)
            && c.store.env().threads().any(|t| {
                t.parent_thread_id.as_ref() == Some(&id) && t.status == ThreadStatus::Completed
            })
    })
    .await;
    let request_id = peer
        .store
        .env()
        .permissions()
        .next()
        .unwrap()
        .request_id
        .clone();

    alternate_link.set_online(true).await;
    wake.send_modify(|v| v.revision += 1);
    remote
        .until("remote catch-up", |c| {
            c.link == Link::Online
                && c.store
                    .env()
                    .projects()
                    .any(|project| project.project_id == peer_project.project_id)
        })
        .await;
    remote
        .until("peer turn and approval", |c| {
            c.store
                .env()
                .permissions()
                .any(|p| p.request_id == request_id)
                && c.store.thread(&id).is_some_and(|thread| {
                    thread
                        .pending_permissions()
                        .iter()
                        .any(|p| p.request_id == request_id)
                        && thread.item(&accepted.item_id).is_some()
                })
        })
        .await;
    assert_eq!(
        remote.active_route.as_deref(),
        Some(alternate_origin.as_str())
    );
    assert_forwarding_route(&remote.handle).await;
    assert_eq!(remote.store.env().permissions().count(), 1);
    assert_eq!(
        remote
            .store
            .thread(&id)
            .unwrap()
            .pending_permissions()
            .len(),
        1
    );
    assert_eq!(
        remote
            .store
            .env()
            .threads()
            .filter(|t| t.parent_thread_id.as_ref() == Some(&id) && t.delegation_result.is_some())
            .count(),
        1
    );
    remote
        .handle
        .request::<s1_protocol::ops::PermissionResolve>(
            &s1_protocol::ops::PermissionResolveParams {
                request_id: request_id.clone(),
                decision: s1_protocol::permission::Decision::AllowOnce,
            },
        )
        .await
        .unwrap();
    remote
        .until("approval removed from both streams", |c| {
            c.store
                .env()
                .permissions()
                .all(|p| p.request_id != request_id)
                && c.store.thread(&id).is_some_and(|t| {
                    t.pending_permissions()
                        .iter()
                        .all(|p| p.request_id != request_id)
                })
        })
        .await;
    assert_eq!(remote.store.env().projects().count(), 1);
    assert!(
        remote.resumed_listings > 0,
        "reconnecting sent the whole sidebar"
    );
    remote
        .until("next approval on the alternate route", |c| {
            c.store
                .env()
                .permissions()
                .any(|p| p.request_id != request_id)
        })
        .await;
    let current_approval = remote
        .store
        .env()
        .permissions()
        .next()
        .unwrap()
        .request_id
        .clone();
    assert_ne!(current_approval, request_id);
    let full_before_switch = remote.full_listings;
    remote_link.set_online(true).await;
    wake.send_modify(|w| w.revision += 1);
    let preferred = format!("http://{address}");
    remote
        .until("preferred route recovered", |c| {
            c.active_route.as_ref() == Some(&preferred)
        })
        .await;
    assert_eq!(
        remote.full_listings, full_before_switch,
        "returning to the preferred route sent the whole sidebar"
    );
    assert!(remote.store.env().thread(&id).is_some());
    let pending = remote
        .store
        .env()
        .permissions()
        .map(|p| &p.request_id)
        .collect::<Vec<_>>();
    assert_eq!(pending, [&current_approval]);
    let epoch = remote.connection_epoch;
    let before = remote.links.len();
    wake.send_modify(|w| w.revision += 1);
    remote
        .until("healthy lease probed", |c| c.links.len() > before)
        .await;
    assert!(remote.links[before..].iter().all(|s| s == &Link::Online));
    assert_eq!(remote.connection_epoch, epoch);
}

#[cfg(unix)]
async fn check_maintenance_admission(http: &reqwest::Client, origin: &str, token: &str) {
    use s1_client_core::net::DaemonClient;
    use s1_protocol::ops::{DaemonInfoGet, DaemonUpdate, Empty, EnvSubscribe, Hello, HelloParams};
    use s1_protocol::remote::{
        MAINTENANCE, MAINTENANCE_VALUE, PROTOCOL_MAJOR, RPC_TICKET, Ticket, UpgradeQuery,
    };
    use s1_protocol::update::{DaemonUpdateParams, ProtocolMismatchData};
    use s1_protocol::{PROTOCOL_VERSION, ProtocolVersion};
    use s1_transport::websocket::{Error, connect};

    let wrong = ProtocolVersion {
        major: PROTOCOL_VERSION.major + 1,
        minor: 0,
    };
    let ticket = |major: u16, maintenance: bool| {
        let request = http
            .post(format!("{origin}{RPC_TICKET}"))
            .bearer_auth(token)
            .header(PROTOCOL_MAJOR, major);
        if maintenance {
            request.header(MAINTENANCE, MAINTENANCE_VALUE)
        } else {
            request
        }
    };
    assert_eq!(
        ticket(wrong.major, false).send().await.unwrap().status(),
        426
    );
    let normal: Ticket = ticket(PROTOCOL_VERSION.major, false)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let maintenance: Ticket = ticket(wrong.major, true)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let upgrade = |ticket: &Ticket, maintenance, major| {
        let query = UpgradeQuery {
            ws_ticket: ticket.ticket.clone(),
            dpop: None,
            protocol_major: Some(major),
            environment_id: None,
            maintenance,
        };
        let query = serde_urlencoded::to_string(query).unwrap();
        format!(
            "ws://{}/ws?{query}",
            origin.strip_prefix("http://").unwrap()
        )
    };
    for (url, status) in [
        (upgrade(&normal, false, wrong.major), 426),
        (upgrade(&normal, true, wrong.major), 401),
        (upgrade(&maintenance, false, PROTOCOL_VERSION.major), 401),
    ] {
        assert!(
            matches!(connect(&url).await, Err(Error::Http(reply)) if reply.status().as_u16() == status)
        );
    }

    let wire = connect(&upgrade(&maintenance, true, wrong.major))
        .await
        .unwrap();
    let (client, _events) = DaemonClient::over(wire);
    assert_eq!(
        client
            .request::<DaemonInfoGet>(&Empty {})
            .await
            .unwrap_err()
            .code,
        ErrorCode::HandshakeRequired
    );
    let error = client
        .request::<Hello>(&HelloParams {
            version: wrong,
            client_name: "test".into(),
            client_version: "2.0.0".into(),
            joins_parts: false,
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ProtocolMismatch);
    let data = ProtocolMismatchData::from_error(error).unwrap();
    assert_eq!(data.protocol_version, PROTOCOL_VERSION);
    assert_eq!(
        client
            .request::<DaemonInfoGet>(&Empty {})
            .await
            .unwrap()
            .daemon_version,
        data.daemon_version
    );
    let update = client
        .request::<DaemonUpdate>(&DaemonUpdateParams {
            target_version: "9.0.0".into(),
            stage_only: false,
            channel: None,
        })
        .await
        .unwrap_err();
    assert_eq!(update.code, ErrorCode::UpdateUnsupported);
    assert_eq!(
        client
            .request::<EnvSubscribe>(&Empty {})
            .await
            .unwrap_err()
            .code,
        ErrorCode::HandshakeRequired
    );
    client.hello("same major").await.unwrap();
    assert_eq!(
        client
            .request::<EnvSubscribe>(&Empty {})
            .await
            .unwrap_err()
            .code,
        ErrorCode::HandshakeRequired
    );
}

#[cfg(feature = "fake-agent")]
#[tokio::test]
async fn saved_direct_and_connect_routes_fail_over_and_resume_the_preferred_socket() {
    use s1_client_core::net::{remote, remote_channel, with_application_home};
    #[derive(serde::Deserialize)]
    struct Fixture {
        viewer: std::path::PathBuf,
        connect: String,
        link: String,
    }
    let Ok(fixture) = std::env::var("S1_CONNECT_ROUTE_FIXTURE") else {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/connect/peers.mjs");
        let status = tokio::process::Command::new("node")
            .arg(script)
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "saved_direct_and_connect_routes_fail_over_and_resume_the_preferred_socket",
            ])
            .env("S1_CONNECT_TEST_BINARY", env!("CARGO_BIN_EXE_s1-daemon"))
            .status()
            .await
            .unwrap();
        assert!(status.success());
        return;
    };
    let info: Fixture = serde_json::from_str(&fixture).unwrap();
    let link = url::Url::parse(&info.link).unwrap();
    let target = link.socket_addrs(|| None).unwrap()[0];
    let (direct, address) = loopback::Loopback::tcp(target).await;
    let direct_origin = format!("http://{address}");
    let invitation = format!("{direct_origin}/pair#{}", link.fragment().unwrap());
    with_application_home(info.viewer.clone(), async {
        let invite = remote::preview(&invitation).await.unwrap();
        let entry = remote::confirm(invite, "Direct viewer".into())
            .await
            .unwrap();
        let entry = remote::save_pairing(&entry).await.unwrap();
        let (handle, inbox) = remote_channel();
        let (updates, rx) = mpsc::channel(128);
        let (wake, signal) = tokio::sync::watch::channel(remote::Wake::default());
        let task = tokio::spawn(with_application_home(
            info.viewer.clone(),
            remote::supervise(entry, inbox, updates, signal),
        ));
        let mut client = Client::with_updates(handle, rx);
        client
            .until("direct session ready", |c| {
                c.active_route.as_ref() == Some(&direct_origin)
            })
            .await;
        let machine = client.remote_label.clone();
        let rename = async |name: &str, handle: &SessionHandle| {
            remote::RenameAccess::Allowed
                .rename(name.into(), async |patch| {
                    handle
                        .request::<s1_protocol::ops::SettingsUpdate>(&patch)
                        .await
                })
                .await
                .unwrap();
        };
        rename("Renamed host", &client.handle).await;
        client
            .until("new host name on the direct route", |c| {
                c.remote_label == "Renamed host"
            })
            .await;
        direct.set_online(false).await;
        client
            .until("managed tunnel session ready", |c| {
                c.active_route.as_ref() == Some(&info.connect)
            })
            .await;
        assert_forwarding_route(&client.handle).await;
        assert_eq!(client.remote_label, "Renamed host");
        assert_eq!(remote::load().await.unwrap()[0].label, "Renamed host");
        rename("", &client.handle).await;
        client
            .until("machine name on the relay route", |c| {
                c.remote_label == machine
            })
            .await;
        direct.set_online(true).await;
        wake.send_modify(|w| w.revision += 1);
        client
            .until("direct route restored", |c| {
                c.active_route.as_ref() == Some(&direct_origin)
            })
            .await;
        drop((client, wake));
        task.abort();
        let _ = task.await;
    })
    .await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_route_order_moves_a_live_connection_to_the_best_answering_route() {
    let home = tempfile::tempdir().unwrap();
    let viewer = tempfile::tempdir().unwrap();
    let socket = home.path().join("d.sock");
    let (_daemon, address) = Daemon::start_remote(&home.path().join("s1.db"), &socket);
    let mut local = Client::connect(&socket);
    local.until("local", |c| c.link == Link::Online).await;
    let work = async {
        let mut ways = Vec::new();
        let mut routes = Vec::new();
        let mut id = String::new();
        for _ in 0..3 {
            let (way, proxy) = loopback::Loopback::tcp(address).await;
            let blank = Default::default();
            let code = local
                .handle
                .request::<PairIssue>(&blank)
                .await
                .unwrap()
                .code;
            let pairing = format!("http://{proxy}/pair#token={code}");
            let invite = remote::preview(&pairing).await.unwrap();
            let paired = remote::confirm(invite, "Viewer".into()).await.unwrap();
            id = remote::save_pairing(&paired).await.unwrap().id;
            ways.push(way);
            routes.push(format!("http://{proxy}"));
        }
        let order = async |places: [usize; 3], live: bool| {
            let order = places.map(|place| routes[place].clone()).to_vec();
            remote::edit(&id, remote::CatalogEdit::Order(order), live)
                .await
                .unwrap_or_else(|_| panic!("the order was refused"))
        };
        let entry = order([0, 1, 2], false).await;
        let (handle, inbox) = s1_client_core::net::remote_channel();
        let (updates, rx) = mpsc::channel(128);
        let (wake, signal) = tokio::sync::watch::channel(remote::Wake::default());
        let task = tokio::spawn(s1_client_core::net::with_application_home(
            viewer.path().to_owned(),
            remote::supervise(entry, inbox, updates, signal),
        ));
        let mut client = Client::with_updates(handle, rx);
        let first = |c: &Client| c.active_route.as_ref() == Some(&routes[0]);
        client.until("the first route", first).await;
        client.links.clear();

        ways[2].set_online(false).await;
        order([2, 1, 0], true).await;
        wake.send_modify(remote::Wake::reread);
        let second = |c: &Client| c.active_route.as_ref() == Some(&routes[1]);
        client.until("the best route that answers", second).await;
        ways[2].set_online(true).await;
        order([2, 0, 1], true).await;
        wake.send_modify(remote::Wake::reread);
        let third = |c: &Client| c.active_route.as_ref() == Some(&routes[2]);
        client.until("the route that came back", third).await;

        assert!(client.links.iter().all(|link| *link == Link::Online));
        let to = |place: usize| (routes[2].clone(), routes[place].clone());
        assert_eq!(client.switching, [to(1), to(2)]);
        assert_eq!(client.full_listings, 1);
        drop((client, wake));
        task.abort();
    };
    s1_client_core::net::with_application_home(viewer.path().to_owned(), work).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_upload_resumes_after_a_lost_connection_and_reaches_the_chat_unchanged() {
    let home = tempfile::tempdir().unwrap();
    let viewer = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let socket = home.path().join("d.sock");
    let (_daemon, address) = Daemon::start_remote(&home.path().join("s1.db"), &socket);
    let (link, proxy) = loopback::Loopback::tcp(address).await;
    let mut local = Client::connect(&socket);
    local.until("local", |c| c.link == Link::Online).await;
    let code = local
        .handle
        .request::<PairIssue>(&Default::default())
        .await
        .unwrap()
        .code;
    let (handle, inbox) = s1_client_core::net::remote_channel();
    let (updates, rx) = mpsc::channel(128);
    let (wake, signal) = tokio::sync::watch::channel(remote::Wake::default());
    let connection = async move {
        let pairing = format!("http://{proxy}/pair#token={code}");
        let invite = remote::preview(&pairing).await.unwrap();
        let saved = remote::confirm(invite, "Viewer".into()).await.unwrap();
        remote::supervise(saved, inbox, updates, signal).await;
    };
    let viewer_home = viewer.path().to_owned();
    tokio::spawn(s1_client_core::net::with_application_home(
        viewer_home,
        connection,
    ));
    let mut client = Client::with_updates(handle, rx);
    client.until("online", |c| c.link == Link::Online).await;

    let picture: Arc<Vec<u8>> = Arc::new((0..6 << 20).map(|at: u32| (at % 251) as u8).collect());
    let sending = |name: &str| remote::Sending {
        file: Attachment {
            kind: AttachmentKind::Image,
            id: "local-1".into(),
            name: name.into(),
            mime_type: "image/png".into(),
            size_bytes: picture.len() as u64,
            source: None,
        },
        source: s1_client_core::source::Source::Memory(picture.clone()),
        partial: None,
        urgent: Arc::default(),
    };
    let halfway = tokio::sync::Notify::new();
    let seen = std::sync::Mutex::new(Vec::new());
    let handle = client.handle.clone();
    let mut upload = std::pin::pin!(handle.upload(sending("shot.png"), |partial| {
        let received = partial.covered.received();
        if received > 512 * 1024 {
            halfway.notify_one();
        }
        let grant = partial.grant.attachment.id.clone();
        seen.lock().unwrap().push((grant, received));
    }));
    tokio::select! {
        _ = &mut upload => panic!("the upload finished before the connection was cut"),
        () = halfway.notified() => (),
    }
    let before = seen.lock().unwrap().len();
    link.set_online(false).await;
    client
        .until("offline", |c| matches!(c.link, Link::Offline(_)))
        .await;
    link.set_online(true).await;
    wake.send_modify(remote::Wake::restart);
    let online = client.until("online again", |c| c.link == Link::Online);
    let (stored, ()) = tokio::join!(upload, online);
    let stored = stored.unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(seen.len() > before);
    assert!(seen.iter().all(|(grant, _)| *grant == stored.id));
    assert!(seen.is_sorted_by_key(|(_, received)| *received), "{seen:?}");

    let thread = chat(&client, workspace.path()).await;
    let image = send_image(&mut client, &thread, stored.clone()).await;
    assert_ne!(image, stored.id);
    client
        .handle
        .request::<AttachmentDiscard>(&AttachmentDiscardParams {
            attachment_ids: vec![stored.id.clone()],
        })
        .await
        .unwrap();
    let read = |thread_id: Option<&ThreadId>, attachment_id: &str| AttachmentImageParams {
        thread_id: thread_id.cloned(),
        attachment_id: attachment_id.into(),
    };
    let pending = read(None, &stored.id);
    let pending = client.handle.request::<AttachmentImageRead>(&pending).await;
    assert_eq!(pending.unwrap_err().code, ErrorCode::NotFound);
    let existing = Attachment {
        id: image.clone(),
        ..stored
    };
    assert_eq!(
        send_image(&mut client, &thread, existing.clone()).await,
        image
    );
    let elsewhere = tempfile::tempdir().unwrap();
    let other = chat(&client, elsewhere.path()).await;
    let refused = client
        .handle
        .request::<MessageSend>(&MessageSendParams {
            thread_id: other,
            client_msg_id: ClientMsgId::new(),
            text: "Reuse".into(),
            attachments: vec![existing],
            follow_up: None,
            title_seed: None,
            fresh_context: false,
            context: None,
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::AttachmentRejected);
    let sent = read(Some(&thread), &image);
    let sent = client.handle.request::<AttachmentImageRead>(&sent).await;
    assert!(
        base64::engine::general_purpose::STANDARD
            .decode(sent.unwrap().data_base64)
            .is_ok_and(|bytes| bytes == *picture)
    );

    assert_eq!(
        (local.handle.upload_lanes(), client.handle.upload_lanes()),
        (1, 3)
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_large_file_on_this_machine_reaches_the_chat_unchanged() {
    let home = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let socket = home.path().join("d.sock");
    let (_daemon, _address) = Daemon::start_remote(&home.path().join("s1.db"), &socket);
    let mut client = Client::connect(&socket);
    client.until("online", |c| c.link == Link::Online).await;

    let film: Vec<u8> = (0..24 << 20).map(|at: u32| (at % 251) as u8).collect();
    let path = workspace.path().join("demo.mov");
    std::fs::write(&path, &film).unwrap();
    let film = Arc::new(film);
    let sources = [
        s1_client_core::source::Source::open(path.clone()).unwrap(),
        s1_client_core::source::Source::Memory(film.clone()),
    ];
    let mut stored = Vec::new();
    for source in sources {
        let sending = remote::Sending {
            file: Attachment {
                kind: AttachmentKind::File,
                id: "local-1".into(),
                name: "demo.mov".into(),
                mime_type: "video/quicktime".into(),
                size_bytes: source.size(),
                source: None,
            },
            source,
            partial: None,
            urgent: Arc::default(),
        };
        stored.push(client.handle.upload(sending, |_| ()).await.unwrap());
    }

    for attachment in stored {
        let project = tempfile::tempdir().unwrap();
        let thread = chat(&client, project.path()).await;
        let sent = send_image(&mut client, &thread, attachment.clone()).await;
        assert_ne!(sent, attachment.id);
        let kept = find(home.path(), &sent).expect("the chat keeps the file");
        assert!(std::fs::read(kept).unwrap() == *film);
    }
    assert!(std::fs::read(&path).unwrap() == *film);
}

#[cfg(unix)]
fn find(dir: &Path, id: &str) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        if path.is_dir() {
            return find(&path, id);
        }
        let name = entry.file_name();
        name.to_string_lossy().starts_with(id).then_some(path)
    })
}

#[cfg(unix)]
async fn chat(client: &Client, workspace: &Path) -> ThreadId {
    let project = client
        .handle
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: workspace.display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    let create = serde_json::json!({ "project_id": project.project_id, "agent_id": "fake" });
    client
        .handle
        .request::<ThreadCreate>(&serde_json::from_value(create).unwrap())
        .await
        .unwrap()
        .thread_id
}

#[cfg(unix)]
async fn send_image(client: &mut Client, thread: &ThreadId, image: Attachment) -> String {
    use s1_protocol::context::{ContextRecord, MessageContext};
    client.handle.watch(thread.clone(), None);
    let record = ContextRecord::for_attachment("inline".into(), &image);
    let accepted = client
        .handle
        .request::<MessageSend>(&MessageSendParams {
            follow_up: None,
            title_seed: None,
            thread_id: thread.clone(),
            client_msg_id: ClientMsgId::new(),
            text: format!("What is this? {}", record.reference()),
            fresh_context: false,
            context: Some(MessageContext::new(vec![record])),
            attachments: vec![image],
        })
        .await
        .unwrap();
    let sent = |c: &Client| {
        let state = c.store.thread(thread)?;
        let item = state.item(&accepted.item_id).or_else(|| {
            state
                .queued_messages()
                .iter()
                .find(|item| accepted.queued && item.item_id == accepted.item_id)
        })?;
        match &item.body {
            ItemBody::UserMsg {
                attachments,
                context,
                ..
            } => {
                let file = attachments.first()?;
                let record = &context.as_ref().unwrap().records[0];
                assert_eq!(record.context_id(), "inline");
                assert_eq!(record.attachment_id(), Some(file.id.as_str()));
                Some(file.id.clone())
            }
            _other => None,
        }
    };
    client
        .until("the message with its image", |c| sent(c).is_some())
        .await;
    sent(client).unwrap()
}

#[cfg(unix)]
#[path = "session/peers.rs"]
mod peers;
