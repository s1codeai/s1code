use s1_protocol::workstream::WorkstreamRefusal;
use serde::Serialize;

use crate::store::StoreError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    CapabilityDenied,
    ParentNotActive,
    ProviderUnavailable,
    BrowserUnavailable,
    ModelUnavailable,
    RuntimeModeEscalationDenied,
    InteractionModeEscalationDenied,
    TaskNotFound,
    TaskNotCancellable,
    ThreadNotFound,
    RunNotFound,
    ThreadNotSendable,
    ThreadNotInterruptible,
    InvalidRequest,
    OrchestrationError,
    ThreadCredentialRequired,
    TargetRequired,
    ProjectNotFound,
    AlreadyInWorktree,
    WorktreeUnavailable,
    OperationFailed,
    #[serde(untagged)]
    PullRequestForge(s1_protocol::pull_request::tools::PullRequestForgeFailureCode),
    #[serde(untagged)]
    IssueForge(s1_protocol::source_control::SourceControlFailureReason),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum FailureTag {
    #[default]
    #[serde(rename = "OrchestratorMcpFailure")]
    Orchestrator,
    #[serde(rename = "WorktreeMcpFailure")]
    Worktree,
    #[serde(rename = "PullRequestForgeError")]
    PullRequestForge,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct ToolError {
    #[serde(skip)]
    pub tag: FailureTag,
    pub code: FailureCode,
    pub message: String,
}

pub type ToolResult<T> = Result<T, ToolError>;

impl ToolError {
    pub fn new(code: FailureCode, message: impl Into<String>) -> Self {
        Self {
            tag: FailureTag::Orchestrator,
            code,
            message: message.into(),
        }
    }

    pub fn worktree(code: FailureCode, message: impl Into<String>) -> Self {
        Self {
            tag: FailureTag::Worktree,
            code,
            message: message.into(),
        }
    }

    pub fn refused(message: impl Into<String>) -> Self {
        Self::new(FailureCode::OrchestrationError, message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(FailureCode::InvalidRequest, message)
    }

    pub fn linked_environments_off() -> Self {
        Self::new(
            FailureCode::CapabilityDenied,
            "Linked environments is off on this machine, so no tool can act on another machine. Leave out environmentId to work here.",
        )
    }
}

impl From<StoreError> for ToolError {
    fn from(err: StoreError) -> Self {
        Self::new(FailureCode::OrchestrationError, err.to_string())
    }
}

impl From<s1_protocol::RpcError> for ToolError {
    fn from(err: s1_protocol::RpcError) -> Self {
        if err.code == s1_protocol::ErrorCode::WorktreeUnavailable {
            let status = err
                .params
                .get("status")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("missing");
            return Self::new(
                FailureCode::WorktreeUnavailable,
                format!("The target worktree is unavailable ({status})."),
            );
        }
        if err.code == s1_protocol::ErrorCode::WorkstreamRefused
            && let Some(refusal) = err
                .params
                .get("reason")
                .and_then(serde_json::Value::as_str)
                .and_then(WorkstreamRefusal::parse)
        {
            return Self::invalid(refusal_text(refusal));
        }
        Self::new(FailureCode::OrchestrationError, err.to_string())
    }
}

fn refusal_text(refusal: WorkstreamRefusal) -> &'static str {
    match refusal {
        WorkstreamRefusal::BriefTooLong => "The instructions may have at most 16,000 characters.",
        WorkstreamRefusal::FileExists => {
            "A file with that name exists. Choose another name or remove it first."
        }
        WorkstreamRefusal::FileMissing => "No such Project file. Use `list` to see the names.",
        WorkstreamRefusal::FileName => "Use a relative file name, at most six folders deep.",
        WorkstreamRefusal::FileTooLarge => "A Project file may have at most 100 MB.",
        WorkstreamRefusal::FolderBranch => "No branch is checked out in the Project's folder.",
        WorkstreamRefusal::FolderChanges => {
            "The Project's folder holds changes that are not committed."
        }
        WorkstreamRefusal::GoalTooLong => "A goal is one line of at most 300 characters.",
        WorkstreamRefusal::MemoryText => {
            "Save one sentence of at most 400 characters. Put more in `detail` with a `topic`."
        }
        WorkstreamRefusal::MemoryTooLong => "A memory file may have at most 64 KB.",
        WorkstreamRefusal::MemoryTopic => {
            "Name the topic in words, and keep its `detail` below 64 KB."
        }
        WorkstreamRefusal::MemoryFull => {
            "The memory is full. Replace or forget lines that no longer matter, then save again."
        }
        WorkstreamRefusal::MemoryMissing => "No line of the memory has those words. Read it first.",
        WorkstreamRefusal::MemoryAmbiguous => {
            "More than one line has those words. Pass more of the line."
        }
        WorkstreamRefusal::MemoryChanged => "The memory changed in the meantime. Read it again.",
        WorkstreamRefusal::NotAFile => "That path is not a file.",
        WorkstreamRefusal::PostBody => {
            "`body` may have at most 600 characters. Say only what the title leaves out."
        }
        WorkstreamRefusal::PostFiles => "A post takes at most four files.",
        WorkstreamRefusal::PostOptions => {
            "Pass at most four `options`, each with a `label` of at most 60 and a `detail` of at most 120 characters."
        }
        WorkstreamRefusal::PostOwner => "Another chat wrote that post.",
        WorkstreamRefusal::PostTitle => "`title` is one sentence of at most 120 characters.",
        WorkstreamRefusal::RoutineName => "`name` may have at most 80 characters.",
        WorkstreamRefusal::RoutinePrompt => "`prompt` may have at most 8,000 characters.",
        WorkstreamRefusal::RoutineSchedule => {
            "Pass `time` as HH:MM or `everyMinutes` from 10 to 1440, and `weekdays` from 1 to 7."
        }
        WorkstreamRefusal::RoutinesFull => "A Project has at most 20 routines. Remove one first.",
        WorkstreamRefusal::TaskBody => {
            "A page has at most 16,000 characters and 20 conditions, and may not be empty."
        }
        WorkstreamRefusal::TaskChanged => "The page changed in the meantime. `read` it again.",
        WorkstreamRefusal::TaskMissing => "No task of the list has that id. `read` shows them.",
        WorkstreamRefusal::TaskStage => {
            "That does not fit where the task stands. `read` shows its state."
        }
        WorkstreamRefusal::TaskTitle => "`title` is one line of at most 80 characters.",
        WorkstreamRefusal::TasksFull => "The list has 500 open tasks. Drop some first.",
        WorkstreamRefusal::WatchKnown => "The Project already follows that repository.",
        WorkstreamRefusal::WatchMissing => "GitHub has no such repository.",
        WorkstreamRefusal::WatchName => "Name the repository as owner/name.",
        WorkstreamRefusal::WatchesFull => "A Project follows at most 40 things. Remove one first.",
    }
}

impl From<serde_json::Error> for ToolError {
    fn from(err: serde_json::Error) -> Self {
        Self::invalid(err.to_string())
    }
}

#[derive(Serialize)]
pub struct FailurePayload<'a> {
    #[serde(rename = "_tag")]
    tag: FailureTag,
    #[serde(flatten)]
    error: &'a ToolError,
}

