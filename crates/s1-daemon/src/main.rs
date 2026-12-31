mod cli;

#[cfg(all(debug_assertions, feature = "dev-ws"))]
use cli::dev_ws;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::Context;
use clap::{Parser, Subcommand, ValueEnum};
use s1_daemon::agent::launcher::Launcher;
use s1_daemon::engine::{DaemonPaths, Engine, RESTART_EXIT_STATUS};
use s1_daemon::rpc::server;
use s1_daemon::service::{self, ServiceCommand, update};
use s1_daemon::settings::SettingsStore;
use s1_daemon::store::Store;
use s1_protocol::model::AgentKind;
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::AgentRegistry;
use s1_transport::{LocalListener, default_socket_path};

const HANDOFF_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Parser)]
#[command(name = "s1-daemon", version = update::VERSION, about = "Headless s1code daemon")]
struct Cli {
    #[arg(long, env = "S1_HOME", global = true)]
    home: Option<PathBuf>,
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(hide = true)]
    AcpMcpStdio,
    #[command(about = "Run the daemon in this terminal")]
    Serve {
        #[cfg(all(debug_assertions, feature = "dev-ws"))]
        #[arg(long)]
        dev_ws: bool,
        #[arg(long)]
        supervised: bool,
        #[arg(long, requires = "supervised")]
        app: Option<PathBuf>,
        #[arg(long, env = "S1_REMOTE_BIND")]
        remote_bind: Option<std::net::SocketAddr>,
    },
    #[command(hide = true)]
    ServiceLauncher {
        #[arg(long, env = "S1_REMOTE_BIND")]
        remote_bind: Option<std::net::SocketAddr>,
        #[arg(
            long,
            conflicts_with = "remote_bind",
            help = "Install the launcher first, for a host without a service manager"
        )]
        detached: bool,
    },
    #[command(hide = true)]
    ServicePreflight {
        #[arg(long)]
        database_path: PathBuf,
        #[arg(long)]
        launcher_protocol: u32,
    },
    #[command(about = "Stop the running daemon and its local tasks")]
    Stop,
    #[command(subcommand, about = "Manage the daemon as a user service")]
    Service(ServiceCommand),
    #[command(about = "Create a one-time link that adds this machine to another device")]
    Pair(cli::remote::Pair),
    #[command(
        subcommand,
        about = "List or remove the devices that can use this machine"
    )]
    Devices(cli::remote::Devices),
    #[command(about = "Reach this machine from anywhere with S1 Connect")]
    Connect(cli::connect::Args),
    #[command(subcommand, about = "Show or change this machine's name")]
    Environment(cli::environment::Command),
    #[command(about = "List the coding agents found on this machine")]
    Agents,
    #[command(about = "Send one message to an agent from the terminal")]
    Chat {
        #[arg(long)]
        agent: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = Mode::ApprovalRequired)]
        mode: Mode,
        #[arg(long, value_enum)]
        approve: Option<Approve>,
        prompt: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    ApprovalRequired,
    AutoAcceptEdits,
    Auto,
    FullAccess,
}

impl From<Mode> for PermissionMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::ApprovalRequired => PermissionMode::ApprovalRequired,
            Mode::AutoAcceptEdits => PermissionMode::AutoAcceptEdits,
            Mode::Auto => PermissionMode::Auto,
            Mode::FullAccess => PermissionMode::FullAccess,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Approve {
    Once,
    Session,
    Deny,
}

impl From<Approve> for Decision {
    fn from(a: Approve) -> Self {
        match a {
            Approve::Once => Decision::AllowOnce,
            Approve::Session => Decision::AllowSession,
            Approve::Deny => Decision::Deny,
        }
    }
}

fn home_dir(cli_home: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    cli_home
        .or_else(|| s1_client_core::net::default_home(cfg!(feature = "fake-agent")))
        .context("HOME is not set")
}

fn child_env() -> s1_provider::Env {
    let mut env = s1_provider::shell_env::inherited();
    env.remove("S1_DEV_WS_ORIGIN");
    env.remove("S1_DEV_WS_SECRET");
    env.remove(update::LAUNCHER_CONTEXT_ENV);
    s1_daemon::agent::shell_access::agent_environment(env)
}

#[cfg(not(feature = "fake-agent"))]
fn agent_registry(config: Option<&Path>, _web_fake_only: bool) -> anyhow::Result<AgentRegistry> {
    Ok(config
        .map(AgentRegistry::load)
        .transpose()?
        .unwrap_or_else(AgentRegistry::builtin))
}

