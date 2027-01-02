use std::sync::{Arc, Weak};
use std::time::Duration;

use s1_protocol::ids::{ClientMsgId, RoutineId, ThreadId};
use s1_protocol::model::Timestamp;
use s1_protocol::ops::MessageSendParams;
use s1_protocol::workstream::WorkstreamRefusal;
use s1_protocol::workstream::feed::bounded;
use s1_protocol::workstream::routine::{
    ROUTINE_NAME_CHARS, ROUTINE_PROMPT_CHARS, ROUTINES, RoutineEdit, RoutineEditParams,
    RoutinePatch, RoutineRunStatus, WorkstreamRoutine, WorkstreamRoutines,
};
use s1_protocol::workstream::watch::DAILY_SUMMARY;
use s1_protocol::{ErrorCode, RpcError};

use super::folder::{publish, refused};
use super::{clock, digest, findings};
use crate::engine::Engine;
use crate::store::{DueRoutine, NewRoutine, StoreResult};

const CHECK: Duration = Duration::from_secs(60);
const IDLE_CHECK: Duration = Duration::from_secs(15 * 60);

fn run_text(routine: &WorkstreamRoutine) -> String {
    let news = if routine.quiet {
        " Post an update only when something changed or needs the user."
    } else {
        " Post the result as an update."
    };
    format!(
        "{}\n\n_Routine “{}”.{news}_",
        routine.prompt.trim(),
        routine.name
    )
}

impl Engine {
    pub fn start_workstreams(self: &Arc<Self>) {
        if let Err(error) = super::settle_all(self) {
            tracing::warn!(%error, "closing a project's open replies failed");
        }
        if let Err(error) = super::outside::start(self).and_then(|()| super::learn::resume(self)) {
            tracing::warn!(%error, "picking up a project's watches and lessons failed");
        }
        let engine = Arc::downgrade(self);
        tokio::spawn(async move {
            while let Some(wait) = check(&engine).await {
                let Some(engine) = engine.upgrade() else {
                    return;
                };
                let alarm = engine.workstream_alarm.notified();
                let _ = tokio::time::timeout(wait, alarm).await;
            }
        });
    }

    pub async fn run_due_routines(self: &Arc<Self>, now: Timestamp) -> StoreResult<()> {
        for due in self.store().enabled_routines()? {
            let Some(at) = due.routine.next_at.filter(|at| *at <= now) else {
                continue;
            };
            let id = &due.routine.routine_id;
            self.store()
                .schedule_routine(id, clock::next_run(&due.routine.schedule, now))?;
            if clock::day_of(at) != clock::day_of(now) {
                self.store()
                    .add_run(&due.project, id, RoutineRunStatus::Skipped, None, at)?;
                publish(self, &due.project)?;
                continue;
            }
            if let Err(error) = run(self, &due, now).await {
                tracing::warn!(routine = %id, ?error, "a routine did not start");
                self.store()
                    .add_run(&due.project, id, RoutineRunStatus::Failed, None, now)?;
                publish(self, &due.project)?;
            }
        }
        Ok(())
    }

    pub(crate) fn workstream_routines(
        &self,
        project: &ThreadId,
    ) -> Result<WorkstreamRoutines, RpcError> {
        Ok(self.store().routines(project)?)
    }

    pub(crate) async fn edit_workstream_routine(
        self: &Arc<Self>,
        params: RoutineEditParams,
    ) -> Result<WorkstreamRoutines, RpcError> {
        edit(self, &params.thread_id, params.edit).await?;
        self.workstream_routines(&params.thread_id)
    }
}

async fn check(engine: &Weak<Engine>) -> Option<Duration> {
    let engine = engine.upgrade()?;
    let now = engine.clock().now_ms();
    if let Err(error) = engine.run_due_routines(now).await {
        tracing::warn!(%error, "checking routines failed");
    }
    let busy = engine
        .look_after_projects(now)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "looking after a project's chats failed");
            true
        });
    match digest::due(&engine, now) {
        Ok(true) => {
            if let Err(error) = digest::nightly(&engine, &clock::day_of(now)).await {
                tracing::warn!(%error, "the nightly project tidy failed");
            }
        }
        Ok(false) => (),
        Err(error) => tracing::warn!(%error, "checking the nightly project tidy failed"),
    }
    if let Err(error) = digest::sum_up(&engine, now).await {
        tracing::warn!(%error, "a project's day was not summed up");
    }
    if let Err(error) = findings::think(&engine, now).await {
        tracing::warn!(%error, "looking over a project failed");
    }
    let next = engine
        .store()
        .enabled_routines()
        .ok()?
        .iter()
        .filter_map(|due| due.routine.next_at)
        .min();
    let clock = clock::at_most(IDLE_CHECK, now, &[DAILY_SUMMARY]);
    let wait = next.map_or(clock, |at| {
        let left = u64::try_from(at - engine.clock().now_ms()).unwrap_or_default();
        Duration::from_millis(left).clamp(Duration::from_millis(50), CHECK)
    });
    Some(if busy { wait.min(CHECK) } else { wait })
}

