use std::collections::BTreeMap;
use std::sync::Arc;

use s1_protocol::checkpoint::{Checkpoint, CheckpointStatus};
use s1_protocol::event::StopReason;
use s1_protocol::host::HostPressureLevel;
use s1_protocol::ids::{ClientMsgId, ProjectTaskId, ThreadId, WAKE_CLIENT_PREFIX};
use s1_protocol::item::{ActionCode, DelegationStatus, ItemBody};
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::ops::MessageSendParams;
use s1_protocol::pull_request::{
    PullRequestChecksState, PullRequestMergeability, PullRequestState, ThreadPullRequestLink,
};
use s1_protocol::settings::FollowUp;
use s1_protocol::task::{CompletionWake, DelegationMode, Isolation};
use s1_protocol::workstream::WorkstreamRefusal;
use s1_protocol::workstream::feed::{BODY_CHARS, PostKind, headline};
use s1_protocol::workstream::task::{
    CheckState, TaskEventKind, TaskStage, TaskStuck, TaskTrouble, conditions,
};
use s1_protocol::workstream::weight::Weight;
use s1_protocol::{ErrorCode, RpcError};

use super::{page, plan, tell, words};
use crate::engine::Engine;
use crate::git::local_merge::LocalMerge;
use crate::git::repo;
use crate::mcp::delegation::stop_task;
use crate::mcp::tools::tasks::{Role, Sending, send_out};
use crate::pull_requests::watch::ended_at_by;
use crate::store::{
    NewEvent, NewMessage, Outcome, Passed, QueuedTransition, StoreResult, TaskRow, TaskRun,
};
use crate::sync::LockExt;
use crate::workstream::folder::refused;
use crate::workstream::weight::{Raise, Table};
use crate::workstream::{checks, digest, feed, folder};

const ROUNDS: u32 = 2;

pub(crate) fn worked(engine: &Engine, id: &ProjectTaskId) -> StoreResult<bool> {
    Ok(chat_of(engine, id, false)?.is_some())
}

fn chat_of(engine: &Engine, id: &ProjectTaskId, review: bool) -> StoreResult<Option<ThreadId>> {
    let store = engine.store();
    let Some(run) = store
        .task_runs(id)?
        .into_iter()
        .rev()
        .find(|run| run.review == review)
    else {
        return Ok(None);
    };
    Ok(store.has_thread(&run.thread_id)?.then_some(run.thread_id))
}

fn open_run(runs: &[TaskRun]) -> Option<&TaskRun> {
    runs.last().filter(|run| !run.closed)
}

pub(super) fn stop(engine: &Engine, id: &ProjectTaskId) -> StoreResult<()> {
    let store = engine.store();
    let runs = store.task_runs(id)?;
    let Some(run) = open_run(&runs) else {
        return Ok(());
    };
    let project = store.workstream_root(&run.thread_id)?;
    if let Some(project) = project {
        store.write_task_run(
            &project,
            &TaskRun {
                closed: true,
                ..run.clone()
            },
        )?;
    }
    if let Some(task) = store
        .task_for_child(&run.thread_id)?
        .filter(|task| !task.status.is_terminal())
    {
        stop_task(engine, &task, DelegationStatus::Cancelled)?;
    }
    Ok(())
}

fn message(thread: &ThreadId, key: &str, text: String) -> MessageSendParams {
    MessageSendParams {
        follow_up: Some(FollowUp::Steer),
        thread_id: thread.clone(),
        client_msg_id: ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}task:{key}")),
        text,
        title_seed: None,
        fresh_context: false,
        context: None,
        attachments: Vec::new(),
    }
}

fn unmet(row: &TaskRow, runs: &[TaskRun]) -> bool {
    page::checks(&row.body, runs, false)
        .iter()
        .any(|check| !check.yours && matches!(check.state, CheckState::Open | CheckState::Unmet))
}

fn back_to_work(row: &mut TaskRow) {
    row.stage = TaskStage::Work;
    row.stuck = None;
    row.rounds = 0;
    row.starts_over();
}

pub(crate) fn reopen(engine: &Engine, row: &mut TaskRow) -> StoreResult<bool> {
    let reopens = matches!(row.stage, TaskStage::Ready | TaskStage::Done)
        && unmet(row, &engine.store().task_runs(&row.id)?);
    if reopens {
        back_to_work(row);
    }
    Ok(reopens)
}

