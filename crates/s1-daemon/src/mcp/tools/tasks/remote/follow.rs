use super::*;
use crate::mcp::tools::status::Status;
use s1_protocol::peer::Failure;
use std::collections::HashSet;
use std::sync::Arc;

pub(crate) fn resume(engine: &Arc<Engine>) {
    match engine.store().open_remote_tasks() {
        Ok(tasks) => {
            for id in tasks {
                start(engine, id);
            }
        }
        Err(error) => tracing::error!(%error,"cannot resume linked tasks"),
    }
}

pub(super) fn start(engine: &Arc<Engine>, task: TaskId) {
    let engine = engine.clone();
    tokio::spawn(async move {
        let mut closing = engine.closing();
        if *closing.borrow() {
            return;
        }
        let run = async {
            let _guard = engine.reserve_request(&format!("follow:{task}")).await;
            if let Err(error) = follow(&engine, &task).await {
                tracing::error!(%task,%error,"linked task follow failed");
            }
        };
        tokio::select! {_ = closing.changed()=>(),()=run=>()}
    });
}

pub(crate) async fn wrap_up(engine: &Engine) -> StoreResult<()> {
    let Some(origin) = engine.remote.get() else {
        return Ok(());
    };
    let mut away = HashSet::new();
    for task in engine.store().archived_remote_work()? {
        let Some(remote) = &task.remote_child else {
            continue;
        };
        if away.contains(&remote.environment_id) {
            continue;
        }
        let told = origin
            .peers
            .call(
                engine,
                &remote.environment_id,
                ToolName::ThreadOrganize.as_str(),
                json!({"threadId":remote.thread_id,"action":"mark_done"}),
                &limits(&task),
                Value::Null,
            )
            .await;
        if matches!(told, Err(Failure::Unreachable | Failure::Storage)) {
            away.insert(remote.environment_id.clone());
        } else {
            engine.store().wrapped_up(remote)?;
        }
    }
    Ok(())
}

fn limits(task: &DelegatedTask) -> String {
    format!("{}/{}", task.runtime_mode, task.interaction_mode)
}

enum Follow {
    Retry,
    Active(DelegationStatus, Vec<RequestId>),
    Complete(DelegationStatus, Option<String>),
}

async fn observe(engine: &Engine, task: &DelegatedTask, remote: &RemoteChild) -> Follow {
    let Some(origin) = engine.remote.get() else {
        return Follow::Retry;
    };
    let limits = limits(task);
    let rpc = |tool: ToolName, args| {
        origin.peers.call(
            engine,
            &remote.environment_id,
            tool.as_str(),
            args,
            &limits,
            json!({"knownQuestions":remote.questions}),
        )
    };
    let mut input = json!({"threadId":remote.thread_id,"runId":remote.run_id});
    if task.remote_stop.is_some() {
        let response = rpc(ToolName::ThreadInterrupt, input.clone()).await;
        match response {
            Err(Failure::Unreachable | Failure::Storage) => return Follow::Retry,
            Err(error) => {
                return Follow::Complete(
                    DelegationStatus::Failed,
                    Some(format!(
                        "The linked machine could not confirm cancellation ({error})."
                    )),
                );
            }
            Ok(value) if value["isError"] == true => {
                return Follow::Complete(
                    DelegationStatus::Failed,
                    Some(mcp::forward_error(&value).message),
                );
            }
            Ok(_) => (),
        }
    }
    input["timeoutMs"] = json!(25_000);
    input["untilDelegatedWorkSettled"] = json!(true);
    let reply = match rpc(ToolName::ThreadWait, input).await {
        Err(Failure::Unreachable | Failure::Storage) => return Follow::Retry,
        Err(error) => {
            return Follow::Complete(
                DelegationStatus::Failed,
                Some(format!(
                    "Unable to follow the linked thread ({error}). It may still be running."
                )),
            );
        }
        Ok(value) if value["isError"] == true => {
            let error = mcp::forward_error(&value);
            return Follow::Complete(DelegationStatus::Failed, Some(error.message));
        }
        Ok(value) => value,
    };
    let result = &reply["structuredContent"];
    if result["threadId"] != remote.thread_id.as_str() || result["runId"] != remote.run_id.as_str()
    {
        return Follow::Complete(
            DelegationStatus::Failed,
            Some("The linked machine returned a different run.".into()),
        );
    }
    if let Some(questions) = result.get("pendingQuestionRequestIds")
        && let Ok(questions) = serde_json::from_value::<Vec<RequestId>>(questions.clone())
        && !questions.is_empty()
        && task.remote_stop.is_none()
    {
        return Follow::Active(DelegationStatus::Waiting, questions);
    }
    if result["timedOut"] == true {
        return Follow::Active(DelegationStatus::Running, Vec::new());
    }
    let status = result["resultRun"]["status"]
        .as_str()
        .or_else(|| result["status"].as_str())
        .and_then(Status::parse);
    let terminal = match status {
        Some(Status::Starting | Status::Preparing | Status::Running | Status::Queued) => {
            return Follow::Active(DelegationStatus::Running, Vec::new());
        }
        Some(Status::Waiting) => return Follow::Active(DelegationStatus::Waiting, Vec::new()),
        Some(Status::Completed) => DelegationStatus::Completed,
        Some(Status::Cancelled) => DelegationStatus::Cancelled,
        Some(Status::Interrupted | Status::RolledBack) => DelegationStatus::Interrupted,
        Some(Status::Failed) => DelegationStatus::Failed,
        None | Some(Status::Idle) => {
            return Follow::Complete(
                DelegationStatus::Failed,
                Some("The remote run no longer has a known state.".into()),
            );
        }
    };
    let summary = reply["_meta"]["summary"]
        .as_str()
        .map(|s| s.chars().take(120_000).collect());
    Follow::Complete(task.remote_stop.unwrap_or(terminal), summary)
}

