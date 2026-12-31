crate::string_enum! {
    pub enum Problem {
        Busy => "busy",
        Children => "children",
        ReadOnly => "read_only",
        CloudWorkspace => "cloud_workspace",
        Workstream => "workstream",
        Fenced => "fenced",
        Invalid => "invalid",
        Changed => "changed",
        Project => "project",
        Unavailable => "unavailable",
        Incompatible => "incompatible",
        Access => "access",
        Git => "git",
        NotRepository => "not_repository",
        Conflict => "conflict",
        Diverged => "diverged",
        MissingBase => "missing_base",
        Submodule => "submodule",
        Lfs => "lfs",
        TrackedFolders => "tracked_folders",
        UnsafeFolder => "unsafe_folder",
        TooLarge => "too_large",
        Storage => "storage",
        Agent => "agent",
        Interrupted => "interrupted",
    }
}

use crate::ids::{ItemId, ProjectId, ThreadId};
use crate::peer::Access;
use serde::{Deserialize, Serialize};

crate::string_enum! {
    pub enum Phase {
        Waiting => "waiting",
        Preparing => "preparing",
        Sending => "sending",
        Checking => "checking",
        Moved => "moved",
        Failed => "failed",
        Received => "received",
    }
}

impl Phase {
    pub fn frozen(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Sending | Self::Checking | Self::Moved
        )
    }

    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Waiting | Self::Preparing | Self::Sending | Self::Checking
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub id: String,
    pub environment_id: String,
    pub label: String,
    pub phase: Phase,
    pub project_id: Option<ProjectId>,
    pub item_id: Option<ItemId>,
    pub other_thread: Option<ThreadId>,
    pub error: Option<Problem>,
    #[serde(default)]
    pub fenced: bool,
    #[serde(default)]
    pub after_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub environment_id: String,
    pub thread_id: ThreadId,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub environment_id: Option<String>,
    pub label: Option<String>,
    pub project_id: Option<ProjectId>,
    pub continuation_prompt: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OptionsRequest {
    pub thread_id: ThreadId,
    pub item_id: Option<ItemId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Options {
    pub scratch: bool,
    pub targets: Vec<Destination>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Destination {
    pub environment_id: String,
    pub label: String,
    pub access: Access,
    pub reason: Option<Problem>,
    pub projects: Vec<Choice>,
    pub selected: Option<ProjectId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    pub id: ProjectId,
    pub name: String,
    pub root: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Decision {
    pub thread_id: ThreadId,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Start {
        environment_id: String,
        project_id: Option<ProjectId>,
        item_id: Option<ItemId>,
    },
    Decline {
        item_id: ItemId,
    },
    Cancel {
        id: String,
    },
    Check {
        id: String,
    },
    Adopt {
        id: String,
    },
}
