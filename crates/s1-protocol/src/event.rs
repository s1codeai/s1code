use serde::{Deserialize, Serialize};

use crate::ids::{ItemId, ProjectId, RequestId, ThreadId, TurnId};
use crate::item::Item;
use crate::model::{AgentInfo, PendingPermission, ProjectSummary, ThreadSummary, Timestamp};
use crate::settings::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeltaChannel {
    Message,
    Thought,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnTrigger {
    User,
    Wake,
    Resume,
}

impl TurnTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Wake => "wake",
            Self::Resume => "resume",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    MaxTurnRequests,
    Refusal,
    Cancelled,
    Failed,
}

impl StopReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EndTurn => "end_turn",
            Self::MaxTokens => "max_tokens",
            Self::MaxTurnRequests => "max_turn_requests",
            Self::Refusal => "refusal",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionOutcome {
    ApprovedOnce,
    ApprovedSession,
    Denied,
    Expired,
    Cancelled,
}

impl PermissionOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApprovedOnce => "approved_once",
            Self::ApprovedSession => "approved_session",
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ThreadEvent {
    TurnStarted {
        turn_id: TurnId,
        trigger: TurnTrigger,
        at: Timestamp,
    },
    TurnEnded {
        turn_id: TurnId,
        stop_reason: StopReason,
        at: Timestamp,
        #[serde(default)]
        usage: Usage,
    },
    UserMsg {
        item: Item,
    },
    AgentDelta {
        item_id: ItemId,
        turn_id: TurnId,
        channel: DeltaChannel,
        text: String,
    },
    AgentMsg {
        item: Item,
    },
    Thought {
        item: Item,
    },
    Plan {
        item: Item,
    },
    Item {
        item: Item,
    },
    Permission {
        permission: PendingPermission,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<PermissionOutcome>,
    },
    ContextReset {
        item: Item,
    },
    System {
        item: Item,
    },
}

impl ThreadEvent {
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::TurnStarted { .. } => "turn_started",
            Self::TurnEnded { .. } => "turn_ended",
            Self::UserMsg { .. } => "user_msg",
            Self::AgentDelta { .. } => "agent_delta",
            Self::AgentMsg { .. } => "agent_msg",
            Self::Thought { .. } => "thought",
            Self::Plan { .. } => "plan",
            Self::Item { .. } => "item",
            Self::Permission { .. } => "permission",
            Self::ContextReset { .. } => "context_reset",
            Self::System { .. } => "system",
        }
    }

    pub fn item(&self) -> Option<&Item> {
        match self {
            Self::UserMsg { item }
            | Self::AgentMsg { item }
            | Self::Thought { item }
            | Self::Plan { item }
            | Self::Item { item }
            | Self::ContextReset { item }
            | Self::System { item } => Some(item),
            _ => None,
        }
    }

    pub fn item_id(&self) -> Option<&ItemId> {
        match self {
            Self::AgentDelta { item_id, .. } => Some(item_id),
            Self::Permission { permission, .. } => permission.item_id.as_ref(),
            other => other.item().map(|item| &item.item_id),
        }
    }

    pub fn for_item(item: Item) -> Self {
        use crate::item::ItemBody;
        match item.body {
            ItemBody::UserMsg { .. } => Self::UserMsg { item },
            ItemBody::AgentMsg { .. } => Self::AgentMsg { item },
            ItemBody::Thought { .. } => Self::Thought { item },
            ItemBody::Plan { .. } => Self::Plan { item },
            ItemBody::ContextReset { .. } => Self::ContextReset { item },
            ItemBody::System { .. } => Self::System { item },
            _ => Self::Item { item },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EnvEvent {
    ProjectUpserted {
        project: ProjectSummary,
    },
    ProjectRemoved {
        project_id: ProjectId,
    },
    ThreadUpserted {
        thread: ThreadSummary,
    },
    ThreadRemoved {
        thread_id: ThreadId,
    },
    PermissionPending {
        permission: PendingPermission,
    },
    PermissionResolved {
        request_id: RequestId,
        thread_id: ThreadId,
        outcome: PermissionOutcome,
    },
    AgentsChanged {
        agents: Vec<AgentInfo>,
    },
    SettingsChanged {
        settings: Settings,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{ItemBody, ItemStatus};

    #[test]
    fn thread_event_tag_matches_event_type() {
        let item = Item::new(
            TurnId::from_raw("trn_1"),
            ItemStatus::Completed,
            ItemBody::AgentMsg {
                text: "done".into(),
            },
            5,
        );
        let events = [
            ThreadEvent::for_item(item.clone()),
            ThreadEvent::AgentDelta {
                item_id: item.item_id.clone(),
                turn_id: item.turn_id.clone(),
                channel: DeltaChannel::Message,
                text: "do".into(),
            },
            ThreadEvent::TurnStarted {
                turn_id: TurnId::from_raw("trn_1"),
                trigger: TurnTrigger::User,
                at: 1,
            },
        ];
        for event in events {
            let value = serde_json::to_value(&event).unwrap();
            assert_eq!(value["type"], event.event_type());
            let back: ThreadEvent = serde_json::from_value(value).unwrap();
            assert_eq!(back, event);
        }
    }

    #[test]
    fn for_item_routes_by_body() {
        let tool = Item::new(
            TurnId::from_raw("trn_1"),
            ItemStatus::Running,
            ItemBody::ExecCommand {
                command: "ls".into(),
                cwd: None,
                exit_code: None,
                duration_ms: None,
                output: Default::default(),
            },
            1,
        );
        assert_eq!(ThreadEvent::for_item(tool).event_type(), "item");
    }
}