impl<'a> From<&'a ToolError> for FailurePayload<'a> {
    fn from(error: &'a ToolError) -> Self {
        Self {
            tag: error.tag,
            error,
        }
    }
}

pub fn rpc_detail(error: &s1_protocol::RpcError) -> String {
    error
        .params
        .get("detail")
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.is_empty())
        .map_or_else(|| error.to_string(), str::to_owned)
}

pub fn ensure_local(environment_id: Option<&str>) -> ToolResult<()> {
    match environment_id {
        None | Some(super::LOCAL_ENVIRONMENT) => Ok(()),
        Some(_) => Err(ToolError::linked_environments_off()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_failures_carry_their_own_tag() {
        let error = ToolError::worktree(FailureCode::AlreadyInWorktree, "busy");
        assert_eq!(
            serde_json::to_value(FailurePayload::from(&error)).unwrap(),
            serde_json::json!({
                "_tag": "WorktreeMcpFailure",
                "code": "already_in_worktree",
                "message": "busy",
            })
        );
    }

    #[test]
    fn another_environment_is_refused_with_links_off() {
        assert!(ensure_local(None).is_ok());
        assert!(ensure_local(Some(crate::mcp::LOCAL_ENVIRONMENT)).is_ok());
        let error = ensure_local(Some("env_vps")).unwrap_err();
        assert_eq!(
            serde_json::to_value(FailurePayload::from(&error)).unwrap()["code"],
            "capability_denied"
        );
        assert!(!error.to_string().contains("Labs"));
    }

    #[test]
    fn failures_serialize() {
        let error = ToolError::new(FailureCode::RuntimeModeEscalationDenied, "no");
        assert_eq!(
            serde_json::to_value(FailurePayload::from(&error)).unwrap(),
            serde_json::json!({
                "_tag": "OrchestratorMcpFailure",
                "code": "runtime_mode_escalation_denied",
                "message": "no",
            })
        );
    }
}
