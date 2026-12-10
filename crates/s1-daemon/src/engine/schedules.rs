use std::sync::Arc;

use s1_protocol::event::EnvEvent;
use s1_protocol::schedule::{
    ScheduleDeleteParams, ScheduleListParams, ScheduleListResult, ScheduleRunNowParams,
    ScheduleRunNowResult, ScheduleUpsertParams, ScheduledTaskSummary,
};
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::scheduler::exec;
use crate::scheduler::math::{
    default_timezone, initial_next_run, normalize_and_validate_schedule, validate_timezone,
};
use crate::store::{NewScheduledTask, ScheduledTaskUpdate};

const DEFAULT_RUN_HISTORY_LIMIT: usize = 50;

impl Engine {
    pub fn scheduler(&self) -> &crate::scheduler::Scheduler {
        &self.scheduler
    }

    pub async fn recover_schedules(self: &Arc<Self>) -> Result<(), RpcError> {
        crate::scheduler::recover(self).await
    }

    pub(crate) fn list_schedules(
        &self,
        params: ScheduleListParams,
    ) -> Result<ScheduleListResult, RpcError> {
        let tasks = self.store().scheduled_tasks(
            params.project_id.as_ref(),
            params.thread_id.as_ref(),
            params.task_id.as_ref(),
        )?;
        let runs = match &params.task_id {
            Some(task_id) => self
                .store()
                .scheduled_runs(Some(task_id), DEFAULT_RUN_HISTORY_LIMIT)?,
            None => {
                let mut collected = Vec::new();
                for task in &tasks {
                    collected.extend(
                        self.store()
                            .scheduled_runs(Some(&task.task_id), DEFAULT_RUN_HISTORY_LIMIT)?,
                    );
                }
                collected
            }
        };
        Ok(ScheduleListResult { tasks, runs })
    }

    pub(crate) fn upsert_schedule(
        &self,
        params: ScheduleUpsertParams,
    ) -> Result<ScheduledTaskSummary, RpcError> {
        let now = self.clock().now_ms();
        self.scheduler
            .observe_clock(now, self.clock().monotonic_ms());
        match params.task_id.clone() {
            None => self.create_schedule(params, now),
            Some(task_id) => self.update_schedule(&task_id, params, now),
        }
    }

