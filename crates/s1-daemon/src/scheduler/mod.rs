pub mod exec;
pub mod math;

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use s1_protocol::RpcError;
use s1_protocol::event::EnvEvent;
use s1_protocol::model::Timestamp;
use s1_protocol::schedule::TaskSchedule;
use tokio::sync::Notify;

use crate::engine::Engine;
use crate::sync::LockExt;

use math::{
    DueAction, evaluate_due, initial_next_run, recompute_after_rollback, validate_timezone,
};

const MAX_SLEEP: Duration = Duration::from_secs(30);

pub type JobFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
pub type JobHandler = Arc<dyn Fn(Arc<Engine>) -> JobFuture + Send + Sync>;

#[derive(Clone)]
pub struct InternalJob {
    pub id: String,
    pub schedule: TaskSchedule,
    pub timezone: String,
    pub enabled: bool,
    pub next_run_at: Option<Timestamp>,
    pub last_scheduled_for: Option<Timestamp>,
    pub handler: JobHandler,
}

#[derive(Clone, Copy)]
struct ClockAnchor {
    last_wall_ms: Timestamp,
    last_monotonic_ms: u64,
}

#[derive(Default)]
pub struct Scheduler {
    notify: Arc<Notify>,
    started: AtomicBool,
    recovered: AtomicBool,
    tick_lock: tokio::sync::Mutex<()>,
    clock_anchor: Mutex<Option<ClockAnchor>>,
    internal_jobs: Mutex<Vec<InternalJob>>,
}

impl Scheduler {
    pub fn notify(&self) {
        self.notify.notify_one();
    }

    pub fn is_recovered(&self) -> bool {
        self.recovered.load(Ordering::Acquire)
    }

    pub fn observe_clock(&self, wall_ms: Timestamp, monotonic_ms: u64) -> Option<Timestamp> {
        let mut guard = self.clock_anchor.locked();
        match *guard {
            None => {
                *guard = Some(ClockAnchor {
                    last_wall_ms: wall_ms,
                    last_monotonic_ms: monotonic_ms,
                });
                None
            }
            Some(prev) => {
                *guard = Some(ClockAnchor {
                    last_wall_ms: wall_ms,
                    last_monotonic_ms: monotonic_ms.max(prev.last_monotonic_ms),
                });
                (wall_ms < prev.last_wall_ms).then_some(prev.last_wall_ms)
            }
        }
    }

    pub fn register_internal_job(
        &self,
        id: impl Into<String>,
        schedule: TaskSchedule,
        timezone: Option<String>,
        now_ms: Timestamp,
        handler: JobHandler,
    ) -> Result<(), RpcError> {
        let schedule = math::normalize_and_validate_schedule(schedule)?;
        let tz_name = timezone.unwrap_or_else(math::default_timezone);
        let tz = validate_timezone(&tz_name)?;
        let next_run_at = initial_next_run(&schedule, &tz, now_ms)?;
        let id = id.into();
        let mut jobs = self.internal_jobs.locked();
        jobs.retain(|job| job.id != id);
        jobs.push(InternalJob {
            id,
            schedule,
            timezone: tz_name,
            enabled: true,
            next_run_at,
            last_scheduled_for: None,
            handler,
        });
        drop(jobs);
        self.notify();
        Ok(())
    }

    pub fn remove_internal_job(&self, id: &str) {
        self.internal_jobs.locked().retain(|job| job.id != id);
        self.notify();
    }
}

pub fn spawn(engine: &Arc<Engine>) {
    if engine.scheduler().started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(run(
        Arc::downgrade(engine),
        engine.scheduler().notify.clone(),
        engine.closing(),
    ));
}

pub async fn recover(engine: &Arc<Engine>) -> Result<(), RpcError> {
    let _guard = engine.scheduler().tick_lock.lock().await;
    let now = engine.clock().now_ms();
    let mono = engine.clock().monotonic_ms();
    engine.scheduler().observe_clock(now, mono);
    let unfinished = engine.store().unfinished_scheduled_runs()?;
    for run in unfinished {
        match engine.store().scheduled_task(&run.task_id) {
            Ok(task) => {
                if let Err(err) = exec::sync_or_resume_run(engine, &task, &run).await {
                    tracing::warn!(run_id = %run.run_id, "scheduled run recovery failed: {err}");
                }
            }
            Err(_) => exec::cancel_missing_task_run(engine, &run.run_id, &run.task_id),
        }
    }
    let _ = tick_once_locked(engine).await?;
    engine.scheduler().recovered.store(true, Ordering::Release);
    Ok(())
}

