use nsh_core::prelude::*;
use s1_protocol::ids::{ProjectTaskId, ThreadId};
use s1_protocol::model::Actor;
use s1_protocol::workstream::task::{
    self, CheckState, ProjectTask, TaskEdit, TaskEditParams, TaskStuck,
};

use super::{PostOptionView, edit, option};
use crate::codes::{CheckState as CheckCode, TaskEventKind, TaskGroup, TaskStage, TaskTrouble};
use crate::rpc::Failure;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskStuckView {
    pub trouble: TaskTrouble,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskRowView {
    pub task_id: String,
    pub title: String,
    pub stage: TaskStage,
    pub group: TaskGroup,
    pub question: Option<String>,
    pub stuck: Option<TaskStuckView>,
    pub met: u32,
    pub checks: u32,
    pub sent_back: bool,
    pub filling: bool,
    pub asks: bool,
    pub waits_for_checks: bool,
    pub goes_on: bool,
    pub note: Option<String>,
    pub chat: Option<String>,
    pub reviewer: Option<String>,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskCheckView {
    pub text: String,
    pub yours: bool,
    pub state: CheckCode,
    pub proof: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskQuestionView {
    pub title: String,
    pub detail: Option<String>,
    pub options: Vec<PostOptionView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskEventView {
    pub at: f64,
    pub by_user: bool,
    pub kind: TaskEventKind,
    pub text: Option<String>,
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskNameView {
    pub task_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskPageView {
    pub body: String,
    pub prose: String,
    pub said: Vec<String>,
    pub checks: Vec<TaskCheckView>,
    pub question: Option<TaskQuestionView>,
    pub summary: Option<String>,
    pub after: Vec<TaskNameView>,
    pub events: Vec<TaskEventView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum TaskStep {
    Shelve,
    First,
    Drop,
    Accept,
    Join,
}

impl TaskStep {
    pub fn edit(self, task_id: ProjectTaskId) -> TaskEdit {
        match self {
            Self::Shelve => TaskEdit::Shelve { task_id },
            Self::First => TaskEdit::First { task_id },
            Self::Drop => TaskEdit::Drop { task_id },
            Self::Accept => TaskEdit::Accept { task_id },
            Self::Join => TaskEdit::Join { note: task_id },
        }
    }
}

fn stuck(stuck: TaskStuck) -> TaskStuckView {
    TaskStuckView {
        trouble: stuck.trouble.into(),
        text: stuck.text,
    }
}

pub(super) fn row(task: ProjectTask) -> TaskRowView {
    let group = task.group();
    let met = task
        .checks
        .iter()
        .filter(|check| matches!(check.state, CheckState::Met | CheckState::Claimed))
        .count();
    let sent_back = task
        .checks
        .iter()
        .any(|check| check.state == CheckState::Unmet);
    TaskRowView {
        task_id: task.task_id.into_string(),
        title: task.title,
        stage: task.stage.into(),
        group: group.into(),
        question: task.question.map(|asked| asked.title),
        stuck: task.stuck.map(stuck),
        met: met as u32,
        checks: task.checks.len() as u32,
        sent_back,
        filling: task.filling,
        asks: task.asks,
        waits_for_checks: task.waits_for_checks,
        goes_on: task.goes_on,
        note: task.note.map(ProjectTaskId::into_string),
        chat: task.chat.map(ThreadId::into_string),
        reviewer: task.reviewer.map(ThreadId::into_string),
        created_at: task.created_at as f64,
        updated_at: task.updated_at as f64,
    }
}

pub fn page(env_id: &str, id: &ThreadId, task: &ProjectTaskId) -> Option<TaskPageView> {
    let shown = crate::state::with_store(env_id, |store| store.workstreams.tasks(id))??;
    let named = |id: &ProjectTaskId| {
        let task = shown.tasks.iter().find(|task| task.task_id == *id)?;
        Some(TaskNameView {
            task_id: id.to_string(),
            title: task.title.clone(),
        })
    };
    let found = shown.tasks.iter().find(|known| known.task_id == *task)?;
    let after = found.after.iter().filter_map(named).collect();
    let found = found.clone();
    Some(TaskPageView {
        prose: task::prose(&found.body),
        body: found.body,
        said: found.said,
        checks: found
            .checks
            .into_iter()
            .map(|check| TaskCheckView {
                text: check.text,
                yours: check.yours,
                state: check.state.into(),
                proof: check.proof,
            })
            .collect(),
        question: found.question.map(|asked| TaskQuestionView {
            title: asked.title,
            detail: asked.detail,
            options: asked.options.into_iter().map(option).collect(),
        }),
        summary: found.summary,
        after,
        events: found
            .events
            .into_iter()
            .map(|event| TaskEventView {
                at: event.at as f64,
                by_user: event.by == Actor::User,
                kind: event.kind.into(),
                text: event.text,
                thread_id: event.thread_id.map(ThreadId::into_string),
            })
            .collect(),
    })
}

pub async fn change(env_id: &str, thread_id: String, change: TaskEdit) -> Result<(), Failure> {
    let params = TaskEditParams {
        thread_id: ThreadId::from_raw(thread_id),
        edit: change,
        known: Vec::new(),
    };
    edit(env_id, super::BookEdit::Task(params)).await
}
