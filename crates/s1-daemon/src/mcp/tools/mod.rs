pub mod capabilities;
pub mod projects;
pub mod tasks;
pub mod threads;

use std::sync::Arc;

use rmcp::model::JsonObject;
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
            ToolError::new(FailureCode::ThreadNotFound, "This thread no longer exists.")
        })
    }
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
    #[serde(rename = "claudeAgent")]
    ClaudeAgent,
    #[serde(rename = "codex")]
    Codex,
    #[serde(rename = "fake")]
    Fake,
}

impl DriverKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeAgent => "claudeAgent",
            Self::Codex => "codex",
            Self::Fake => "fake",
        }
    }

    pub fn effort_option(self) -> &'static str {
        match self {
            Self::Codex => "reasoningEffort",
            Self::ClaudeAgent | Self::Fake => "effort",
        }
    }
}

pub fn driver_kind(agent: &AgentInfo) -> DriverKind {
    match agent.kind.as_deref() {
        Some("claude") => DriverKind::ClaudeAgent,
        Some("codex") => DriverKind::Codex,
        _ => DriverKind::Fake,
    }
}

pub fn agent_ready(agent: &AgentInfo) -> bool {
    agent.available
        && agent
            .status
            .as_deref()
            .is_none_or(|status| status == "ready")
}

pub fn unavailable_reason(agent: &AgentInfo) -> String {
    match agent.status.as_deref() {
        Some(status) => format!("{} is unavailable ({status})", agent.name),
        None => format!("{} is unavailable", agent.name),
    }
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
    fn driver_kinds_serialize_like_t3() {
        for kind in [DriverKind::ClaudeAgent, DriverKind::Codex, DriverKind::Fake] {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
        }
    }
}
