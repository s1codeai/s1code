pub mod args;
pub mod budget;
pub mod catalog;
pub mod context_transfer;
pub mod delegation;
pub mod error;
pub mod exposure;
pub mod handler;
pub mod instructions;
pub mod notices;
pub mod prompt;
mod push_approval;
pub mod registry;
pub mod role;
pub mod roster;
pub mod server;
pub mod time;
pub mod tools;
pub mod upload;
pub mod wake;

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use s1_protocol::ids::ThreadId;
use s1_protocol::model::ThreadSummary;
use s1_provider::{AgentKind, Instruction, McpServerConfig};

pub use notices::Notices;
pub use registry::{Capability, Registry, Scope};
pub use role::Role;

use crate::clock::Clock;
use crate::engine::Engine;
use tools::ToolName;

pub const SERVER_NAME: &str = "s1code";
pub const DIRECT_SERVER_NAME: &str = "s1code-direct";
pub const DIRECT_TOOLS: [ToolName; 2] = [ToolName::ThreadWait, ToolName::DelegateTask];
pub const UNASKED_TOOLS: [&str; 6] = [
    "project_ask",
    "project_goal",
    "project_memory",
    "project_post",
    "project_schedule",
    "project_watch",
];
pub const TOOL_TIMEOUT: Duration = Duration::from_secs(65 * 60);

#[derive(Default)]
pub struct Mcp {
    pub registry: Registry,
    pub notices: Notices,
    pub rosters: roster::Rosters,
    pub attachments: crate::attachments::Attachments,
    pub secrets: crate::secrets::Secrets,
    endpoint: OnceLock<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub server: McpServerConfig,
    pub instructions: Vec<Instruction>,
}

impl Mcp {
    pub(crate) fn with_clock(clock: Clock) -> Self {
        Self {
            attachments: crate::attachments::Attachments::with_clock(clock),
            ..Self::default()
        }
    }

    pub fn endpoint(&self) -> Option<&str> {
        self.endpoint.get().map(String::as_str)
    }

    pub fn origin(&self) -> Option<&str> {
        self.endpoint()?.strip_suffix("/mcp")
    }

    pub fn mount(
        &self,
        thread: &ThreadSummary,
        role: Role,
        kind: AgentKind,
        label: &str,
    ) -> Option<Mount> {
        let url = self.endpoint()?.to_owned();
        let mut capabilities: BTreeSet<Capability> = [
            Capability::Orchestration,
            Capability::Worktree,
            Capability::Browser,
        ]
        .into();
        if roster::offers_background_wait(kind) {
            capabilities.insert(Capability::BackgroundWait);
        }
        let (_, token) = self.registry.issue(
            &thread.thread_id,
            &thread.agent_id,
            thread.parent_thread_id.is_some(),
            capabilities,
        );
        Some(Mount {
            server: McpServerConfig {
                name: SERVER_NAME.into(),
                direct_name: DIRECT_SERVER_NAME.into(),
                url,
                authorization: format!("Bearer {token}"),
                direct_tools: DIRECT_TOOLS
                    .into_iter()
                    .filter(|tool| role.lists(*tool))
                    .map(|tool| tool.as_str().to_owned())
                    .collect(),
                unasked_tools: UNASKED_TOOLS.map(str::to_owned).to_vec(),
                timeout: TOOL_TIMEOUT,
            },
            instructions: instructions::for_role(role, kind, label),
        })
    }
}

pub async fn start(engine: &Arc<Engine>) -> std::io::Result<String> {
    if let Some(endpoint) = engine.mcp().endpoint() {
        return Ok(endpoint.to_owned());
    }
    Ok(activate(engine, prepare().await?))
}

pub struct Prepared {
    listener: tokio::net::TcpListener,
    port: u16,
}

pub async fn prepare() -> std::io::Result<Prepared> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    Ok(Prepared { listener, port })
}

pub fn activate(engine: &Arc<Engine>, prepared: Prepared) -> String {
    wake::spawn(engine.clone());
    let endpoint = server::start(engine.clone(), prepared.listener, prepared.port);
    crate::pull_requests::watch::spawn(engine);
    crate::pull_requests::merge_wait::spawn(engine);
    engine.mcp().endpoint.get_or_init(|| endpoint).clone()
}

pub const LOCAL_ENVIRONMENT: &str = "local";

tokio::task_local! {static HOST_ID: String;}

fn host_id() -> String {
    HOST_ID
        .try_with(Clone::clone)
        .unwrap_or_else(|_| LOCAL_ENVIRONMENT.to_owned())
}

fn link_label(label: &str) -> String {
    label
        .replace(['[', ']', '\\', '\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn thread_link(thread_id: &ThreadId, title: Option<&str>) -> String {
    environment_thread_link(&host_id(), thread_id, title)
}

pub(crate) fn environment_thread_link(
    env: &str,
    thread_id: &ThreadId,
    title: Option<&str>,
) -> String {
    let href = format!("s1-thread://v2/{env}/{thread_id}");
    let label = title.map(link_label).unwrap_or_default();
    if label.is_empty() {
        return format!("<{href}>");
    }
    let destination = if href.contains(['(', ')']) {
        format!("<{href}>")
    } else {
        href
    };
    format!("[{label}]({destination})")
}
