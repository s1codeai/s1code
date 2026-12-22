use serde::{Deserialize, Serialize};

use crate::ids::{ItemId, ProjectId, RequestId, ThreadId, TurnId};
use crate::item::Item;
use crate::model::{AgentInfo, PendingPermission, ProjectSummary, ThreadSummary, Timestamp};
use crate::settings::Settings;
use crate::string_enum;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeltaChannel {
    Message,
    Thought,
}

string_enum! {
    pub enum TurnTrigger {
        User => "user",
        Restart => "restart",
    }
}

string_enum! {
    pub enum StopReason {
        EndTurn => "end_turn",
        MaxTokens => "max_tokens",
        MaxTurnRequests => "max_turn_requests",
        Refusal => "refusal",
        Cancelled => "cancelled",
        Failed => "failed",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_1h_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported_cost_nanos: Option<u64>,
}

string_enum! {
    pub enum PermissionOutcome {
        ApprovedOnce => "approved_once",
        ApprovedSession => "approved_session",
        Denied => "denied",
        Expired => "expired",
        Cancelled => "cancelled",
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
    TurnProgress {
        turn_id: TurnId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_id: Option<String>,
        stream_ms: u64,
        stream_tokens: u64,
    },
    UserMsg {
        item: Item,
    },
    QueuedMessageRemoved {
        item_id: ItemId,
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
    Checkpoint {
        checkpoint: crate::checkpoint::Checkpoint,
    },
    RolledBack {
        turn_ids: Vec<TurnId>,
    },
    GitActionProgress {
        progress: Box<crate::git_action::GitActionProgressEvent>,
    },
}

impl ThreadEvent {
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::TurnStarted { .. } => "turn_started",
            Self::TurnEnded { .. } => "turn_ended",
            Self::TurnProgress { .. } => "turn_progress",
            Self::UserMsg { .. } => "user_msg",
            Self::QueuedMessageRemoved { .. } => "queued_message_removed",
            Self::AgentDelta { .. } => "agent_delta",
            Self::AgentMsg { .. } => "agent_msg",
            Self::Thought { .. } => "thought",
            Self::Plan { .. } => "plan",
            Self::Item { .. } => "item",
            Self::Permission { .. } => "permission",
            Self::ContextReset { .. } => "context_reset",
            Self::System { .. } => "system",
            Self::Checkpoint { .. } => "checkpoint",
            Self::RolledBack { .. } => "rolled_back",
            Self::GitActionProgress { .. } => "git_action_progress",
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

    pub fn item_mut(&mut self) -> Option<&mut Item> {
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
            Self::AgentDelta { item_id, .. } | Self::QueuedMessageRemoved { item_id } => {
                Some(item_id)
            }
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
    ProjectClonesChanged {
        clones: Vec<crate::project_clone::ProjectCloneSnapshot>,
    },
    ThreadUpserted {
        thread: Box<ThreadSummary>,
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
        settings: Box<Settings>,
    },
    WorktreeCleanupUpdated {
        report: crate::worktree::WorktreeCleanupReport,
    },
    HostPressureChanged {
        pressure: Box<crate::host::HostPressure>,
    },
    GitAutoPulled {
        project_id: ProjectId,
        result: crate::workbench::GitPullResult,
    },
    ReviewGuideChanged {
        run: crate::review_guide::GuideRun,
    },
    DaemonUpdateChanged {
        update: Option<crate::update::DaemonUpdateState>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desktop: Option<crate::update::DesktopUpdateStatus>,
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
        let item_id = item.item_id.clone();
        let turn_id = item.turn_id.clone();
        let wrapped = |item: &Item| item.clone();
        let events = [
            ThreadEvent::TurnStarted {
                turn_id: turn_id.clone(),
                trigger: TurnTrigger::User,
                at: 1,
            },
            ThreadEvent::TurnEnded {
                turn_id: turn_id.clone(),
                stop_reason: StopReason::EndTurn,
                at: 2,
                usage: Usage::default(),
            },
            ThreadEvent::TurnProgress {
                turn_id: turn_id.clone(),
                model_id: None,
                stream_ms: 1_500,
                stream_tokens: 300,
            },
            ThreadEvent::UserMsg {
                item: wrapped(&item),
            },
            ThreadEvent::QueuedMessageRemoved {
                item_id: item_id.clone(),
            },
            ThreadEvent::AgentDelta {
                item_id,
                turn_id: turn_id.clone(),
                channel: DeltaChannel::Message,
                text: "do".into(),
            },
            ThreadEvent::AgentMsg {
                item: wrapped(&item),
            },
            ThreadEvent::Thought {
                item: wrapped(&item),
            },
            ThreadEvent::Plan {
                item: wrapped(&item),
            },
            ThreadEvent::Item {
                item: wrapped(&item),
            },
            ThreadEvent::Permission {
                permission: serde_json::from_value(serde_json::json!({
                    "request_id": "req_1", "thread_id": "thr_1", "action": "execute",
                    "created_at": 1
                }))
                .unwrap(),
                outcome: None,
            },
            ThreadEvent::ContextReset {
                item: wrapped(&item),
            },
            ThreadEvent::System {
                item: wrapped(&item),
            },
            ThreadEvent::Checkpoint {
                checkpoint: serde_json::from_value(serde_json::json!({
                    "thread_id": "thr_1", "ordinal": 0, "status": "ready", "captured_at": 1
                }))
                .unwrap(),
            },
            ThreadEvent::RolledBack {
                turn_ids: vec![turn_id],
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