pub(crate) async fn page_changed(
    engine: &Arc<Engine>,
    project: &ThreadId,
    id: &ProjectTaskId,
) -> Result<(), RpcError> {
    let store = engine.store();
    let Some(mut row) = store.task_row(project, id)? else {
        return Ok(());
    };
    let runs = store.task_runs(id)?;
    match row.stage {
        TaskStage::Work => {
            if let Some(run) = open_run(&runs) {
                let at = now_ms();
                let text = words::carry_on(&row);
                engine
                    .accept_message(message(&run.thread_id, &format!("{}:{at}", row.id), text))
                    .await?;
            }
        }
        TaskStage::Review | TaskStage::Ready | TaskStage::Done if unmet(&row, &runs) => {
            stop(engine, id)?;
            back_to_work(&mut row);
            store.save_tasks(project, &[(row, Vec::new())], now_ms())?;
        }
        TaskStage::Idea
        | TaskStage::Queue
        | TaskStage::Review
        | TaskStage::Ready
        | TaskStage::Done => (),
    }
    Ok(())
}

pub(crate) async fn turn_ended(
    engine: &Arc<Engine>,
    thread: &ThreadId,
    stop: StopReason,
) -> StoreResult<()> {
    let store = engine.store();
    if engine.is_stopping() {
        return Ok(());
    }
    let Some(project) = store.workstream_root(thread)? else {
        return Ok(());
    };
    let _guard = super::reserve(engine, &project).await;
    if project == *thread {
        if super::notes_heard(engine, &project)? {
            super::changed(engine, &project)?;
        }
        return tell::news(engine, &project).await;
    }
    let Some(run) = store.run_of_chat(thread)? else {
        return Ok(());
    };
    let chat = store.thread(thread)?;
    if store.queue_len(thread)? > 0
        || store.open_turn(thread)?.is_some()
        || !chat.background.is_empty()
    {
        return Ok(());
    }
    let Some(row) = store.task_row(&project, &run.task_id)? else {
        return Ok(());
    };
    if run.closed {
        look_again(engine, &project, &chat, row, run.review).await?;
        engine.notices().slots_changed(&project);
        return Ok(());
    }
    let asks = store
        .open_asks(&project)?
        .iter()
        .any(|asked| asked.post.thread_id == *thread);
    settle(engine, &project, &chat, row, run, stop, asks).await?;
    super::changed(engine, &project)
}

async fn settle(
    engine: &Arc<Engine>,
    project: &ThreadId,
    chat: &ThreadSummary,
    mut row: TaskRow,
    mut run: TaskRun,
    stop: StopReason,
    asks: bool,
) -> StoreResult<()> {
    let store = engine.store();
    let at = now_ms();
    let thread = &chat.thread_id;
    if stop == StopReason::Cancelled {
        run.closed = true;
        row.stage = TaskStage::Idea;
        let event = NewEvent::user(TaskEventKind::Shelved);
        return store.settle_task(project, Some(&run), (row, vec![event]), at);
    }
    let Some(outcome) = run.report.outcome else {
        if stop != StopReason::Failed && asks {
            return Ok(());
        }
        if stop == StopReason::Failed {
            let said = crate::mcp::wake::last_words(engine, thread)?;
            run.closed = true;
            let failed = TaskTrouble::Failed;
            return stuck(engine, project, Some(&run), row, failed, said, thread);
        }
        if run.nudged {
            run.closed = true;
            let silent = TaskTrouble::Silent;
            return stuck(engine, project, Some(&run), row, silent, None, thread);
        }
        run.nudged = true;
        store.write_task_run(project, &run)?;
        let text = if run.review {
            words::NUDGE_REVIEW
        } else {
            words::NUDGE_WORK
        };
        let key = ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}nudge:{}", run.run_id));
        store.enqueue_message(thread, &key, text, at)?;
        engine.wake(thread);
        return Ok(());
    };
    run.closed = true;
    let run = &run;
    if outcome == Outcome::Stuck {
        let needs = run.report.needs.clone();
        let trouble = TaskTrouble::Needs;
        return stuck(engine, project, Some(run), row, trouble, needs, thread);
    }
    if !run.review {
        checks::watch(engine, chat);
        row.summary.clone_from(&run.report.summary);
        if row.reads && left_unchanged(engine, thread).await? {
            return passed(engine, project, run, row, None);
        }
        row.stage = TaskStage::Review;
        return store.settle_task(project, Some(run), (row, Vec::new()), at);
    }
    if run.report.sends_back() {
        row.rounds += 1;
        let reasons = words::reasons(run);
        if row.rounds > ROUNDS {
            return stuck(
                engine,
                project,
                Some(run),
                row,
                TaskTrouble::SentBack,
                Some(reasons),
                thread,
            );
        }
        row.stage = TaskStage::Work;
        let event = NewEvent::agent(TaskEventKind::SentBack, Some(thread)).with(reasons);
        return store.settle_task(project, Some(run), (row, vec![event]), at);
    }
    let now = head_of(engine, chat).await;
    if !row.reads && run.head.is_some() && now.is_some() && run.head != now {
        return store.settle_task(project, Some(run), (row, Vec::new()), at);
    }
    passed(engine, project, run, row, Some(thread))
}

