use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand, ValueEnum};
use s1_acp::registry::{AgentKind, AgentRegistry, AgentSpec, which};
use s1_client_core::net::DaemonClient;
use s1_daemon::engine::Engine;
use s1_daemon::launcher::{AgentLauncher, BoxFuture, NativeProvider, NativeStart, ProcessLauncher};
use s1_daemon::server;
use s1_daemon::store::Store;
use s1_protocol::event::{DeltaChannel, EnvEvent, ThreadEvent};
use s1_protocol::ids::{ClientMsgId, ItemId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::ops::{
    AgentList, Empty, EnvSubscribe, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ThreadCreate, ThreadCreateParams,
    ThreadSubscribe, ThreadSubscribeParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::{ErrorCode, PendingPermission};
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
    Serve,
    Agents,
    Chat {
        #[arg(long)]
        agent: String,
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
    FullAccess,
}

impl From<Mode> for PermissionMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::ApprovalRequired => PermissionMode::ApprovalRequired,
            Mode::AutoAcceptEdits => PermissionMode::AutoAcceptEdits,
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
    if let Some(home) = cli_home {
        return Ok(home);
    }
    let user = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(user).join(".s1code"))
}

fn child_env() -> s1_provider::Env {
    s1_provider::shell_env::fix_path(s1_provider::shell_env::inherited())
}

struct ClaudeNative(s1_claude::ClaudeProvider);

impl NativeProvider for ClaudeNative {
    fn start(&self, config: s1_provider::SessionConfig) -> NativeStart {
        let provider = self.0.clone();
        Box::pin(async move { provider.start(config).await })
    }

    fn probe(
        &self,
        env: s1_provider::Env,
        program: String,
    ) -> BoxFuture<s1_provider::ProviderStatus> {
        let provider = self.0.clone();
        Box::pin(async move { provider.probe(&env, &program).await })
    }
}

struct CodexNative(s1_codex::CodexProvider);

impl NativeProvider for CodexNative {
    fn start(&self, config: s1_provider::SessionConfig) -> NativeStart {
        let provider = self.0.clone();
        Box::pin(async move { provider.start(config).await })
    }

    fn probe(
        &self,
        env: s1_provider::Env,
        program: String,
    ) -> BoxFuture<s1_provider::ProviderStatus> {
        let provider = self.0.clone();
        Box::pin(async move { provider.probe(&env, &program).await })
    }

    fn shutdown(&self) -> BoxFuture<()> {
        let provider = self.0.clone();
        Box::pin(async move { provider.shutdown().await })
    }
}

fn natives(launcher: ProcessLauncher) -> ProcessLauncher {
    launcher
        .with_native(
            AgentKind::Claude,
            Arc::new(ClaudeNative(s1_claude::ClaudeProvider::new())),
        )
        .with_native(
            AgentKind::Codex,
            Arc::new(CodexNative(s1_codex::CodexProvider::new())),
        )
}

fn registry(home: &Path) -> anyhow::Result<AgentRegistry> {
    let mut registry = AgentRegistry::load(&home.join("agents.toml"))?;
    if registry.get("fake").is_none()
        && let Some(fake) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join("s1-fake-agent")))
            .filter(|p| which(&p.display().to_string(), None).is_some())
    {
        registry.upsert(AgentSpec::new(
            "fake",
            "Fake Agent",
            &fake.display().to_string(),
            &[],
        ));
    }
    Ok(registry)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("S1_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    let home = home_dir(cli.home)?;
    let socket = cli.socket.unwrap_or_else(|| default_socket_path(&home));
    match cli.command {
        Cmd::Serve => serve(&home, &socket).await,
        Cmd::Agents => {
            let launcher = natives(ProcessLauncher::new(registry(&home)?, child_env()));
            launcher.refresh().await;
            for info in launcher.agents() {
                println!(
                    "{}\t{}\t{}\t{}",
                    info.agent_id,
                    info.status.as_deref().unwrap_or(""),
                    info.version.as_deref().unwrap_or("-"),
                    info.name
                );
            }
            Ok(())
        }
        Cmd::Chat {
            agent,
            project,
            mode,
            approve,
            prompt,
        } => {
            chat(
                &socket,
                &agent,
                project,
                mode.into(),
                approve.map(Into::into),
                &prompt,
            )
            .await
        }
    }
}

async fn serve(home: &Path, socket: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(home)?;
    let listener = LocalListener::bind(socket).await?;
    let store = Arc::new(Store::open(&home.join("s1code.db"))?);
    let env = child_env();
    let launcher = Arc::new(natives(ProcessLauncher::new(registry(home)?, env)));
    let name = std::env::var("HOSTNAME").unwrap_or_else(|_| "local".into());
    let engine = Engine::new(store, launcher, &name);
    let report = engine
        .recover()
        .map_err(|e| anyhow::anyhow!("recovery failed: {e}"))?;
    tracing::info!(
        interrupted = report.interrupted_threads.len(),
        expired = report.expired_permissions.len(),
        "recovered"
    );
    tracing::info!(socket = %listener.path().display(), "listening");
    engine.spawn_agent_refresh();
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
    let agents = client.request::<AgentList>(&Empty {}).await.map_err(rpc)?;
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
            project_id: project.project_id,
            agent_id: agent.to_owned(),
            title: Some(title),
            permission_mode: Some(mode),
            model_id: None,
            orchestration: false,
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
