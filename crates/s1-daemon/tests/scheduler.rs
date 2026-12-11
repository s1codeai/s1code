mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use s1_client_core::net::DaemonClient;
use s1_daemon::clock::{Clock, ManualClock};
use s1_daemon::engine::Engine;
use s1_daemon::rpc::server::handle_connection;
use s1_daemon::scheduler::{recover, tick_once};
use s1_daemon::store::Store;
use s1_protocol::ErrorCode;
use s1_protocol::ProjectSummary;
use s1_protocol::event::{EnvEvent, TurnTrigger};
use s1_protocol::ids::{ScheduledTaskId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::ThreadStatus;
use s1_protocol::ops::{
    Empty, EnvSubscribe, ProjectCreate, ProjectCreateParams, ProjectRef, ProjectRemove,
    ScheduleDelete, ScheduleList, ScheduleRunNow, ScheduleUpsert, SettingsUpdate, ThreadCreate,
    ThreadCreateParams, ThreadDelete, ThreadRef, ThreadSubscribe, ThreadSubscribeParams,
    ThreadSubscription, ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::rpc::EventFrame;
use s1_protocol::schedule::{
    ScheduleDeleteParams, ScheduleListParams, ScheduleRunNowParams, ScheduleUpsertParams,
    ScheduledRunStatus, TaskSchedule,
};
use s1_protocol::settings::{ChatDefaults, SettingsUpdateParams};
use s1_transport::Connection;
use tokio::sync::mpsc;

struct Harness {
    store: Arc<Store>,
    engine: Arc<Engine>,
    clock: ManualClock,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    project: ProjectSummary,
    _dir: tempfile::TempDir,
}

async fn harness(start_ms: i64, pace: Duration) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("s1code.db");
    let store = Arc::new(Store::open(&db).unwrap());
    let (clock, manual) = Clock::manual(start_ms);
    let engine = Engine::with_clock(store.clone(), common::fake_launcher(pace), "test", clock);
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(handle_connection(
        engine.clone(),
        Connection::new(server_io),
    ));
    let (client, events) = DaemonClient::over(Connection::new(client_io));
    client.hello("scheduler-test").await.unwrap();
    client.request::<EnvSubscribe>(&Empty {}).await.unwrap();
    let workspace = dir.path().join("repo");
    std::fs::create_dir_all(&workspace).unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: workspace.display().to_string(),
            name: Some("repo".into()),
            default_agent_id: Some("fake".into()),
        })
        .await
        .unwrap();
    client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            defaults: Some(ChatDefaults {
                permission_mode: Some(PermissionMode::FullAccess),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    Harness {
        store,
        engine,
        clock: manual,
        client,
        events,
        project,
        _dir: dir,
    }
}

fn ts(iso: &str) -> i64 {
    iso.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

async fn wait_for_env(
    events: &mut mpsc::UnboundedReceiver<EventFrame>,
    pick: impl Fn(&EnvEvent) -> bool,
) -> EnvEvent {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let frame = events.recv().await.expect("event stream closed");
            if let Some(event) = frame.env_event()
                && pick(&event)
            {
                return event;
            }
        }
    })
    .await
    .expect("timed out waiting for env event")
}

async fn wait_for_task_status(
    h: &mut Harness,
    task_id: &ScheduledTaskId,
    expected: ScheduledRunStatus,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(task) = h.store.scheduled_task(task_id)
                && task.last_status == Some(expected)
            {
                return;
            }
            let frame = h.events.recv().await.expect("event stream closed");
            if !expected.is_terminal()
                && let Some(EnvEvent::ScheduledTaskUpserted { task }) = frame.env_event()
                && &task.task_id == task_id
                && task.last_status == Some(expected)
            {
                return;
            }
        }
    })
    .await
    .expect("timed out waiting for scheduled task status");
}

async fn wait_for_runs_settled(
    h: &mut Harness,
    task_id: &ScheduledTaskId,
    expected_count: usize,
    expected_status: ScheduledRunStatus,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(runs) = h.store.scheduled_runs(Some(task_id), expected_count + 5)
                && runs.len() >= expected_count
                && runs[0].status == expected_status
                && h.store
                    .scheduled_task(task_id)
                    .is_ok_and(|task| task.last_status == Some(expected_status))
            {
                return;
            }
            h.events.recv().await.expect("event stream closed");
        }
    })
    .await
    .expect("timed out waiting for scheduled runs to settle");
}

