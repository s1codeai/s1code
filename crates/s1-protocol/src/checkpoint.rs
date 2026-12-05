use serde::{Deserialize, Serialize};

use crate::attachment::Attachment;
use crate::ids::{ThreadId, TurnId};
use crate::model::Timestamp;
use crate::names::{from_unit_name, unit_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointStatus {
    Ready,
    Missing,
    Error,
}

impl CheckpointStatus {
    pub fn as_str(self) -> &'static str {
        unit_name(&self)
    }

    pub fn parse(value: &str) -> Option<Self> {
        from_unit_name(value)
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RollbackFailure {
    RollbackTargetInvalid,
    ActiveProviderChanged,
    ProviderTurnUnavailable,
    SharedWorkspace,
    UnexpectedFailure,
}

impl RollbackFailure {
    pub fn as_str(self) -> &'static str {
        unit_name(&self)
    }

    pub fn parse(value: &str) -> Option<Self> {
        from_unit_name(value)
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
