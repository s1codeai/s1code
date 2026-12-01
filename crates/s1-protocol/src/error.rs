use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    ProtocolMismatch,
    HandshakeRequired,
    InvalidRequest,
    UnknownOp,
    InvalidParams,
    NotFound,
    AlreadyExists,
    ThreadBusy,
    ThreadReadOnly,
    AlreadyResolved,
    PermissionExpired,
    Unauthorized,
    AgentNotFound,
    AgentDisabled,
    AgentStartFailed,
    AgentAuthRequired,
    AgentCrashed,
    AgentError,
    LimitExceeded,
    Disconnected,
    Cancelled,
    Internal,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProtocolMismatch => "protocol_mismatch",
            Self::HandshakeRequired => "handshake_required",
            Self::InvalidRequest => "invalid_request",
            Self::UnknownOp => "unknown_op",
            Self::InvalidParams => "invalid_params",
            Self::NotFound => "not_found",
            Self::AlreadyExists => "already_exists",
            Self::ThreadBusy => "thread_busy",
            Self::ThreadReadOnly => "thread_read_only",
            Self::AlreadyResolved => "already_resolved",
            Self::PermissionExpired => "permission_expired",
            Self::Unauthorized => "unauthorized",
            Self::AgentNotFound => "agent_not_found",
            Self::AgentDisabled => "agent_disabled",
            Self::AgentStartFailed => "agent_start_failed",
            Self::AgentAuthRequired => "agent_auth_required",
            Self::AgentCrashed => "agent_crashed",
            Self::AgentError => "agent_error",
            Self::LimitExceeded => "limit_exceeded",
            Self::Disconnected => "disconnected",
            Self::Cancelled => "cancelled",
            Self::Internal => "internal",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{}", code.as_str())]
pub struct RpcError {
    pub code: ErrorCode,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub params: Map<String, Value>,
}

impl RpcError {
    pub fn new(code: ErrorCode) -> Self {
        Self {
            code,
            params: Map::new(),
        }
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.params.insert(key.to_owned(), value.into());
        self
    }

    pub fn not_found(kind: &str, id: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::NotFound)
            .with("kind", kind)
            .with("id", id.to_string())
    }

    pub fn invalid_params(detail: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::InvalidParams).with("detail", detail.to_string())
    }

    pub fn internal(detail: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::Internal).with("detail", detail.to_string())
    }
}

impl From<ErrorCode> for RpcError {
    fn from(code: ErrorCode) -> Self {
        Self::new(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_serializes_code_and_params_only() {
        let err = RpcError::new(ErrorCode::ThreadBusy).with("thread_id", "thr_1");
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "code": "thread_busy", "params": { "thread_id": "thr_1" } })
        );
    }

    #[test]
    fn empty_params_are_omitted() {
        let json = serde_json::to_string(&RpcError::new(ErrorCode::Internal)).unwrap();
        assert_eq!(json, r#"{"code":"internal"}"#);
    }

    #[test]
    fn as_str_matches_serde_name() {
        for code in [
            ErrorCode::ProtocolMismatch,
            ErrorCode::AlreadyResolved,
            ErrorCode::AgentAuthRequired,
            ErrorCode::LimitExceeded,
        ] {
            let json = serde_json::to_value(code).unwrap();
            assert_eq!(json, code.as_str());
        }
    }
}
