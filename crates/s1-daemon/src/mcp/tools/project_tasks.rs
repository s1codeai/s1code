use std::collections::HashMap;

use s1_protocol::ids::{ProjectTaskId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::now_ms;
use s1_protocol::workstream::feed::PostOption;
use s1_protocol::workstream::task::{
    ProjectTask, TASKS_AT_ONCE, TaskEventKind, TaskQuestion, TaskStage, conditions,
};
use s1_protocol::workstream::weight::Weight;
use serde::{Deserialize, Serialize};

use super::{Context, workstream};
use crate::mcp::error::{ToolError, ToolResult};
use crate::store::{Checked, NewEvent, Note, Outcome, Report, TaskRow};
use crate::workstream::tasks::{self, page};

const LEAD_CONDITIONS: usize = 5;
const FOUND: usize = 5;
const PROOF_CHARS: usize = 2_000;
const SUMMARY_CHARS: usize = 2_000;
const FOUND_CHARS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Add,
    Write,
    Start,
    Merge,
    First,
    Drop,
    Read,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    title: String,
    detail: Option<String>,
    #[serde(default)]
    options: Vec<PostOption>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewTask {
    key: Option<String>,
    title: String,
    #[serde(default)]
    said: Vec<String>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    area: Vec<String>,
    #[serde(default)]
    after: Vec<String>,
    weight: Option<Weight>,
    #[serde(default)]
    reads: bool,
    #[serde(default)]
    idea: bool,
    question: Option<Asked>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksArgs {
    action: Action,
    id: Option<ProjectTaskId>,
    #[serde(default)]
    ids: Vec<ProjectTaskId>,
    from: Option<ProjectTaskId>,
    #[serde(default)]
    tasks: Vec<NewTask>,
    #[serde(default)]
    edits: Vec<page::Amendment>,
    title: Option<String>,
    area: Option<Vec<String>>,
    question: Option<Asked>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    id: ProjectTaskId,
    title: String,
    state: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksView {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tasks: Vec<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<Box<ProjectTask>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<&'static str>,
}

const STARTED: &str =
    "s1code starts what may start. End your turn after your answer, do not wait for it.";

fn allowed(may_start: bool) -> ToolResult<()> {
    may_start.then_some(()).ok_or_else(|| {
        ToolError::refused(
            "Nothing was changed. You went on three times without a word from the user. Tell them where things stand against the goal and which step you would take next, then end your turn and wait for their answer.",
        )
    })
}

fn save(
    cx: &Context<'_>,
    project: &ThreadId,
    gone: &[ProjectTaskId],
    changed: &[tasks::Change],
    starts: bool,
) -> ToolResult<()> {
    let store = cx.store();
    if starts {
        return allowed(store.start_work(project, gone, changed, now_ms())?);
    }
    Ok(store.replace_tasks(project, gone, changed, now_ms())?)
}

fn to_split(cx: &Context<'_>, project: &ThreadId, id: &ProjectTaskId) -> ToolResult<TaskRow> {
    let note = tasks::find(cx.engine, project, id)?;
    let waits = matches!(note.stage, TaskStage::Idea | TaskStage::Queue) || note.stuck.is_some();
    waits.then_some(note).ok_or_else(|| {
        ToolError::invalid(
            "Nothing was added. `from` takes work that has not started or is stuck. Add new tasks without `from`, or `write` a new condition on that page.",
        )
    })
}

fn line(task: &ProjectTask) -> Line {
    Line {
        id: task.task_id.clone(),
        title: task.title.clone(),
        state: tasks::standing(task),
    }
}

fn shown(cx: &Context<'_>, project: &ThreadId, ids: &[ProjectTaskId]) -> ToolResult<Vec<Line>> {
    let list = tasks::list(cx.store(), project)?;
    Ok(list
        .tasks
        .iter()
        .filter(|task| ids.contains(&task.task_id))
        .map(line)
        .collect())
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn user_words(cx: &Context<'_>, project: &ThreadId) -> ToolResult<String> {
    let words: Vec<String> = cx
        .store()
        .timeline(project)?
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::UserMsg {
                text,
                client_msg_id,
                delegated_from: None,
                ..
            } if client_msg_id.as_ref().is_none_or(|id| !id.is_wake()) => Some(flat(&text)),
            _ => None,
        })
        .collect();
    Ok(words.join("\n"))
}

fn known_words(task: &NewTask, words: &str) -> Option<String> {
    task.said
        .iter()
        .find(|said| !words.contains(&flat(said)))
        .map(|said| {
            format!("`said` “{said}” is not in the user's messages. Copy their words unchanged.")
        })
}

fn complete(task: &NewTask) -> Option<&'static str> {
    if task.question.is_some() || task.idea {
        return None;
    }
    let count = conditions(&task.body).len();
    if count == 0 {
        return Some("`body` has no condition, a line that starts with `- [ ] `.");
    }
    if count > LEAD_CONDITIONS {
        return Some("`body` has more than five conditions. Keep those that prove it.");
    }
    (task.area.is_empty() && !task.reads).then_some(
        "`area` is missing. Name what it will change, or set `reads` when it changes no files.",
    )
}

fn add(
    cx: &Context<'_>,
    project: &ThreadId,
    from: Option<ProjectTaskId>,
    mut new: Vec<NewTask>,
) -> ToolResult<Vec<ProjectTaskId>> {
    for task in &mut new {
        task.said
            .retain(|said| said.chars().any(char::is_alphanumeric));
    }
    if new.is_empty() || new.len() > TASKS_AT_ONCE {
        return Err(ToolError::invalid("Pass 1 to 30 `tasks`."));
    }
    tasks::room(cx.engine, project, new.len())?;
    let note = match &from {
        Some(id) => Some(to_split(cx, project, id)?),
        None => None,
    };
    let words = match &note {
        Some(note) => flat(&note.body),
        None => user_words(cx, project)?,
    };
    for (at, task) in new.iter().enumerate() {
        let wrong = known_words(task, &words)
            .or_else(|| complete(task).map(str::to_owned))
            .or_else(|| {
                task.said.is_empty().then(|| {
                    "`said` is missing. The list holds only what the user asked for. Post your own idea with `project_post`, `kind: \"idea\"`.".to_owned()
                })
            });
        if let Some(wrong) = wrong {
            return Err(ToolError::invalid(format!(
                "Nothing was added. tasks[{at}] “{}”: {wrong}",
                task.title
            )));
        }
    }
    let ids: Vec<ProjectTaskId> = new.iter().map(|_| ProjectTaskId::new()).collect();
    let keys: HashMap<&str, &ProjectTaskId> = new
        .iter()
        .zip(&ids)
        .filter_map(|(task, id)| Some((task.key.as_deref()?, id)))
        .collect();
    let at = now_ms();
    let place = match &note {
        Some(note) => note.place,
        None => cx.store().next_task_place(project)?,
    };
    let stage = |task: &NewTask| match (&note, task.idea) {
        (Some(note), _) if note.stage != TaskStage::Idea => TaskStage::Queue,
        (Some(_), _) | (None, true) => TaskStage::Idea,
        (None, false) => TaskStage::Queue,
    };
    let starts = new
        .iter()
        .any(|task| stage(task) == TaskStage::Queue && task.question.is_none());
    if starts {
        allowed(cx.store().may_start_work(project)?)?;
    }
    let mut fresh = Vec::new();
    for (count, (task, id)) in new.iter().zip(&ids).enumerate() {
        let step = i64::try_from(count).unwrap_or_default();
        let place = if note.is_some() { place } else { place + step };
        let mut row = tasks::fresh(id.clone(), tasks::checked_title(&task.title)?, place, at);
        row.stage = stage(task);
        row.body = tasks::checked_body(&task.body)?;
        row.said.clone_from(&task.said);
        row.area.clone_from(&task.area);
        row.weight = task.weight;
        row.reads = task.reads;
        row.note = note.as_ref().map(|note| Note {
            id: note.id.clone(),
            text: note.body.clone(),
        });
        row.after = after(cx, project, &task.after, &keys)?;
        fresh.push((row, task));
    }
    let mut saved = Vec::new();
    for (mut row, task) in fresh {
        if let Some(asked) = &task.question {
            row.question = Some(ask(cx, project, row.stage, asked)?);
        }
        let event = match &note {
            Some(_) => TaskEventKind::Noted,
            None => TaskEventKind::Said,
        };
        saved.push((row, vec![NewEvent::user(event)]));
    }
    let gone: Vec<ProjectTaskId> = from.into_iter().collect();
    save(cx, project, &gone, &saved, starts)?;
    Ok(ids)
}

fn after(
    cx: &Context<'_>,
    project: &ThreadId,
    names: &[String],
    keys: &HashMap<&str, &ProjectTaskId>,
) -> ToolResult<Vec<ProjectTaskId>> {
    names
        .iter()
        .map(|name| match keys.get(name.as_str()) {
            Some(id) => Ok((*id).clone()),
            None => {
                let id = ProjectTaskId::from_raw(name.clone());
                match cx.store().task_row(project, &id)? {
                    Some(row) => Ok(row.id),
                    None => Err(ToolError::invalid(format!(
                        "`after` names {name}, which is neither a `key` of this call nor a task of the list."
                    ))),
                }
            }
        })
        .collect()
}

fn ask(
    cx: &Context<'_>,
    project: &ThreadId,
    stage: TaskStage,
    asked: &Asked,
) -> ToolResult<TaskQuestion> {
    let question = TaskQuestion {
        title: asked.title.clone(),
        detail: asked.detail.clone(),
        options: asked.options.clone(),
        post_id: None,
    };
    Ok(tasks::put_question(cx.engine, project, stage, question)?)
}

async fn write(
    cx: &Context<'_>,
    project: &ThreadId,
    id: &ProjectTaskId,
    args: &TasksArgs,
) -> ToolResult<()> {
    let mut row = tasks::find(cx.engine, project, id)?;
    let before = row.body.clone();
    if let Some(title) = &args.title {
        row.title = tasks::checked_title(title)?;
    }
    if let Some(area) = &args.area {
        row.area.clone_from(area);
    }
    let body = page::amend(&row.body, &row.mine, &args.edits)
        .map_err(|why| ToolError::invalid(format!("Nothing was written. {why}")))?;
    row.body = tasks::checked_body(&body)?;
    let changed = row.body != before;
    let reopens = changed && tasks::reopen(cx.engine, &mut row)?;
    if reopens {
        allowed(cx.store().may_start_work(project)?)?;
    }
    if let Some(asked) = &args.question {
        row.question = Some(ask(cx, project, row.stage, asked)?);
    } else if conditions(&row.body).is_empty() {
        return Err(ToolError::invalid(
            "Nothing was written. The page has no condition, a line that starts with `- [ ] `. Add one, or a `question` when the words are too vague.",
        ));
    }
    row.written = true;
    let events = if changed {
        vec![NewEvent::agent(TaskEventKind::Edited, Some(project))]
    } else {
        Vec::new()
    };
    save(cx, project, &[], &[(row, events)], reopens)?;
    if changed {
        tasks::page_changed(cx.engine, project, id).await?;
    }
    Ok(())
}

fn named(id: Option<&ProjectTaskId>) -> ToolResult<&ProjectTaskId> {
    id.ok_or_else(|| ToolError::invalid("`id` is required for this action."))
}

pub async fn tasks(cx: &Context<'_>, args: TasksArgs) -> ToolResult<TasksView> {
    let project = workstream::owned(cx)?;
    if args.action == Action::Read {
        return match &args.id {
            Some(id) => {
                let task = tasks::one(cx.store(), &project, id)?.ok_or_else(|| {
                    ToolError::invalid("No task of the list has that id. `read` shows them.")
                })?;
                Ok(TasksView {
                    page: Some(Box::new(task)),
                    ..TasksView::default()
                })
            }
            None => Ok(TasksView {
                tasks: tasks::list(cx.store(), &project)?
                    .tasks
                    .iter()
                    .map(line)
                    .collect(),
                ..TasksView::default()
            }),
        };
    }
    let guard = tasks::reserve(cx.engine, &project).await;
    let ids = match args.action {
        Action::Add => add(cx, &project, args.from, args.tasks)?,
        Action::Write => {
            let id = named(args.id.as_ref())?.clone();
            write(cx, &project, &id, &args).await?;
            vec![id]
        }
        Action::Start => {
            let ids: Vec<_> = args.ids.into_iter().chain(args.id).collect();
            if ids.is_empty() {
                return Err(ToolError::invalid("`ids` is required for `start`."));
            }
            let started = tasks::started(cx.engine, &project, &ids, |kind| {
                NewEvent::agent(kind, Some(&project))
            })?;
            save(cx, &project, &[], &started, true)?;
            ids
        }
        Action::Merge => {
            let ids: Vec<_> = args.ids.into_iter().chain(args.id).collect();
            if ids.is_empty() {
                return Err(ToolError::invalid("`ids` is required for `merge`."));
            }
            for id in &ids {
                let row = tasks::find(cx.engine, &project, id)?;
                tasks::accept(cx.engine, &project, row, Some(&project)).await?;
            }
            ids
        }
        Action::First => {
            let id = named(args.id.as_ref())?.clone();
            tasks::first(cx.engine, &project, &id)?;
            vec![id]
        }
        Action::Drop => {
            tasks::drop_task(cx.engine, &project, named(args.id.as_ref())?)?;
            Vec::new()
        }
        Action::Read => Vec::new(),
    };
    drop(guard);
    tasks::changed(cx.engine, &project)?;
    Ok(TasksView {
        tasks: shown(cx, &project, &ids)?,
        page: None,
        next: Some(STARTED),
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckArgs {
    n: usize,
    met: bool,
    proof: String,
}

#[derive(Debug, Deserialize)]
pub struct ReportArgs {
    outcome: Option<Outcome>,
    summary: Option<String>,
    #[serde(default)]
    checks: Vec<CheckArgs>,
    #[serde(default)]
    found: Vec<String>,
    #[serde(default)]
    caused: Vec<String>,
    needs: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Handed {
    conditions: Vec<HandedCheck>,
    next: &'static str,
}

#[derive(Debug, Serialize)]
struct HandedCheck {
    n: usize,
    text: String,
    state: &'static str,
}

fn clipped(text: &str, chars: usize) -> String {
    crate::workstream::model::cut(text.trim(), chars).to_owned()
}

fn refusal(row: &TaskRow, review: bool, merged: &Report, args: &ReportArgs) -> Option<String> {
    if !review && !args.caused.is_empty() {
        return Some("`caused` is for the check. Fix what your change broke, in this task.".into());
    }
    let found = conditions(&row.body);
    if let Some(bad) = args
        .checks
        .iter()
        .find(|check| check.n == 0 || check.n > found.len() || check.proof.trim().is_empty())
    {
        return Some(format!(
            "`checks` names condition {}, which the page does not have, or gives no `proof`. The page has {} conditions.",
            bad.n,
            found.len()
        ));
    }
    let outcome = args.outcome?;
    if outcome == Outcome::Stuck {
        let silent = args
            .needs
            .as_deref()
            .is_none_or(|text| text.trim().is_empty());
        return silent.then(|| "Say in `needs` what is missing.".to_owned());
    }
    let at = |met: Option<bool>| -> Vec<String> {
        found
            .iter()
            .enumerate()
            .filter(|(_, condition)| !condition.yours)
            .filter(|(_, condition)| {
                let given = merged
                    .checks
                    .iter()
                    .find(|checked| checked.text == condition.text)
                    .map(|checked| checked.met);
                given == met
            })
            .map(|(at, _)| (at + 1).to_string())
            .collect()
    };
    let missing = at(None);
    if !missing.is_empty() {
        return Some(format!("No entry for condition {}.", missing.join(", ")));
    }
    let open = at(Some(false));
    if !review && !open.is_empty() {
        return Some(format!(
            "Condition {} is not met, so the outcome cannot be `done`.",
            open.join(", ")
        ));
    }
    let silent = args
        .summary
        .as_deref()
        .is_none_or(|text| text.trim().is_empty());
    (!review && silent).then(|| "`summary` is missing.".to_owned())
}

fn texts(given: &[String], chars: usize) -> impl Iterator<Item = String> {
    given
        .iter()
        .map(move |text| clipped(text, chars))
        .filter(|text| !text.is_empty())
        .take(FOUND)
}

pub async fn report(cx: &Context<'_>, args: ReportArgs) -> ToolResult<Handed> {
    let caller = cx.live_caller()?;
    let thread = &caller.thread_id;
    let none = || ToolError::invalid("This chat has no task to hand in. Reply in your message.");
    let project = workstream::root(cx)?;
    let _guard = tasks::reserve(cx.engine, &project).await;
    let store = cx.store();
    let mut run = store
        .run_of_chat(thread)?
        .filter(|run| !run.closed)
        .ok_or_else(none)?;
    let row = store.task_row(&project, &run.task_id)?.ok_or_else(none)?;
    let found = conditions(&row.body);
    let mut merged = run.report.clone();
    for check in &args.checks {
        let Some(condition) = check.n.checked_sub(1).and_then(|at| found.get(at)) else {
            continue;
        };
        merged
            .checks
            .retain(|checked| checked.text != condition.text);
        merged.checks.push(Checked {
            text: condition.text.to_owned(),
            met: check.met,
            proof: clipped(&check.proof, PROOF_CHARS),
        });
    }
    if let Some(why) = refusal(&row, run.review, &merged, &args) {
        return Err(ToolError::invalid(why));
    }
    merged.outcome = args.outcome;
    merged.needs = args
        .needs
        .as_deref()
        .map(|text| clipped(text, SUMMARY_CHARS));
    merged.summary = args
        .summary
        .as_deref()
        .map(|text| clipped(text, SUMMARY_CHARS))
        .or(merged.summary);
    for text in texts(&args.caused, FOUND_CHARS) {
        if !merged.caused.contains(&text) {
            merged.caused.push(text);
        }
    }
    run.report = merged;
    let mut noted = row.clone();
    for text in texts(&args.found, FOUND_CHARS) {
        noted.note_found(&text, now_ms());
    }
    if noted != row {
        store.settle_task(&project, Some(&run), (noted, Vec::new()), now_ms())?;
    } else {
        store.write_task_run(&project, &run)?;
    }
    crate::workstream::folder::publish(cx.engine, &project)?;
    let handed = found
        .iter()
        .enumerate()
        .map(|(at, condition)| {
            let given = run
                .report
                .checks
                .iter()
                .find(|checked| checked.text == condition.text);
            HandedCheck {
                n: at + 1,
                text: condition.text.to_owned(),
                state: match given {
                    Some(checked) if checked.met => "met",
                    Some(_) => "not met",
                    None if condition.yours => "for the user",
                    None => "open",
                },
            }
        })
        .collect();
    Ok(Handed {
        conditions: handed,
        next: if run.report.outcome.is_some() {
            "Handed in. End your turn."
        } else {
            "Saved. Go on with the next condition."
        },
    })
}