async fn run(engine: &Arc<Engine>, due: &DueRoutine, now: Timestamp) -> Result<(), RpcError> {
    let store = engine.store();
    let (project, routine) = (&due.project, &due.routine);
    let chat = match &routine.thread_id {
        Some(chat) => chat.clone(),
        None => {
            let project = store.thread(project)?;
            let chat = super::open_chat(engine, &project, &routine.name)?;
            store.give_routine_chat(&routine.routine_id, &chat.thread_id)?;
            chat.thread_id
        }
    };
    if store.open_turn(&chat)?.is_some() || store.queue_len(&chat)? > 0 {
        store.add_run(
            project,
            &routine.routine_id,
            RoutineRunStatus::Skipped,
            None,
            now,
        )?;
        return Ok(publish(engine, project)?);
    }
    let accepted = engine
        .accept_message(MessageSendParams {
            follow_up: None,
            thread_id: chat.clone(),
            client_msg_id: ClientMsgId::new(),
            text: run_text(routine),
            title_seed: None,
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        })
        .await?;
    store.add_run(
        project,
        &routine.routine_id,
        RoutineRunStatus::Running,
        Some(&accepted.item_id),
        now,
    )?;
    publish(engine, project)?;
    Ok(super::settle(engine, project, &chat)?)
}

pub(crate) fn settle(engine: &Engine, project: &ThreadId, thread: &ThreadId) -> StoreResult<bool> {
    let mut closed = false;
    for run in engine.store().open_runs(thread)? {
        let Some(outcome) = super::outcome(engine, thread, &run.item)? else {
            continue;
        };
        let status = if outcome.failed {
            RoutineRunStatus::Failed
        } else {
            RoutineRunStatus::Done
        };
        let summary = outcome.text.as_deref().map(digest::first_sentence);
        engine
            .store()
            .finish_run(project, run.run_id, status, summary)?;
        closed = true;
    }
    Ok(closed)
}

fn merged(
    current: Option<&WorkstreamRoutine>,
    patch: RoutinePatch,
) -> Result<WorkstreamRoutine, RpcError> {
    let missing = |field: &str| RpcError::new(ErrorCode::InvalidParams).with("field", field);
    let name = match (patch.name, current) {
        (Some(name), _) => bounded(&name, ROUTINE_NAME_CHARS)
            .ok_or_else(|| refused(WorkstreamRefusal::RoutineName))?,
        (None, Some(current)) => current.name.clone(),
        (None, None) => return Err(missing("name")),
    };
    let prompt = match (patch.prompt, current) {
        (Some(prompt), _) => bounded(&prompt, ROUTINE_PROMPT_CHARS)
            .ok_or_else(|| refused(WorkstreamRefusal::RoutinePrompt))?,
        (None, Some(current)) => current.prompt.clone(),
        (None, None) => return Err(missing("prompt")),
    };
    let schedule = match (patch.schedule, current) {
        (Some(schedule), _) if schedule.is_valid() => schedule,
        (Some(_), _) => return Err(refused(WorkstreamRefusal::RoutineSchedule)),
        (None, Some(current)) => current.schedule.clone(),
        (None, None) => return Err(missing("schedule")),
    };
    Ok(WorkstreamRoutine {
        routine_id: current.map_or_else(RoutineId::new, |current| current.routine_id.clone()),
        name,
        prompt,
        schedule,
        enabled: patch
            .enabled
            .unwrap_or_else(|| current.is_none_or(|current| current.enabled)),
        quiet: patch
            .quiet
            .unwrap_or_else(|| current.is_none_or(|current| current.quiet)),
        thread_id: current.and_then(|current| current.thread_id.clone()),
        next_at: current.and_then(|current| current.next_at),
        runs: Vec::new(),
    })
}

pub(crate) async fn edit(
    engine: &Arc<Engine>,
    project: &ThreadId,
    edit: RoutineEdit,
) -> Result<Option<RoutineId>, RpcError> {
    let store = engine.store();
    let now = engine.clock().now_ms();
    let save = |routine: &WorkstreamRoutine, moved: bool| -> StoreResult<()> {
        let next_at = if !routine.enabled {
            None
        } else if moved || routine.next_at.is_none() {
            clock::next_run(&routine.schedule, now)
        } else {
            routine.next_at
        };
        store.write_routine(
            project,
            &routine.routine_id,
            &NewRoutine {
                name: &routine.name,
                prompt: &routine.prompt,
                schedule: &routine.schedule,
                enabled: routine.enabled,
                quiet: routine.quiet,
                next_at,
            },
            now,
        )
    };
    let id = match edit {
        RoutineEdit::Create { patch } => {
            if store.routines(project)?.routines.len() >= ROUTINES {
                return Err(refused(WorkstreamRefusal::RoutinesFull));
            }
            let routine = merged(None, patch)?;
            save(&routine, true)?;
            Some(routine.routine_id)
        }
        RoutineEdit::Change { routine_id, patch } => {
            let current = store.routine(project, &routine_id)?;
            let routine = merged(Some(&current), patch)?;
            let moved = routine.schedule != current.schedule || !current.enabled;
            save(&routine, moved)?;
            Some(routine_id)
        }
        RoutineEdit::Run { routine_id } => {
            let due = DueRoutine {
                project: project.clone(),
                routine: store.routine(project, &routine_id)?,
            };
            run(engine, &due, now).await?;
            Some(routine_id)
        }
        RoutineEdit::Remove { routine_id } => {
            store.remove_routine(project, &routine_id)?;
            None
        }
    };
    engine.workstream_alarm.notify_one();
    publish(engine, project)?;
    Ok(id)
}
