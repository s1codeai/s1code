pub mod attachments;
pub mod background;
pub mod capabilities;
pub mod launch;
pub mod manage;
pub mod messaging;
pub mod projects;
pub mod queue;
pub mod search;
pub mod tasks;
pub mod threads;
pub mod transfer;
pub mod worktrees;

use std::sync::Arc;

use rmcp::model::JsonObject;
use s1_protocol::ids::ThreadId;
use s1_protocol::model::{AgentInfo, ThreadSummary};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::error::{FailureCode, ToolError, ToolResult};
use super::registry::Scope;
use crate::engine::Engine;
use crate::store::Store;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolName {
    OrchestratorCapabilities,
    DelegateTask,
    TaskStatus,
    TaskCancel,
    ThreadList,
    ThreadRead,
    ProjectList,
    ProjectRead,
    ThreadSend,
    ThreadWait,
    ThreadInterrupt,
    SubmitOutput,
    Queue,
    PendingRequest,
    ThreadLaunch,
    CreateThreads,
    ThreadUpdate,
    ThreadOrganize,
    ThreadConfigure,
    ThreadSearch,
    ThreadTransfer,
    WorktreeStatus,
    WorktreeList,
    WorktreeHandoff,
    AttachmentPrepareUpload,
    AttachmentDiscard,
    ThreadSendAttachments,
    BackgroundWait,
    WorkflowStop,
}

impl ToolName {
    pub const IMPLEMENTED: &'static [Self] = &[
        Self::OrchestratorCapabilities,
        Self::DelegateTask,
        Self::TaskStatus,
        Self::TaskCancel,
        Self::ThreadList,
        Self::ThreadRead,
        Self::ProjectList,
        Self::ProjectRead,
        Self::ThreadSend,
        Self::ThreadWait,
        Self::ThreadInterrupt,
        Self::SubmitOutput,
        Self::Queue,
        Self::PendingRequest,
        Self::ThreadLaunch,
        Self::CreateThreads,
        Self::ThreadUpdate,
        Self::ThreadOrganize,
        Self::ThreadConfigure,
        Self::ThreadSearch,
        Self::ThreadTransfer,
        Self::WorktreeStatus,
        Self::WorktreeList,
        Self::WorktreeHandoff,
        Self::AttachmentPrepareUpload,
        Self::AttachmentDiscard,
        Self::ThreadSendAttachments,
        Self::BackgroundWait,
        Self::WorkflowStop,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OrchestratorCapabilities => "orchestrator_capabilities",
            Self::DelegateTask => "delegate_task",
            Self::TaskStatus => "task_status",
            Self::TaskCancel => "task_cancel",
            Self::ThreadList => "s1_thread_list",
            Self::ThreadRead => "s1_thread_read",
            Self::ProjectList => "s1_project_list",
            Self::ProjectRead => "s1_project_read",
            Self::ThreadSend => "s1_thread_send",
            Self::ThreadWait => "s1_thread_wait",
            Self::ThreadInterrupt => "s1_thread_interrupt",
            Self::SubmitOutput => "s1_submit_output",
            Self::Queue => "s1_queue",
            Self::PendingRequest => "s1_pending_request",
            Self::ThreadLaunch => "s1_thread_launch",
            Self::CreateThreads => "create_threads",
            Self::ThreadUpdate => "s1_thread_update",
            Self::ThreadOrganize => "s1_thread_organize",
            Self::ThreadConfigure => "s1_thread_configure",
            Self::ThreadSearch => "s1_thread_search",
            Self::ThreadTransfer => "s1_thread_transfer",
            Self::WorktreeStatus => "s1_worktree_status",
            Self::WorktreeList => "s1_worktree_list",
            Self::WorktreeHandoff => "s1_worktree_handoff",
            Self::AttachmentPrepareUpload => "s1_attachment_prepare_upload",
            Self::AttachmentDiscard => "s1_attachment_discard",
            Self::ThreadSendAttachments => "s1_thread_send_attachments",
            Self::BackgroundWait => "s1_background_wait",
            Self::WorkflowStop => "s1_workflow_stop",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::IMPLEMENTED
            .iter()
            .copied()
            .find(|tool| tool.as_str() == name)
    }
}

pub struct Context<'a> {
    pub engine: &'a Arc<Engine>,
    pub scope: &'a Scope,
}