fn cannot_write(body: &ItemBody) -> bool {
    match body {
        ItemBody::EditDiff { .. } | ItemBody::ExecCommand { .. } | ItemBody::Delegation { .. } => {
            false
        }
        ItemBody::Generic { action, server, .. } => {
            let ours = [crate::mcp::SERVER_NAME, crate::mcp::DIRECT_SERVER_NAME];
            body.is_compaction()
                || server.as_deref().is_some_and(|name| ours.contains(&name))
                || match action {
                    ActionCode::Read
                    | ActionCode::Search
                    | ActionCode::List
                    | ActionCode::Fetch => true,
                    ActionCode::Edit
                    | ActionCode::Create
                    | ActionCode::Delete
                    | ActionCode::Move
                    | ActionCode::Execute
                    | ActionCode::Delegate
                    | ActionCode::Call => false,
                }
        }
        ItemBody::UserMsg { .. }
        | ItemBody::AgentMsg { .. }
        | ItemBody::Thought { .. }
        | ItemBody::Plan { .. }
        | ItemBody::ProposedPlan { .. }
        | ItemBody::Question { .. }
        | ItemBody::ReadSearch { .. }
        | ItemBody::ContextReset { .. }
        | ItemBody::System { .. }
        | ItemBody::HandoffRequest { .. }
        | ItemBody::LinkRequest { .. }
        | ItemBody::SecretRequest { .. }
        | ItemBody::HtmlRender { .. }
        | ItemBody::SentMessage { .. }
        | ItemBody::Ask { .. }
        | ItemBody::ProjectFile { .. }
        | ItemBody::TaskNews { .. } => true,
    }
}

async fn left_unchanged(engine: &Engine, chat: &ThreadId) -> StoreResult<bool> {
    let store = engine.store();
    let checkpoints = engine.checkpoints();
    checkpoints.settle(chat).await;
    let Ok(cwd) = engine.thread_workspace(chat) else {
        return Ok(false);
    };
    let kept: BTreeMap<u32, Checkpoint> = store
        .checkpoints(chat)?
        .into_iter()
        .map(|checkpoint| (checkpoint.ordinal, checkpoint))
        .collect();
    let mut outside_git = false;
    for (at, _) in store.live_turns(chat)?.iter().enumerate() {
        let before = u32::try_from(at).unwrap_or(u32::MAX);
        let (Some(before), Some(after)) = (kept.get(&before), kept.get(&(before + 1))) else {
            return Ok(false);
        };
        let (from, to) = (before.ordinal, after.ordinal);
        match (before.status, after.status) {
            (CheckpointStatus::Ready, CheckpointStatus::Ready)
                if checkpoints.same_files(&cwd, chat, from, to).await => {}
            (CheckpointStatus::Missing, CheckpointStatus::Missing) => outside_git = true,
            (
                CheckpointStatus::Ready | CheckpointStatus::Missing | CheckpointStatus::Error,
                CheckpointStatus::Ready | CheckpointStatus::Missing | CheckpointStatus::Error,
            ) => return Ok(false),
        }
    }
    Ok(!outside_git
        || store
            .timeline(chat)?
            .iter()
            .all(|item| cannot_write(&item.body)))
}

