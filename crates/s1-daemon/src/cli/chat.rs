use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use s1_client_core::net::DaemonClient;
use s1_protocol::event::{DeltaChannel, EnvEvent, ThreadEvent};
use s1_protocol::ids::{ClientMsgId, ItemId, ProjectId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::{AgentInfo, AgentStatus, ProjectSummary, ThreadSummary};
use s1_protocol::ops::{
    AgentList, Empty, EnvSubscribe, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ProviderRefresh,
    ProviderRefreshParams, ThreadCreate, ThreadCreateParams, ThreadSubscribe,
    ThreadSubscribeParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::platform::canonicalize;
use s1_protocol::{ErrorCode, PendingPermission};

pub(crate) struct ChatRequest<'a> {
    pub(crate) agent: &'a str,
    pub(crate) model: Option<String>,
    pub(crate) project: Option<PathBuf>,
    pub(crate) mode: PermissionMode,
    pub(crate) approve: Option<Decision>,
    pub(crate) prompt: &'a str,
}

pub(crate) async fn chat(socket: &Path, request: ChatRequest<'_>) -> anyhow::Result<()> {
    let (client, mut events) = DaemonClient::connect(socket).await.with_context(|| {
        format!(
            "cannot reach daemon at {}; run `s1-daemon serve` first",
            socket.display()
        )
    })?;
    client.hello("s1-daemon-chat").await.map_err(rpc)?;
    let agent = request.agent;
    let mut agents = wait_for_agent(&client, agent).await?;
    if agents.iter().any(|a| a.agent_id == agent && !a.available) {
        let params = ProviderRefreshParams {
            instance_id: agent.into(),
        };
        agents = client
            .request::<ProviderRefresh>(&params)
            .await
            .map_err(rpc)?;
    }
    match agents.iter().find(|a| a.agent_id == agent) {
        None => bail!("unknown agent {agent}"),
        Some(info) if !info.available => bail!("agent {agent} is not installed"),
        Some(_) => {}
    }
    let project = ensure_project(&client, request.project.clone(), agent).await?;
    let thread = start_thread(&client, project.project_id, &request).await?;
    let mut printer = Printer::default();
    while let Some(frame) = events.recv().await {
        if let Some(EnvEvent::PermissionPending { permission }) = frame.env_event() {
            if permission.thread_id != thread.thread_id {
                continue;
            }
            printer.newline();
            let decision = match request.approve {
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

async fn wait_for_agent(client: &DaemonClient, agent: &str) -> anyhow::Result<Vec<AgentInfo>> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let agents = client.request::<AgentList>(&Empty {}).await.map_err(rpc)?;
        let checking = agents
            .iter()
            .any(|a| a.agent_id == agent && a.status == AgentStatus::Checking);
        if !checking || tokio::time::Instant::now() >= deadline {
            return Ok(agents);
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

async fn ensure_project(
    client: &DaemonClient,
    project: Option<PathBuf>,
    agent: &str,
) -> anyhow::Result<ProjectSummary> {
    let root = canonicalize(project.unwrap_or(std::env::current_dir()?))?;
    let root_str = root.display().to_string();
    let snapshot = client
        .request::<EnvSubscribe>(&Empty {})
        .await
        .map_err(rpc)?;
    match snapshot
        .projects
        .into_iter()
        .find(|p| p.workspace_root == root_str)
    {
        Some(p) => Ok(p),
        None => client
            .request::<ProjectCreate>(&ProjectCreateParams {
                workspace_root: root_str,
                name: None,
                default_agent_id: Some(agent.to_owned()),
                tracked_folders: Vec::new(),
            })
            .await
            .map_err(rpc),
    }
}

async fn start_thread(
    client: &DaemonClient,
    project_id: ProjectId,
    request: &ChatRequest<'_>,
) -> anyhow::Result<ThreadSummary> {
    let agent = request.agent;
    let title: String = request.prompt.chars().take(60).collect();
    let thread = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id,
            agent_id: agent.to_owned(),
            title: Some(title),
            permission_mode: Some(request.mode),
            model_id: request.model.clone(),
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .map_err(rpc)?;
    eprintln!(
        "thread {} ({agent}, {})",
        thread.thread_id,
        request.mode.as_str()
    );
    client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: thread.thread_id.clone(),
            after_seq: None,
        })
        .await
        .map_err(rpc)?;
    client
        .request::<MessageSend>(&MessageSendParams {
            follow_up: None,
            title_seed: Some(thread.title.clone()),
            thread_id: thread.thread_id.clone(),
            client_msg_id: ClientMsgId::new(),
            text: request.prompt.to_owned(),
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        })
        .await
        .map_err(rpc)?;
    Ok(thread)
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
            ThreadEvent::TurnStarted { .. }
            | ThreadEvent::TurnEnded { .. }
            | ThreadEvent::TurnProgress { .. }
            | ThreadEvent::UserMsg { .. }
            | ThreadEvent::QueuedMessageRemoved { .. }
            | ThreadEvent::Permission { .. }
            | ThreadEvent::Checkpoint { .. }
            | ThreadEvent::GitActionProgress { .. }
            | ThreadEvent::RolledBack { .. } => {}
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
        ItemBody::SecretRequest {
            label,
            secret_status,
            ..
        } => format!("· [secret] {label} {secret_status} ({status})"),
        ItemBody::HtmlRender { title, height, .. } => {
            format!("· [html_render] {title} {height}px ({status})")
        }
        ItemBody::ProjectFile { path, .. } => format!("· [project_file] {path}"),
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
        other @ (ItemBody::UserMsg { .. }
        | ItemBody::AgentMsg { .. }
        | ItemBody::HandoffRequest { .. }
        | ItemBody::LinkRequest { .. }
        | ItemBody::SentMessage { .. }
        | ItemBody::Thought { .. }
        | ItemBody::ProposedPlan { .. }
        | ItemBody::Question { .. }
        | ItemBody::Ask { .. }
        | ItemBody::TaskNews { .. }) => format!("· [{}]", other.kind()),
    }
}