async fn follow(engine: &Engine, id: &TaskId) -> StoreResult<()> {
    let Some(origin) = engine.remote.get() else {
        return Ok(());
    };
    let mut changes = origin.peers.changes.subscribe();
    let mut delay = 1;
    loop {
        changes.borrow_and_update();
        let Some(task) = engine.store().task(id)? else {
            return Ok(());
        };
        let Some(remote) = &task.remote_child else {
            return Ok(());
        };
        if task.status.is_terminal() {
            return Ok(());
        }
        let observation = tokio::select! {
            _=changes.changed()=>continue,
            result=observe(engine,&task,remote)=>result,
        };
        let pause = match observation {
            Follow::Retry => {
                let pause = delay;
                delay = (2 * delay).min(30);
                pause
            }
            Follow::Active(status, questions) => {
                delay = 1;
                if task.status != status || remote.questions != questions {
                    let changed = RemoteChild {
                        questions,
                        ..remote.clone()
                    };
                    if engine
                        .store()
                        .remote_progress(&task, &changed, status, None, now_ms())?
                    {
                        wake::sync_remote_questions(engine, &task, &changed)?;
                        wake::publish_result(engine, &task)?;
                        engine.notices().status_changed();
                    }
                }
                0
            }
            Follow::Complete(status, summary) => {
                let settled = RemoteChild {
                    questions: Vec::new(),
                    ..remote.clone()
                };
                if !engine.store().remote_progress(
                    &task,
                    &settled,
                    status,
                    summary.as_deref(),
                    now_ms(),
                )? {
                    continue;
                }
                wake::sync_remote_questions(engine, &task, &settled)?;
                wake::publish_result(engine, &task)?;
                engine.notices().status_changed();
                engine.notices().slots_changed(&task.parent_thread_id);
                return Ok(());
            }
        };
        if pause > 0 {
            tokio::select! {
                _=changes.changed()=>(),
                ()=tokio::time::sleep(Duration::from_secs(pause))=>(),
            }
        }
    }
}

impl Engine {
    pub(crate) fn refresh_remote_item(&self, parent: &ThreadId, id: &TaskId) -> StoreResult<()> {
        if let Some((seq, event)) = self.store().remote_task_item(parent, id)? {
            self.hub().publish_thread(parent, seq, &event);
        }
        Ok(())
    }
}