fn passed(
    engine: &Engine,
    project: &ThreadId,
    run: &TaskRun,
    mut row: TaskRow,
    reviewer: Option<&ThreadId>,
) -> StoreResult<()> {
    let store = engine.store();
    let worker = chat_of(engine, &row.id, false)?;
    let yours = conditions(&row.body)
        .iter()
        .any(|condition| condition.yours);
    row.rounds = 0;
    row.passed = row.passed.or(Some(Passed::Untold));
    let mut events: Vec<NewEvent> = reviewer
        .map(|reviewer| NewEvent::agent(TaskEventKind::Passed, Some(reviewer)))
        .into_iter()
        .collect();
    row.stage = if row.reads && !yours {
        events.push(NewEvent::agent(TaskEventKind::Finished, None));
        TaskStage::Done
    } else {
        TaskStage::Ready
    };
    store.settle_task(project, Some(run), (row.clone(), events), now_ms())?;
    if let Some(worker) = &worker {
        tell(engine, project, worker, &row);
    }
    Ok(())
}

fn tell(engine: &Engine, project: &ThreadId, worker: &ThreadId, row: &TaskRow) {
    let summary = row.summary.as_deref().unwrap_or(&row.title);
    let first = digest::first_sentence(summary);
    let title = headline(first).unwrap_or_else(|| row.title.clone());
    let rest = summary
        .trim()
        .strip_prefix(first)
        .unwrap_or_default()
        .trim_start_matches(['。', '！', '？', '.'])
        .trim();
    let pull_request = engine.store().thread(worker).ok().and_then(|chat| {
        let link = chat.pull_requests.last()?;
        Some(link.identity.url.clone())
    });
    let draft = feed::Draft {
        kind: PostKind::Update,
        title,
        body: Some(crate::workstream::model::cut(rest, BODY_CHARS).to_owned())
            .filter(|text| !text.is_empty()),
        files: Vec::new(),
        pull_request,
        options: Vec::new(),
        context: Default::default(),
    };
    if let Err(error) = feed::add(engine, project, worker, &draft) {
        tracing::warn!(task = %row.id, ?error, "a finished task was not posted");
    }
}

fn stuck(
    engine: &Engine,
    project: &ThreadId,
    run: Option<&TaskRun>,
    mut row: TaskRow,
    trouble: TaskTrouble,
    text: Option<String>,
    thread: &ThreadId,
) -> StoreResult<()> {
    let at = now_ms();
    let mut event = NewEvent::agent(TaskEventKind::Stuck, Some(thread));
    event.text.clone_from(&text);
    row.starts_over();
    row.stuck = Some(TaskStuck { trouble, text });
    row.passed = Some(Passed::Untold);
    engine
        .store()
        .settle_task(project, run, (row, vec![event]), at)
}

async fn head_of(engine: &Engine, chat: &ThreadSummary) -> Option<String> {
    let path = engine.thread_workspace(&chat.thread_id).ok()?;
    repo::head(&path).await.ok()
}

async fn look_again(
    engine: &Arc<Engine>,
    project: &ThreadId,
    chat: &ThreadSummary,
    mut row: TaskRow,
    review: bool,
) -> StoreResult<()> {
    if review || row.reads || row.stage != TaskStage::Ready || row.stuck.is_some() {
        return Ok(());
    }
    let store = engine.store();
    let seen = store
        .task_runs(&row.id)?
        .into_iter()
        .rev()
        .find(|run| run.review)
        .and_then(|run| run.head);
    let now = head_of(engine, chat).await;
    if seen.is_none() || now.is_none() || seen == now {
        return Ok(());
    }
    row.stage = TaskStage::Review;
    store.save_tasks(project, &[(row, Vec::new())], now_ms())?;
    super::changed(engine, project)
}

