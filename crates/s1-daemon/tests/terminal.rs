use std::sync::Arc;
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::agent::launcher::Launcher;
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::store::Store;
use s1_protocol::ErrorCode;
use s1_protocol::ids::TerminalId;
use s1_protocol::model::AgentKind;
use s1_protocol::ops::{
    ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams, ThreadDelete, ThreadRef,
    ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::ops::{TerminalAttach, TerminalClose, TerminalList, TerminalOpen, TerminalWrite};
#[cfg(unix)]
use s1_protocol::ops::{TerminalDetach, TerminalResize};
use s1_protocol::rpc::EventFrame;
#[cfg(unix)]
use s1_protocol::terminal::TerminalResizeParams;
use s1_protocol::terminal::{
    TerminalAttachParams, TerminalAttachment, TerminalEvent, TerminalOpenParams, TerminalRef,
    TerminalSummary, TerminalWriteParams,
};
use s1_protocol::{ProjectSummary, ThreadSummary};
use s1_provider::fake::FakeProvider;
use s1_provider::{AgentRegistry, AgentSpec, Env};
use s1_transport::Connection;
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(15);

struct Harness {
    engine: Arc<Engine>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    project: ProjectSummary,
    _home: tempfile::TempDir,
    _project_dir: tempfile::TempDir,
}

fn launcher(home: &std::path::Path) -> Arc<Launcher> {
    #[cfg(unix)]
    let env: Env = [
        ("SHELL", "/bin/sh"),
        ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
        ("HOME", &home.display().to_string()),
        ("LANG", "en_US.UTF-8"),
        ("PS1", "$ "),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    #[cfg(windows)]
    let env = {
        let system_root = std::env::var_os("SystemRoot").expect("Windows system root");
        let cmd = std::path::PathBuf::from(system_root).join(r"System32\cmd.exe");
        Env::from([
            ("COMSPEC".into(), cmd.display().to_string()),
            ("HOME".into(), home.display().to_string()),
            ("PROMPT".into(), "$G".into()),
            ("S1_TERMINAL_TEST".into(), "hello".into()),
        ])
    };
    Arc::new(
        Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("fake", "Fake", AgentKind::Fake, "fake")),
            env,
        )
        .with_provider(AgentKind::Fake, Arc::new(FakeProvider::new(Duration::ZERO))),
    )
}

fn connect(engine: &Arc<Engine>) -> (DaemonClient, mpsc::UnboundedReceiver<EventFrame>) {
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    DaemonClient::over(Connection::new(client_io))
}

async fn setup() -> Harness {
    let home = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, launcher(home.path()), "test");
    let (client, events) = connect(&engine);
    client.hello("terminal").await.unwrap();
    let project_dir = tempfile::tempdir().unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: project_dir.path().display().to_string(),
            name: None,
            default_agent_id: None,
            tracked_folders: Vec::new(),
        })
        .await
        .unwrap();
    Harness {
        engine,
        client,
        events,
        project,
        _home: home,
        _project_dir: project_dir,
    }
}

async fn create_thread(h: &Harness) -> ThreadSummary {
    h.client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("terminal".into()),
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap()
}

