use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use std::collections::BTreeMap;

use crate::attachment::Attachment;
use crate::ids::{ClientMsgId, ItemId, RequestId, TaskId, ThreadId, TurnId};
use crate::model::Timestamp;
use crate::string_enum;

string_enum! {
    pub enum ActionCode {
        Read => "read",
        Search => "search",
        List => "list",
        Edit => "edit",
        Create => "create",
        Delete => "delete",
        Move => "move",
        Execute => "execute",
        Delegate => "delegate",
        Fetch => "fetch",
        Call => "call",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelHandoff {
    pub from: crate::model_selection::ModelSelection,
    pub to: crate::model_selection::ModelSelection,
}

pub const COMPACTION_TOOL: &str = "context_compaction";
pub const GOAL_TOOL: &str = "project_goal_saved";

pub fn is_web_search_tool(tool: &str) -> bool {
    ["websearch", "web_search", "web search"]
        .iter()
        .any(|name| tool.eq_ignore_ascii_case(name))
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordinal: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<crate::message::MessagePhase>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub omits_steps: bool,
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
            ordinal: None,
            phase: None,
            omits_steps: false,
        }
    }

    pub fn viewed_image(&self) -> Option<&str> {
        self.body.viewed_image_path().filter(|path| {
            self.status == ItemStatus::Completed
                && crate::attachment::workspace_image_mime(path).is_some()
        })
    }

    pub fn compact_command(&mut self) {
        if let ItemBody::ExecCommand { output, .. } = &mut self.body
            && output.head.len() + output.tail.len() > 2048
        {
            output.deferred = true;
            let head = std::mem::take(&mut output.head);
            if output.tail.is_empty() {
                output.tail = head;
            }
            let cut = output
                .tail
                .ceil_char_boundary(output.tail.len().saturating_sub(384));
            let end = &output.tail[cut..];
            output.tail = match end.split_once('\n') {
                Some((_, lines)) if !lines.trim().is_empty() => lines.to_owned(),
                _ => end.to_owned(),
            };
            output.artifact_path = None;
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        moved_from: Option<Box<crate::handoff::Origin>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context: Option<crate::context::MessageContext>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<Box<crate::model_selection::ModelSelection>>,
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
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_message: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        answered_by_agent: bool,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        viewed_image_path: Option<String>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        child_environment_id: Option<String>,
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
        server: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        viewed_image_path: Option<String>,
    },
    ContextReset {
        reason: ContextResetReason,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        handoff: Option<Box<ModelHandoff>>,
    },
    System {
        code: SystemCode,
        #[serde(default, skip_serializing_if = "Map::is_empty")]
        params: Map<String, Value>,
    },
    HandoffRequest {
        request: Box<crate::handoff::Proposal>,
    },
    LinkRequest {
        request: Box<crate::peer::LinkRequest>,
    },
    SecretRequest {
        label: String,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delivery: Option<SecretDelivery>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<SecretField>>,
        secret_status: SecretStatus,
    },
    HtmlRender {
        attachment_id: String,
        title: String,
        height: u32,
    },
    SentMessage {
        text: String,
    },
    Ask {
        ask: Box<crate::workstream::ask::ProjectAsk>,
    },
    ProjectFile {
        file_id: String,
        path: String,
    },
    TaskNews {
        news: Vec<crate::workstream::task::TaskNews>,
    },
}

string_enum! {
    pub enum SecretStatus {
        Pending => "pending",
        Saved => "saved",
        Declined => "declined",
        Cancelled => "cancelled",
    }
}

string_enum! {
    pub enum SecretDelivery {
        File => "file",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretField {
    pub name: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optional: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

impl WebResult {
    pub fn from_array(value: &Value) -> Vec<Self> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let field = |name| {
                    entry
                        .get(name)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(str::to_owned)
                };
                let result = Self {
                    title: field("title"),
                    url: field("url"),
                    snippet: field("snippet"),
                };
                (result.title.is_some() || result.url.is_some() || result.snippet.is_some())
                    .then_some(result)
            })
            .collect()
    }
}

impl ItemBody {
    pub fn is_user_authored(&self) -> bool {
        matches!(self,Self::UserMsg {client_msg_id,delegated_from:None,moved_from:None,..}
            if !client_msg_id.as_ref().is_some_and(ClientMsgId::is_wake))
    }

    pub fn said(&self) -> Option<&str> {
        match self {
            Self::AgentMsg { text } | Self::SentMessage { text } => Some(text),
            _ => None,
        }
    }

    pub fn answered_by_message(&self) -> bool {
        matches!(
            self,
            Self::Question {
                by_message: true,
                ..
            }
        )
    }

    pub fn viewed_image_path(&self) -> Option<&str> {
        match self {
            Self::ReadSearch {
                viewed_image_path, ..
            }
            | Self::Generic {
                viewed_image_path, ..
            } => viewed_image_path.as_deref(),
            _ => None,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::UserMsg { .. } => "user_msg",
            Self::AgentMsg { .. } => "agent_msg",
            Self::Thought { .. } => "thought",
            Self::Plan { .. } => "plan",
            Self::ProposedPlan { .. } => "proposed_plan",
            Self::Question { .. } => "question",
            Self::ReadSearch { .. } => "read_search",
            Self::EditDiff { .. } => "edit_diff",
            Self::ExecCommand { .. } => "exec_command",
            Self::Delegation { .. } => "delegation",
            Self::Generic { .. } => "generic",
            Self::ContextReset { .. } => "context_reset",
            Self::System { .. } => "system",
            Self::HandoffRequest { .. } => "handoff_request",
            Self::LinkRequest { .. } => "link_request",
            Self::SecretRequest { .. } => "secret_request",
            Self::HtmlRender { .. } => "html_render",
            Self::SentMessage { .. } => "sent_message",
            Self::Ask { .. } => "ask",
            Self::ProjectFile { .. } => "project_file",
            Self::TaskNews { .. } => "task_news",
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

    pub fn notice(&self) -> Option<String> {
        let Self::System { code, params } = self else {
            return None;
        };
        let reason = ["detail", "error"].iter().find_map(|key| {
            let text = params.get(*key)?.as_str()?.trim();
            (!text.is_empty()).then_some(text)
        });
        Some(reason.unwrap_or(code.as_str()).to_owned())
    }

    pub fn system(code: SystemCode) -> Self {
        Self::System {
            code,
            params: Map::new(),
        }
    }

    pub fn generic(
        action: ActionCode,
        tool: impl Into<String>,
        target: Option<String>,
        result: Option<Value>,
    ) -> Self {
        Self::Generic {
            action,
            tool: tool.into(),
            server: None,
            target,
            input: None,
            result,
            viewed_image_path: None,
        }
    }

    pub fn with_input(mut self, arguments: &Value) -> Self {
        if let Self::Generic { input, .. } = &mut self {
            *input = match arguments {
                Value::Null => None,
                Value::Object(object) if object.is_empty() => None,
                other => Some(other.clone()),
            };
        }
        self
    }

    pub fn mcp(server: &str, tool: &str, input: &Value, result: Option<Value>) -> Self {
        let mut body = Self::generic(ActionCode::Call, tool, Some(server.to_owned()), result)
            .with_input(input);
        if let Self::Generic { server: from, .. } = &mut body {
            *from = Some(server.to_owned());
        }
        body
    }

    pub fn compaction() -> Self {
        Self::generic(ActionCode::Call, COMPACTION_TOOL, None, None)
    }

    pub fn compaction_failed(reason: Option<&str>) -> Self {
        let reason = reason.map(str::trim).filter(|reason| !reason.is_empty());
        Self::generic(
            ActionCode::Call,
            COMPACTION_TOOL,
            None,
            reason.map(Value::from),
        )
    }

    pub fn viewed_image(action: ActionCode, target: Option<&str>) -> Option<String> {
        target
            .filter(|path| {
                action == ActionCode::Read
                    && crate::attachment::workspace_image_mime(path).is_some()
            })
            .map(str::to_owned)
    }

    pub fn is_compaction(&self) -> bool {
        matches!(self, Self::Generic { tool, .. } if tool == COMPACTION_TOOL)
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deferred: bool,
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
    ResumeFailed,
}

string_enum! {
    pub enum SystemCode {
        Interrupted => "interrupted",
        RestartContinuation => "restart_continuation",
        AgentExited => "agent_exited",
        AgentError => "agent_error",
        AgentDisabled => "agent_disabled",
        AgentNotFound => "agent_not_found",
        AgentNotInstalled => "agent_not_installed",
        AgentAuthRequired => "agent_auth_required",
        CloudAgentNotStarted => "cloud_agent_not_started",
        SideChatContext => "side_chat_context",
        BranchNotRenamed => "branch_not_renamed",
        WorktreeSubmodulesFailed => "worktree_submodules_failed",
    }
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
            ordinal: None,
            phase: None,
            omits_steps: false,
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
            json!({ "kind": "user_msg", "text": "x" }),
            json!({ "kind": "agent_msg", "text": "x" }),
            json!({ "kind": "thought", "text": "x" }),
            json!({ "kind": "plan", "entries": [] }),
            json!({ "kind": "proposed_plan", "text": "x" }),
            json!({ "kind": "question", "request_id": "req_1", "questions": [] }),
            json!({ "kind": "read_search", "action": "read", "target": "a" }),
            json!({ "kind": "edit_diff", "action": "edit", "path": "a", "added": 1, "removed": 0 }),
            json!({ "kind": "exec_command", "command": "ls" }),
            json!({
                "kind": "delegation", "task_id": "tsk_1", "agent_id": "codex", "task": "x",
                "task_status": "running"
            }),
            json!({ "kind": "generic", "action": "call", "tool": "x" }),
            json!({ "kind": "context_reset", "reason": "user_requested" }),
            json!({ "kind": "system", "code": "interrupted" }),
        ];
        for value in bodies {
            let body: ItemBody = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(value["kind"], body.kind());
            assert_eq!(serde_json::to_value(&body).unwrap()["kind"], body.kind());
        }
    }

    #[test]
    fn compaction_rows_are_generic_calls() {
        let body = ItemBody::compaction();
        assert!(body.is_compaction());
        assert_eq!(
            serde_json::to_value(&body).unwrap(),
            json!({ "kind": "generic", "action": "call", "tool": "context_compaction" })
        );
    }
}
