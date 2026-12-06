use std::collections::BTreeMap;
use std::path::PathBuf;

use s1_protocol::context::ContextReport;
use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, PlanEntry, Question, SystemCode};
use s1_protocol::model::{GitStatus, ModelInfo, UsageLimits};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::{BackgroundKind, InteractionMode};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::attachment::SavedAttachment;
use crate::shell_env::Env;
use crate::text::{TextError, TextRequest};

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub thread_key: String,
    pub cwd: PathBuf,
    pub env: Env,
    pub program: String,
    pub args: Vec<String>,
    pub mode: PermissionMode,
    pub resume: Option<String>,
    pub resume_at: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub service_tier: Option<String>,
    pub title: Option<String>,
    pub client_name: String,
    pub client_version: String,
    pub mcp: Option<McpServerConfig>,
    pub instructions: Vec<Instruction>,
    pub interaction_mode: InteractionMode,
    pub auto_compact: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServerConfig {
    pub name: String,
    pub direct_name: String,
    pub url: String,
    pub authorization: String,
    pub direct_tools: Vec<String>,
    pub timeout: std::time::Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
    pub key: String,
    pub text: String,
}

pub fn wrap_instructions(instructions: &[Instruction], text: &str) -> String {
    let body = instructions
        .iter()
        .map(|item| item.text.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if body.is_empty() {
        return text.to_owned();
    }
    format!("<s1code_instructions>\n{body}\n</s1code_instructions>\n\n{text}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalRequest {
    pub request_key: String,
    pub tool_key: Option<String>,
    pub action: ActionCode,
    pub title: Option<String>,
    pub command: Option<String>,
    pub path: Option<String>,
    pub cwd: Option<String>,
    pub offers_session: bool,
    pub session_covers_kind: bool,
    pub always_ask: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriverEvent {
    Ready {
        native_id: String,
    },
    ResumeFailed {
        detail: String,
    },
    TurnCursor {
        native_id: String,
    },
    Text {
        key: String,
        channel: DeltaChannel,
        delta: String,
    },
    TextDone {
        key: String,
        channel: DeltaChannel,
        text: Option<String>,
    },
    Tool {
        key: String,
        status: ItemStatus,
        body: ItemBody,
        urgent: bool,
    },
    Plan {
        entries: Vec<PlanEntry>,
    },
    Approval(ApprovalRequest),
    ApprovalWithdrawn {
        request_key: String,
    },
    SteerRejected {
        attachments: Vec<SavedAttachment>,
        text: String,
    },
    TurnEnded {
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        usage: Usage,
    },
    Exited {
        detail: String,
    },
    BackgroundTasks(Vec<BackgroundTask>),
    GitStatus(Option<GitStatus>),
    Context(ContextReport),
    Limits(UsageLimits),
    Question {
        request_key: String,
        tool_key: Option<String>,
        questions: Vec<Question>,
    },
    QuestionWithdrawn {
        request_key: String,
    },
    Subagent {
        key: String,
        update: SubagentUpdate,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SubagentUpdate {
    Started {
        title: Option<String>,
        model: Option<String>,
    },
    Prompt(String),
    Event(Box<DriverEvent>),
}

impl DriverEvent {
    pub fn subagent(key: &str, event: DriverEvent) -> Self {
        Self::Subagent {
            key: key.to_owned(),
            update: SubagentUpdate::Event(Box::new(event)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundTask {
    pub task_id: String,
    pub kind: BackgroundKind,
    pub description: Option<String>,
    pub command: Option<String>,
    pub auto_awaited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriverCommand {
    Prompt {
        wake: bool,
        text: String,
        attachments: Vec<SavedAttachment>,
    },
    Interrupt,
    SetMode(PermissionMode),
    SetInteractionMode(InteractionMode),
    Configure(TurnOptions),
    Answer {
        request_key: String,
        decision: Decision,
    },
    AnswerQuestion {
        request_key: String,
        answers: BTreeMap<String, Vec<String>>,
    },
    Shutdown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnOptions {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub service_tier: Option<String>,
}

impl DriverCommand {
    pub fn prompt(text: impl Into<String>) -> Self {
        Self::Prompt {
            wake: false,
            text: text.into(),
            attachments: Vec::new(),
        }
    }
}

impl TurnOptions {
    pub fn of(config: &SessionConfig) -> Self {
        Self {
            model: config.model.clone(),
            effort: config.effort.clone(),
            service_tier: config.service_tier.clone(),
        }
    }
}

pub struct DriverHandle {
    pub commands: mpsc::UnboundedSender<DriverCommand>,
    pub events: mpsc::UnboundedReceiver<DriverEvent>,
}

impl DriverHandle {
    pub fn send(&self, command: DriverCommand) -> bool {
        self.commands.send(command).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    #[error("not installed: {0}")]
    NotInstalled(String),
    #[error("authentication required: {0}")]
    AuthRequired(String),
    #[error("{0}")]
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderStatus {
    pub installed: bool,
    pub version: Option<String>,
    pub authenticated: Option<bool>,
    pub models: Vec<ModelInfo>,
    pub limits: Option<UsageLimits>,
    pub account: ProviderAccount,
    pub version_unsupported: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderAccount {
    pub kind: Option<String>,
    pub label: Option<String>,
    pub email: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: Env,
}

pub type BoxFuture<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send>>;

pub trait Provider: Send + Sync + 'static {
    fn capabilities(&self) -> s1_protocol::model::Capabilities;
    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>>;
    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus>;
    fn workspace_catalog(
        &self,
        command: LaunchCommand,
        cwd: std::path::PathBuf,
    ) -> BoxFuture<Option<s1_protocol::model::ProviderCatalog>> {
        let _ = (command, cwd);
        Box::pin(async { Some(s1_protocol::model::ProviderCatalog::default()) })
    }
    fn efforts(&self) -> Vec<String> {
        Vec::new()
    }
    fn text_model(&self) -> Option<&'static str> {
        None
    }
    fn generate(&self, request: TextRequest) -> BoxFuture<Result<Value, TextError>> {
        let _ = request;
        Box::pin(async {
            Err(TextError::new(
                "Text generation is not supported by this provider.",
            ))
        })
    }
    fn shutdown(&self) -> BoxFuture<()> {
        Box::pin(async {})
    }
}
