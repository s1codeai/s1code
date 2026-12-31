use crate::{AgentKind, ProjectId, Timestamp, WorkspaceCatalog, WorkspaceCatalogParams};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CatalogQuery {
    Workspace(WorkspaceCatalogParams),
    History { catalog: HistoryCatalog },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryCatalog {
    AgentSessions,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CatalogResult {
    Workspace(WorkspaceCatalog),
    History(SessionScan),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectGit {
    pub remote_key: Option<String>,
    pub repository: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectCandidate {
    pub git: Option<ProjectGit>,
    pub path: String,
    pub title: String,
    pub project_id: Option<ProjectId>,
    pub sources: Vec<AgentKind>,
    pub thread_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_thread_count: Option<usize>,
    pub last_active_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionScan {
    pub candidates: Vec<ProjectCandidate>,
    pub scanned_at: Timestamp,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportParams {
    pub project_id: ProjectId,
    pub expected_workspace_root: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ImportResult {
    pub imported_count: u32,
    pub skipped_count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StateQuery {
    pub instance_id: String,
    #[serde(default)]
    pub after_revision: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetupTerminal {
    #[serde(flatten)]
    pub terminal: crate::terminal::ProviderLoginParams,
    pub step: TerminalStep,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminalStep {
    TerminalInstall,
    TerminalSignIn,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallCancel {
    pub instance_id: String,
    pub operation_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallPhase {
    Idle,
    Downloading,
    Extracting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupFailure {
    InstallFailed,
    SignInFailed,
    VerificationFailed,
    DeviceCodeDisabled,
    TimedOut,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallState {
    pub failure: Option<SetupFailure>,
    pub driver: AgentKind,
    pub operation_id: Option<String>,
    pub phase: InstallPhase,
    pub revision: u32,
    pub version: Option<String>,
    pub executable_path: Option<String>,
    pub install_command: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CallbackMode {
    Server,
    #[default]
    Client,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthStart {
    pub instance_id: String,
    pub method_id: Option<String>,
    #[serde(default)]
    pub callback_mode: CallbackMode,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthFlow {
    pub instance_id: String,
    pub flow_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthRespond {
    #[serde(flatten)]
    pub flow: AuthFlow,
    pub interaction_id: String,
    pub values: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthComplete {
    #[serde(flatten)]
    pub flow: AuthFlow,
    pub callback_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthPhase {
    Idle,
    Starting,
    Waiting,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Interaction {
    Browser {
        id: String,
        url: String,
        accepts_callback: bool,
    },
    DeviceCode {
        id: String,
        url: String,
        user_code: String,
    },
    Credentials {
        id: String,
        field: String,
        secret: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthState {
    pub failure: Option<SetupFailure>,
    pub instance_id: String,
    pub flow_id: Option<String>,
    pub phase: AuthPhase,
    pub revision: u32,
    pub methods: Vec<String>,
    pub authorization_url: Option<String>,
    pub interaction: Option<Interaction>,
    pub expires_at: Option<Timestamp>,
}