pub(crate) async fn pick_up(engine: &Arc<Engine>, project: &ThreadId) -> StoreResult<()> {
    let store = engine.store();
    let _guard = super::reserve(engine, project).await;
    for row in store.task_rows(project)?.rows {
        if row.stuck.is_some() || !matches!(row.stage, TaskStage::Work | TaskStage::Review) {
            continue;
        }
        let runs = store.task_runs(&row.id)?;
        let Some(run) = open_run(&runs) else {
            continue;
        };
        let chat = store.thread(&run.thread_id)?;
        if chat.awaiting_slot
            || store.queue_len(&chat.thread_id)? > 0
            || store.open_turn(&chat.thread_id)?.is_some()
        {
            continue;
        }
        let run = run.clone();
        if run.report.outcome.is_some() {
            settle(engine, project, &chat, row, run, StopReason::EndTurn, false).await?;
        } else {
            store.write_task_run(
                project,
                &TaskRun {
                    closed: true,
                    ..run
                },
            )?;
        }
    }
    super::ask_again(engine, project)
}

pub(crate) async fn advance(engine: &Arc<Engine>, project: &ThreadId) -> StoreResult<()> {
    let store = engine.store();
    if !store.has_thread(project)? {
        return Ok(());
    }
    let lead = store.thread(project)?;
    let Some(stream) = lead.workstream.clone().filter(|_| !lead.archived) else {
        return Ok(());
    };
    let _guard = super::reserve(engine, project).await;
    let rows = store.task_rows(project)?.rows;
    let mut moved = false;
    for row in rows.iter().filter(|row| row.stage == TaskStage::Ready) {
        moved |= delivered(engine, project, row)?;
    }
    if !stream.paused {
        for row in rows.iter().filter(|row| row.stuck.is_none()) {
            let runs = match row.stage {
                TaskStage::Work | TaskStage::Review => store.task_runs(&row.id)?,
                TaskStage::Idea | TaskStage::Queue | TaskStage::Ready | TaskStage::Done => continue,
            };
            if open_run(&runs).is_some() {
                continue;
            }
            moved = true;
            let sent = if row.stage == TaskStage::Work {
                work(engine, project, &lead, row, &runs).await
            } else {
                review(engine, project, &lead, row, &runs).await
            };
            give_up_on(engine, project, row, sent)?;
        }
        let strained = {
            let pressure = engine.host_pressure.locked();
            [pressure.cpu, pressure.memory].contains(&HostPressureLevel::Severe)
        };
        let limit = if strained { 1 } else { stream.child_limit } as usize;
        let busy = store.open_local_children(project)?;
        let room = limit.saturating_sub(busy);
        let waiting = room > 0 && rows.iter().any(plan::may_start);
        let one_folder = waiting && one_folder(engine, &lead).await;
        for id in plan::next(&rows, room, one_folder) {
            let Some(mut row) = store.task_row(project, &id)? else {
                continue;
            };
            moved = true;
            row.stage = TaskStage::Work;
            store.save_tasks(project, &[(row.clone(), Vec::new())], now_ms())?;
            let sent = work(engine, project, &lead, &row, &[]).await;
            give_up_on(engine, project, &row, sent)?;
        }
    }
    if moved {
        folder::publish(engine, project)?;
    }
    tell::news(engine, project).await
}

