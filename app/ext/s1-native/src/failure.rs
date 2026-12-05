use nsh_core::prelude::*;
use s1_protocol::ErrorCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum FailureCode {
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
    EmptyMessage,
    HomeUnknown,
    LiveUnavailable,
    PermissionNotPending,
    RestartFailed,
    SessionStartFailed,
    UnknownEnvironment,
    UnknownThread,
}

impl From<ErrorCode> for FailureCode {
    fn from(code: ErrorCode) -> Self {
        match code {
            ErrorCode::ProtocolMismatch => Self::ProtocolMismatch,
            ErrorCode::HandshakeRequired => Self::HandshakeRequired,
            ErrorCode::UnknownOp => Self::UnknownOp,
            ErrorCode::InvalidParams => Self::InvalidParams,
            ErrorCode::NotFound => Self::NotFound,
            ErrorCode::AlreadyExists => Self::AlreadyExists,
            ErrorCode::ThreadBusy => Self::ThreadBusy,
            ErrorCode::CheckoutBusy => Self::CheckoutBusy,
            ErrorCode::WorktreeUnavailable => Self::WorktreeUnavailable,
            ErrorCode::WorktreeFetchFailed => Self::WorktreeFetchFailed,
            ErrorCode::WorktreeCreateFailed => Self::WorktreeCreateFailed,
            ErrorCode::WorktreeNoCommits => Self::WorktreeNoCommits,

            ErrorCode::AlreadyResolved => Self::AlreadyResolved,
            ErrorCode::PermissionExpired => Self::PermissionExpired,
            ErrorCode::AgentNotFound => Self::AgentNotFound,
            ErrorCode::AgentDisabled => Self::AgentDisabled,
            ErrorCode::AgentStartFailed => Self::AgentStartFailed,
            ErrorCode::AgentAuthRequired => Self::AgentAuthRequired,
            ErrorCode::NotARepository => Self::NotARepository,
            ErrorCode::Disconnected => Self::Disconnected,
            ErrorCode::RollbackFailed => Self::RollbackFailed,
            ErrorCode::ContextTransferPending => Self::ContextTransferPending,
            ErrorCode::HasRunningChildren => Self::HasRunningChildren,
            ErrorCode::ChildStopFailed => Self::ChildStopFailed,
            ErrorCode::Internal => Self::Internal,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ActionResult {
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub id: Option<String>,
    pub detail: Option<String>,
}

impl ActionResult {
    pub fn ok() -> Self {
        Self {
            ok: true,
            code: None,
            id: None,
            detail: None,
        }
    }

    pub fn with_id(id: String) -> Self {
        Self {
            ok: true,
            code: None,
            id: Some(id),
            detail: None,
        }
    }

    pub fn failed(code: impl Into<FailureCode>) -> Self {
        Self {
            ok: false,
            code: Some(code.into()),
            id: None,
            detail: None,
        }
    }
}
