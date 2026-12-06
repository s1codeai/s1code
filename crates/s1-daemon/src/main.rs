#[cfg(all(debug_assertions, feature = "dev-ws"))]
mod dev_ws;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand, ValueEnum};
use s1_client_core::net::DaemonClient;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::launcher::Launcher;
use s1_daemon::server;
use s1_daemon::settings::SettingsStore;
use s1_daemon::store::Store;
use s1_protocol::event::{DeltaChannel, EnvEvent, ThreadEvent};
use s1_protocol::ids::{ClientMsgId, ItemId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::{AgentKind, AgentStatus};
use s1_protocol::ops::{
    AgentList, Empty, EnvSubscribe, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams,
    ThreadSubscribe, ThreadSubscribeParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::{ErrorCode, PendingPermission};
use s1_provider::AgentRegistry;
use s1_transport::{LocalListener, default_socket_path};

#[derive(Parser)]
#[command(name = "s1-daemon", version, about = "Headless s1code daemon")]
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
    Serve {
        #[cfg(all(debug_assertions, feature = "dev-ws"))]
        #[arg(long)]
        dev_ws: bool,
    },
    Agents,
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
    s1_provider::shell_env::fix_path(env)
}

#[cfg(not(feature = "fake-agent"))]
fn agent_registry(config: Option<&Path>, _web_fake_only: bool) -> anyhow::Result<AgentRegistry> {
    Ok(config
        .map(|path| AgentRegistry::load(path, false))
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
            .map(|path| AgentRegistry::load(path, true))
            .transpose()?
            .unwrap_or_else(AgentRegistry::builtin)
    };
    if fake_only || mode == "mixed" {
        registry.upsert(s1_provider::AgentSpec::new(
            "fake",
            "Fake Agent",
            AgentKind::Fake,
            "fake",
        ));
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
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    if matches!(cli.command, Cmd::AcpMcpStdio) {
        return Ok(s1_acp::mcp::run_stdio_bridge().await?);
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("S1_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    #[cfg(all(debug_assertions, feature = "dev-ws"))]
    let access = if matches!(cli.command, Cmd::Serve { dev_ws: true }) {
        anyhow::ensure!(
            cli.home.is_some(),
            "--dev-ws requires an explicit data directory"
        );
        Some(dev_ws::Access::from_env()?)
    } else {
        None
    };
    let home = home_dir(cli.home)?;
    let socket = cli.socket.unwrap_or_else(|| default_socket_path(&home));
    match cli.command {
        Cmd::AcpMcpStdio => Ok(()),
        Cmd::Serve { .. } => {
            serve(
                &home,
                &socket,
                #[cfg(all(debug_assertions, feature = "dev-ws"))]
                access,
            )
            .await
        }
        Cmd::Agents => {
            let launcher = launcher(&home, child_env(), false)?;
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
        Cmd::Chat {
            agent,
            model,
            project,
            mode,
            approve,
            prompt,
        } => {
            chat(
                &socket,
                &agent,
                model,
                project,
                mode.into(),
                approve.map(Into::into),
                &prompt,
            )
            .await
        }
    }
}

async fn serve(
    home: &Path,
    socket: &Path,
    #[cfg(all(debug_assertions, feature = "dev-ws"))] access: Option<dev_ws::Access>,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(home)?;
    let listener = LocalListener::bind(socket).await?;
    let database = home.join("s1code.db");
    let store = Arc::new(Store::open(&database)?);
    #[cfg(all(debug_assertions, feature = "dev-ws"))]
    let fake_only = access.is_some();
    #[cfg(not(all(debug_assertions, feature = "dev-ws")))]
    let fake_only = false;
    let launcher = Arc::new(launcher(home, child_env(), fake_only)?);
    let name = std::env::var("HOSTNAME").unwrap_or_else(|_| "local".into());
    let engine = Engine::new(store, launcher, &name);
    let log = home.join("logs").join("daemon.log");
    engine.set_paths(DaemonPaths {
        home: home.to_owned(),
        socket: socket.to_owned(),
        database,
        log: log.exists().then_some(log),
    });
    engine
        .recover_worktree_claims()
        .await
        .map_err(|error| anyhow::anyhow!("worktree recovery failed: {error}"))?;
    let report = engine
        .recover()
        .map_err(|e| anyhow::anyhow!("recovery failed: {e}"))?;
    engine
        .reconcile_worktrees_on_startup()
        .await
        .map_err(|error| anyhow::anyhow!("worktree reconciliation failed: {error}"))?;
    tracing::info!(
        interrupted = report.interrupted_threads.len(),
        expired = report.expired_permissions.len(),
        "recovered"
    );
    tracing::info!(socket = %listener.path().display(), "listening");
    match engine.start_mcp().await {
        Ok(endpoint) => tracing::info!(%endpoint, "mcp listening"),
        Err(err) => tracing::warn!("mcp server failed to start: {err}"),
    }
    #[cfg(all(debug_assertions, feature = "dev-ws"))]
    if let Some(access) = access {
        let port = dev_ws::start(engine.clone(), access).await?;
        println!("S1_DEV_WS_PORT={port}");
    }
    engine.spawn_agent_refresh();
    engine.start_worktree_cleanup();
    s1_daemon::awake::spawn(engine.clone());
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = server::serve(engine.clone(), listener) => {}
        _ = tokio::signal::ctrl_c() => tracing::info!("shutting down"),
        _ = terminate.recv() => tracing::info!("terminated"),
    }
    engine.shutdown().await;
    Ok(())
}

async fn chat(
    socket: &Path,
    agent: &str,
    model: Option<String>,
    project: Option<PathBuf>,
    mode: PermissionMode,
    approve: Option<Decision>,
    prompt: &str,
) -> anyhow::Result<()> {
    let (client, mut events) = DaemonClient::connect(socket).await.with_context(|| {
        format!(
            "cannot reach daemon at {}; run `s1-daemon serve` first",
            socket.display()
        )
    })?;
    client.hello("s1-daemon-chat").await.map_err(rpc)?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    let agents = loop {
        let agents = client.request::<AgentList>(&Empty {}).await.map_err(rpc)?;
        let checking = agents
            .iter()
            .any(|a| a.agent_id == agent && a.status == AgentStatus::Checking);
        if !checking || tokio::time::Instant::now() >= deadline {
            break agents;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    };
    match agents.iter().find(|a| a.agent_id == agent) {
        None => bail!("unknown agent {agent}"),
        Some(info) if !info.available => bail!("agent {agent} is not installed"),
        Some(_) => {}
    }
    let root = std::fs::canonicalize(project.unwrap_or(std::env::current_dir()?))?;
    let root_str = root.display().to_string();
    let snapshot = client
        .request::<EnvSubscribe>(&Empty {})
        .await
        .map_err(rpc)?;
    let project = match snapshot
        .projects
        .into_iter()
        .find(|p| p.workspace_root == root_str)
    {
        Some(p) => p,
        None => client
            .request::<ProjectCreate>(&ProjectCreateParams {
                workspace_root: root_str,
                name: None,
                default_agent_id: Some(agent.to_owned()),
            })
            .await
            .map_err(rpc)?,
    };
    let title: String = prompt.chars().take(60).collect();
    let thread = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id,
            agent_id: agent.to_owned(),
            title: Some(title),
            permission_mode: Some(mode),
            model_id: model,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .map_err(rpc)?;
    eprintln!("thread {} ({agent}, {})", thread.thread_id, mode.as_str());
    client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .map_err(rpc)?;
    client
        .request::<MessageSend>(&MessageSendParams {
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::new(),
            text: prompt.to_owned(),
            fresh_context: false,
            context: None,
        })
        .await
        .map_err(rpc)?;
    let mut printer = Printer::default();
    while let Some(frame) = events.recv().await {
        if let Some(EnvEvent::PermissionPending { permission }) = frame.env_event() {
            if permission.thread_id != thread.thread_id {
                continue;
            }
            printer.newline();
            let decision = match approve {
                Some(d) => d,
                None => ask(&permission)?,
            };
            eprintln!("  → {decision:?}");
            client
                .request::<PermissionResolve>(&PermissionResolveParams {
                    request_id: permission.request_id,
                    decision,
                })
                .await
                .map_err(rpc)?;
            continue;
        }
        let Some((_, event)) = frame.thread_event() else {
            continue;
        };
        if let ThreadEvent::TurnEnded { stop_reason, .. } = &event {
            printer.newline();
            println!("[turn_ended] {}", stop_reason.as_str());
            break;
        }
        printer.event(&event);
    }
    Ok(())
}

fn rpc(err: s1_protocol::RpcError) -> anyhow::Error {
    if err.code == ErrorCode::Disconnected {
        anyhow::anyhow!("daemon disconnected")
    } else {
        anyhow::anyhow!(
            "{}: {}",
            err.code.as_str(),
            serde_json::Value::Object(err.params)
        )
    }
}

fn ask(permission: &PendingPermission) -> anyhow::Result<Decision> {
    let target = permission
        .command
        .as_deref()
        .or(permission.path.as_deref())
        .or(permission.title.as_deref())
        .unwrap_or("");
    let session = permission
        .scope
        .as_ref()
        .map(|s| format!(" [s]ession({})", s.label.as_deref().unwrap_or(&s.key)))
        .unwrap_or_default();
    eprint!(
        "[permission] {} {target}\n  [d]eny [o]nce{session} > ",
        permission.action.as_str()
    );
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(match line.trim() {
        "o" | "once" => Decision::AllowOnce,
        "s" | "session" if permission.scope.is_some() => Decision::AllowSession,
        _ => Decision::Deny,
    })
}

#[derive(Default)]
struct Printer {
    seen: HashMap<ItemId, ItemStatus>,
    streaming: Option<(ItemId, DeltaChannel)>,
}

impl Printer {
    fn newline(&mut self) {
        if self.streaming.take().is_some() {
            println!();
        }
    }

    fn event(&mut self, event: &ThreadEvent) {
        match event {
            ThreadEvent::AgentDelta {
                item_id,
                channel,
                text,
                ..
            } => {
                if self.streaming.as_ref().map(|(id, _)| id) != Some(item_id) {
                    self.newline();
                    if *channel == DeltaChannel::Thought {
                        print!("[thought] ");
                    }
                    self.streaming = Some((item_id.clone(), *channel));
                }
                print!("{text}");
                let _ = std::io::stdout().flush();
                self.seen.insert(item_id.clone(), ItemStatus::Running);
            }
            ThreadEvent::AgentMsg { item } | ThreadEvent::Thought { item } => {
                if !self.seen.contains_key(&item.item_id) {
                    self.newline();
                    if let ItemBody::AgentMsg { text } | ItemBody::Thought { text, .. } = &item.body
                    {
                        println!("{text}");
                    }
                }
                self.newline();
                self.seen.insert(item.item_id.clone(), item.status);
            }
            ThreadEvent::Item { item }
            | ThreadEvent::Plan { item }
            | ThreadEvent::System { item }
            | ThreadEvent::ContextReset { item } => {
                if self.seen.get(&item.item_id) == Some(&item.status) {
                    return;
                }
                let first = !self.seen.contains_key(&item.item_id);
                self.seen.insert(item.item_id.clone(), item.status);
                if first || item.status.is_terminal() {
                    self.newline();
                    println!("{}", describe(item));
                }
            }
            _ => {}
        }
    }
}

fn describe(item: &Item) -> String {
    let status = format!("{:?}", item.status).to_lowercase();
    match &item.body {
        ItemBody::ReadSearch {
            action,
            target,
            lines,
            matches,
            ..
        } => {
            let extra = lines
                .map(|l| format!(" lines={l}"))
                .or(matches.map(|m| format!(" matches={m}")))
                .unwrap_or_default();
            format!("· [{}] {target}{extra} ({status})", action.as_str())
        }
        ItemBody::EditDiff {
            action,
            path,
            added,
            removed,
            ..
        } => format!(
            "· [{}] {path} +{added} -{removed} ({status})",
            action.as_str()
        ),
        ItemBody::ExecCommand {
            command,
            exit_code,
            duration_ms,
            output,
            ..
        } => {
            let mut line = format!("· [execute] {command} ({status}");
            if let Some(code) = exit_code {
                line.push_str(&format!(", exit={code}"));
            }
            if let Some(ms) = duration_ms {
                line.push_str(&format!(", {ms}ms"));
            }
            line.push(')');
            let text = format!("{}{}", output.head, output.tail);
            for out in text.lines().take(8) {
                line.push_str(&format!("\n    {out}"));
            }
            line
        }
        ItemBody::Plan { entries } => {
            let done = entries
                .iter()
                .filter(|e| e.status == s1_protocol::item::PlanEntryStatus::Completed)
                .count();
            format!("· [plan] {done}/{} done ({status})", entries.len())
        }
        ItemBody::Generic {
            action,
            tool,
            target,
            ..
        } => format!(
            "· [{}] {tool}{} ({status})",
            action.as_str(),
            target
                .as_ref()
                .map(|t| format!(" @{t}"))
                .unwrap_or_default()
        ),
        ItemBody::Delegation { agent_id, task, .. } => {
            format!("· [delegate] {agent_id}: {task} ({status})")
        }
        ItemBody::System { code, params } => format!(
            "· [system] {} {}",
            serde_json::to_value(code)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            serde_json::Value::Object(params.clone())
        ),
        ItemBody::ContextReset { .. } => "· [context_reset]".into(),
        other => format!("· [{}]", other.kind()),
    }
}

#[cfg(all(test, not(feature = "fake-agent")))]
mod tests {
    use super::*;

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