fn give_up_on(
    engine: &Engine,
    project: &ThreadId,
    row: &TaskRow,
    sent: Result<(), String>,
) -> StoreResult<()> {
    let Err(why) = sent else {
        return Ok(());
    };
    tracing::warn!(task = %row.id, %why, "a task did not start");
    stuck(
        engine,
        project,
        None,
        row.clone(),
        TaskTrouble::NotStarted,
        Some(why),
        project,
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Fate {
    Open,
    Merged,
    Closed,
}

fn fate(states: &[PullRequestState]) -> Fate {
    if states.is_empty() || states.contains(&PullRequestState::Open) {
        Fate::Open
    } else if states.contains(&PullRequestState::Merged) {
        Fate::Merged
    } else {
        Fate::Closed
    }
}

fn states(chat: &ThreadSummary) -> Vec<PullRequestState> {
    chat.pull_requests
        .iter()
        .filter_map(|link| Some(link.snapshot.as_ref()?.state))
        .collect()
}

fn given_up(chat: &ThreadSummary) -> Option<String> {
    let broken = chat.pull_requests.iter().find_map(|link| {
        let snapshot = link.snapshot.as_ref()?;
        let last = link.ended_watch.as_ref()?;
        let fails = snapshot.checks_state == Some(PullRequestChecksState::Failing)
            || snapshot.mergeability == Some(PullRequestMergeability::Conflicting);
        let over = last
            .repairs
            .is_some_and(|repairs| repairs >= checks::REPAIRS);
        (snapshot.state == PullRequestState::Open && link.watch.is_none() && over && fails)
            .then_some((link, last))
    });
    broken.map(|(link, last)| {
        format!("{}\n{}", link.identity.url, last.failed_checks.join(", "))
            .trim()
            .to_owned()
    })
}

fn merge(
    engine: &Engine,
    project: &ThreadId,
    row: &TaskRow,
    chat: &ThreadSummary,
) -> StoreResult<Option<NewEvent>> {
    if engine.store().last_merge(&row.id)?.is_some() {
        return Ok(None);
    }
    let by_lead = chat
        .pull_requests
        .iter()
        .filter_map(|link| ended_at_by(engine, project, &link.identity, link.snapshot.as_ref()?))
        .max();
    Ok(Some(match by_lead {
        Some(at) => NewEvent {
            at: Some(at),
            ..NewEvent::agent(TaskEventKind::Merged, Some(project))
        },
        None => NewEvent::user(TaskEventKind::Merged),
    }))
}

pub(crate) fn merged_by(
    engine: &Engine,
    actor: &ThreadId,
    chat: &ThreadSummary,
) -> StoreResult<()> {
    let store = engine.store();
    if store.workstream_root(&chat.thread_id)?.as_ref() != Some(actor)
        || fate(&states(chat)) != Fate::Merged
    {
        return Ok(());
    }
    match store.run_of_chat(&chat.thread_id)? {
        Some(run) if store.last_merge(&run.task_id)?.is_none() => {
            let event = NewEvent::agent(TaskEventKind::Merged, Some(actor));
            store.log_task(&run.task_id, &event, now_ms())
        }
        Some(_) | None => Ok(()),
    }
}

fn delivered(engine: &Engine, project: &ThreadId, row: &TaskRow) -> StoreResult<bool> {
    let store = engine.store();
    let Some(chat) = chat_of(engine, &row.id, false)? else {
        return Ok(false);
    };
    let chat = store.thread(&chat)?;
    let mut row = row.clone();
    let event = match fate(&states(&chat)) {
        Fate::Open => {
            let Some(why) = given_up(&chat).filter(|_| row.stuck.is_none()) else {
                return Ok(false);
            };
            let needs = TaskTrouble::Needs;
            stuck(
                engine,
                project,
                None,
                row,
                needs,
                Some(why),
                &chat.thread_id,
            )?;
            return Ok(true);
        }
        Fate::Merged => {
            let event = merge(engine, project, &row, &chat)?;
            row.stage = TaskStage::Done;
            row.stuck = None;
            tell::merged(store, project, &mut row)?;
            event
        }
        Fate::Closed if row.stuck.is_some() => return Ok(false),
        Fate::Closed => {
            let chat = &chat.thread_id;
            let closed = TaskTrouble::Closed;
            stuck(engine, project, None, row, closed, None, chat)?;
            return Ok(true);
        }
    };
    store.save_tasks(project, &[(row, event.into_iter().collect())], now_ms())?;
    Ok(true)
}

pub(crate) async fn accept(
    engine: &Arc<Engine>,
    project: &ThreadId,
    mut row: TaskRow,
    lead: Option<&ThreadId>,
) -> Result<(), RpcError> {
    if row.stage != TaskStage::Ready {
        return Err(refused(WorkstreamRefusal::TaskStage));
    }
    let store = engine.store();
    let mut kind = TaskEventKind::Accepted;
    if let Some(chat) = chat_of(engine, &row.id, false)? {
        let chat = store.thread(&chat)?;
        let open = |link: &ThreadPullRequestLink| {
            let snapshot = link.snapshot.as_ref();
            snapshot.is_none_or(|snapshot| snapshot.state == PullRequestState::Open)
        };
        if chat.pull_requests.iter().any(open) {
            return Err(refused(WorkstreamRefusal::TaskStage));
        }
        if super::merges_here(&row, &chat) {
            let git = engine.git_at(&engine.thread_workspace(&chat.thread_id)?);
            let left = git.uncommitted(true).await?;
            if !left.is_empty() {
                let text = words::uncommitted(&left);
                return send_back(engine, project, row, &chat.thread_id, text, &left).await;
            }
            let commit = head_of(engine, &chat)
                .await
                .ok_or(ErrorCode::NotARepository)?;
            match engine
                .merge_into_checkout(project, &commit, &row.title)
                .await?
            {
                LocalMerge::Merged => kind = TaskEventKind::Merged,
                LocalMerge::Conflicts { branch, files } => {
                    let text = words::conflicts(&branch, &files);
                    return send_back(engine, project, row, &chat.thread_id, text, &files).await;
                }
            }
        }
    }
    row.stage = TaskStage::Done;
    row.stuck = None;
    if kind == TaskEventKind::Merged {
        tell::merged(store, project, &mut row)?;
    }
    let event = match lead {
        Some(_) => NewEvent::agent(kind, lead),
        None => NewEvent::user(kind),
    };
    Ok(store.save_tasks(project, &[(row, vec![event])], now_ms())?)
}

async fn send_back(
    engine: &Arc<Engine>,
    project: &ThreadId,
    mut row: TaskRow,
    chat: &ThreadId,
    text: String,
    files: &[String],
) -> Result<(), RpcError> {
    let store = engine.store();
    let at = now_ms();
    row.stage = TaskStage::Work;
    row.rounds = 0;
    row.starts_over();
    store.open_task_run(&row.id, chat, false, None, at)?;
    let key = format!("{}:{at}", row.id);
    let event = NewEvent::agent(TaskEventKind::SentBack, Some(chat)).with(files.join("\n"));
    store.save_tasks(project, &[(row, vec![event])], at)?;
    engine.accept_message(message(chat, &key, text)).await?;
    Ok(())
}

async fn one_folder(engine: &Engine, lead: &ThreadSummary) -> bool {
    let scratch = engine
        .store()
        .project(&lead.project_id)
        .is_ok_and(|project| project.is_scratch());
    if scratch {
        return true;
    }
    match engine.thread_workspace(&lead.thread_id) {
        Ok(path) => repo::head(&path).await.is_err(),
        Err(_) => true,
    }
}

async fn work(
    engine: &Arc<Engine>,
    project: &ThreadId,
    lead: &ThreadSummary,
    row: &TaskRow,
    runs: &[TaskRun],
) -> Result<(), String> {
    let store = engine.store();
    let error = |error: crate::store::StoreError| error.to_string();
    let at = now_ms();
    let started = |thread: &ThreadId| -> StoreResult<()> {
        store.open_task_run(&row.id, thread, false, None, at)?;
        let event = NewEvent::agent(TaskEventKind::Working, Some(thread));
        store.save_tasks(project, &[(row.clone(), vec![event])], at)
    };
    if let Some(chat) = chat_of(engine, &row.id, false).map_err(error)? {
        let text = match runs.last().filter(|run| run.review) {
            Some(last) if last.report.sends_back() => words::sent_back(last),
            _ if runs
                .last()
                .is_some_and(|run| !run.review && run.report.outcome.is_none()) =>
            {
                words::go_on(row)
            }
            _ => words::carry_on(row),
        };
        started(&chat).map_err(error)?;
        let chat = store.thread(&chat).map_err(error)?;
        let stronger = (row.rounds >= ROUNDS)
            .then(|| stronger(engine, lead, &chat))
            .transpose()
            .map_err(|error| error.to_string())?
            .flatten();
        let key = ClientMsgId::from_raw(format!("{WAKE_CLIENT_PREFIX}task:{}:{at}", row.id));
        let message = NewMessage {
            transition: stronger,
            text,
            ..NewMessage::default()
        };
        engine
            .enqueue_for_delivery(&chat.thread_id, &key, message)
            .await
            .map_err(|error| error.to_string())?;
        engine.wake(&chat.thread_id);
        return Ok(());
    }
    let mut after = Vec::new();
    for id in &row.after {
        if let Some(chat) = chat_of(engine, id, false).map_err(error)?
            && let Some(task) = store.task_for_child(&chat).map_err(error)?
        {
            after.push(task.task_id);
        }
    }
    let sending = Sending {
        parent: lead,
        parent_run: None,
        place: lead,
        target: Default::default(),
        task: words::work(row),
        title: row.title.clone(),
        role: row.reads.then_some(Role::Research),
        weight: Some(row.weight.unwrap_or(Weight::Standard)),
        isolation: if row.reads || one_folder(engine, lead).await {
            Isolation::Shared
        } else {
            Isolation::Worktree
        },
        mode: DelegationMode::Async,
        wake: CompletionWake::SettledOnly,
        after,
        client_request_id: None,
        runtime_mode: None,
        interaction_mode: None,
    };
    let sent = send_out(engine, sending)
        .await
        .map_err(|error| error.to_string())?;
    match &sent.child_thread_id {
        Some(chat) => started(chat).map_err(error),
        None => Err("no chat was created".into()),
    }
}

fn stronger(
    engine: &Engine,
    lead: &ThreadSummary,
    chat: &ThreadSummary,
) -> Result<Option<Box<QueuedTransition>>, RpcError> {
    if chat.cloud.is_some() {
        return Ok(None);
    }
    let agents = engine.agents();
    let table = Table {
        engine,
        agents: &agents,
        project: lead,
    };
    let above = |weight| match weight {
        Weight::Light => Weight::Standard,
        Weight::Standard | Weight::Heavy => Weight::Heavy,
    };
    match table.step_up(chat, above)? {
        Raise::To(choice) => {
            let mut transition = engine.prepare_selection(chat, choice.selection)?;
            transition.automatic = true;
            Ok(Some(transition))
        }
        Raise::AlreadyThere | Raise::AtTheTop => Ok(None),
    }
}

async fn review(
    engine: &Arc<Engine>,
    project: &ThreadId,
    lead: &ThreadSummary,
    row: &TaskRow,
    runs: &[TaskRun],
) -> Result<(), String> {
    let store = engine.store();
    let error = |error: crate::store::StoreError| error.to_string();
    let at = now_ms();
    let Some(worker) = runs.iter().rev().find(|run| !run.review) else {
        return Err("the chat that did the work is gone".into());
    };
    let worker = store.thread(&worker.thread_id).map_err(error)?;
    let head = head_of(engine, &worker).await;
    let started = |thread: &ThreadId| -> StoreResult<()> {
        store.open_task_run(&row.id, thread, true, head.as_deref(), at)?;
        let event = NewEvent::agent(TaskEventKind::Reviewing, Some(thread));
        store.save_tasks(project, &[(row.clone(), vec![event])], at)
    };
    if let Some(chat) = chat_of(engine, &row.id, true).map_err(error)? {
        let text = words::review_again(row);
        started(&chat).map_err(error)?;
        return engine
            .accept_message(message(&chat, &format!("{}:{at}", row.id), text))
            .await
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    let pulls: Vec<String> = worker
        .pull_requests
        .iter()
        .map(|link| link.identity.url.clone())
        .collect();
    let result = crate::mcp::wake::last_words(engine, &worker.thread_id).map_err(error)?;
    let sending = Sending {
        parent: lead,
        parent_run: None,
        place: &worker,
        target: Default::default(),
        task: words::review(row, &pulls, result.as_deref()),
        title: row.title.clone(),
        role: Some(Role::Review),
        weight: None,
        isolation: Isolation::Shared,
        mode: DelegationMode::Async,
        wake: CompletionWake::SettledOnly,
        after: Vec::new(),
        client_request_id: None,
        runtime_mode: None,
        interaction_mode: None,
    };
    let sent = send_out(engine, sending)
        .await
        .map_err(|error| error.to_string())?;
    match &sent.child_thread_id {
        Some(chat) => started(chat).map_err(error),
        None => Err("no chat was created".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_ends_with_its_last_pull_request() {
        use PullRequestState::{Closed, Merged, Open};
        for (states, expected) in [
            (&[][..], Fate::Open),
            (&[Open], Fate::Open),
            (&[Merged, Open], Fate::Open),
            (&[Merged], Fate::Merged),
            (&[Closed, Merged], Fate::Merged),
            (&[Closed], Fate::Closed),
        ] {
            assert_eq!(fate(states), expected, "{states:?}");
        }
    }
}