async fn open(client: &DaemonClient, thread: &ThreadSummary) -> TerminalSummary {
    client
        .request::<TerminalOpen>(&TerminalOpenParams {
            thread_id: thread.thread_id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap()
}

async fn attach(client: &DaemonClient, id: &TerminalId, after: Option<u64>) -> TerminalAttachment {
    client
        .request::<TerminalAttach>(&TerminalAttachParams {
            terminal_id: id.clone(),
            after,
        })
        .await
        .unwrap()
}

async fn write(client: &DaemonClient, id: &TerminalId, data: &str) {
    client
        .request::<TerminalWrite>(&TerminalWriteParams {
            terminal_id: id.clone(),
            data: data.into(),
        })
        .await
        .unwrap();
}

struct Screen {
    text: String,
    cursor: u64,
}

impl Screen {
    fn from(attachment: &TerminalAttachment) -> Self {
        Self {
            text: attachment.data.clone(),
            cursor: attachment.end(),
        }
    }
}

async fn output_until(
    events: &mut mpsc::UnboundedReceiver<EventFrame>,
    id: &TerminalId,
    screen: &mut Screen,
    needle: &str,
) {
    tokio::time::timeout(WAIT, async {
        while !screen.text.contains(needle) {
            let frame = events.recv().await.expect("event stream ended");
            if let Some((terminal, TerminalEvent::Output { data })) = frame.terminal_event()
                && &terminal == id
            {
                assert_eq!(frame.seq, screen.cursor + data.len() as u64);
                screen.cursor = frame.seq;
                screen.text.push_str(&data);
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {needle:?}; saw {:?}", screen.text));
}

async fn exit_code(events: &mut mpsc::UnboundedReceiver<EventFrame>, id: &TerminalId) -> i32 {
    tokio::time::timeout(WAIT, async {
        loop {
            let frame = events.recv().await.expect("event stream ended");
            if let Some((terminal, TerminalEvent::Exited { code })) = frame.terminal_event()
                && &terminal == id
            {
                return code;
            }
        }
    })
    .await
    .expect("timed out waiting for exit")
}

#[cfg(unix)]
#[tokio::test]
async fn the_shared_terminal_fits_every_attached_viewer_until_it_leaves() {
    let h = setup().await;
    let thread = create_thread(&h).await;
    let id = open(&h.client, &thread).await.terminal_id;
    let (peer, _events) = connect(&h.engine);
    peer.hello("second screen").await.unwrap();
    let resize = async |client: &DaemonClient, cols, rows| {
        client
            .request::<TerminalResize>(&TerminalResizeParams {
                terminal_id: id.clone(),
                cols,
                rows,
            })
            .await
            .unwrap();
    };
    attach(&h.client, &id, None).await;
    resize(&h.client, 72, 42).await;
    attach(&peer, &id, None).await;
    resize(&peer, 130, 24).await;
    assert_eq!(h.engine.terminals().size(&id).unwrap(), (72, 24));
    attach(&h.client, &id, Some(0)).await;
    resize(&peer, 144, 31).await;
    assert_eq!(h.engine.terminals().size(&id).unwrap(), (72, 31));
    h.client
        .request::<TerminalDetach>(&TerminalRef {
            terminal_id: id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(h.engine.terminals().size(&id).unwrap(), (144, 31));
    resize(&h.client, 40, 18).await;
    assert_eq!(h.engine.terminals().size(&id).unwrap(), (144, 31));
    let (input, socket) = tokio::io::duplex(1 << 20);
    let handler = tokio::spawn(handle_connection(h.engine.clone(), Connection::new(socket)));
    let (transient, _events) = DaemonClient::over(Connection::new(input));
    transient.hello("temporary window").await.unwrap();
    attach(&transient, &id, None).await;
    resize(&transient, 50, 19).await;
    assert_eq!(h.engine.terminals().size(&id).unwrap(), (50, 19));
    handler.abort();
    assert!(handler.await.unwrap_err().is_cancelled());
    assert_eq!(h.engine.terminals().size(&id).unwrap(), (144, 31));
    peer.request::<TerminalClose>(&TerminalRef { terminal_id: id })
        .await
        .unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn terminal_runs_commands_replays_resizes_and_closes() {
    let mut h = setup().await;
    let thread = create_thread(&h).await;
    let summary = open(&h.client, &thread).await;
    let id = summary.terminal_id.clone();
    assert_eq!(summary.thread_id, thread.thread_id);
    assert_eq!(summary.cwd, h.project.workspace_root);
    assert_eq!(summary.exited, None);

    let first = attach(&h.client, &id, None).await;
    assert_eq!(first.start, 0);
    let mut screen = Screen::from(&first);
    write(
        &h.client,
        &id,
        "printf 'mark%s\\n' 42; printf '%s\\n' \"$TERM\" \"$PWD\"\n",
    )
    .await;
    output_until(&mut h.events, &id, &mut screen, "mark42").await;
    output_until(&mut h.events, &id, &mut screen, "xterm-256color").await;

    write(&h.client, &id, "printf 'caf\\303\\251 %s\\n' done\n").await;
    output_until(&mut h.events, &id, &mut screen, "café done").await;

    h.client
        .request::<TerminalResize>(&TerminalResizeParams {
            terminal_id: id.clone(),
            cols: 101,
            rows: 33,
        })
        .await
        .unwrap();
    assert_eq!(h.engine.terminals().size(&id).unwrap(), (101, 33));
    write(&h.client, &id, "stty size\n").await;
    output_until(&mut h.events, &id, &mut screen, "33 101").await;

    write(&h.client, &id, "tr a-z A-Z\n").await;
    write(&h.client, &id, "ping\n").await;
    output_until(&mut h.events, &id, &mut screen, "PING").await;
    let listed = h
        .client
        .request::<TerminalList>(&ThreadRef {
            thread_id: thread.thread_id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].terminal_id, id);
    assert_eq!(listed[0].process.as_deref(), Some("tr"));
    write(&h.client, &id, "\u{4}").await;

    h.client
        .request::<TerminalDetach>(&TerminalRef {
            terminal_id: id.clone(),
        })
        .await
        .unwrap();
    let again = attach(&h.client, &id, None).await;
    assert!(again.reset);
    assert!(again.data.contains("mark42"));
    assert!(again.data.contains("café done"));
    let resumed = attach(&h.client, &id, Some(first.end())).await;
    assert!(!resumed.reset);
    assert_eq!(resumed.start, first.end());
    assert!(resumed.data.contains("mark42"));

    let (other, mut other_events) = connect(&h.engine);
    other.hello("terminal-reconnect").await.unwrap();
    let reconnected = attach(&other, &id, None).await;
    assert!(reconnected.data.contains("PING"));
    let mut other_screen = Screen::from(&reconnected);
    write(&other, &id, "printf 'after%s\\n' reconnect\n").await;
    output_until(&mut other_events, &id, &mut other_screen, "afterreconnect").await;

    h.client
        .request::<TerminalClose>(&TerminalRef {
            terminal_id: id.clone(),
        })
        .await
        .unwrap();
    exit_code(&mut other_events, &id).await;
    let listed = h
        .client
        .request::<TerminalList>(&ThreadRef {
            thread_id: thread.thread_id.clone(),
        })
        .await
        .unwrap();
    assert!(listed.is_empty());
    let err = h
        .client
        .request::<TerminalWrite>(&TerminalWriteParams {
            terminal_id: id.clone(),
            data: "ls\n".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn shell_exit_is_reported_and_kept_for_replay() {
    let mut h = setup().await;
    let thread = create_thread(&h).await;
    let id = open(&h.client, &thread).await.terminal_id;
    let mut screen = Screen::from(&attach(&h.client, &id, None).await);
    #[cfg(unix)]
    let (command, marker) = ("printf 'bye%s\\n' now; exit 3\n", "byenow");
    #[cfg(windows)]
    let (command, marker) = ("echo bye%S1_TERMINAL_TEST% & exit 3\r", "byehello");
    write(&h.client, &id, command).await;
    output_until(&mut h.events, &id, &mut screen, marker).await;
    assert_eq!(exit_code(&mut h.events, &id).await, 3);

    let listed = h
        .client
        .request::<TerminalList>(&ThreadRef {
            thread_id: thread.thread_id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(listed[0].exited, Some(3));
    let replay = attach(&h.client, &id, None).await;
    assert_eq!(replay.terminal.exited, Some(3));
    assert!(replay.data.contains(marker));
}

#[tokio::test]
async fn deleting_or_archiving_the_thread_kills_its_terminals() {
    let mut h = setup().await;
    let doomed = create_thread(&h).await;
    let archived = create_thread(&h).await;
    let kept = create_thread(&h).await;
    let doomed_id = open(&h.client, &doomed).await.terminal_id;
    let archived_id = open(&h.client, &archived).await.terminal_id;
    let kept_id = open(&h.client, &kept).await.terminal_id;
    attach(&h.client, &doomed_id, None).await;
    attach(&h.client, &archived_id, None).await;

    h.client
        .request::<ThreadDelete>(&ThreadRef {
            thread_id: doomed.thread_id.clone(),
        })
        .await
        .unwrap();
    exit_code(&mut h.events, &doomed_id).await;
    assert!(h.engine.terminals().list(&doomed.thread_id).is_empty());

    h.client
        .request::<ThreadUpdate>(&ThreadUpdateParams {
            archived: Some(true),
            ..ThreadUpdateParams::new(archived.thread_id.clone())
        })
        .await
        .unwrap();
    exit_code(&mut h.events, &archived_id).await;
    assert!(h.engine.terminals().list(&archived.thread_id).is_empty());

    let kept_list = h.engine.terminals().list(&kept.thread_id);
    assert_eq!(kept_list.len(), 1);
    assert_eq!(kept_list[0].terminal_id, kept_id);
    h.engine.shutdown().await;
    assert!(h.engine.terminals().list(&kept.thread_id).is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn setup_runs_the_selected_command_in_its_own_terminal_and_leaves_after_success() {
    use s1_protocol::onboarding::{SetupTerminal, TerminalStep};
    use s1_protocol::ops::ProviderSetupTerminal;
    use s1_protocol::terminal::ProviderLoginParams;
    let home = tempfile::tempdir().unwrap();
    let shell = s1_provider::testing::install_script(
        home.path(),
        "shell",
        "#!/bin/sh\nread -r line\nprintf 'ran: %s\\n' \"$line\"\n",
    );
    let mut env = launcher(home.path()).env().clone();
    env.insert("SHELL".into(), shell.display().to_string());
    let engine = Engine::new(
        Arc::new(Store::open_in_memory().unwrap()),
        Arc::new(Launcher::new(AgentRegistry::builtin(), env)),
        "welcome",
    );
    let (client, mut events) = connect(&engine);
    client.hello("welcome").await.unwrap();
    engine.set_paths(s1_daemon::engine::DaemonPaths {
        home: home.path().to_owned(),
        ..Default::default()
    });
    let pi_menu = home.path().join("pi-sign-in.mjs");
    let pi_sign_in = format!("pi --extension {}", pi_menu.display());
    let (download, run) = s1_claude::setup::INSTALL.split_once(" | ").unwrap();
    let install =
        format!(r#"/bin/sh -c 'script="$({download})" && printf "%s\n" "$script" | {run}'"#);
    for (agent, step, expected) in [
        ("claude", TerminalStep::TerminalInstall, &install[..]),
        ("claude", TerminalStep::TerminalSignIn, "claude auth login"),
        ("pi", TerminalStep::TerminalSignIn, &pi_sign_in),
    ] {
        let terminal = client
            .request::<ProviderSetupTerminal>(&SetupTerminal {
                terminal: ProviderLoginParams {
                    instance_id: agent.into(),
                    cols: 400,
                    rows: 24,
                },
                step,
            })
            .await
            .unwrap();
        let id = terminal.terminal_id;
        let mut screen = Screen::from(&attach(&client, &id, None).await);
        let ran = format!("ran: {expected} && exit");
        output_until(&mut events, &id, &mut screen, &ran).await;
        client
            .request::<TerminalClose>(&TerminalRef { terminal_id: id })
            .await
            .unwrap();
    }
    assert!(pi_menu.is_file());
}

#[cfg(windows)]
#[tokio::test]
async fn conpty_runs_a_command_and_closes() {
    let mut h = setup().await;
    let thread = create_thread(&h).await;
    let summary = open(&h.client, &thread).await;
    assert_eq!(summary.cwd, h.project.workspace_root);
    let id = summary.terminal_id;
    let mut screen = Screen::from(&attach(&h.client, &id, None).await);
    output_until(&mut h.events, &id, &mut screen, ">").await;
    write(&h.client, &id, "echo conpty-%S1_TERMINAL_TEST%\r").await;
    output_until(&mut h.events, &id, &mut screen, "conpty-hello").await;

    h.client
        .request::<TerminalClose>(&TerminalRef {
            terminal_id: id.clone(),
        })
        .await
        .unwrap();
    exit_code(&mut h.events, &id).await;
    let list = h
        .client
        .request::<TerminalList>(&ThreadRef {
            thread_id: thread.thread_id,
        })
        .await
        .unwrap();
    assert!(list.is_empty());
    let err = h
        .client
        .request::<TerminalWrite>(&TerminalWriteParams {
            terminal_id: id,
            data: "echo closed\r".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}
