use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::names::unit_name;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    ProtocolMismatch,
    HandshakeRequired,
    UnknownOp,
    InvalidParams,
    NotFound,
    AlreadyExists,
    ThreadBusy,
    CheckoutBusy,
    WorktreeUnavailable,
    WorktreeFetchFailed,
    WorktreeCreateFailed,
    WorktreeNoCommits,

    AlreadyResolved,
    PermissionExpired,
    AgentNotFound,
    AgentDisabled,
    AgentStartFailed,
    AgentAuthRequired,
    NotARepository,
    Disconnected,
    RollbackFailed,
    ContextTransferPending,
    HasRunningChildren,
    ChildStopFailed,
    Internal,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        unit_name(&self)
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
}
