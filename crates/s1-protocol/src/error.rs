use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::string_enum;

string_enum! {
    pub enum ErrorCode {
        ProtocolMismatch => "protocol_mismatch",
        HandshakeRequired => "handshake_required",
        UnknownOp => "unknown_op",
        InvalidParams => "invalid_params",
        NotFound => "not_found",
        AlreadyExists => "already_exists",
        ServerBusy => "server_busy",
        ThreadBusy => "thread_busy",
        ThreadChanged => "thread_changed",
        CheckoutBusy => "checkout_busy",
        GitCommitHookFailed => "git_commit_hook_failed",
        GitInitFailed => "git_init_failed",
        WorktreeUnavailable => "worktree_unavailable",
        WorktreeFetchFailed => "worktree_fetch_failed",
        WorktreeCreateFailed => "worktree_create_failed",
        WorktreeSparsePatternsUnavailable => "worktree_sparse_patterns_unavailable",
        WorktreeNoCommits => "worktree_no_commits",
        ScratchInsideCheckout => "scratch_inside_checkout",

        AlreadyResolved => "already_resolved",
        PermissionExpired => "permission_expired",
        BrowserUnavailable => "browser_unavailable",
        BrowserInstallFailed => "browser_install_failed",
        BrowserClosed => "browser_closed",
        BrowserStale => "browser_stale",
        BrowserTimeout => "browser_timeout",
        BrowserFailed => "browser_failed",
        BrowserBlocked => "browser_blocked",
        BrowserProfileInUse => "browser_profile_in_use",
        AgentNotFound => "agent_not_found",
        AgentDisabled => "agent_disabled",
        AgentStartFailed => "agent_start_failed",
        AgentAuthRequired => "agent_auth_required",
        NotARepository => "not_a_repository",
        Disconnected => "disconnected",
        RollbackFailed => "rollback_failed",
        ContextTransferPending => "context_transfer_pending",
        ResultContextUnsupported => "result_context_unsupported",
        AttachmentRejected => "attachment_rejected",
        HasRunningChildren => "has_running_children",
        DoneBlocked => "settle_blocked",
        WorkstreamRefused => "workstream_refused",
        ChildStopFailed => "child_stop_failed",
        InsufficientScope => "insufficient_scope",
        TailnetUnavailable => "tailnet_unavailable",
        TunnelLimit => "tunnel_limit",
        LocalOwnerRequired => "local_owner_required",
        StopUnsupported => "stop_unsupported",
        RestartUnsupported => "restart_unsupported",
        UpdateUnsupported => "update_unsupported",
        UpdateFailed => "update_failed",
        AgentStopped => "agent_stopped",
        RequestTimeout => "request_timeout",
        Internal => "internal",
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

    pub fn without_retry(self) -> Self {
        self.with("retryable", false)
    }

    pub fn allows_retry(&self) -> bool {
        self.params
            .get("retryable")
            .is_none_or(|value| value == true)
    }

    pub fn settles(&self, may_have_arrived: bool) -> bool {
        self.code != ErrorCode::Disconnected
            && !(may_have_arrived
                && matches!(
                    self.code,
                    ErrorCode::ServerBusy | ErrorCode::ResultContextUnsupported
                ))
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
    fn a_host_too_busy_to_look_says_nothing_about_an_earlier_attempt() {
        for (code, first, later) in [
            (ErrorCode::Disconnected, false, false),
            (ErrorCode::ServerBusy, true, false),
            (ErrorCode::ResultContextUnsupported, true, false),
            (ErrorCode::ThreadBusy, true, true),
        ] {
            let error = RpcError::new(code);
            assert_eq!((error.settles(false), error.settles(true)), (first, later));
        }
    }

    #[test]
    fn retry_veto_survives_the_wire_and_legacy_errors_leave_policy_to_the_caller() {
        let legacy = RpcError::new(ErrorCode::Internal);
        assert!(legacy.allows_retry());
        let wire = serde_json::to_string(&legacy.without_retry()).unwrap();
        let error: RpcError = serde_json::from_str(&wire).unwrap();
        assert_eq!(error.code, ErrorCode::Internal);
        assert!(!error.allows_retry());
    }

    #[test]
    fn empty_params_are_omitted() {
        let json = serde_json::to_string(&RpcError::new(ErrorCode::Internal)).unwrap();
        assert_eq!(json, r#"{"code":"internal"}"#);
    }
}