pub async fn tick_once(engine: &Arc<Engine>) -> Result<Option<Duration>, RpcError> {
    let _guard = engine.scheduler().tick_lock.lock().await;
    tick_once_locked(engine).await
}

async fn tick_once_locked(engine: &Arc<Engine>) -> Result<Option<Duration>, RpcError> {
    let now = engine.clock().now_ms();
    let mono = engine.clock().monotonic_ms();
    if let Some(prev_wall) = engine.scheduler().observe_clock(now, mono) {
        handle_rollback(engine, prev_wall, now)?;
    }
    process_due_tasks(engine, now).await?;
    process_internal_jobs(engine, now).await?;
    next_sleep_delay(engine, engine.clock().now_ms())
}

fn handle_rollback(
    engine: &Arc<Engine>,
    prev_wall_ms: Timestamp,
    now_ms: Timestamp,
) -> Result<(), RpcError> {
    let tasks = engine.store().enabled_scheduled_tasks()?;
    for task in tasks {
        let Ok(tz) = validate_timezone(&task.timezone) else {
            continue;
        };
        if let Some(next_run_at) = recompute_after_rollback(
            &task.schedule,
            &tz,
            task.enabled,
            task.next_run_at,
            task.last_scheduled_for,
            prev_wall_ms,
            now_ms,
        )? && let Some(updated) = engine.store().set_scheduled_task_next_run_after_rollback(
            &task.task_id,
            next_run_at,
            now_ms,
        )? {
            exec::publish_task(engine, updated);
        }
    }
    let mut jobs = engine.scheduler().internal_jobs.locked();
    for job in jobs.iter_mut() {
        let Ok(tz) = validate_timezone(&job.timezone) else {
            continue;
        };
        if let Some(next) = recompute_after_rollback(
            &job.schedule,
            &tz,
            job.enabled,
            job.next_run_at,
            job.last_scheduled_for,
            prev_wall_ms,
            now_ms,
        )? {
            job.next_run_at = next;
        }
    }
    drop(jobs);
    for stored in engine.store().list_stewards_with_report_schedule()? {
        let Some(schedule) = &stored.record.report_schedule else {
            continue;
        };
        let Ok(tz) = validate_timezone(&stored.record.timezone) else {
            continue;
        };
        if let Some(next_report_at) = recompute_after_rollback(
            schedule,
            &tz,
            stored.record.enabled,
            stored.record.next_report_at,
            stored.record.last_report_scheduled_for,
            prev_wall_ms,
            now_ms,
        )? && let Some(updated) = engine.store().set_steward_next_report_after_rollback(
            &stored.record.project_id,
            next_report_at,
            now_ms,
        )? {
            engine.hub().publish_env(&EnvEvent::StewardUpdated {
                summary: updated.record.summary(updated.last_digest),
            });
        }
    }
    Ok(())
}

async fn process_due_tasks(engine: &Arc<Engine>, now: Timestamp) -> Result<(), RpcError> {
    let due = engine.store().due_scheduled_tasks(now)?;
    for task in due {
        let tz = match validate_timezone(&task.timezone) {
            Ok(tz) => tz,
            Err(err) => {
                tracing::warn!(task_id = %task.task_id, "invalid task timezone: {err}");
                continue;
            }
        };
        match evaluate_due(
            &task.schedule,
            &tz,
            task.enabled,
            task.next_run_at,
            task.last_scheduled_for,
            now,
        )? {
            DueAction::None => {}
            DueAction::Advance {
                next_run_at,
                disable,
            } => {
                if disable {
                    let updated = engine.store().update_scheduled_task(
                        &task.task_id,
                        crate::store::ScheduledTaskUpdate {
                            enabled: Some(false),
                            next_run_at: Some(None),
                            ..Default::default()
                        },
                        now,
                    )?;
                    exec::publish_task(engine, updated);
                } else if let Some(updated) =
                    engine
                        .store()
                        .set_scheduled_task_next_run(&task.task_id, next_run_at, now)?
                {
                    exec::publish_task(engine, updated);
                }
            }
            DueAction::Missed {
                scheduled_for,
                next_run_at,
            } => {
                if let Some(updated) = engine.store().record_missed_run(
                    &task.task_id,
                    scheduled_for,
                    next_run_at,
                    now,
                )? {
                    exec::publish_task(engine, updated);
                }
            }
            DueAction::Run {
                scheduled_for,
                next_run_at,
                disable,
            } => {
                if let Some((claimed_task, run)) = engine.store().claim_due_run(
                    &task.task_id,
                    scheduled_for,
                    next_run_at,
                    disable,
                    now,
                )? {
                    exec::publish_task(engine, claimed_task.clone());
                    if let Err(err) = exec::dispatch_run(engine, &claimed_task, &run).await {
                        tracing::warn!(task_id = %task.task_id, "scheduled run dispatch failed: {err}");
                    }
                }
            }
        }
    }
    Ok(())
}

