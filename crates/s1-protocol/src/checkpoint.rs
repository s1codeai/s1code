use serde::{Deserialize, Serialize};

use crate::attachment::Attachment;
use crate::ids::{ThreadId, TurnId};
use crate::model::Timestamp;
use crate::string_enum;

string_enum! {
    pub enum CheckpointStatus {
        Ready => "ready",
        Missing => "missing",
        Error => "error",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointFile {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub thread_id: ThreadId,
    pub ordinal: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub status: CheckpointStatus,
    #[serde(default)]
    pub files: Vec<CheckpointFile>,
    pub captured_at: Timestamp,
}

string_enum! {
    pub enum RollbackFailure {
        RollbackTargetInvalid => "rollback-target-invalid",
        ActiveProviderChanged => "active-provider-changed",
        ProviderTurnUnavailable => "provider-turn-unavailable",
        SharedWorkspace => "shared-workspace",
        UnexpectedFailure => "unexpected-failure",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointRollbackParams {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    #[serde(default)]
    pub restore_files: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointRollbackResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<crate::context::MessageContext>,
}
