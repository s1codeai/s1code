use std::collections::BTreeMap;

use nsh_core::prelude::*;
use s1_protocol::attachment::Attachment;
use s1_protocol::context::{ContextRecord, MessageContext};
use s1_protocol::ids::ClientMsgId;
use s1_protocol::item::{
    CommandOutput, DelegatedFrom, DiffHunk, Item, ItemBody, Location, PlanEntry, Question,
    QuestionOption, WebResult,
};

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    ActionCode, ContextResetReason, DelegationStatus, ItemKind, ItemStatus, ItemUpdateKind,
    PlanEntryStatus, SystemCode,
};
use crate::steward::{StewardBriefingEntryView, StewardDigestView};

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct LocationView {
    pub path: String,
    pub line: Option<u32>,
}

view_from!(Location => LocationView { path, line });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct HunkView {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<String>,
}

view_from!(DiffHunk => HunkView { old_start, old_lines, new_start, new_lines, lines });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PlanEntryView {
    pub content: String,
    pub status: PlanEntryStatus,
}

view_from!(PlanEntry => PlanEntryView { content, status });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct QuestionOptionView {
    pub label: String,
    pub description: String,
}

view_from!(QuestionOption => QuestionOptionView { label, description });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct QuestionView {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<QuestionOptionView>,
    pub multi_select: bool,
}

