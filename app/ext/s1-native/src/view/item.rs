use std::collections::BTreeMap;

use nsh_core::prelude::*;
use s1_protocol::attachment::Attachment;
use s1_protocol::context::{ContextRecord, MessageContext};
use s1_protocol::item::{
    CommandOutput, DiffHunk, Item, ItemBody, Location, PlanEntry, Question, QuestionOption,
    SecretDelivery, WebResult,
};
use s1_protocol::message::substantial;

use s1_protocol::tool_result::{self, FoundTool, Part};

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    ActionCode, ContextResetReason, DelegationStatus, ItemKind, ItemStatus, MessagePhase,
    PlanEntryStatus, ProjectItemKind, ResultFormat, SecretStatus, SystemCode, ToolPartKind,
};
use crate::workstream::tasks::{TaskNewsView, news as task_news};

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
pub struct SecretInputView {
    pub key: String,
    pub label: String,
    pub placeholder: Option<String>,
    pub masked: bool,
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SecretRequestView {
    pub label: String,
    pub reason: String,
    pub page: Option<String>,
    pub host: Option<String>,
    pub file: bool,
    pub multiple: bool,
    pub inputs: Vec<SecretInputView>,
    pub status: SecretStatus,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SavedFileView {
    pub file_id: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct HtmlRenderView {
    pub attachment_id: String,
    pub title: String,
    pub height: u32,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct SecretValueView {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AnswerView {
    pub question_id: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AttachmentView {
    pub offset: Option<u32>,
    pub id: String,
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

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct FoundToolView {
    pub server: Option<String>,
    pub name: String,
    pub description: Option<String>,
}

view_from!(FoundTool => FoundToolView { server, name, description });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ToolFieldView {
    pub name: String,
    pub text: String,
    pub json: bool,
}

view_from!(tool_result::Field => ToolFieldView { name, text, json });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ToolPartView {
    pub kind: ToolPartKind,
    pub text: String,
    pub fields: Vec<ToolFieldView>,
    pub title: Option<String>,
    pub uri: Option<String>,
    pub mime_type: Option<String>,
}

impl From<Part> for ToolPartView {
    fn from(part: Part) -> Self {
        let of = |kind, text| Self {
            kind,
            text,
            fields: Vec::new(),
            title: None,
            uri: None,
            mime_type: None,
        };
        match part {
            Part::Text(text) => of(ToolPartKind::Text, text),
            Part::Markdown(text) => of(ToolPartKind::Markdown, text),
            Part::Json(text) => of(ToolPartKind::Json, text),
            Part::Error(text) => of(ToolPartKind::Error, text),
            Part::Fields(fields) => Self {
                fields: fields.bridge(),
                ..of(ToolPartKind::Fields, String::new())
            },
            Part::Link {
                title,
                uri,
                mime_type,
            } => Self {
                title: Some(title),
                uri,
                mime_type,
                ..of(ToolPartKind::Link, String::new())
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SelectionContextView {
    pub context_id: String,
    pub attachment_id: Option<String>,
    pub result_format: Option<ResultFormat>,
    pub source_thread_id: Option<String>,
    pub source_item_id: Option<String>,
    pub browser_tab_id: Option<String>,
    pub project_item: Option<ProjectItemKind>,
    pub project_item_id: Option<String>,
    pub title: String,
    pub range: String,
    pub excerpt: String,
    pub offsets: Vec<u32>,
    pub line_start: Option<u32>,
    pub line_end: Option<u32>,
}

impl From<&ContextRecord> for SelectionContextView {
    fn from(record: &ContextRecord) -> Self {
        let mut result_format = None;
        let mut source_thread_id = None;
        let mut source_item_id = None;
        let mut browser_tab_id = None;
        let mut project_item = None;
        let mut project_item_id = None;
        let (title, range, excerpt, line_start, line_end) = match record {
            ContextRecord::Image(file) | ContextRecord::File(file) => {
                (file.name.clone(), String::new(), String::new(), None, None)
            }
            ContextRecord::Result {
                label,
                format,
                thread_id,
                item_id,
                text,
                ..
            } => {
                source_thread_id.clone_from(thread_id);
                result_format = Some((*format).into());
                source_item_id = Some(item_id.clone());
                (label.clone(), String::new(), text.clone(), None, None)
            }
            ContextRecord::Browser {
                label,
                tab_id,
                text,
                ..
            } => {
                browser_tab_id = Some(tab_id.clone());
                let (range, excerpt) = s1_client_core::browser::note_preview(text);
                (label.clone(), range, excerpt, None, None)
            }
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
            ContextRecord::ProjectItem {
                label,
                item,
                id,
                thread_id,
                text,
                ..
            } => {
                source_thread_id.clone_from(thread_id);
                project_item = Some((*item).into());
                project_item_id = Some(id.clone());
                (label.clone(), String::new(), text.clone(), None, None)
            }
        };
        Self {
            context_id: record.context_id().to_owned(),
            attachment_id: record.attachment_id().map(str::to_owned),
            result_format,
            source_thread_id,
            source_item_id,
            browser_tab_id,
            project_item,
            project_item_id,
            title,
            range,
            excerpt,
            line_start,
            line_end,
            offsets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct CommandOutputView {
    pub head: String,
    pub tail: String,
    pub omitted: f64,
    pub error: Option<crate::codes::FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct MoveOriginView {
    pub env_id: String,
    pub thread_id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ChatOutcomeView {
    pub thread_id: String,
    pub title: String,
    pub status: Option<DelegationStatus>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ItemView {
    pub phase: Option<MessagePhase>,
    pub substantial: bool,
    pub omits_steps: bool,
    pub output_deferred: Option<bool>,
    pub delivery: Option<crate::codes::Delivery>,
    pub failure: Option<crate::codes::FailureCode>,
    pub failure_detail: Option<String>,
    pub client_msg_id: Option<String>,
    pub answers_ask: Option<String>,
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
    pub preview: String,
    pub push_hook_approval_unavailable: bool,
    pub browser_shown: bool,
    pub browser_unavailable: bool,
    pub tool: String,
    pub server: Option<String>,
    pub tool_search: bool,
    pub input: Vec<ToolFieldView>,
    pub parts: Vec<ToolPartView>,
    pub found_tools: Option<Vec<FoundToolView>>,
    pub images: Vec<ImageView>,
    pub viewed_image: Option<String>,
    pub web_results: Vec<WebResultView>,
    pub web_search: bool,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<HunkView>,
    pub command: String,
    pub program: Option<String>,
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
    pub child_environment_id: Option<String>,
    pub delegate_task_id: Option<String>,
    pub conclusion: Option<String>,
    pub delegated_by: Option<String>,
    pub wake: bool,
    pub woken_by: Vec<ChatOutcomeView>,
    pub moved_from: Option<MoveOriginView>,
    pub request_id: String,
    pub questions: Vec<QuestionView>,
    pub answers: Vec<AnswerView>,
    pub by_message: bool,
    pub attachments: Vec<AttachmentView>,
    pub selection_context: Vec<SelectionContextView>,
    pub system_code: Option<SystemCode>,
    pub system_detail: Option<String>,
    pub reset_reason: Option<ContextResetReason>,
    pub selection: Option<super::env::ModelSelectionView>,
    pub handoff_from: Option<super::env::ModelSelectionView>,
    pub handoff_to: Option<super::env::ModelSelectionView>,
    pub secret: Option<SecretRequestView>,
    pub ask: Option<super::ask::AskView>,
    pub handoff_request: Option<crate::peers::handoff::MoveProposal>,
    pub link_request: Option<crate::peers::LinkRequestView>,
    pub html_render: Option<HtmlRenderView>,
    pub saved_file: Option<SavedFileView>,
    pub task_news: Vec<TaskNewsView>,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ItemLayout {
    pub item_id: String,
    pub turn_id: String,
    pub kind: ItemKind,
    pub status: ItemStatus,
    pub created_at: f64,
    pub action: Option<ActionCode>,
    pub target: String,
    pub path: String,
    pub new_path: Option<String>,
    pub exit_code: Option<i32>,
    pub viewed_image: Option<String>,
    pub images: Vec<ImageView>,
    pub tool: String,
    pub server: Option<String>,
    pub web_search: bool,
    pub task_status: Option<DelegationStatus>,
    pub child_thread_id: Option<String>,
    pub child_environment_id: Option<String>,
    pub delegate_task_id: Option<String>,
    pub system_code: Option<SystemCode>,
    pub reset_reason: Option<ContextResetReason>,
    pub wake: bool,
    pub woken_by: Vec<ChatOutcomeView>,
    pub moved_from: Option<MoveOriginView>,
    pub client_msg_id: Option<String>,
    pub text: String,
    pub attachments: Vec<AttachmentView>,
    pub phase: Option<MessagePhase>,
    pub substantial: bool,
    pub omits_steps: bool,
    pub blocks: Option<bool>,
    pub answers_ask: Option<String>,
    pub saved_file: Option<SavedFileView>,
}

pub fn layout(thread_id: &str, i: &Item) -> ItemLayout {
    let view = shared_fields(i);
    ItemLayout {
        blocks: super::ask::blocks(thread_id, i),
        answers_ask: view.answers_ask,
        item_id: view.item_id,
        turn_id: view.turn_id,
        kind: view.kind,
        status: view.status,
        created_at: view.created_at,
        action: view.action,
        target: view.target,
        path: view.path,
        new_path: view.new_path,
        exit_code: view.exit_code,
        viewed_image: view.viewed_image,
        images: view.images,
        tool: view.tool,
        server: view.server,
        web_search: view.web_search,
        task_status: view.task_status,
        child_thread_id: view.child_thread_id.filter(|id| id != thread_id),
        child_environment_id: view.child_environment_id,
        delegate_task_id: view.delegate_task_id,
        system_code: view.system_code,
        reset_reason: view.reset_reason,
        wake: view.wake,
        woken_by: view.woken_by,
        moved_from: view.moved_from,
        client_msg_id: view.client_msg_id,
        text: view.text,
        attachments: view.attachments,
        phase: view.phase,
        substantial: view.substantial,
        omits_steps: view.omits_steps,
        saved_file: view.saved_file,
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ItemSnapshot {
    pub item: ItemView,
    pub seq: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ItemAppend {
    pub item_id: String,
    pub text: String,
}

pub fn item(env_id: &str, i: &Item) -> ItemView {
    let mut view = shared_fields(i);
    view.ask = super::ask::view(env_id, i);
    match &i.body {
        ItemBody::UserMsg {
            delegated_from,
            context,
            selection,
            ..
        } => {
            view.selection = selection.as_deref().cloned().map(Into::into);
            view.selection_context = selection_contexts(context.as_ref(), &view.text);
            view.delegated_by = delegated_from.as_ref().map(|d| d.agent_id.clone());
        }
        ItemBody::AgentMsg { text }
        | ItemBody::SentMessage { text }
        | ItemBody::ProposedPlan { text } => view.text = text.clone(),
        ItemBody::Thought { text, duration_ms } => {
            view.text = text.clone();
            view.duration_ms = duration_ms.map(|d| d as f64);
        }
        ItemBody::Plan { entries } => view.entries = entries.clone().bridge(),
        ItemBody::Question {
            request_id,
            questions,
            answers,
            by_message,
            answered_by_agent: _,
        } => {
            view.request_id = request_id.to_string();
            view.questions = questions.clone().bridge();
            view.answers = answer_views(answers.as_ref());
            view.by_message = *by_message;
        }
        ItemBody::ReadSearch {
            locations, preview, ..
        } => {
            view.locations = locations.clone().bridge();
            view.preview = preview.clone().unwrap_or_default();
        }
        ItemBody::EditDiff {
            added,
            removed,
            hunks,
            ..
        } => edit_diff(&mut view, *added, *removed, hunks),
        ItemBody::ExecCommand {
            command,
            cwd,
            duration_ms,
            output,
            ..
        } => {
            view.cwd = cwd.clone();
            view.duration_ms = duration_ms.map(|d| d as f64);
            command_output(&mut view, command, output);
        }
        ItemBody::Delegation {
            agent_id,
            task,
            conclusion,
            ..
        } => {
            view.target.clone_from(task);
            view.agent_id.clone_from(agent_id);
            view.conclusion.clone_from(conclusion);
        }
        ItemBody::Generic {
            tool,
            input,
            result,
            ..
        } => generic_tool(&mut view, tool, input.as_ref(), result.as_ref()),
        ItemBody::ContextReset { handoff, .. } => {
            if let Some(transfer) = handoff {
                view.handoff_from = Some(transfer.from.clone().into());
                view.handoff_to = Some(transfer.to.clone().into());
            }
        }
        ItemBody::System { params, .. } => view.system_detail = system_detail(params),
        ItemBody::HandoffRequest { request } => {
            view.handoff_request = Some(request.as_ref().into())
        }
        ItemBody::LinkRequest { request } => view.link_request = Some(request.as_ref().into()),
        ItemBody::SecretRequest { .. } => view.secret = secret_request(&i.body),
        ItemBody::HtmlRender {
            attachment_id,
            title,
            height,
        } => {
            view.html_render = Some(HtmlRenderView {
                attachment_id: attachment_id.clone(),
                title: title.clone(),
                height: *height,
            });
        }
        ItemBody::TaskNews { news } => {
            view.task_news = news.iter().cloned().map(task_news).collect();
        }
        ItemBody::Ask { .. } | ItemBody::ProjectFile { .. } => {}
    }
    view
}

pub(super) fn secret_request(body: &ItemBody) -> Option<SecretRequestView> {
    let ItemBody::SecretRequest {
        label,
        reason,
        url,
        placeholder,
        delivery,
        fields,
        secret_status,
    } = body
    else {
        return None;
    };
    let page = url.as_deref().and_then(s1_client_core::secret::page);
    Some(SecretRequestView {
        label: label.clone(),
        reason: reason.trim().to_owned(),
        host: page.as_ref().map(|(_, host)| host.clone()),
        page: page.map(|(page, _)| page),
        file: match delivery {
            Some(SecretDelivery::File) => true,
            None => false,
        },
        multiple: fields.is_some(),
        inputs: s1_client_core::secret::inputs(label, placeholder.as_deref(), fields.as_deref())
            .into_iter()
            .map(|input| SecretInputView {
                key: input.key.to_owned(),
                label: input.label.to_owned(),
                placeholder: input.placeholder.map(str::to_owned),
                masked: input.masked,
                optional: input.optional,
            })
            .collect(),
        status: (*secret_status).into(),
    })
}

fn outcomes(text: &str) -> Vec<ChatOutcomeView> {
    s1_protocol::wake::outcomes(text)
        .map(|outcome| ChatOutcomeView {
            thread_id: outcome.thread_id.to_owned(),
            title: outcome.title.to_owned(),
            status: outcome.status.map(DelegationStatus::from),
            text: outcome.text.to_owned(),
        })
        .collect()
}

fn sent_as(view: &mut ItemView, id: &s1_protocol::ids::ClientMsgId, text: &str) {
    view.client_msg_id = Some(id.to_string());
    view.answers_ask = id
        .answers()
        .map(|post| s1_protocol::workstream::ask::card_for(post.as_str()).into_string());
    view.wake = id.is_wake();
    if view.wake {
        view.woken_by = outcomes(text);
    }
}

fn called_tool(
    view: &mut ItemView,
    tool: &str,
    server: Option<&str>,
    target: Option<&str>,
    result: Option<&serde_json::Value>,
) {
    view.web_search = s1_protocol::item::is_web_search_tool(tool);
    if view.web_search && view.action == Some(ActionCode::Fetch) {
        view.action = Some(ActionCode::Search);
    }
    let named = tool_result::mcp_name(tool);
    view.server = server
        .or(named.map(|(server, _)| server))
        .map(str::to_owned);
    view.tool = named.map_or(tool, |(_, tool)| tool).to_owned();
    view.target = target.unwrap_or(&view.tool).to_owned();
    if let Some(result) = result {
        view.images = result_images(result);
        if tool.ends_with("s1_thread_send")
            && let Some((thread, task)) = s1_protocol::wake::sent_to(result)
        {
            view.child_thread_id = Some(thread);
            view.delegate_task_id = task;
        }
    }
}

fn shared_fields(i: &Item) -> ItemView {
    let mut view = ItemView {
        delivery: None,
        failure: None,
        failure_detail: None,
        item_id: i.item_id.to_string(),
        turn_id: i.turn_id.to_string(),
        kind: ItemKind::from(&i.body),
        action: i.body.action().map(ActionCode::from),
        status: i.status.into(),
        viewed_image: i.viewed_image().map(str::to_owned),
        created_at: i.created_at as f64,
        updated_at: i.updated_at as f64,
        phase: i.phase.map(Into::into),
        substantial: matches!(&i.body, ItemBody::AgentMsg { text } if substantial(text)),
        omits_steps: i.omits_steps,
        ..ItemView::default()
    };
    match &i.body {
        ItemBody::AgentMsg { .. }
        | ItemBody::SentMessage { .. }
        | ItemBody::Thought { .. }
        | ItemBody::ProposedPlan { .. }
        | ItemBody::Plan { .. }
        | ItemBody::Question { .. }
        | ItemBody::HandoffRequest { .. }
        | ItemBody::LinkRequest { .. }
        | ItemBody::SecretRequest { .. }
        | ItemBody::TaskNews { .. } => {}
        ItemBody::ExecCommand { exit_code, .. } => view.exit_code = *exit_code,
        ItemBody::ReadSearch { target, .. } => view.target.clone_from(target),
        ItemBody::EditDiff { path, new_path, .. } => {
            view.path.clone_from(path);
            view.new_path.clone_from(new_path);
        }
        ItemBody::Generic {
            tool,
            server,
            target,
            result,
            ..
        } => called_tool(
            &mut view,
            tool,
            server.as_deref(),
            target.as_deref(),
            result.as_ref(),
        ),
        ItemBody::UserMsg {
            text,
            client_msg_id,
            attachments,
            moved_from,
            ..
        } => {
            view.moved_from = moved_from.as_ref().map(|origin| MoveOriginView {
                env_id: origin.environment_id.clone(),
                thread_id: origin.thread_id.to_string(),
                label: origin.label.clone(),
            });
            view.text.clone_from(text);
            view.attachments = attachments.iter().map(attachment).collect();
            if let Some(id) = client_msg_id {
                sent_as(&mut view, id, text);
            }
        }
        ItemBody::ContextReset { reason, .. } => view.reset_reason = Some((*reason).into()),
        ItemBody::System { code, params } => view.system_code = Some(system_code(*code, params)),
        ItemBody::Delegation {
            child_thread_id,
            child_environment_id,
            task_status,
            task_id,
            ..
        } => {
            view.child_environment_id.clone_from(child_environment_id);
            view.delegate_task_id = (!task_id.as_str().is_empty()).then(|| task_id.to_string());
            view.task_status = Some((*task_status).into());
            view.child_thread_id = child_thread_id.as_ref().map(ToString::to_string);
        }
        ItemBody::Ask { ask } => view.child_thread_id = Some(ask.thread_id.to_string()),
        ItemBody::HtmlRender { title, .. } => view.saved_file = page_file(title),
        ItemBody::ProjectFile { file_id, path } => {
            view.saved_file = Some(SavedFileView {
                file_id: Some(file_id.clone()),
                path: path.clone(),
            });
        }
    }
    view
}

fn page_file(title: &str) -> Option<SavedFileView> {
    let path = s1_protocol::workstream::folder::file_name(&format!("{title}.html"))?;
    Some(SavedFileView {
        file_id: None,
        path,
    })
}

pub(crate) fn selection_contexts(
    context: Option<&MessageContext>,
    text: &str,
) -> Vec<SelectionContextView> {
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

pub fn attachment(attachment: &Attachment) -> AttachmentView {
    AttachmentView {
        offset: None,
        id: attachment.id.clone(),
        kind: attachment.kind.as_str().to_owned(),
        name: attachment.name.clone(),
        mime_type: s1_client_core::attachment::attachment_mime(
            &attachment.name,
            &attachment.mime_type,
        ),
        size_bytes: attachment.size_bytes as f64,
    }
}

fn edit_diff(view: &mut ItemView, added: u32, removed: u32, hunks: &[DiffHunk]) {
    view.target.clone_from(&view.path);
    view.added = added;
    view.removed = removed;
    view.hunks = hunks.to_vec().bridge();
}

fn command_output(view: &mut ItemView, command: &str, output: &CommandOutput) {
    view.command = command.to_owned();
    view.program = s1_protocol::shell::command_program(command);
    view.target = command.to_owned();
    view.output_deferred = output.deferred.then_some(true);
    view.output_head = output.head.clone();
    view.output_tail = output.tail.clone();
    view.omitted_bytes = output.omitted_bytes as f64;
}

pub(super) fn answer_views(answers: Option<&BTreeMap<String, Vec<String>>>) -> Vec<AnswerView> {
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
    input: Option<&serde_json::Value>,
    result: Option<&serde_json::Value>,
) {
    view.input = input.map(tool_result::fields).unwrap_or_default().bridge();
    view.tool_search = tool_result::is_tool_search(tool);
    if let Some(result) = result {
        view.web_results = WebResult::from_array(&result["web_results"]).bridge();
        if view.tool_search {
            view.found_tools = tool_result::found_tools(result).map(Bridge::bridge);
        }
        if view.web_results.is_empty() {
            view.preview = generic_preview(result);
            if view.found_tools.is_none() {
                view.parts = tool_result::parts(result, view.status == ItemStatus::Failed)
                    .into_iter()
                    .map(Into::into)
                    .collect();
            }
            let structured = result
                .get("structuredContent")
                .filter(|data| data.is_object());
            let parsed = structured
                .is_none()
                .then(|| serde_json::from_str(&view.preview).ok())
                .flatten();
            if let Some(data) = structured.or(parsed.as_ref()) {
                use s1_protocol::pull_request::tools::PullRequestForgeFailureCode;
                view.push_hook_approval_unavailable = data["_tag"] == "PullRequestForgeError"
                    && data["code"]
                        == PullRequestForgeFailureCode::PushHookApprovalUnavailable.as_str();
                if tool.contains("preview_") || tool.ends_with("tool_call") {
                    view.browser_shown = data["show"] == true && data["tabId"].is_string();
                    view.browser_unavailable = data["code"] == "browser_unavailable";
                }
            }
        }
    }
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
        (AgentError, Some("dispatch_invalidated")) => SystemCode::DispatchInvalidated,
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
    fn layout_keeps_prompt_content_but_leaves_large_replies_for_the_reader() {
        let message = |kind: &str, text: &str| {
            serde_json::from_value::<Item>(serde_json::json!({
                "item_id": "itm_message", "turn_id": "trn_one", "status": "completed",
                "kind": kind, "text": text, "created_at": 1, "updated_at": 2,
            }))
            .unwrap()
        };
        let large = "abc".repeat(100_000);
        let reply = message("agent_msg", &large);
        let row = layout("thr_1", &reply);
        assert!(row.text.is_empty());
        assert_eq!(item("env", &reply).text, large);
        assert_eq!(
            layout("thr_1", &message("user_msg", "/compact")).text,
            "/compact"
        );
    }

    #[test]
    fn result_previews_preserve_format_and_source_with_identical_labels_and_text() {
        let preview = |format: ResultFormat, source: &str| {
            let record = ContextRecord::Result {
                version: 1,
                context_id: "ref_1".into(),
                label: "Example".into(),
                thread_id: None,
                item_id: source.into(),
                format: format.into(),
                text: "flowchart LR\nA --> B".into(),
            };
            let text = format!("Check {}", record.reference());
            selection_contexts(Some(&MessageContext::new(vec![record])), &text).remove(0)
        };
        for format in [ResultFormat::Code, ResultFormat::Mermaid] {
            for source in ["itm_1", "itm_2"] {
                let view = preview(format, source);
                assert_eq!(view.result_format, Some(format));
                assert_eq!(view.source_item_id.as_deref(), Some(source));
                assert_eq!(view.offsets, [6]);
            }
        }
        let file = SelectionContextView::from(&ContextRecord::Mention {
            version: 1,
            context_id: "ref_2".into(),
            label: "Diagram".into(),
            path: "src/diagram.ts".into(),
        });
        assert_eq!(file.result_format, None);
        assert_eq!(file.source_item_id, None);
    }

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
            let last = item("env", state.items().next().unwrap());
            assert!(last.preview.contains(expected) || last.output_head.contains(expected));
        }
    }

    fn generic(result: serde_json::Value) -> ItemView {
        tool_result("lookup", result)
    }

    fn tool_result(tool: &str, result: serde_json::Value) -> ItemView {
        let item: Item = serde_json::from_value(serde_json::json!({
            "item_id": "itm_01M8RK9Z13DTFD912W65JE08KG",
            "turn_id": "trn_01M8RK9QGGYRRZPM245V44WFTP",
            "status": "completed",
            "kind": "generic",
            "action": "call",
            "tool": tool,
            "target": "docs",
            "result": result,
            "created_at": 0,
            "updated_at": 0
        }))
        .unwrap();
        super::item("env", &item)
    }

    #[test]
    fn preview_tool_cards_keep_display_intent_setup_errors_and_images() {
        let shown = tool_result(
            "mcp__s1code__preview_open",
            serde_json::json!({
                "content": [{"type": "text", "text": "Page opened"}],
                "structuredContent": {"show": true, "tabId": "tab"}
            }),
        );
        assert!(shown.browser_shown);
        assert!(shown.preview.contains("Page opened"));
        let failure = serde_json::json!({
            "content": [{"type": "text", "text": "{\"code\":\"browser_unavailable\"}"}],
            "isError": true
        });
        assert!(tool_result("preview_open", failure.clone()).browser_unavailable);
        assert!(tool_result("mcp__s1code__tool_call", failure.clone()).browser_unavailable);
        assert!(!generic(failure).browser_unavailable);
        let snapshot = tool_result(
            "preview_snapshot",
            serde_json::json!({
                "content": [
                    {"type":"text","text":"Button"},
                    {"type":"image","mimeType":"image/png","data":"AAAA"}
                ]
            }),
        );
        assert_eq!(snapshot.preview, "Button");
        assert_eq!(snapshot.images[0].mime_type, "image/png");
        assert!(!snapshot.browser_shown);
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
        assert_eq!(item("env", &result).viewed_image, None);
        result.status = s1_protocol::item::ItemStatus::Completed;
        assert_eq!(
            item("env", &result).viewed_image.as_deref(),
            Some("mockup.png")
        );
        result.status = s1_protocol::item::ItemStatus::Failed;
        assert_eq!(item("env", &result).viewed_image, None);
    }

    #[test]
    fn generic_results_keep_their_tool_and_readable_payload() {
        let fetched = generic(serde_json::json!({"status": 200, "text": "Parser reference"}));
        assert_eq!(fetched.preview, "Parser reference");
        assert_eq!(fetched.tool, "lookup");
        let listed = tool_result(
            "ToolSearch",
            serde_json::json!({"matches": ["mcp__docs__read"], "query": "docs"}),
        );
        assert!(listed.tool_search && listed.parts.is_empty());
        assert_eq!(
            listed.found_tools,
            Some(vec![FoundToolView {
                server: Some("docs".into()),
                name: "read".into(),
                description: None,
            }])
        );
        let named = tool_result("mcp__docs__read", serde_json::json!("Done"));
        assert_eq!(
            (named.server.as_deref(), named.tool.as_str()),
            (Some("docs"), "read")
        );
        assert_eq!(named.parts[0].kind, ToolPartKind::Text);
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
}