    fn create_schedule(
        &self,
        params: ScheduleUpsertParams,
        now: i64,
    ) -> Result<ScheduledTaskSummary, RpcError> {
        let project_id = params
            .project_id
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams).with("field", "project_id"))?;
        self.store().project(&project_id)?;
        let title = require_non_empty(params.title, "title")?;
        let prompt = require_non_empty(params.prompt, "prompt")?;
        let schedule = params
            .schedule
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams).with("field", "schedule"))?;
        let schedule = normalize_and_validate_schedule(schedule)?;
        let tz_name = params
            .timezone
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(default_timezone);
        let tz = validate_timezone(&tz_name)?;
        let thread_id = params.thread_id.flatten();
        if let Some(tid) = &thread_id {
            validate_bound_thread(self.store(), &project_id, tid)?;
        }
        let enabled = params.enabled.unwrap_or(true);
        let fresh_session = params.fresh_session.unwrap_or(false);
        let client_request_id = params
            .client_request_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let next_run_at = if enabled {
            initial_next_run(&schedule, &tz, now)?
        } else {
            None
        };
        let (task, created) = self.store().create_scheduled_task(
            NewScheduledTask {
                project_id,
                thread_id,
                title,
                prompt,
                schedule,
                timezone: tz_name,
                enabled,
                fresh_session,
                client_request_id,
                next_run_at,
            },
            now,
        )?;
        if created {
            exec::publish_task(self, task.clone());
            self.scheduler.notify();
        }
        Ok(task)
    }

    fn update_schedule(
        &self,
        task_id: &s1_protocol::ids::ScheduledTaskId,
        params: ScheduleUpsertParams,
        now: i64,
    ) -> Result<ScheduledTaskSummary, RpcError> {
        let existing = self.store().scheduled_task(task_id)?;
        if let Some(project_id) = &params.project_id
            && project_id != &existing.project_id
        {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "project_id"));
        }
        let title = params
            .title
            .map(|v| require_non_empty(Some(v), "title"))
            .transpose()?;
        let prompt = params
            .prompt
            .map(|v| require_non_empty(Some(v), "prompt"))
            .transpose()?;
        let schedule = params
            .schedule
            .map(normalize_and_validate_schedule)
            .transpose()?;
        let timezone = params
            .timezone
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|tz| validate_timezone(tz).map(|_| tz.to_owned()))
            .transpose()?;
        if let Some(Some(tid)) = &params.thread_id {
            validate_bound_thread(self.store(), &existing.project_id, tid)?;
        }
        let next_enabled = params.enabled.unwrap_or(existing.enabled);
        let effective_schedule = schedule.as_ref().unwrap_or(&existing.schedule);
        let effective_tz_name = timezone.as_deref().unwrap_or(&existing.timezone);
        let effective_tz = validate_timezone(effective_tz_name)?;
        let timing_changed = schedule.is_some()
            || timezone.is_some()
            || params.enabled.is_some_and(|e| e != existing.enabled);
        let next_run_at = if !next_enabled {
            Some(None)
        } else if timing_changed || existing.next_run_at.is_none() {
            let computed = match effective_schedule {
                s1_protocol::schedule::TaskSchedule::Once { run_at }
                    if schedule.is_none() && existing.last_scheduled_for == Some(*run_at) =>
                {
                    None
                }
                _ => initial_next_run(effective_schedule, &effective_tz, now)?,
            };
            Some(computed)
        } else {
            None
        };
        let updated = self.store().update_scheduled_task(
            task_id,
            ScheduledTaskUpdate {
                thread_id: params.thread_id,
                title,
                prompt,
                schedule,
                timezone,
                enabled: params.enabled,
                fresh_session: params.fresh_session,
                next_run_at,
            },
            now,
        )?;
        exec::publish_task(self, updated.clone());
        self.scheduler.notify();
        Ok(updated)
    }

    pub(crate) fn delete_schedule(&self, params: ScheduleDeleteParams) -> Result<(), RpcError> {
        let now = self.clock().now_ms();
        let (_deleted, active_runs) = self.store().delete_scheduled_task(&params.task_id, now)?;
        for (thread_id, run_id) in active_runs {
            if let Err(err) = exec::remove_queued_run_message(self, &thread_id, &run_id) {
                tracing::warn!(%thread_id, %run_id, "removing queued scheduled message failed: {err}");
            }
        }
        self.hub().publish_env(&EnvEvent::ScheduledTaskDeleted {
            task_id: params.task_id,
        });
        self.scheduler.notify();
        Ok(())
    }

    pub(crate) async fn run_schedule_now(
        self: &Arc<Self>,
        params: ScheduleRunNowParams,
    ) -> Result<ScheduleRunNowResult, RpcError> {
        let now = self.clock().now_ms();
        self.scheduler
            .observe_clock(now, self.clock().monotonic_ms());
        let (task, run) = self.store().create_manual_run(&params.task_id, now)?;
        exec::publish_task(self, task.clone());
        let thread_id = exec::dispatch_run(self, &task, &run).await?;
        Ok(ScheduleRunNowResult {
            started: true,
            thread_id: Some(thread_id),
            run_id: Some(run.run_id),
        })
    }
}

fn validate_bound_thread(
    store: &crate::store::Store,
    project_id: &s1_protocol::ids::ProjectId,
    thread_id: &s1_protocol::ids::ThreadId,
) -> Result<(), RpcError> {
    let thread = store.thread(thread_id)?;
    if thread.project_id != *project_id {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "thread_id"));
    }
    if thread.archived || thread.worktree_removed {
        return Err(RpcError::new(ErrorCode::InvalidParams)
            .with("field", "thread_id")
            .with("reason", "thread_unavailable"));
    }
    Ok(())
}

fn require_non_empty(value: Option<String>, field: &str) -> Result<String, RpcError> {
    let trimmed = value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    trimmed.ok_or_else(|| RpcError::new(ErrorCode::InvalidParams).with("field", field))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_bound_thread_rejects_worktree_removed_and_archived() {
        let store = crate::store::Store::open_in_memory().unwrap();
        let project = store
            .create_project("/tmp/sched", "sched", None, 1)
            .unwrap();
        let thread = store
            .create_thread(
                crate::store::fixtures::new_thread(project.project_id.clone()),
                1,
            )
            .unwrap();
        validate_bound_thread(&store, &project.project_id, &thread.thread_id).unwrap();

        store
            .set_worktree(&thread.thread_id, "/tmp/sched-wt", Some("feat"))
            .unwrap();
        store
            .worktree_removed(&["/tmp/sched-wt".to_owned()])
            .unwrap();

        let err =
            validate_bound_thread(&store, &project.project_id, &thread.thread_id).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams);
        assert_eq!(
            err.params.get("reason").and_then(|v| v.as_str()),
            Some("thread_unavailable")
        );
    }
}
