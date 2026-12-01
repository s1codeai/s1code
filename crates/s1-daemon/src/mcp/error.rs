use serde::Serialize;

use crate::store::StoreError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    CapabilityDenied,
    ParentNotActive,
    ProviderUnavailable,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct ToolError {
    pub code: FailureCode,
    pub message: String,
}

pub type ToolResult<T> = Result<T, ToolError>;

impl ToolError {
    pub fn new(code: FailureCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(FailureCode::InvalidRequest, message)
    }

    pub fn unlinked_environment(environment_id: &str) -> Self {
        Self::invalid(format!(
            "Environment {environment_id} is not linked. Linked environments are not enabled here; say to enable Settings → Labs → Linked environments."
        ))
    }
}

impl From<StoreError> for ToolError {
    fn from(err: StoreError) -> Self {
        Self::new(FailureCode::OrchestrationError, err.to_string())
    }
}

impl From<s1_protocol::RpcError> for ToolError {
    fn from(err: s1_protocol::RpcError) -> Self {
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
    tag: &'static str,
    #[serde(flatten)]
    error: &'a ToolError,
}

impl<'a> From<&'a ToolError> for FailurePayload<'a> {
    fn from(error: &'a ToolError) -> Self {
        Self {
            tag: "OrchestratorMcpFailure",
            error,
        }
    }
}

pub fn ensure_local(environment_id: Option<&str>) -> ToolResult<()> {
    match environment_id {
        None => Ok(()),
        Some(id) => Err(ToolError::unlinked_environment(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