#[cfg(feature = "fake-agent")]
fn agent_registry(config: Option<&Path>, web_fake_only: bool) -> anyhow::Result<AgentRegistry> {
    let mode = std::env::var("S1_FAKE_AGENT");
    let mode = mode
        .as_deref()
        .unwrap_or(if web_fake_only { "1" } else { "mixed" });
    let fake_only = mode == "1" || (web_fake_only && mode != "mixed");
    let mut registry = if fake_only {
        AgentRegistry::empty()
    } else {
        config
            .map(AgentRegistry::load_with_fake)
            .transpose()?
            .unwrap_or_else(AgentRegistry::builtin)
    };
    if fake_only || mode == "mixed" {
        registry.upsert(s1_provider::AgentSpec::builtin(AgentKind::Fake));
    }
    Ok(registry)
}

fn launcher(home: &Path, env: s1_provider::Env, web_fake_only: bool) -> anyhow::Result<Launcher> {
    let defaults = agent_registry(None, web_fake_only)?;
    let settings = Arc::new(SettingsStore::load(&home.join("settings.json")));
    let registry = if settings.get().providers_migrated {
        defaults
    } else {
        let legacy = agent_registry(Some(&home.join("agents.toml")), web_fake_only)?;
        match settings.migrate_providers(&legacy, &defaults) {
            Ok(()) => defaults,
            Err(error) => {
                tracing::warn!(?error, "could not persist provider migration");
                legacy
            }
        }
    };
    let launcher = Launcher::new(registry, env)
        .with_settings(settings)
        .with_provider(AgentKind::Acp, Arc::new(s1_acp::AcpProvider::generic()))
        .with_provider(AgentKind::Agy, Arc::new(s1_acp::AcpProvider::agy()))
        .with_provider(AgentKind::Grok, Arc::new(s1_acp::AcpProvider::grok()))
        .with_provider(AgentKind::Dsh, Arc::new(s1_acp::AcpProvider::dsh()))
        .with_provider(
            AgentKind::Claude,
            Arc::new(s1_claude::ClaudeProvider::new()),
        )
        .with_factory(
            AgentKind::Codex,
            || Arc::new(s1_codex::CodexProvider::new()),
        )
        .with_provider(AgentKind::Pi, Arc::new(s1_pi::PiProvider::new()))
        .with_factory(AgentKind::Opencode, || {
            Arc::new(s1_opencode::OpencodeProvider::new())
        });
    #[cfg(feature = "fake-agent")]
    let launcher = launcher.with_provider(
        AgentKind::Fake,
        Arc::new(s1_provider::fake::FakeProvider::new(
            std::time::Duration::from_millis(120),
        )),
    );
    Ok(launcher)
}

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    if matches!(cli.command, Cmd::AcpMcpStdio) {
        s1_acp::mcp::run_stdio_bridge().await?;
        return Ok(ExitCode::SUCCESS);
    }
    init_tracing();
    #[cfg(all(debug_assertions, feature = "dev-ws"))]
    let access = if matches!(cli.command, Cmd::Serve { dev_ws: true, .. }) {
        anyhow::ensure!(
            cli.home.is_some(),
            "--dev-ws requires an explicit data directory"
        );
        Some(dev_ws::Access::from_env()?)
    } else {
        None
    };
    let home = home_dir(cli.home)?;
    let default_socket = default_socket_path(&home);
    let socket = cli.socket.as_deref().unwrap_or(&default_socket);
    match cli.command {
        Cmd::AcpMcpStdio => (),
        Cmd::Serve {
            supervised,
            app,
            remote_bind,
            ..
        } => {
            return serve(
                &home,
                socket,
                supervised,
                app,
                remote_bind,
                #[cfg(all(debug_assertions, feature = "dev-ws"))]
                access,
            )
            .await;
        }
        Cmd::ServiceLauncher { detached: true, .. } => {
            return Err(service::launch_detached(&home, cli.socket.as_deref())?.into());
        }
        Cmd::ServiceLauncher { remote_bind, .. } => {
            update::launch(&home, socket, remote_bind).await?
        }
        Cmd::ServicePreflight {
            database_path,
            launcher_protocol,
        } => update::preflight(&database_path, launcher_protocol)?,
        Cmd::Stop => stop(&home, socket).await?,
        Cmd::Service(action) => service_command(action, &home, cli.socket.as_deref()).await?,
        Cmd::Pair(args) => cli::remote::pair(socket, args.into()).await?,
        Cmd::Connect(action) => {
            s1_client_core::net::with_application_home(
                home.clone(),
                cli::connect::run(&home, socket, action),
            )
            .await?;
        }
        Cmd::Devices(action) => cli::remote::devices(socket, action).await?,
        Cmd::Environment(cmd) => cli::environment::run(&home, socket, cmd).await?,
        Cmd::Agents => list_agents(&home).await?,
        Cmd::Chat {
            agent,
            model,
            project,
            mode,
            approve,
            prompt,
        } => {
            cli::chat::chat(
                socket,
                cli::chat::ChatRequest {
                    agent: &agent,
                    model,
                    project,
                    mode: mode.into(),
                    approve: approve.map(Into::into),
                    prompt: &prompt,
                },
            )
            .await?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn service_command(
    action: ServiceCommand,
    home: &Path,
    socket: Option<&Path>,
) -> anyhow::Result<()> {
    let status = service::run(action, home, socket).await?;
    println!(
        "unit: {}\ninstalled: {}\nloaded: {}\nrunning: {}",
        status.path.display(),
        status.installed,
        status.loaded,
        status.running
    );
    if let Some(bind) = status.bind {
        println!("remote bind: {bind}\nreachable: {}", status.reachable);
    }
    if let Some(linger) = status.linger {
        println!("linger: {linger}");
    }
    println!("runtime: {}", serde_json::to_string(&status.runtime)?);
    Ok(())
}

async fn list_agents(home: &Path) -> anyhow::Result<()> {
    let launcher = launcher(home, child_env(), false)?;
    launcher.refresh().await;
    for info in launcher.agents() {
        println!(
            "{}\t{}\t{}\t{}",
            info.agent_id,
            info.status.as_str(),
            info.version.as_deref().unwrap_or("-"),
            info.name
        );
    }
    Ok(())
}

async fn serve(
    home: &Path,
    socket: &Path,
    supervised: bool,
    app: Option<PathBuf>,
    remote_bind: Option<std::net::SocketAddr>,
    #[cfg(all(debug_assertions, feature = "dev-ws"))] access: Option<dev_ws::Access>,
) -> anyhow::Result<ExitCode> {
    prepare_home(home)?;
    let service = update::ServiceChild::from_environment()?;
    let _ownership = claim_home(home, supervised, service.is_some()).await?;
    if let Some(child) = &service {
        child.authorize_start().await?;
    }
    serve_until_shutdown(
        home,
        socket,
        supervised,
        app,
        remote_bind,
        service,
        #[cfg(all(debug_assertions, feature = "dev-ws"))]
        access,
    )
    .await
}

fn prepare_home(home: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let private = std::fs::Permissions::from_mode(0o700);
        if let Err(error) = std::fs::set_permissions(home, private) {
            tracing::warn!(%error, "could not make the data directory private");
        }
    }
    Ok(())
}

async fn stop(home: &Path, socket: &Path) -> anyhow::Result<()> {
    s1_client_core::net::stop_local_daemon(socket).await?;
    claim_home(home, true, false).await.map(drop)
}

async fn claim_home(home: &Path, supervised: bool, service: bool) -> anyhow::Result<impl Sized> {
    let deadline = tokio::time::Instant::now() + HANDOFF_WAIT;
    loop {
        match update::serve_lock(home, service) {
            Ok(lock) => return Ok(lock),
            Err(error) if !supervised || service || tokio::time::Instant::now() >= deadline => {
                return Err(error);
            }
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
        }
    }
}

fn start_upkeep(engine: &Arc<Engine>, app: Option<PathBuf>) {
    engine.spawn_agent_refresh();
    engine.start_project_auto_pull();
    engine.start_auto_done();
    engine.start_chat_retention();
    engine.start_worktree_cleanup();
    engine.start_host_pressure();
    engine.start_workstreams();
    s1_daemon::awake::spawn(engine.clone());
    if let Some(app) = app {
        s1_daemon::lifetime::follow(engine, app);
    }
}

async fn serve_until_shutdown(
    home: &Path,
    socket: &Path,
    supervised: bool,
    app: Option<PathBuf>,
    remote_bind: Option<std::net::SocketAddr>,
    service: Option<Arc<update::ServiceChild>>,
    #[cfg(all(debug_assertions, feature = "dev-ws"))] access: Option<dev_ws::Access>,
) -> anyhow::Result<ExitCode> {
    let listener = LocalListener::bind(socket).await?;
    let database = Store::path(home);
    let store = Arc::new(Store::open(&database)?);
    #[cfg(all(debug_assertions, feature = "dev-ws"))]
    let fake_only = access.is_some();
    #[cfg(not(all(debug_assertions, feature = "dev-ws")))]
    let fake_only = false;
    let launcher = Arc::new(launcher(home, child_env(), fake_only)?);
    let name = s1_daemon::environment_label::resolve().await;
    let engine = Engine::new(store, launcher, &name);
    engine.set_supervised(supervised || service.is_some());
    if let Some(child) = &service {
        engine.set_service_child(child.clone())?;
    }
    let log = home.join("logs").join("daemon.log");
    engine.set_paths(DaemonPaths {
        home: home.to_owned(),
        socket: socket.to_owned(),
        database,
        log: log.exists().then_some(log),
    });
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let remote = s1_daemon::remote::prepare(&engine, remote_bind, home).await?;
    let mcp = match s1_daemon::mcp::prepare().await {
        Ok(listener) => Some(listener),
        Err(error) if service.as_ref().is_some_and(|child| child.is_trial()) => {
            return Err(error.into());
        }
        Err(error) => {
            tracing::warn!(%error, "mcp server failed to bind");
            None
        }
    };
    recover_on_startup(&engine, service.as_ref()).await?;
    if let Some(listener) = mcp {
        let endpoint = s1_daemon::mcp::activate(&engine, listener);
        tracing::info!(%endpoint, "mcp listening");
    }
    engine
        .resume_recovered_work()
        .map_err(|error| anyhow::anyhow!("recovery failed: {error}"))?;
    tracing::info!(socket = %listener.path().display(), "listening");
    #[cfg(all(debug_assertions, feature = "dev-ws"))]
    if let Some(access) = access {
        let port = dev_ws::start(engine.clone(), access).await?;
        println!("S1_DEV_WS_PORT={port}");
    }
    let remote = remote.activate(engine.clone());
    tracing::info!(%remote, "remote origin listening");
    start_upkeep(&engine, app);
    let restart = tokio::select! {
        _ = server::serve(engine.clone(), listener) => false,
        _ = tokio::signal::ctrl_c() => {
            tracing::info!("shutting down");
            false
        }
        _ = async {
            #[cfg(unix)]
            {
                let _ = terminate.recv().await;
            }
            #[cfg(not(unix))]
            {
                std::future::pending::<()>().await;
            }
        } => {
            tracing::info!("terminated");
            false
        }
        () = async {
            match &service {
                Some(child) => child.stopped().await,
                None => std::future::pending().await,
            }
        } => false,
        () = engine.stop_requested() => false,
        () = engine.restart_requested() => {
            tracing::info!("restarting");
            true
        }
    };
    engine.close_connections().await;
    engine.shutdown().await;
    Ok(if restart {
        ExitCode::from(RESTART_EXIT_STATUS)
    } else {
        ExitCode::SUCCESS
    })
}

#[cfg(all(test, not(feature = "fake-agent")))]
mod tests {
    use super::*;

    #[test]
    fn non_default_serve_ports_require_tailnet_pairing() {
        let parsed = Cli::try_parse_from([
            "s1-daemon",
            "pair",
            "--tailscale",
            "--tailscale-serve-port",
            "8443",
        ])
        .unwrap();
        let Cmd::Pair(args) = parsed.command else {
            panic!("expected the pair command");
        };
        let options = s1_protocol::remote::PairOptions::from(args);
        assert!(options.tailscale);
        assert_eq!(options.serve_port, Some(8443));
        assert!(
            Cli::try_parse_from(["s1-daemon", "pair", "--tailscale-serve-port", "8443"]).is_err()
        );
        assert!(
            Cli::try_parse_from([
                "s1-daemon",
                "pair",
                "--tailscale",
                "--tailscale-serve-port",
                "0"
            ])
            .is_err()
        );
    }

    #[test]
    fn standard_launcher_keeps_real_agents_when_old_config_declares_fake() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("agents.toml"),
            "[[agents]]\nid='claude'\nname='Old demo'\nkind='fake'\ncommand='fake'\n",
        )
        .unwrap();
        let launcher = launcher(home.path(), Default::default(), false).unwrap();
        assert_eq!(launcher.spec("claude").unwrap().kind, AgentKind::Claude);
        assert!(
            launcher
                .agents()
                .iter()
                .all(|agent| agent.kind != AgentKind::Fake)
        );
    }
}

async fn recover_on_startup(
    engine: &Arc<Engine>,
    service: Option<&Arc<update::ServiceChild>>,
) -> anyhow::Result<()> {
    let trial_recovery = if service.is_some_and(|child| child.is_trial()) {
        Some(
            engine
                .recover_store()
                .map_err(|error| anyhow::anyhow!("recovery failed: {error}"))?,
        )
    } else {
        None
    };
    if let Some(child) = service {
        child.activate().await?;
    }
    engine
        .recover_worktree_claims()
        .await
        .map_err(|error| anyhow::anyhow!("worktree recovery failed: {error}"))?;
    let report = match trial_recovery {
        Some(report) => report,
        None => engine
            .recover_store()
            .map_err(|error| anyhow::anyhow!("recovery failed: {error}"))?,
    };
    engine
        .reconcile_worktrees_on_startup()
        .await
        .map_err(|error| anyhow::anyhow!("worktree reconciliation failed: {error}"))?;
    tracing::info!(
        interrupted = report.interrupted_threads.len(),
        expired = report.expired_permissions.len(),
        "recovered"
    );
    Ok(())
}

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("S1_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
}