async fn wait_for_thread_idle(h: &Harness, thread_id: &ThreadId) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut rx = h.engine.hub().subscribe_thread(thread_id);
    loop {
        if let Ok(thread) = h.store.thread(thread_id)
            && !thread.status.is_busy()
            && h.store.queue_len(thread_id).unwrap_or(0) == 0
            && !h.store.runs(thread_id).unwrap_or_default().is_empty()
            && h.store
                .runs(thread_id)
                .unwrap_or_default()
                .last()
                .is_some_and(|r| !r.is_active())
        {
            return;
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for thread idle");
        let _ = tokio::time::timeout(Duration::from_millis(50), rx.recv()).await;
    }
}

#[tokio::test]
async fn rpc_round_trip_and_client_request_idempotency() {
    let mut h = harness(1_000_000, Duration::ZERO).await;
    let thread = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Bound".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .await
        .unwrap();

    let params = ScheduleUpsertParams {
        task_id: None,
        project_id: Some(h.project.project_id.clone()),
        thread_id: Some(Some(thread.thread_id.clone())),
        title: Some("Hourly check".into()),
        prompt: Some("Say hello".into()),
        schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
        timezone: Some("UTC".into()),
        enabled: Some(true),
        fresh_session: Some(false),
        client_request_id: Some("req-1".into()),
    };
    let created = h.client.request::<ScheduleUpsert>(&params).await.unwrap();
    assert_eq!(created.next_run_at, Some(1_060_000));
    assert_eq!(created.thread_id.as_ref(), Some(&thread.thread_id));
    wait_for_env(&mut h.events, |e| {
        matches!(e, EnvEvent::ScheduledTaskUpserted { task } if task.task_id == created.task_id)
    })
    .await;

    let duplicate = h.client.request::<ScheduleUpsert>(&params).await.unwrap();
    assert_eq!(duplicate.task_id, created.task_id);

    let updated = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            task_id: Some(created.task_id.clone()),
            title: Some("Updated check".into()),
            thread_id: Some(None),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(updated.title, "Updated check");
    assert_eq!(updated.thread_id, None);
    assert_eq!(updated.next_run_at, Some(1_060_000));

    let run_now = h
        .client
        .request::<ScheduleRunNow>(&ScheduleRunNowParams {
            task_id: created.task_id.clone(),
        })
        .await
        .unwrap();
    assert!(run_now.started);
    let run_thread = run_now.thread_id.clone().unwrap();
    wait_for_task_status(&mut h, &created.task_id, ScheduledRunStatus::Succeeded).await;

    let listed = h
        .client
        .request::<ScheduleList>(&ScheduleListParams {
            task_id: Some(created.task_id.clone()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(listed.tasks.len(), 1);
    assert_eq!(listed.runs.len(), 1);
    assert_eq!(listed.runs[0].status, ScheduledRunStatus::Succeeded);

    let ThreadSubscription::Snapshot { turns, .. } = h
        .client
        .request::<ThreadSubscribe>(&ThreadSubscribeParams {
            thread_id: run_thread,
            after_seq: None,
        })
        .await
        .unwrap()
    else {
        panic!("expected snapshot");
    };
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].trigger, TurnTrigger::Scheduled);

    h.client
        .request::<ScheduleDelete>(&ScheduleDeleteParams {
            task_id: created.task_id.clone(),
        })
        .await
        .unwrap();
    wait_for_env(
        &mut h.events,
        |e| matches!(e, EnvEvent::ScheduledTaskDeleted { task_id } if *task_id == created.task_id),
    )
    .await;
    let after_delete = h
        .client
        .request::<ScheduleList>(&ScheduleListParams {
            project_id: Some(h.project.project_id.clone()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(after_delete.tasks.is_empty());
}

#[tokio::test]
async fn startup_catchup_handles_once_interval_and_fixed_time_grace() {
    let base = ts("2026-04-01T08:00:00Z");
    let mut h = harness(base, Duration::ZERO).await;

    let once_task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Once".into()),
            prompt: Some("Once prompt".into()),
            schedule: Some(TaskSchedule::Once {
                run_at: base + 60_000,
            }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let interval_task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Interval".into()),
            prompt: Some("Interval prompt".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let within_grace_task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Fixed 09:00".into()),
            prompt: Some("Grace ok".into()),
            schedule: Some(TaskSchedule::FixedTime {
                time_of_day: "09:00".into(),
                weekdays: vec![],
            }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let past_grace_task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Fixed 08:50".into()),
            prompt: Some("Too late".into()),
            schedule: Some(TaskSchedule::FixedTime {
                time_of_day: "08:50".into(),
                weekdays: vec![],
            }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    h.clock.set(ts("2026-04-01T09:09:00Z"));
    recover(&h.engine).await.unwrap();

    wait_for_task_status(&mut h, &once_task.task_id, ScheduledRunStatus::Succeeded).await;
    wait_for_task_status(
        &mut h,
        &interval_task.task_id,
        ScheduledRunStatus::Succeeded,
    )
    .await;
    wait_for_task_status(
        &mut h,
        &within_grace_task.task_id,
        ScheduledRunStatus::Succeeded,
    )
    .await;
    wait_for_task_status(&mut h, &past_grace_task.task_id, ScheduledRunStatus::Missed).await;

    let once_after = h.store.scheduled_task(&once_task.task_id).unwrap();
    assert!(!once_after.enabled);
    assert_eq!(once_after.next_run_at, None);
    assert_eq!(
        h.store
            .scheduled_runs(Some(&once_task.task_id), 10)
            .unwrap()
            .len(),
        1
    );

    let interval_after = h.store.scheduled_task(&interval_task.task_id).unwrap();
    assert!(interval_after.next_run_at.unwrap() > ts("2026-04-01T09:09:00Z"));
    assert_eq!(
        h.store
            .scheduled_runs(Some(&interval_task.task_id), 10)
            .unwrap()
            .len(),
        1
    );

    let grace_after = h.store.scheduled_task(&within_grace_task.task_id).unwrap();
    assert_eq!(grace_after.next_run_at, Some(ts("2026-04-02T09:00:00Z")));

    let missed_runs = h
        .store
        .scheduled_runs(Some(&past_grace_task.task_id), 10)
        .unwrap();
    assert_eq!(missed_runs.len(), 1);
    assert_eq!(missed_runs[0].status, ScheduledRunStatus::Missed);
    assert_eq!(missed_runs[0].thread_id, None);
    let missed_after = h.store.scheduled_task(&past_grace_task.task_id).unwrap();
    assert_eq!(missed_after.next_run_at, Some(ts("2026-04-02T08:50:00Z")));
}

#[tokio::test]
async fn clock_rollback_neither_skips_nor_double_fires() {
    let start = ts("2026-05-01T08:55:00Z");
    let mut h = harness(start, Duration::ZERO).await;

    let interval = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Interval".into()),
            prompt: Some("Tick".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let fixed = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Fixed 09:00".into()),
            prompt: Some("Daily".into()),
            schedule: Some(TaskSchedule::FixedTime {
                time_of_day: "09:00".into(),
                weekdays: vec![],
            }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    h.clock.set(ts("2026-05-01T09:00:05Z"));
    tick_once(&h.engine).await.unwrap();
    wait_for_task_status(&mut h, &interval.task_id, ScheduledRunStatus::Succeeded).await;
    wait_for_task_status(&mut h, &fixed.task_id, ScheduledRunStatus::Succeeded).await;

    let interval_next = h
        .store
        .scheduled_task(&interval.task_id)
        .unwrap()
        .next_run_at
        .unwrap();
    assert!(interval_next > ts("2026-05-01T09:00:05Z"));

    h.clock.set(ts("2026-05-01T08:59:50Z"));
    tick_once(&h.engine).await.unwrap();

    let fixed_after_rollback = h.store.scheduled_task(&fixed.task_id).unwrap();
    assert_eq!(
        fixed_after_rollback.next_run_at,
        Some(ts("2026-05-02T09:00:00Z"))
    );

    let interval_after_rollback = h.store.scheduled_task(&interval.task_id).unwrap();
    let expected_interval_next =
        ts("2026-05-01T08:59:50Z") + (interval_next - ts("2026-05-01T09:00:05Z"));
    assert_eq!(
        interval_after_rollback.next_run_at,
        Some(expected_interval_next)
    );

    h.clock.set(ts("2026-05-01T09:00:02Z"));
    tick_once(&h.engine).await.unwrap();
    assert_eq!(
        h.store
            .scheduled_runs(Some(&fixed.task_id), 10)
            .unwrap()
            .len(),
        1
    );

    h.clock.set(expected_interval_next);
    tick_once(&h.engine).await.unwrap();
    let interval_runs = h.store.scheduled_runs(Some(&interval.task_id), 10).unwrap();
    assert_eq!(interval_runs.len(), 2);
}

#[tokio::test]
async fn restart_resumes_pending_run_without_duplicate_message() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("s1code.db");
    let workspace = dir.path().join("repo");
    std::fs::create_dir_all(&workspace).unwrap();

    let (task_id, thread_id, run_id) = {
        let store = Arc::new(Store::open(&db).unwrap());
        let (clock, _manual) = Clock::manual(100_000);
        let engine = Engine::with_clock(
            store.clone(),
            common::fake_launcher(Duration::ZERO),
            "test",
            clock,
        );
        let project = store
            .create_project(
                &workspace.display().to_string(),
                "repo",
                Some("fake"),
                100_000,
            )
            .unwrap();
        let thread = store
            .create_thread(
                s1_daemon::store::NewThread {
                    permission_mode: PermissionMode::FullAccess,
                    ..s1_daemon::store::NewThread {
                        project_id: project.project_id.clone(),
                        parent_thread_id: None,
                        title: "Existing".into(),
                        agent_id: "fake".into(),
                        model_id: None,
                        effort: None,
                        service_tier: None,
                        permission_mode: PermissionMode::FullAccess,
                        interaction_mode: Default::default(),
                        created_by: Default::default(),
                        creation_source: Default::default(),
                    }
                },
                100_000,
            )
            .unwrap();
        let task = engine
            .handle(
                &s1_protocol::Request::new::<ScheduleUpsert>(
                    "1",
                    &ScheduleUpsertParams {
                        project_id: Some(project.project_id),
                        thread_id: Some(Some(thread.thread_id.clone())),
                        title: Some("Restart task".into()),
                        prompt: Some("Continue cleanly".into()),
                        schedule: Some(TaskSchedule::Once { run_at: 100_000 }),
                        timezone: Some("UTC".into()),
                        ..Default::default()
                    },
                )
                .unwrap(),
            )
            .await
            .unwrap();
        let task: s1_protocol::schedule::ScheduledTaskSummary =
            serde_json::from_value(task).unwrap();
        let (_, run) = store
            .claim_due_run(&task.task_id, 100_000, None, true, 100_000)
            .unwrap()
            .unwrap();
        let client_msg_id = s1_daemon::scheduler::exec::run_client_msg_id(&run.run_id);
        store
            .enqueue_message(
                &thread.thread_id,
                &client_msg_id,
                "Continue cleanly",
                100_000,
            )
            .unwrap();
        (task.task_id, thread.thread_id, run.run_id)
    };

    let store = Arc::new(Store::open(&db).unwrap());
    let (clock, _manual) = Clock::manual(105_000);
    let engine = Engine::with_clock(
        store.clone(),
        common::fake_launcher(Duration::ZERO),
        "test",
        clock,
    );
    let mut env_rx = engine.hub().subscribe_env();
    engine.recover().unwrap();
    recover(&engine).await.unwrap();

    if store.scheduled_task(&task_id).unwrap().last_status != Some(ScheduledRunStatus::Succeeded) {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(frame) = env_rx.recv().await
                    && let Some(EnvEvent::ScheduledTaskUpserted { task }) = frame.env_event()
                    && task.task_id == task_id
                    && task.last_status == Some(ScheduledRunStatus::Succeeded)
                {
                    break;
                }
            }
        })
        .await
        .expect("timed out waiting for recovered run completion");
    }

    let runs = store.scheduled_runs(Some(&task_id), 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, ScheduledRunStatus::Succeeded);
    assert_eq!(runs[0].run_id, run_id);

    let timeline = store.timeline(&thread_id).unwrap();
    let user_msgs: Vec<_> = timeline
        .iter()
        .filter(|item| matches!(item.body, ItemBody::UserMsg { .. }))
        .collect();
    assert_eq!(user_msgs.len(), 1);
    assert_eq!(store.runs(&thread_id).unwrap().len(), 1);
    drop((_manual, dir));
}

#[tokio::test]
async fn delete_while_running_stops_future_schedules_and_completes_cleanly() {
    let mut h = harness(100_000, Duration::from_millis(80)).await;
    let task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Slow task".into()),
            prompt: Some("Take your time".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    h.clock.advance(Duration::from_secs(60));
    tick_once(&h.engine).await.unwrap();
    wait_for_task_status(&mut h, &task.task_id, ScheduledRunStatus::Running).await;
    let active_thread = h
        .store
        .scheduled_task(&task.task_id)
        .unwrap()
        .last_thread_id
        .unwrap();

    h.client
        .request::<ScheduleDelete>(&ScheduleDeleteParams {
            task_id: task.task_id.clone(),
        })
        .await
        .unwrap();
    wait_for_env(
        &mut h.events,
        |e| matches!(e, EnvEvent::ScheduledTaskDeleted { task_id } if *task_id == task.task_id),
    )
    .await;

    wait_for_thread_idle(&h, &active_thread).await;
    let thread = h.store.thread(&active_thread).unwrap();
    assert_eq!(thread.status, ThreadStatus::Completed);

    h.clock.advance(Duration::from_secs(120));
    tick_once(&h.engine).await.unwrap();
    assert!(
        h.store
            .scheduled_tasks(None, None, Some(&task.task_id))
            .unwrap()
            .is_empty()
    );
    assert_eq!(h.store.runs(&active_thread).unwrap().len(), 1);
}

#[tokio::test]
async fn fresh_session_reuses_created_thread_with_context_reset() {
    let mut h = harness(100_000, Duration::ZERO).await;
    let shared_fresh = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Fresh shared".into()),
            prompt: Some("Check status".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            fresh_session: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();

    h.clock.advance(Duration::from_secs(60));
    tick_once(&h.engine).await.unwrap();
    wait_for_runs_settled(
        &mut h,
        &shared_fresh.task_id,
        1,
        ScheduledRunStatus::Succeeded,
    )
    .await;
    let first_thread = h
        .store
        .scheduled_task(&shared_fresh.task_id)
        .unwrap()
        .thread_id
        .clone()
        .unwrap();

    h.clock.advance(Duration::from_secs(60));
    tick_once(&h.engine).await.unwrap();
    wait_for_runs_settled(
        &mut h,
        &shared_fresh.task_id,
        2,
        ScheduledRunStatus::Succeeded,
    )
    .await;

    let after_second = h.store.scheduled_task(&shared_fresh.task_id).unwrap();
    assert_eq!(after_second.thread_id.as_ref(), Some(&first_thread));
    assert_eq!(after_second.last_thread_id.as_ref(), Some(&first_thread));
    let runs = h.store.runs(&first_thread).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|run| run.fresh_context));
    let resets = h
        .store
        .timeline(&first_thread)
        .unwrap()
        .into_iter()
        .filter(|item| matches!(item.body, ItemBody::ContextReset { .. }))
        .count();
    assert_eq!(resets, 2);

    let separate_threads = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Per-run thread".into()),
            prompt: Some("Isolated".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            fresh_session: Some(false),
            ..Default::default()
        })
        .await
        .unwrap();
    let r1 = h
        .client
        .request::<ScheduleRunNow>(&ScheduleRunNowParams {
            task_id: separate_threads.task_id.clone(),
        })
        .await
        .unwrap();
    wait_for_runs_settled(
        &mut h,
        &separate_threads.task_id,
        1,
        ScheduledRunStatus::Succeeded,
    )
    .await;
    let r2 = h
        .client
        .request::<ScheduleRunNow>(&ScheduleRunNowParams {
            task_id: separate_threads.task_id.clone(),
        })
        .await
        .unwrap();
    wait_for_runs_settled(
        &mut h,
        &separate_threads.task_id,
        2,
        ScheduledRunStatus::Succeeded,
    )
    .await;
    assert_ne!(r1.thread_id, r2.thread_id);
    assert_eq!(
        h.store
            .scheduled_task(&separate_threads.task_id)
            .unwrap()
            .thread_id,
        None
    );
}

#[tokio::test]
async fn internal_job_seam_runs_on_schedule_and_respects_rollback() {
    let h = harness(100_000, Duration::ZERO).await;
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = hits.clone();
    h.engine
        .scheduler()
        .register_internal_job(
            "m14.patrol.test",
            TaskSchedule::Interval { every_ms: 60_000 },
            Some("UTC".into()),
            h.clock.now_ms(),
            Arc::new(move |_engine| {
                let hits = hits_clone.clone();
                Box::pin(async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                })
            }),
        )
        .unwrap();

    tick_once(&h.engine).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    h.clock.advance(Duration::from_secs(60));
    tick_once(&h.engine).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    h.clock.advance(Duration::from_secs(10));
    tick_once(&h.engine).await.unwrap();
    h.clock.set(130_000);
    tick_once(&h.engine).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    h.clock.advance(Duration::from_secs(50));
    tick_once(&h.engine).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn validation_rejects_short_interval_bad_fixed_time_and_unknown_timezone() {
    let h = harness(100_000, Duration::ZERO).await;

    let short = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Too fast".into()),
            prompt: Some("Ping".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 59_999 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await;
    assert!(short.is_err());

    let bad_time = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Bad time".into()),
            prompt: Some("Ping".into()),
            schedule: Some(TaskSchedule::FixedTime {
                time_of_day: "25:00".into(),
                weekdays: vec![],
            }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await;
    assert!(bad_time.is_err());

    let bad_tz = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Bad tz".into()),
            prompt: Some("Ping".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("Mars/Phobos".into()),
            ..Default::default()
        })
        .await;
    assert!(bad_tz.is_err());
}

#[tokio::test]
async fn restart_syncs_finished_turn_and_cascades_thread_and_project_removals() {
    let mut h = harness(100_000, Duration::ZERO).await;
    let thread = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Bound".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .await
        .unwrap();
    let task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            thread_id: Some(Some(thread.thread_id.clone())),
            title: Some("Sync check".into()),
            prompt: Some("Ping".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let (_, run) = h
        .store
        .claim_due_run(&task.task_id, 160_000, Some(220_000), false, 160_000)
        .unwrap()
        .unwrap();
    let turn_id = s1_protocol::ids::TurnId::new();
    h.store
        .start_turn(&thread.thread_id, &turn_id, TurnTrigger::Scheduled, 160_000)
        .unwrap();
    h.store
        .update_run_dispatched(
            &run.run_id,
            &task.task_id,
            &thread.thread_id,
            &turn_id,
            false,
            160_000,
        )
        .unwrap();
    h.store
        .end_turn(
            &turn_id,
            s1_protocol::event::StopReason::EndTurn,
            Default::default(),
            161_000,
        )
        .unwrap();

    recover(&h.engine).await.unwrap();
    let synced_run = h.store.scheduled_runs(Some(&task.task_id), 10).unwrap();
    assert_eq!(synced_run.len(), 1);
    assert_eq!(synced_run[0].status, ScheduledRunStatus::Succeeded);
    assert_eq!(
        h.store.scheduled_task(&task.task_id).unwrap().last_status,
        Some(ScheduledRunStatus::Succeeded)
    );

    h.client
        .request::<ThreadDelete>(&ThreadRef {
            thread_id: thread.thread_id.clone(),
        })
        .await
        .unwrap();
    wait_for_env(&mut h.events, |e| {
        matches!(
            e,
            EnvEvent::ScheduledTaskUpserted { task: updated }
                if updated.task_id == task.task_id && updated.thread_id.is_none()
        )
    })
    .await;

    h.client
        .request::<ProjectRemove>(&ProjectRef {
            project_id: h.project.project_id.clone(),
        })
        .await
        .unwrap();
    wait_for_env(
        &mut h.events,
        |e| matches!(e, EnvEvent::ScheduledTaskDeleted { task_id } if *task_id == task.task_id),
    )
    .await;
}

#[tokio::test]
async fn interval_rollback_by_exact_multiple_still_fires_after_remaining_duration() {
    let mut h = harness(100_000, Duration::ZERO).await;
    let task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Exact rollback".into()),
            prompt: Some("Tick".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(task.next_run_at, Some(160_000));

    let job_hits = Arc::new(AtomicUsize::new(0));
    let job_hits_clone = job_hits.clone();
    h.engine
        .scheduler()
        .register_internal_job(
            "exact.rollback.test",
            TaskSchedule::Interval { every_ms: 60_000 },
            Some("UTC".into()),
            h.clock.now_ms(),
            Arc::new(move |_engine| {
                let hits = job_hits_clone.clone();
                Box::pin(async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                })
            }),
        )
        .unwrap();

    h.clock.set(160_000);
    tick_once(&h.engine).await.unwrap();
    wait_for_runs_settled(&mut h, &task.task_id, 1, ScheduledRunStatus::Succeeded).await;
    assert_eq!(job_hits.load(Ordering::SeqCst), 1);

    h.clock.set(170_000);
    tick_once(&h.engine).await.unwrap();
    h.clock.set(110_000);
    tick_once(&h.engine).await.unwrap();

    let after_rollback = h.store.scheduled_task(&task.task_id).unwrap();
    assert_eq!(after_rollback.next_run_at, Some(160_001));

    h.clock.set(160_000);
    tick_once(&h.engine).await.unwrap();
    assert_eq!(
        h.store
            .scheduled_runs(Some(&task.task_id), 10)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(job_hits.load(Ordering::SeqCst), 1);

    h.clock.set(160_001);
    tick_once(&h.engine).await.unwrap();
    let runs = h.store.scheduled_runs(Some(&task.task_id), 10).unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].scheduled_for, 160_001);
    assert_eq!(job_hits.load(Ordering::SeqCst), 2);
    wait_for_runs_settled(&mut h, &task.task_id, 2, ScheduledRunStatus::Succeeded).await;
}

#[tokio::test]
async fn dispatch_syncs_already_finished_turn_without_leaving_run_running() {
    let h = harness(100_000, Duration::ZERO).await;
    let thread = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Race".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .await
        .unwrap();
    let task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            thread_id: Some(Some(thread.thread_id.clone())),
            title: Some("Race task".into()),
            prompt: Some("Ping".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let (claimed_task, run) = h
        .store
        .claim_due_run(&task.task_id, 160_000, Some(220_000), false, 160_000)
        .unwrap()
        .unwrap();
    let client_msg_id = s1_daemon::scheduler::exec::run_client_msg_id(&run.run_id);
    let enqueued = h
        .store
        .enqueue(
            &thread.thread_id,
            &client_msg_id,
            s1_daemon::store::NewMessage {
                own_turn: true,
                trigger: TurnTrigger::Scheduled,
                ..s1_daemon::store::NewMessage::text("Ping")
            },
            160_000,
        )
        .unwrap();
    let s1_daemon::store::Enqueued::New(entry) = enqueued else {
        panic!("expected newly enqueued scheduled message");
    };
    let turn_id = entry.turn_id;
    h.store
        .start_turn(&thread.thread_id, &turn_id, TurnTrigger::Scheduled, 160_005)
        .unwrap();
    h.store
        .end_turn(
            &turn_id,
            s1_protocol::event::StopReason::Failed,
            Default::default(),
            160_010,
        )
        .unwrap();

    s1_daemon::scheduler::exec::dispatch_run(&h.engine, &claimed_task, &run)
        .await
        .unwrap();

    let after = h.store.scheduled_task(&task.task_id).unwrap();
    assert_eq!(after.last_status, Some(ScheduledRunStatus::Failed));
    assert_eq!(after.last_error.as_deref(), Some("turn_failed"));
    let runs = h.store.scheduled_runs(Some(&task.task_id), 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, ScheduledRunStatus::Failed);
    assert_eq!(runs[0].error.as_deref(), Some("turn_failed"));
}

#[tokio::test]
async fn recover_marks_recovered_and_serializes_with_tick_once() {
    let mut h = harness(100_000, Duration::ZERO).await;
    let task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            title: Some("Concurrent recover".into()),
            prompt: Some("Once".into()),
            schedule: Some(TaskSchedule::Once { run_at: 110_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    assert!(!h.engine.scheduler().is_recovered());
    h.clock.set(110_000);
    let (r1, r2) = tokio::join!(recover(&h.engine), tick_once(&h.engine));
    r1.unwrap();
    r2.unwrap();
    assert!(h.engine.scheduler().is_recovered());

    wait_for_task_status(&mut h, &task.task_id, ScheduledRunStatus::Succeeded).await;
    assert_eq!(
        h.store
            .scheduled_runs(Some(&task.task_id), 10)
            .unwrap()
            .len(),
        1
    );

    s1_daemon::scheduler::spawn(&h.engine);
    assert!(h.engine.scheduler().is_recovered());
}

#[tokio::test]
async fn unavailable_bound_threads_are_rejected_and_fail_with_typed_error_code() {
    let h = harness(100_000, Duration::ZERO).await;
    let active = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Active".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .await
        .unwrap();
    let archived = h
        .client
        .request::<ThreadCreate>(&ThreadCreateParams {
            project_id: h.project.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Archived".into()),
            permission_mode: Some(PermissionMode::FullAccess),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .await
        .unwrap();
    h.client
        .request::<ThreadUpdate>(&ThreadUpdateParams {
            archived: Some(true),
            ..ThreadUpdateParams::new(archived.thread_id.clone())
        })
        .await
        .unwrap();

    let create_err = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            thread_id: Some(Some(archived.thread_id.clone())),
            title: Some("Archived bind".into()),
            prompt: Some("Ping".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(create_err.code, ErrorCode::InvalidParams);
    assert_eq!(
        s1_daemon::scheduler::exec::error_code_for_run(&create_err),
        "thread_unavailable"
    );
    assert_eq!(
        s1_daemon::scheduler::exec::error_code_for_run(&s1_protocol::RpcError::new(
            ErrorCode::NotFound
        )),
        "not_found"
    );

    let task = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            project_id: Some(h.project.project_id.clone()),
            thread_id: Some(Some(active.thread_id.clone())),
            title: Some("Will archive".into()),
            prompt: Some("Ping".into()),
            schedule: Some(TaskSchedule::Interval { every_ms: 60_000 }),
            timezone: Some("UTC".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let update_err = h
        .client
        .request::<ScheduleUpsert>(&ScheduleUpsertParams {
            task_id: Some(task.task_id.clone()),
            thread_id: Some(Some(archived.thread_id.clone())),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(update_err.code, ErrorCode::InvalidParams);
    assert_eq!(
        s1_daemon::scheduler::exec::error_code_for_run(&update_err),
        "thread_unavailable"
    );

    h.client
        .request::<ThreadUpdate>(&ThreadUpdateParams {
            archived: Some(true),
            ..ThreadUpdateParams::new(active.thread_id.clone())
        })
        .await
        .unwrap();

    h.clock.advance(Duration::from_secs(60));
    tick_once(&h.engine).await.unwrap();

    let after = h.store.scheduled_task(&task.task_id).unwrap();
    assert_eq!(after.last_status, Some(ScheduledRunStatus::Failed));
    assert_eq!(after.last_error.as_deref(), Some("thread_unavailable"));
    let runs = h.store.scheduled_runs(Some(&task.task_id), 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, ScheduledRunStatus::Failed);
    assert_eq!(runs[0].error.as_deref(), Some("thread_unavailable"));
    assert!(h.store.queued(&active.thread_id).unwrap().is_empty());
}