view_from!(Question => QuestionView { id, header, question, options, multi_select });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AnswerView {
    pub question_id: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AttachmentView {
    pub kind: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ImageView {
    pub mime_type: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WebResultView {
    pub title: Option<String>,
    pub url: Option<String>,
    pub snippet: Option<String>,
}

view_from!(WebResult => WebResultView { title, url, snippet });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SelectionContextView {
    pub context_id: String,
    pub title: String,
    pub range: String,
    pub excerpt: String,
    pub offsets: Vec<u32>,
    pub line_start: Option<u32>,
    pub line_end: Option<u32>,
}

impl From<&ContextRecord> for SelectionContextView {
    fn from(record: &ContextRecord) -> Self {
        let (title, range, excerpt, line_start, line_end) = match record {
            ContextRecord::Terminal {
                terminal_label,
                line_start,
                line_end,
                text,
                ..
            } => (
                terminal_label.clone(),
                String::new(),
                text.clone(),
                Some(*line_start),
                Some(*line_end),
            ),
            ContextRecord::ReviewComment {
                file_path,
                range_label,
                diff,
                ..
            } => (
                file_path.clone(),
                range_label.clone(),
                diff.clone(),
                None,
                None,
            ),
            ContextRecord::Mention { path, .. } => {
                (path.clone(), String::new(), String::new(), None, None)
            }
        };
        Self {
            context_id: record.context_id().to_owned(),
            title,
            range,
            excerpt,
            line_start,
            line_end,
            offsets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StewardBriefingView {
    pub generated_at: f64,
    pub digest: StewardDigestView,
    pub entries: Vec<StewardBriefingEntryView>,
    pub narrative: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ItemView {
    pub item_id: String,
    pub turn_id: String,
    pub kind: ItemKind,
    pub action: Option<ActionCode>,
    pub status: ItemStatus,
    pub text: String,
    pub target: String,
    pub path: String,
    pub new_path: Option<String>,
    pub locations: Vec<LocationView>,
    pub lines: Option<u32>,
    pub matches: Option<u32>,
    pub files: Option<u32>,
    pub preview: String,
    pub push_hook_approval_unavailable: bool,
    pub tool: String,
    pub images: Vec<ImageView>,
    pub viewed_image: Option<String>,
    pub web_results: Vec<WebResultView>,
    pub web_search: bool,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<HunkView>,
    pub command: String,
    pub cwd: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<f64>,
    pub output_head: String,
    pub output_tail: String,
    pub omitted_bytes: f64,
    pub entries: Vec<PlanEntryView>,
    pub agent_id: String,
    pub task_status: Option<DelegationStatus>,
    pub child_thread_id: Option<String>,
    pub conclusion: Option<String>,
    pub delegated_by: Option<String>,
    pub wake: bool,
    pub request_id: String,
    pub questions: Vec<QuestionView>,
    pub answers: Vec<AnswerView>,
    pub attachments: Vec<AttachmentView>,
    pub selection_context: Vec<SelectionContextView>,
    pub system_code: Option<SystemCode>,
    pub system_detail: Option<String>,
    pub reset_reason: Option<ContextResetReason>,
    pub steward_briefing: Option<StewardBriefingView>,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ItemUpdate {
    pub kind: ItemUpdateKind,
    pub item: Option<ItemView>,
    pub text: String,
}

pub fn item(i: &Item) -> ItemView {
    let mut view = shared_fields(i);
    match &i.body {
        ItemBody::UserMsg {
            text,
            delegated_from,
            client_msg_id,
            attachments,
            context,
        } => user_message(
            &mut view,
            text,
            delegated_from.as_ref(),
            client_msg_id.as_ref(),
            attachments,
            context.as_ref(),
        ),
        ItemBody::AgentMsg { text } | ItemBody::ProposedPlan { text } => view.text = text.clone(),
        ItemBody::Thought { text, duration_ms } => {
            view.text = text.clone();
            view.duration_ms = duration_ms.map(|d| d as f64);
        }
        ItemBody::Plan { entries } => view.entries = entries.clone().bridge(),
        ItemBody::Question {
            request_id,
            questions,
            answers,
        } => question(&mut view, request_id, questions, answers.as_ref()),
        ItemBody::ReadSearch {
            target,
            locations,
            lines,
            matches,
            files,
            preview,
            ..
        } => read_search(
            &mut view, target, locations, *lines, *matches, *files, preview,
        ),
        ItemBody::EditDiff {
            path,
            new_path,
            added,
            removed,
            hunks,
            ..
        } => edit_diff(&mut view, path, new_path.as_ref(), *added, *removed, hunks),
        ItemBody::ExecCommand {
            command,
            cwd,
            exit_code,
            duration_ms,
            output,
        } => command_output(
            &mut view,
            command,
            cwd.as_deref(),
            *exit_code,
            *duration_ms,
            output,
        ),
        ItemBody::Delegation {
            child_thread_id,
            agent_id,
            task,
            task_status,
            conclusion,
            ..
        } => delegation(
            &mut view,
            child_thread_id.as_ref(),
            agent_id,
            task,
            *task_status,
            conclusion.as_ref(),
        ),
        ItemBody::Generic {
            tool,
            target,
            result,
            ..
        } => generic_tool(&mut view, tool, target.as_ref(), result.as_ref()),
        ItemBody::ContextReset { reason } => view.reset_reason = Some((*reason).into()),
        ItemBody::System { code, params } => system_item(&mut view, *code, params),
        ItemBody::StewardBriefing {
            generated_at,
            digest,
            entries,
            narrative,
        } => briefing(
            &mut view,
            *generated_at,
            digest,
            entries,
            narrative.as_deref(),
        ),
    }
    view
}

fn shared_fields(i: &Item) -> ItemView {
    ItemView {
        item_id: i.item_id.to_string(),
        turn_id: i.turn_id.to_string(),
        kind: ItemKind::from(&i.body),
        action: i.body.action().map(ActionCode::from),
        status: i.status.into(),
        viewed_image: (i.status == s1_protocol::item::ItemStatus::Completed)
            .then_some(i.body.viewed_image_path())
            .flatten()
            .filter(|path| s1_protocol::attachment::workspace_image_mime(path).is_some())
            .map(str::to_owned),
        created_at: i.created_at as f64,
        updated_at: i.updated_at as f64,
        ..ItemView::default()
    }
}

fn user_message(
    view: &mut ItemView,
    text: &str,
    delegated_from: Option<&DelegatedFrom>,
    client_msg_id: Option<&ClientMsgId>,
    attachments: &[Attachment],
    context: Option<&MessageContext>,
) {
    view.text = text.to_owned();
    view.selection_context = selection_contexts(context, text);
    view.attachments = attachments.iter().map(attachment).collect();
    view.delegated_by = delegated_from.map(|d| d.agent_id.clone());
    view.wake = client_msg_id.is_some_and(|id| id.as_str().starts_with("s1-wake:"));
}

fn selection_contexts(context: Option<&MessageContext>, text: &str) -> Vec<SelectionContextView> {
    let Some(context) = context else {
        return Vec::new();
    };
    let mut views: Vec<_> = context
        .records
        .iter()
        .map(SelectionContextView::from)
        .collect();
    for (record, offset) in context.reference_offsets(text) {
        if let Some(view) = views
            .iter_mut()
            .find(|view| view.context_id == record.context_id())
        {
            view.offsets.push(offset);
        }
    }
    views
}

fn attachment(attachment: &Attachment) -> AttachmentView {
    AttachmentView {
        kind: attachment.kind.as_str().to_owned(),
        name: attachment.name.clone(),
        mime_type: attachment.mime_type.clone(),
        size_bytes: attachment.size_bytes as f64,
    }
}

fn read_search(
    view: &mut ItemView,
    target: &str,
    locations: &[Location],
    lines: Option<u32>,
    matches: Option<u32>,
    files: Option<u32>,
    preview: &Option<String>,
) {
    view.target = target.to_owned();
    view.locations = locations.to_vec().bridge();
    view.lines = lines;
    view.matches = matches;
    view.files = files;
    view.preview = preview.clone().unwrap_or_default();
}

fn edit_diff(
    view: &mut ItemView,
    path: &str,
    new_path: Option<&String>,
    added: u32,
    removed: u32,
    hunks: &[DiffHunk],
) {
    view.path = path.to_owned();
    view.target = path.to_owned();
    view.new_path = new_path.cloned();
    view.added = added;
    view.removed = removed;
    view.hunks = hunks.to_vec().bridge();
}

fn command_output(
    view: &mut ItemView,
    command: &str,
    cwd: Option<&str>,
    exit_code: Option<i32>,
    duration_ms: Option<u64>,
    output: &CommandOutput,
) {
    view.command = command.to_owned();
    view.target = command.to_owned();
    view.cwd = cwd.map(str::to_owned);
    view.exit_code = exit_code;
    view.duration_ms = duration_ms.map(|d| d as f64);
    view.output_head = output.head.clone();
    view.output_tail = output.tail.clone();
    view.omitted_bytes = output.omitted_bytes as f64;
}

fn question(
    view: &mut ItemView,
    request_id: &s1_protocol::ids::RequestId,
    questions: &[Question],
    answers: Option<&BTreeMap<String, Vec<String>>>,
) {
    view.request_id = request_id.to_string();
    view.questions = questions.to_vec().bridge();
    view.answers = answer_views(answers);
}

fn answer_views(answers: Option<&BTreeMap<String, Vec<String>>>) -> Vec<AnswerView> {
    answers
        .into_iter()
        .flatten()
        .map(|(question_id, values)| AnswerView {
            question_id: question_id.clone(),
            values: values.clone(),
        })
        .collect()
}

fn generic_tool(
    view: &mut ItemView,
    tool: &str,
    target: Option<&String>,
    result: Option<&serde_json::Value>,
) {
    if let Some(result) = result {
        view.web_results = WebResult::from_array(&result["web_results"]).bridge();
        if view.web_results.is_empty() {
            view.preview = generic_preview(result);
            view.push_hook_approval_unavailable =
                serde_json::from_str::<serde_json::Value>(&view.preview).is_ok_and(|error| {
                    use s1_protocol::pull_request::tools::PullRequestForgeFailureCode;
                    error["_tag"] == "PullRequestForgeError"
                        && error["code"]
                            == PullRequestForgeFailureCode::PushHookApprovalUnavailable.as_str()
                });
        }
        view.images = result_images(result);
    }
    view.web_search = s1_protocol::item::is_web_search_tool(tool);
    if view.web_search && view.action == Some(ActionCode::Fetch) {
        view.action = Some(ActionCode::Search);
    }
    view.tool = tool.to_owned();
    view.target = target.cloned().unwrap_or_else(|| tool.to_owned());
}

fn delegation(
    view: &mut ItemView,
    child_thread_id: Option<&s1_protocol::ids::ThreadId>,
    agent_id: &str,
    task: &str,
    task_status: s1_protocol::item::DelegationStatus,
    conclusion: Option<&String>,
) {
    view.target = task.to_owned();
    view.agent_id = agent_id.to_owned();
    view.task_status = Some(task_status.into());
    view.child_thread_id = child_thread_id.map(ToString::to_string);
    view.conclusion = conclusion.cloned();
}

fn briefing(
    view: &mut ItemView,
    generated_at: s1_protocol::model::Timestamp,
    digest: &s1_protocol::steward::StewardDigest,
    entries: &[s1_protocol::steward::StewardBriefingEntry],
    narrative: Option<&str>,
) {
    view.steward_briefing = Some(StewardBriefingView {
        generated_at: generated_at.bridge(),
        digest: crate::steward::digest("", digest.clone()),
        entries: entries.iter().cloned().map(Into::into).collect(),
        narrative: narrative.map(str::to_owned),
    });
}

fn system_item(
    view: &mut ItemView,
    code: s1_protocol::item::SystemCode,
    params: &serde_json::Map<String, serde_json::Value>,
) {
    view.system_code = Some(system_code(code, params));
    view.system_detail = system_detail(params);
}

fn system_code(
    code: s1_protocol::item::SystemCode,
    params: &serde_json::Map<String, serde_json::Value>,
) -> SystemCode {
    use s1_protocol::item::SystemCode::AgentError;
    match (
        code,
        params.get("error").and_then(serde_json::Value::as_str),
    ) {
        (AgentError, Some("agent_disabled")) => SystemCode::AgentDisabled,
        (AgentError, Some("agent_not_found")) if params.contains_key("detail") => {
            SystemCode::AgentNotInstalled
        }
        (AgentError, Some("agent_not_found")) => SystemCode::AgentNotFound,
        _ => code.into(),
    }
}

fn system_detail(params: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    params
        .get("detail")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|detail| !detail.is_empty())
        .map(str::to_owned)
}

fn result_images(result: &serde_json::Value) -> Vec<ImageView> {
    s1_protocol::attachment::tool_output_images(result)
        .map(|(mime_type, _)| ImageView {
            mime_type: mime_type.to_ascii_lowercase(),
        })
        .collect()
}

fn pretty_json(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn readable_text(text: &str) -> String {
    let trimmed = text.trim();
    let structured = (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'));
    match structured
        .then(|| serde_json::from_str::<serde_json::Value>(trimmed).ok())
        .flatten()
    {
        Some(value) => readable_value(&value),
        None => text.to_owned(),
    }
}

fn readable_value(value: &serde_json::Value) -> String {
    let wrapped = value
        .as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| {
            let (key, inner) = object.iter().next()?;
            matches!(
                key.as_str(),
                "text" | "output" | "message" | "result" | "content"
            )
            .then(|| inner.as_str())
            .flatten()
        });
    match wrapped {
        Some(text) => text.to_owned(),
        None => pretty_json(value),
    }
}

fn generic_preview(result: &serde_json::Value) -> String {
    if let Some(text) = result.as_str() {
        return readable_text(text);
    }
    if let Some(blocks) = result.get("content").unwrap_or(result).as_array() {
        let texts: Vec<&str> = blocks
            .iter()
            .filter_map(|block| block.get("text")?.as_str())
            .collect();
        let structured = result
            .get("structuredContent")
            .filter(|value| !value.is_null());
        let text_is_json = texts.iter().any(|text| {
            serde_json::from_str::<serde_json::Value>(text.trim()).is_ok_and(|v| !v.is_string())
        });
        if let Some(structured) = structured
            && (texts.is_empty() || text_is_json)
        {
            return readable_value(structured);
        }
        let text = texts
            .iter()
            .map(|text| readable_text(text))
            .collect::<Vec<_>>()
            .join("\n");
        return [Some(text), structured.map(readable_value)]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
    }
    match result.get("text").and_then(serde_json::Value::as_str) {
        Some(text) => readable_text(text),
        None if result.is_null() => String::new(),
        None => readable_value(result),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::thread::approval;

    #[test]
    fn recorded_tools_expose_their_result_details() {
        for (recording, expected) in [
            (
                include_str!("../../tests/fixtures/claude-fetch.json"),
                "Example Domain",
            ),
            (
                include_str!("../../tests/fixtures/codex-exit-seven.json"),
                "expected failure",
            ),
        ] {
            let events: Vec<s1_protocol::ThreadEvent> = serde_json::from_str(recording).unwrap();
            let mut state = s1_client_core::ThreadState::default();
            let mut requested = false;
            for (index, event) in events.into_iter().enumerate() {
                state.apply(index as u64 + 1, event);
                if let Some(pending) = state.pending_permissions().first() {
                    let view = approval("local", pending);
                    assert!(view.offers_session);
                    assert!(view.scope_label.is_none());
                    requested = true;
                }
            }
            assert!(requested);
            assert!(state.pending_permissions().is_empty());
            assert!(state.turns()[0].ended_at.is_some());
            assert_eq!(state.item_ids().len(), 1);
            let last = item(state.items().next().unwrap());
            assert!(last.preview.contains(expected) || last.output_head.contains(expected));
        }
    }

    fn generic(result: serde_json::Value) -> ItemView {
        let item: Item = serde_json::from_value(serde_json::json!({
            "item_id": "itm_01M8RK9Z13DTFD912W65JE08KG",
            "turn_id": "trn_01M8RK9QGGYRRZPM245V44WFTP",
            "status": "completed",
            "kind": "generic",
            "action": "call",
            "tool": "lookup",
            "target": "docs",
            "result": result,
            "created_at": 0,
            "updated_at": 0
        }))
        .unwrap();
        super::item(&item)
    }

    #[test]
    fn push_hook_approval_failure_is_available_for_localized_display() {
        let payload = serde_json::json!({
            "_tag": "PullRequestForgeError",
            "code": "push_hook_approval_unavailable",
            "message": "Nothing was pushed."
        });
        assert!(generic(payload.clone()).push_hook_approval_unavailable);
        assert!(
            generic(serde_json::json!({
                "isError": true, "content": [{"type": "text", "text": payload.to_string()}]
            }))
            .push_hook_approval_unavailable
        );
        assert!(
            !generic(serde_json::json!({"error": "push_hook_approval_unavailable"}))
                .push_hook_approval_unavailable
        );
    }

    #[test]
    fn image_and_web_tool_details_use_bounded_structured_views() {
        let mut blocks =
            vec![serde_json::json!({"type":"image","mimeType":"image/svg+xml","data":"AAAA"})];
        blocks.extend(std::iter::repeat_n(
            serde_json::json!({"type":"image","mimeType":"image/png","data":"AAAA"}),
            10,
        ));
        let images = generic(serde_json::json!({"content":blocks}));
        assert_eq!(images.images.len(), 8);
        assert!(
            images
                .images
                .iter()
                .all(|image| image.mime_type == "image/png")
        );

        let search = generic(serde_json::json!({"web_results":[
            {"title":"Parser", "url":"https://example.com", "snippet":"Convert a line"},
            {"title":44}
        ]}));
        assert_eq!(search.web_results.len(), 1);
        assert_eq!(search.web_results[0].title.as_deref(), Some("Parser"));
        assert!(search.preview.is_empty());

        let mut result: Item = serde_json::from_value(serde_json::json!({
            "item_id":"image","turn_id":"turn","status":"running","kind":"generic",
            "action":"read","tool":"view_image","target":"mockup.png","viewed_image_path":"mockup.png",
            "created_at":0,"updated_at":0
        })).unwrap();
        assert_eq!(item(&result).viewed_image, None);
        result.status = s1_protocol::item::ItemStatus::Completed;
        assert_eq!(item(&result).viewed_image.as_deref(), Some("mockup.png"));
        result.status = s1_protocol::item::ItemStatus::Failed;
        assert_eq!(item(&result).viewed_image, None);
    }

    #[test]
    fn generic_results_keep_their_tool_and_readable_payload() {
        let fetched = generic(serde_json::json!({"status": 200, "text": "Parser reference"}));
        assert_eq!(fetched.preview, "Parser reference");
        assert_eq!(fetched.tool, "lookup");
        assert_eq!(fetched.target, "docs");
        let combined = generic(serde_json::json!({
            "content": [{"type": "text", "text": "Two matches"}],
            "structuredContent": {"results": [{"path": "src/parser.rs"}]}
        }));
        assert!(
            combined.preview.contains("Two matches") && combined.preview.contains("src/parser.rs")
        );
        let structured = generic(serde_json::json!({
            "content": [{"type": "image", "mimeType": "image/png", "data": "AAAA"}],
            "structuredContent": {"results": [{"path": "src/parser.rs"}]}
        }));
        assert!(structured.preview.contains("src/parser.rs"));
        assert!(!structured.preview.contains("AAAA"));
        let image = generic(serde_json::json!({"content": [{"type": "image", "data": "AAAA"}]}));
        assert_eq!(image.preview, "");
        let object = generic(serde_json::json!({"rows": 3}));
        assert!(object.preview.contains("\"rows\": 3"));
        let mcp = generic(serde_json::json!({
            "content": [{"type": "text", "text": "{\"taskId\":\"t1\",\"status\":\"running\"}"}],
            "structuredContent": {"taskId": "t1", "status": "running"}
        }));
        assert_eq!(
            mcp.preview,
            "{\n  \"status\": \"running\",\n  \"taskId\": \"t1\"\n}"
        );
        let json_text = generic(serde_json::json!("{\"ok\":true,\"n\":2}"));
        assert!(json_text.preview.contains("\"ok\": true"));
    }

    #[test]
    fn steward_briefing_exposes_structured_digest_entries_and_narrative() {
        let briefing: Item = serde_json::from_value(serde_json::json!({
            "item_id": "itm_brief_1",
            "turn_id": "trn_brief_1",
            "status": "completed",
            "kind": "steward_briefing",
            "generated_at": 1_783_000_000_000i64,
            "digest": {
                "project_id": "prj_1",
                "generated_at": 1_783_000_000_000i64,
                "open_count": 1,
                "auto_executed_count": 0,
                "failed_ci_count": 0,
                "reclaimable_bytes": 0,
                "stale_branch_count": 0,
                "stale_worktree_count": 0,
                "review_requested_count": 0,
                "new_issue_count": 0,
                "uncommitted_thread_count": 1,
                "file_overlap_count": 0,
                "unpushed_branch_count": 0,
                "stalled_thread_count": 0
            },
            "entries": [{
                "proposal_id": "prp_1",
                "action_kind": "review_uncommitted_thread",
                "payload": {
                    "kind": "uncommitted_thread",
                    "thread_id": "thr_1",
                    "thread_title": "Feature A",
                    "branch": "feat/a",
                    "dirty_files": 2,
                    "insertions": 5,
                    "deletions": 1,
                    "idle_minutes": 45,
                    "sample_paths": ["src/lib.rs"]
                }
            }],
            "narrative": "1 thread has uncommitted changes.",
            "created_at": 1_783_000_000_000i64,
            "updated_at": 1_783_000_000_000i64
        }))
        .unwrap();
        let view = item(&briefing);
        assert_eq!(view.kind, ItemKind::StewardBriefing);
        let structured = view.steward_briefing.unwrap();
        assert_eq!(structured.digest.uncommitted_thread_count, 1);
        assert_eq!(
            structured.narrative.as_deref(),
            Some("1 thread has uncommitted changes.")
        );
        assert_eq!(structured.entries.len(), 1);
        assert_eq!(
            structured.entries[0].payload.thread_id.as_deref(),
            Some("thr_1")
        );
        assert_eq!(structured.entries[0].payload.dirty_files, Some(2));
    }
}
