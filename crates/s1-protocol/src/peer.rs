use serde::{Deserialize, Serialize};

use crate::permission::PermissionMode;
use crate::remote::{Grants, Scope};

pub const MAX_ADDRESSES: usize = 12;

crate::string_enum! {
    pub enum Access {
        ReadOnly => "read-only",
        ApprovalRequired => "approval-required",
        AutoAcceptEdits => "auto-accept-edits",
        Auto => "auto",
        FullAccess => "full-access",
    }
}

impl Access {
    pub fn grants(self) -> Grants {
        use Scope::{Operate, Read, Settings, SourceControl};
        match self {
            Self::ReadOnly => Grants::from_scopes(&[Read]),
            Self::FullAccess => Grants::from_scopes(&[Read, Operate, Settings, SourceControl]),
            Self::ApprovalRequired | Self::AutoAcceptEdits | Self::Auto => {
                Grants::from_scopes(&[Read, Operate])
            }
        }
    }

    pub fn limit(self) -> Option<PermissionMode> {
        match self {
            Self::ReadOnly => None,
            Self::ApprovalRequired => Some(PermissionMode::ApprovalRequired),
            Self::AutoAcceptEdits => Some(PermissionMode::AutoAcceptEdits),
            Self::Auto => Some(PermissionMode::Auto),
            Self::FullAccess => Some(PermissionMode::FullAccess),
        }
    }
}

crate::string_enum! {
    pub enum Status {
        Reachable => "reachable",
        Unreachable => "unreachable",
        Expired => "expired",
    }
}

crate::string_enum! {
    pub enum Failure {
        NoAddress => "no_address",
        InsecureRoute => "insecure_route",
        Unreachable => "unreachable",
        WrongEnvironment => "wrong_environment",
        SelfLink => "self_link",
        NoPermission => "no_permission",
        AlreadyLinked => "already_linked",
        Incompatible => "incompatible",
        Refused => "refused",
        Storage => "storage",
        ThreadMissing => "thread_missing",
    }
}

#[derive(Serialize, Deserialize)]
pub struct MachineName {
    pub environment_id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize)]
pub struct Issue {
    pub access: Access,
    pub label: String,
}

#[derive(Serialize, Deserialize)]
pub struct Create {
    pub urls: Vec<String>,
    pub pairing_code: String,
    pub access: Access,
    pub expected_environment_id: Option<String>,
    #[serde(default)]
    pub keep_existing: bool,
    #[serde(default)]
    pub allow_lan: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub environment_id: String,
    #[serde(default)]
    pub grant_id: String,
    pub label: String,
    pub urls: Vec<String>,
    pub access: Access,
    pub status: Status,
    pub linked_at: i64,
    pub expires_at: i64,
    pub last_reached_at: Option<i64>,
    pub last_error: Option<Failure>,
}

#[derive(Serialize, Deserialize)]
pub struct Remove {
    pub environment_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_grant_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    #[serde(default)]
    pub changed: bool,
    pub removed: bool,
    pub ended_there: bool,
}

#[derive(Serialize, Deserialize)]
pub struct PairClient {
    pub environment_id: String,
    pub client_label: String,
    #[serde(default)]
    pub for_link: Option<Access>,
}

#[derive(Serialize, Deserialize)]
pub struct Pairing {
    pub environment_id: String,
    pub urls: Vec<String>,
    pub code: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRequest {
    pub environment_id: Option<String>,
    pub hint: Option<String>,
    pub url: Option<String>,
    pub reason: Option<String>,
    pub requested_access: Option<Access>,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Outcome {
    Pending,
    Linked {
        environment_id: String,
        label: String,
        access: Access,
    },
    Failed {
        failure: Failure,
    },
    Declined,
    Cancelled,
}

#[derive(Serialize, Deserialize)]
pub struct Answer {
    pub thread_id: crate::ids::ThreadId,
    pub item_id: crate::ids::ItemId,
    pub decision: Decision,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Decision {
    UseExisting { environment_id: String },
    Decline,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThreadRead {
    pub environment_id: String,
    pub thread_id: crate::ids::ThreadId,
    pub request_id: crate::ids::RequestId,
    pub query: Query,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Query {
    Watch { after_seq: Option<u64> },
    Earlier { before_item: crate::ids::ItemId },
    Item { item_id: crate::ids::ItemId },
}

#[derive(Serialize, Deserialize)]
pub struct CloseRead {
    pub request_id: crate::ids::RequestId,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ThreadPage {
    pub environment_id: String,
    pub thread_id: crate::ids::ThreadId,
    pub title: String,
    pub label: String,
    pub status: crate::model::ThreadStatus,
    pub window: Window,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Window {
    Current {
        subscription: crate::ops::ThreadSubscription,
        events: Vec<(u64, crate::ThreadEvent)>,
    },
    Earlier {
        page: crate::ops::HistoryPage,
    },
    Item {
        item: Box<crate::item::Item>,
    },
}