impl Context<'_> {
    pub fn store(&self) -> &Store {
        self.engine.store()
    }

    pub fn caller(&self) -> ToolResult<ThreadSummary> {
        self.store().thread(&self.scope.thread_id).map_err(|_| {
            ToolError::new(
                FailureCode::ThreadNotFound,
                "The calling thread was not found.",
            )
        })
    }

    pub fn live_caller(&self) -> ToolResult<ThreadSummary> {
        let caller = self.caller()?;
        let active = self
            .store()
            .runs(&caller.thread_id)?
            .last()
            .is_some_and(|run| run.ended_at.is_none());
        if caller.archived || caller.agent_id != self.scope.agent_id || !active {
            return Err(ToolError::new(
                FailureCode::ParentNotActive,
                "The calling provider no longer owns an active thread run.",
            ));
        }
        Ok(caller)
    }

    pub fn thread(&self, thread_id: &ThreadId, base: &str) -> ToolResult<ThreadSummary> {
        if let Ok(thread) = self.store().thread(thread_id) {
            return Ok(thread);
        }
        let linked = parse_thread_link(thread_id.as_str())
            .filter(|candidate| self.store().thread(candidate).is_ok());
        let message = match linked {
            Some(candidate) => format!(
                "`{thread_id}` is a thread link, not a thread id. Pass `{candidate}` instead."
            ),
            None => base.to_owned(),
        };
        Err(ToolError::new(FailureCode::ThreadNotFound, message))
    }

    pub fn within_limits(&self, caller: &ThreadSummary, target: &ThreadSummary) -> ToolResult<()> {
        if target.thread_id == caller.thread_id {
            return Ok(());
        }
        let code = if target.permission_mode > caller.permission_mode {
            FailureCode::RuntimeModeEscalationDenied
        } else if target.interaction_mode > caller.interaction_mode {
            FailureCode::InteractionModeEscalationDenied
        } else {
            return Ok(());
        };
        Err(ToolError::new(
            code,
            format!(
                "Thread \"{}\" runs in {}/{}, above this caller's {}/{} limit. For linked calls, this limit is also capped by the link's approved access. This call does not create an approval request. Have the user act directly in the target thread through an authorized client.",
                target.thread_id,
                target.permission_mode,
                target.interaction_mode,
                caller.permission_mode,
                caller.interaction_mode
            ),
        ))
    }
}

pub fn parse_thread_link(text: &str) -> Option<ThreadId> {
    let start = text.find("s1-thread://v")?;
    let href: &str = text[start..]
        .split(|c: char| c.is_whitespace() || c == '>' || c == ')')
        .next()?;
    let path = href.strip_prefix("s1-thread://")?;
    let id = match path.split_once('/')? {
        ("v1", id) => id,
        ("v2", rest) => rest.split_once('/')?.1,
        _ => return None,
    };
    (!id.is_empty() && !id.contains('/')).then(|| ThreadId::from_raw(id))
}

#[derive(Debug)]
pub enum CallError {
    Arguments(String),
    Failed(ToolError),
}

impl From<ToolError> for CallError {
    fn from(error: ToolError) -> Self {
        Self::Failed(error)
    }
}

pub async fn call(cx: &Context<'_>, tool: ToolName, args: JsonObject) -> Result<Value, CallError> {
    match tool {
        ToolName::OrchestratorCapabilities => encode(capabilities::run(cx, decode(args)?)),
        ToolName::DelegateTask => encode(tasks::delegate(cx, decode(args)?).await),
        ToolName::TaskStatus => encode(tasks::status(cx, decode(args)?)),
        ToolName::TaskCancel => encode(tasks::cancel(cx, decode(args)?)),
        ToolName::ThreadList => encode(threads::list(cx, decode(args)?)),
        ToolName::ThreadRead => encode(threads::read(cx, decode(args)?)),
        ToolName::ProjectList => encode(projects::list(cx, decode(args)?)),
        ToolName::ProjectRead => encode(projects::read(cx, decode(args)?)),
        ToolName::ThreadSend => encode(messaging::send(cx, decode(args)?).await),
        ToolName::ThreadWait => encode(messaging::wait(cx, decode(args)?).await),
        ToolName::ThreadInterrupt => encode(messaging::interrupt(cx, decode(args)?)),
        ToolName::SubmitOutput => encode(messaging::submit_output(cx, decode(args)?)),
        ToolName::Queue => encode(queue::queue(cx, decode(args)?)),
        ToolName::PendingRequest => encode(queue::pending_request(cx, decode(args)?).await),
        ToolName::ThreadLaunch => encode(launch::launch(cx, decode(args)?).await),
        ToolName::CreateThreads => encode(launch::create_threads(cx, decode(args)?).await),
        ToolName::ThreadUpdate => encode(manage::update(cx, decode(args)?).await),
        ToolName::ThreadOrganize => encode(manage::organize(cx, decode(args)?).await),
        ToolName::ThreadConfigure => encode(manage::configure(cx, decode(args)?).await),
        ToolName::ThreadSearch => encode(search::search(cx, decode(args)?)),
        ToolName::ThreadTransfer => encode(transfer::transfer(cx, decode(args)?).await),
        ToolName::WorktreeStatus => encode(worktrees::status(cx, decode(args)?)),
        ToolName::WorktreeList => encode(worktrees::list(cx, decode(args)?).await),
        ToolName::WorktreeHandoff => encode(worktrees::handoff(cx, decode(args)?).await),
        ToolName::AttachmentPrepareUpload => encode(attachments::prepare_upload(cx, decode(args)?)),
        ToolName::AttachmentDiscard => encode(attachments::discard(cx, decode(args)?)),
        ToolName::ThreadSendAttachments => {
            encode(attachments::send_attachments(cx, decode(args)?).await)
        }
        ToolName::BackgroundWait => encode(background::background_wait(cx, decode(args)?)),
        ToolName::WorkflowStop => encode(background::workflow_stop(cx, decode(args)?)),
    }
}

