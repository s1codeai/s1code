use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use std::collections::BTreeMap;

use crate::attachment::Attachment;
use crate::ids::{ClientMsgId, ItemId, RequestId, TaskId, ThreadId, TurnId};
use crate::macros::string_enum;
use crate::model::Timestamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionCode {
    Read,
    Search,
    List,
    Edit,
    Create,
    Delete,
    Move,
    Execute,
    Delegate,
    Fetch,
    Call,
}

impl ActionCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Search => "search",
            Self::List => "list",
            Self::Edit => "edit",
            Self::Create => "create",
            Self::Delete => "delete",
            Self::Move => "move",
            Self::Execute => "execute",
            Self::Delegate => "delegate",
            Self::Fetch => "fetch",
            Self::Call => "call",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl ItemStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub item_id: ItemId,
    pub turn_id: TurnId,
    pub status: ItemStatus,
    #[serde(flatten)]
    pub body: ItemBody,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Item {
    #[cfg(feature = "ids")]
    pub fn new(turn_id: TurnId, status: ItemStatus, body: ItemBody, at: Timestamp) -> Self {
        Self {
            item_id: ItemId::new(),
            turn_id,
            status,
            body,
            created_at: at,
            updated_at: at,
        }
    }

    pub fn kind(&self) -> &'static str {
        self.body.kind()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemBody {
    UserMsg {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_msg_id: Option<ClientMsgId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delegated_from: Option<DelegatedFrom>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    AgentMsg {
        text: String,
    },
    Thought {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    Plan {
        entries: Vec<PlanEntry>,
    },
    ProposedPlan {
        text: String,
    },
    Question {
        request_id: RequestId,
        questions: Vec<Question>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answers: Option<BTreeMap<String, Vec<String>>>,
    },
    ReadSearch {
        action: ActionCode,
        target: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        locations: Vec<Location>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        matches: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview: Option<String>,
    },
    EditDiff {
        action: ActionCode,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_path: Option<String>,
        added: u32,
        removed: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hunks: Vec<DiffHunk>,
    },
    ExecCommand {
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        #[serde(default)]
        output: CommandOutput,
    },
    Delegation {
        task_id: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        child_thread_id: Option<ThreadId>,
        agent_id: String,
        task: String,
        task_status: DelegationStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        conclusion: Option<String>,
    },
    Generic {
        action: ActionCode,
        tool: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
    },
    ContextReset {
        reason: ContextResetReason,
    },
    System {
        code: SystemCode,
        #[serde(default, skip_serializing_if = "Map::is_empty")]
        params: Map<String, Value>,
    },
}

impl ItemBody {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::UserMsg { .. } => "user_msg",
            Self::AgentMsg { .. } => "agent_msg",
            Self::Thought { .. } => "thought",
            Self::Plan { .. } => "plan",
            Self::ReadSearch { .. } => "read_search",
            Self::EditDiff { .. } => "edit_diff",
            Self::ExecCommand { .. } => "exec_command",
            Self::Delegation { .. } => "delegation",
            Self::ProposedPlan { .. } => "proposed_plan",
            Self::Question { .. } => "question",
            Self::Generic { .. } => "generic",
            Self::ContextReset { .. } => "context_reset",
            Self::System { .. } => "system",
        }
    }

    pub fn action(&self) -> Option<ActionCode> {
        match self {
            Self::ReadSearch { action, .. }
            | Self::EditDiff { action, .. }
            | Self::Generic { action, .. } => Some(*action),
            Self::ExecCommand { .. } => Some(ActionCode::Execute),
            Self::Delegation { .. } => Some(ActionCode::Delegate),
            _ => None,
        }
    }

    pub fn system(code: SystemCode) -> Self {
        Self::System {
            code,
            params: Map::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub header: String,
    pub question: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<QuestionOption>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multi_select: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegatedFrom {
    pub parent_thread_id: ThreadId,
    pub agent_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub content: String,
    pub status: PlanEntryStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanEntryStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffHunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandOutput {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tail: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omitted_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl CommandOutput {
    pub fn is_truncated(&self) -> bool {
        self.omitted_bytes > 0
    }
}

string_enum! {
    pub enum DelegationStatus {
        Queued => "queued",
        Starting => "starting",
        Running => "running",
        Waiting => "waiting",
        Completed => "completed",
        Failed => "failed",
        Interrupted => "interrupted",
        Cancelled => "cancelled",
    }
}

impl DelegationStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Interrupted | Self::Cancelled
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextResetReason {
    UserRequested,
    AgentChanged,
    ResumeFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemCode {
    Interrupted,
    AgentExited,
    AgentError,
    AgentAuthRequired,
    PermissionExpired,
    PermissionDenied,
    TurnCancelled,
    WaitingChildren,
    ChildrenReceived,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn item_flattens_body_with_kind_tag() {
        let item = Item {
            item_id: ItemId::from_raw("itm_1"),
            turn_id: TurnId::from_raw("trn_1"),
            status: ItemStatus::Completed,
            body: ItemBody::EditDiff {
                action: ActionCode::Edit,
                path: "src/lib.rs".into(),
                new_path: None,
                added: 6,
                removed: 4,
                hunks: vec![DiffHunk {
                    old_start: 1,
                    old_lines: 1,
                    new_start: 1,
                    new_lines: 1,
                    lines: vec!["-a".into(), "+b".into()],
                }],
            },
            created_at: 10,
            updated_at: 11,
        };
        let value = serde_json::to_value(&item).unwrap();
        assert_eq!(value["kind"], "edit_diff");
        assert_eq!(value["action"], "edit");
        assert_eq!(value["status"], "completed");
        assert_eq!(value["added"], 6);
        let back: Item = serde_json::from_value(value).unwrap();
        assert_eq!(back, item);
    }

    #[test]
    fn exec_command_defaults_output() {
        let value = json!({
            "item_id": "itm_2",
            "turn_id": "trn_1",
            "status": "running",
            "kind": "exec_command",
            "command": "cargo test",
            "created_at": 1,
            "updated_at": 1
        });
        let item: Item = serde_json::from_value(value).unwrap();
        assert_eq!(item.body.action(), Some(ActionCode::Execute));
        match item.body {
            ItemBody::ExecCommand { output, .. } => assert!(!output.is_truncated()),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn kind_matches_serde_tag() {
        let bodies = [
            ItemBody::AgentMsg { text: "x".into() },
            ItemBody::Plan { entries: vec![] },
            ItemBody::system(SystemCode::Interrupted),
            ItemBody::ContextReset {
                reason: ContextResetReason::UserRequested,
            },
        ];
        for body in bodies {
            let value = serde_json::to_value(&body).unwrap();
            assert_eq!(value["kind"], body.kind());
        }
    }
}
