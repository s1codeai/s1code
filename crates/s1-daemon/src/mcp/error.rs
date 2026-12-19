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
        Self::new(FailureCode::OrchestrationError, err.to_string())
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
    fn another_environment_is_refused_like_t3_with_links_off() {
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
    fn failures_serialize_like_t3() {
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