fn decode<T: DeserializeOwned>(args: JsonObject) -> Result<T, CallError> {
    serde_json::from_value(Value::Object(args)).map_err(|err| CallError::Arguments(err.to_string()))
}

fn encode<T: Serialize>(result: ToolResult<T>) -> Result<Value, CallError> {
    let value = result?;
    serde_json::to_value(value)
        .map_err(|err| ToolError::new(FailureCode::OrchestrationError, err.to_string()).into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DriverKind {
    #[serde(rename = "acp")]
    Acp,
    #[serde(rename = "agy")]
    Agy,
    #[serde(rename = "claudeAgent")]
    ClaudeAgent,
    #[serde(rename = "codex")]
    Codex,
    #[serde(rename = "dsh")]
    Dsh,
    #[serde(rename = "fake")]
    Fake,
    #[serde(rename = "opencode")]
    Opencode,
    #[serde(rename = "pi")]
    Pi,
}

impl DriverKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::ClaudeAgent => "claudeAgent",
            Self::Codex => "codex",
            Self::Dsh => "dsh",
            Self::Fake => "fake",
            Self::Agy => "agy",
            Self::Opencode => "opencode",
            Self::Pi => "pi",
        }
    }

    pub fn effort_option(self) -> &'static str {
        match self {
            Self::Codex => "reasoningEffort",
            Self::ClaudeAgent
            | Self::Fake
            | Self::Agy
            | Self::Acp
            | Self::Dsh
            | Self::Pi
            | Self::Opencode => "effort",
        }
    }
}

pub fn driver_kind(agent: &AgentInfo) -> DriverKind {
    match agent.kind {
        s1_protocol::AgentKind::Acp => DriverKind::Acp,
        s1_protocol::AgentKind::Agy => DriverKind::Agy,
        s1_protocol::AgentKind::Claude => DriverKind::ClaudeAgent,
        s1_protocol::AgentKind::Codex => DriverKind::Codex,
        s1_protocol::AgentKind::Dsh => DriverKind::Dsh,
        s1_protocol::AgentKind::Fake => DriverKind::Fake,
        s1_protocol::AgentKind::Opencode => DriverKind::Opencode,
        s1_protocol::AgentKind::Pi => DriverKind::Pi,
    }
}

pub fn agent_ready(agent: &AgentInfo) -> bool {
    agent.available && agent.status == s1_protocol::AgentStatus::Ready
}

pub fn unavailable_reason(agent: &AgentInfo) -> String {
    format!("{} is unavailable ({})", agent.name, agent.status.as_str())
}

pub fn effective_model(engine: &Engine, thread: &ThreadSummary) -> Option<String> {
    thread.model_id.clone().or_else(|| {
        engine
            .settings()
            .agent_or_default(&thread.agent_id)
            .default_model
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_round_trip() {
        for tool in ToolName::IMPLEMENTED {
            assert_eq!(ToolName::parse(tool.as_str()), Some(*tool));
        }
        assert_eq!(ToolName::parse("s1_environment_links"), None);
    }

    #[test]
    fn thread_links_name_their_thread() {
        assert_eq!(
            parse_thread_link("<s1-thread://v1/thr_ABC>"),
            Some(ThreadId::from_raw("thr_ABC"))
        );
        assert_eq!(
            parse_thread_link("see [Fix login](s1-thread://v2/local/thr_ABC) now"),
            Some(ThreadId::from_raw("thr_ABC"))
        );
        assert_eq!(parse_thread_link("thr_ABC"), None);
        assert_eq!(
            crate::mcp::thread_link(&ThreadId::from_raw("thr_A"), Some("Fix [login]\nflow")),
            "[Fix login flow](s1-thread://v2/local/thr_A)"
        );
        assert_eq!(
            crate::mcp::thread_link(&ThreadId::from_raw("thr_A"), None),
            "<s1-thread://v2/local/thr_A>"
        );
    }

    #[test]
    fn driver_kinds_serialize_like_t3() {
        for kind in [DriverKind::ClaudeAgent, DriverKind::Codex, DriverKind::Fake] {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
        }
    }
}