async fn process_internal_jobs(engine: &Arc<Engine>, now: Timestamp) -> Result<(), RpcError> {
    let mut ready_handlers: Vec<JobHandler> = Vec::new();
    {
        let mut jobs = engine.scheduler().internal_jobs.locked();
        for job in jobs.iter_mut() {
            let Ok(tz) = validate_timezone(&job.timezone) else {
                continue;
            };
            match evaluate_due(
                &job.schedule,
                &tz,
                job.enabled,
                job.next_run_at,
                job.last_scheduled_for,
                now,
            )? {
                DueAction::None => {}
                DueAction::Advance {
                    next_run_at,
                    disable,
                } => {
                    job.next_run_at = next_run_at;
                    if disable {
                        job.enabled = false;
                    }
                }
                DueAction::Missed {
                    scheduled_for,
                    next_run_at,
                } => {
                    job.last_scheduled_for = Some(scheduled_for);
                    job.next_run_at = next_run_at;
                }
                DueAction::Run {
                    scheduled_for,
                    next_run_at,
                    disable,
                } => {
                    job.last_scheduled_for = Some(scheduled_for);
                    job.next_run_at = next_run_at;
                    if disable {
                        job.enabled = false;
                    }
                    ready_handlers.push(job.handler.clone());
                }
            }
        }
    }
    for handler in ready_handlers {
        handler(engine.clone()).await;
    }
    Ok(())
}

fn next_sleep_delay(engine: &Engine, now: Timestamp) -> Result<Option<Duration>, RpcError> {
    let mut earliest: Option<Timestamp> = engine
        .store()
        .enabled_scheduled_tasks()?
        .into_iter()
        .filter_map(|task| task.next_run_at)
        .min();
    let job_earliest: Option<Timestamp> = engine
        .scheduler()
        .internal_jobs
        .locked()
        .iter()
        .filter(|job| job.enabled)
        .filter_map(|job| job.next_run_at)
        .min();
    if let Some(job_at) = job_earliest {
        earliest = Some(earliest.map_or(job_at, |db_at| db_at.min(job_at)));
    }
    Ok(earliest.map(|at| {
        let delta_ms = at.saturating_sub(now).max(0) as u64;
        Duration::from_millis(delta_ms).min(MAX_SLEEP)
    }))
}

async fn run(
    engine: Weak<Engine>,
    notify: Arc<Notify>,
    mut closing: tokio::sync::watch::Receiver<bool>,
) {
    if let Some(engine) = engine.upgrade()
        && !engine.scheduler().is_recovered()
        && let Err(err) = recover(&engine).await
    {
        tracing::warn!("scheduled task startup recovery failed: {err}");
    }
    loop {
        let Some(engine_arc) = engine.upgrade() else {
            break;
        };
        let delay = tokio::select! {
            _ = closing.changed() => break,
            result = tick_once(&engine_arc) => match result {
                Ok(delay) => delay,
                Err(err) => {
                    tracing::warn!("scheduler tick failed: {err}");
                    Some(MAX_SLEEP)
                }
            },
        };
        drop(engine_arc);
        tokio::select! {
            _ = closing.changed() => break,
            _ = sleep_delay(delay) => {},
            _ = notify.notified() => {},
        }
    }
}

async fn sleep_delay(delay: Option<Duration>) {
    match delay {
        Some(duration) => tokio::time::sleep(duration).await,
        None => std::future::pending().await,
    }
}
