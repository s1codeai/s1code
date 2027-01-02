use std::collections::BTreeMap;
use std::path::PathBuf;

use s1_protocol::context::ContextReport;
use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::ids::ItemId;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, PlanEntry, Question, SystemCode};
use s1_protocol::message::MessagePhase;
use s1_protocol::model::{GitStatus, ModelInfo, UsageLimits};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::{BackgroundKind, InteractionMode};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::attachment::SavedAttachment;
use crate::events::EventSink;
use crate::exposure::{TOOL_CALL, TOOL_SEARCH};
use crate::output_pace::Generated;
use crate::shell_env::Env;
use crate::text::{Searched, TextError, TextRequest};

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub thread_key: String,
    pub cwd: PathBuf,
    pub extra_roots: Vec<PathBuf>,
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
    pub cloud: bool,
    pub leads: bool,
    pub instructions_change: bool,
    pub version: Option<String>,
}

impl SessionConfig {
    pub fn new(
        thread_key: impl Into<String>,
        cwd: impl Into<PathBuf>,
        program: impl Into<String>,
    ) -> Self {
        Self {
            thread_key: thread_key.into(),
            cwd: cwd.into(),
            extra_roots: Vec::new(),
            env: Env::new(),
            program: program.into(),
            args: Vec::new(),
            mode: PermissionMode::ApprovalRequired,
            resume: None,
            resume_at: None,
            model: None,
            effort: None,
            service_tier: None,
            title: None,
            client_name: "s1code".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            mcp: None,
            instructions: Vec::new(),
            interaction_mode: InteractionMode::default(),
            auto_compact: true,
            cloud: false,
            leads: false,
            instructions_change: false,
            version: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServerConfig {
    pub name: String,
    pub direct_name: String,
    pub url: String,
    pub authorization: String,
    pub direct_tools: Vec<String>,
    pub unasked_tools: Vec<String>,
    pub timeout: std::time::Duration,
}

impl McpServerConfig {
    pub fn runs_unasked(&self, tool: &str, input: &Value) -> bool {
        let named = if tool == TOOL_CALL {
            input["name"].as_str()
        } else {
            Some(tool)
        };
        named.is_some_and(|named| {
            named == TOOL_SEARCH || self.unasked_tools.iter().any(|open| open == named)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
    pub key: String,
    pub text: String,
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
    pub session_label: Option<String>,
    pub session_covers_kind: bool,
    pub always_ask: bool,
}

impl ApprovalRequest {
    pub fn new(request_key: impl Into<String>, action: ActionCode) -> Self {
        Self {
            request_key: request_key.into(),
            tool_key: None,
            action,
            title: None,
            command: None,
            path: None,
            cwd: None,
            offers_session: false,
            session_label: None,
            session_covers_kind: false,
            always_ask: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriverEvent {
    Ready {
        native_id: String,
    },
    ResumeFailed {
        detail: String,
    },
    CloudAgent {
        url: String,
    },
    CloudFile {
        path: String,
        bytes: Vec<u8>,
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
    Phase {
        key: String,
        phase: MessagePhase,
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
    SteerRejected(Prompt),
    WakeStarted,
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
    Generated(Generated),
    Limits(UsageLimits),
    Question {
        request_key: String,
        tool_key: Option<String>,
        questions: Vec<Question>,
    },
    QuestionWithdrawn {
        request_key: String,
    },
    MessageQuestion {
        key: String,
        questions: Vec<Question>,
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
    Resumed {
        launch_key: String,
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

    pub fn tool(key: impl Into<String>, status: ItemStatus, body: ItemBody) -> Self {
        Self::Tool {
            key: key.into(),
            status,
            body,
            urgent: true,
        }
    }

    pub fn tool_progress(key: impl Into<String>, body: ItemBody) -> Self {
        Self::Tool {
            key: key.into(),
            status: ItemStatus::Running,
            body,
            urgent: false,
        }
    }

    pub fn turn_ended(stop: StopReason, failure: Option<String>, usage: Usage) -> Self {
        Self::TurnEnded {
            stop,
            failure: failure.map(|detail| (SystemCode::AgentError, detail)),
            usage,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundTask {
    pub task_id: String,
    pub tool_key: Option<String>,
    pub kind: BackgroundKind,
    pub description: Option<String>,
    pub command: Option<String>,
    pub auto_awaited: bool,
    pub scheduled_at: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prompt {
    pub messages: Vec<ItemId>,
    pub wake: bool,
    pub text: String,
    pub attachments: Vec<SavedAttachment>,
    pub audio_input: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriverCommand {
    Prompt(Prompt),
    Interrupt,
    StopSubagent {
        key: String,
    },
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
        Self::Prompt(Prompt {
            text: text.into(),
            ..Prompt::default()
        })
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
    pub fn channel() -> (Self, EventSink, mpsc::UnboundedReceiver<DriverCommand>) {
        let (commands, inbox) = mpsc::unbounded_channel();
        let (sink, events) = EventSink::channel();
        (Self { commands, events }, sink, inbox)
    }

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

impl From<std::io::Error> for StartError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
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

impl ProviderStatus {
    pub fn installed(version: Option<String>) -> Self {
        Self {
            installed: true,
            version,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderAccount {
    pub kind: Option<String>,
    pub label: Option<String>,
    pub email: Option<String>,
}

impl ProviderAccount {
    pub fn external_billing(&self) -> bool {
        matches!(
            self.kind.as_deref(),
            Some(
                "apiKey"
                    | "customEndpoint"
                    | "bedrock"
                    | "amazonBedrock"
                    | "vertex"
                    | "foundry"
                    | "gcp"
                    | "gemini-api-key"
                    | "agent-platform"
            )
        )
    }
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
    fn goes_online(&self) -> bool {
        false
    }
    fn look_online(&self, request: TextRequest) -> BoxFuture<Result<Searched, TextError>> {
        let _ = request;
        Box::pin(async {
            Err(TextError::new(
                "Searching the web in the background is not supported by this provider.",
            ))
        })
    }
    fn shutdown(&self) -> BoxFuture<()> {
        Box::pin(async {})
    }
}
