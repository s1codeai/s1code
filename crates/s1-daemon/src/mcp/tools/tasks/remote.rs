mod follow;
pub(crate) use follow::{resume, wrap_up};

use super::super::{
    CallError, ToolName,
    target::{self, ModelSelection},
};
use super::*;
use crate::remote::peer::mcp;
use crate::store::RemoteChild;
use s1_protocol::ids::ProjectId;
use s1_protocol::model::RemoteParent;
use s1_protocol::remote::token_digest;
use serde_json::{Value, json};

fn required(text: &str) -> ToolError {
    ToolError::new(FailureCode::TargetRequired, text)
}

async fn call(cx: &Context<'_>, env: &str, tool: ToolName, body: Value) -> ToolResult<Value> {
    call_with(cx, env, tool, body, Value::Null).await
}

async fn call_with(
    cx: &Context<'_>,
    env: &str,
    tool: ToolName,
    body: Value,
    meta: Value,
) -> ToolResult<Value> {
    let args = body
        .as_object()
        .cloned()
        .ok_or_else(|| ToolError::invalid("Expected a machine request."))?;
    mcp::forward(cx, tool, env, args, meta)
        .await
        .map_err(|err| match err {
            CallError::Failed(error) => error,
            CallError::InputRequired(_) | CallError::Arguments(_) => {
                ToolError::invalid("The other machine refused the request.")
            }
        })
}

async fn project(
    cx: &Context<'_>,
    env: &str,
    parent: &ThreadSummary,
    target: &Target,
) -> ToolResult<Option<ProjectId>> {
    if target.scratch {
        if target.project_id.is_some() {
            return Err(ToolError::invalid(
                "Choose either target.scratch or target.projectId.",
            ));
        }
        return Ok(None);
    }
    if let Some(id) = &target.project_id {
        return Ok(Some(id.clone()));
    }
    let project = cx.store().project(&parent.project_id)?;
    if project.is_scratch() {
        return Ok(None);
    }
    let identity = cx
        .engine
        .git_at(std::path::Path::new(&project.workspace_root))
        .repository_identity()
        .await;
    let Some(identity) = identity else {
        return Err(required(
            "No repository to match. Choose target.projectId from s1_workspace_list there or target.scratch:true for a machine task.",
        ));
    };
    let key = identity.checkout_key();
    let mut cursor = 0;
    let mut found = None;
    loop {
        let page = call(
            cx,
            env,
            ToolName::WorkspaceList,
            json!({"cursor":cursor,"limit":100}),
        )
        .await?;
        let projects = page["projects"]
            .as_array()
            .ok_or_else(|| ToolError::refused("Invalid project list."))?;
        for project in projects {
            let repo = &project["repositoryIdentity"];
            if repo.get("originKey").unwrap_or(&repo["canonicalKey"]) == key {
                let id = project["id"]
                    .as_str()
                    .ok_or_else(|| ToolError::refused("Invalid project identity."))?;
                if found.replace(ProjectId::from_raw(id)).is_some() {
                    return Err(required(
                        "Multiple remote projects match this repository. Pass target.projectId.",
                    ));
                }
            }
        }
        let Some(next) = page["nextCursor"].as_u64() else {
            break;
        };
        if next <= cursor || projects.is_empty() {
            return Err(ToolError::refused("Remote project list did not advance."));
        }
        cursor = next;
    }
    found.map(Some).ok_or_else(|| {
        required("No matching remote checkout. Add the repository there, choose target.projectId, or use target.scratch:true for a machine task.")
    })
}

async fn provider(
    cx: &Context<'_>,
    env: &str,
    target: &Target,
    inherit: &str,
) -> ToolResult<String> {
    let named = target.provider_instance_id.as_deref();
    let Some(kind) = target.driver_kind.as_deref() else {
        return Ok(named.unwrap_or(inherit).to_owned());
    };
    let caps = call(cx, env, ToolName::OrchestratorCapabilities, json!({})).await?;
    let providers = caps["providers"]
        .as_array()
        .ok_or_else(|| ToolError::refused("Invalid provider list from the linked machine."))?;
    if let Some(id) = named
        && let Some(provider) = providers.iter().find(|p| p["providerInstanceId"] == id)
        && provider["driverKind"] != kind
    {
        return Err(ToolError::invalid(format!(
            "Provider {id} on the linked machine uses a different driver than {kind}."
        )));
    }
    let mut candidates = providers
        .iter()
        .filter(|p| p["driverKind"] == kind && p["canRunChildTask"] == true)
        .filter_map(|p| p["providerInstanceId"].as_str())
        .filter(|id| named.is_none_or(|given| given == *id));
    let first = candidates.next().ok_or_else(|| ToolError::new(
        FailureCode::ProviderUnavailable,
        format!("No matching {kind} agent can run this task on the linked machine. Check orchestrator_capabilities with this environmentId."),
    ))?;
    Ok(candidates
        .find(|id| *id == inherit)
        .unwrap_or(first)
        .to_owned())
}

async fn model(
    cx: &Context<'_>,
    env: &str,
    parent: &ThreadSummary,
    target: &Target,
) -> ToolResult<ModelSelection> {
    let inherited = target::inherited_selection(cx, parent);
    let instance_id = provider(cx, env, target, &inherited.instance_id).await?;
    let model = target
        .model_name()
        .or_else(|| (instance_id == inherited.instance_id).then_some(inherited.model.as_str()))
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            required("Choose target.model from orchestrator_capabilities on the linked machine.")
        })?;
    let options = match &target.options {
        Some(options) => options.0.clone(),
        None if instance_id == inherited.instance_id && model == inherited.model => {
            inherited.options
        }
        None => Vec::new(),
    };
    Ok(ModelSelection {
        instance_id,
        model: model.to_owned(),
        options,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Launched {
    thread_id: ThreadId,
    run_id: TurnId,
    model_selection: ModelSelection,
}

fn required_link(cx: &Context<'_>, env: &str) -> ToolResult<s1_protocol::peer::Summary> {
    let origin = cx
        .engine
        .remote
        .get()
        .ok_or_else(ToolError::linked_environments_off)?;
    let link = origin
        .peers
        .existing(env, cx.engine.clock().now_ms())
        .map_err(mcp::link_error)?;
    if link.access.limit().is_none() {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "A read-only link cannot start a task. Ask the user to change agent access in Settings > Machines. The app's connection can stay as it is.",
        ));
    }
    Ok(link)
}

async fn launch(
    cx: &Context<'_>,
    parent: &ThreadSummary,
    env: &str,
    target: &Target,
    args: &DelegateArgs,
    request: &str,
) -> ToolResult<(Launched, String, Isolation)> {
    let isolation = args.isolation.unwrap_or(Isolation::Shared);
    let strategy = match isolation {
        Isolation::Shared => json!({"type":"root"}),
        Isolation::Worktree => json!({"type":"worktree","startFromOrigin":true}),
        Isolation::Cloud => {
            return Err(ToolError::invalid(
                "Choose a linked machine with target.environmentId or the provider's cloud with isolation \"cloud\".",
            ));
        }
    };
    let project_id = project(cx, env, parent, target).await?;
    if project_id.is_none() && isolation == Isolation::Worktree {
        return Err(required(
            "A remote worktree needs target.projectId for a Git repository.",
        ));
    }
    let selection = model(cx, env, parent, target).await?;
    let title = args
        .title
        .as_deref()
        .and_then(first_line_title)
        .or_else(|| Some(parent.title.clone()).filter(|title| !title.trim().is_empty()))
        .unwrap_or_else(|| subagent_title("", None, &args.task, 1));
    let mut launch = json!({"title":title,"message":task_prompt(&args.task,args.role),"clientRequestId":request,
        "modelSelection":selection});
    if let Some(id) = project_id {
        launch["projectId"] = json!(id);
        launch["workspaceStrategy"] = strategy;
    } else {
        launch["scratch"] = json!(true);
    }
    if let Some(Inheritable::Value(value)) = args.runtime_mode {
        launch["runtimeMode"] = json!(value);
    }
    if let Some(Inheritable::Value(value)) = args.interaction_mode {
        launch["interactionMode"] = json!(value);
    }
    let origin = cx
        .engine
        .remote
        .get()
        .ok_or_else(ToolError::linked_environments_off)?;
    let delegated_by = RemoteParent {
        environment_id: origin.identity.id.to_string(),
        thread_id: parent.thread_id.clone(),
    };
    let meta = json!({mcp::DELEGATED_BY: delegated_by});
    let reply = call_with(cx, env, ToolName::ThreadLaunch, launch, meta).await?;
    let started: Launched = serde_json::from_value(reply).map_err(|_| {
        ToolError::refused("Invalid launch result. Retry with the same clientRequestId.")
    })?;
    Ok((started, title, isolation))
}

pub(super) async fn delegate(
    cx: &Context<'_>,
    args: DelegateArgs,
    target: Target,
    env: &str,
) -> ToolResult<TaskView> {
    let parent = cx.live_caller()?;
    let thread = &parent.thread_id;
    let run = active_run(cx.store(), thread)?
        .ok_or_else(|| ToolError::refused("The calling turn has ended."))?;
    let key = RequestKey::or_random(args.client_request_id.as_ref());
    let request = format!(
        "remote-task:{}",
        token_digest(format!("{}\n{thread}\n{key}", cx.scope.provider_session_id))
    );
    let guard = cx.engine.reserve_request(&request).await;
    if let Some(task) = cx.store().task_for_request(thread, &request)? {
        if task
            .remote_child
            .as_ref()
            .is_none_or(|r| r.environment_id != env)
        {
            return Err(ToolError::invalid(
                "The request id already names a different task.",
            ));
        }
        return Ok(respond(cx.engine, &task)?);
    }
    let link = required_link(cx, env)?;
    let runtime = target::resolve_runtime_mode(parent.child_permission_cap(), args.runtime_mode)?;
    let interaction =
        target::resolve_interaction_mode(parent.interaction_mode, args.interaction_mode)?;
    let (started, title, isolation) = launch(cx, &parent, env, &target, &args, &request).await?;
    let at = now_ms();
    let mode = args.mode.unwrap_or(DelegationMode::Async);
    let task = DelegatedTask {
        task_id: TaskId::new(),
        parent_thread_id: thread.clone(),
        parent_run_id: Some(run.turn_id.clone()),
        child_thread_id: None,
        remote_child: Some(RemoteChild {
            questions: Vec::new(),
            environment_id: env.into(),
            thread_id: started.thread_id,
            run_id: started.run_id,
            label: link.label,
            parent_archived: false,
        }),
        remote_stop: None,
        after: Vec::new(),
        work: None,
        title,
        task: args.task.into_string(),
        role: args.role.map(|r| r.to_string()),
        isolation,
        mode,
        provider_instance_id: started.model_selection.instance_id,
        model: Some(started.model_selection.model),
        options: started.model_selection.options,
        runtime_mode: runtime.narrow(
            link.access
                .limit()
                .ok_or_else(|| ToolError::refused("The link is read-only."))?,
        ),
        interaction_mode: interaction,
        status: DelegationStatus::Starting,
        completion_wake: mode.completion_wake(),
        completion_delivery: None,
        summary: None,
        client_request_id: Some(request),
        created_at: at,
        updated_at: at,
        completed_at: None,
    };
    let (_, reservation) = cx.engine.reserve_thread(thread).await?;
    cx.store().insert_task(&task)?;
    if cx
        .store()
        .open_turn(thread)?
        .is_none_or(|open| open.id != run.turn_id || open.stop_requested)
    {
        cx.store()
            .request_remote_stop(&task.task_id, DelegationStatus::Interrupted, at)?;
    }
    drop(reservation);
    drop(guard);
    cx.engine.publish_background(thread);
    follow::start(cx.engine, task.task_id.clone());
    match mode {
        DelegationMode::Async => Ok(respond(cx.engine, &task)?),
        DelegationMode::Wait => {
            await_settled(cx.engine, &task.task_id, wait_budget(args.timeout_ms)).await
        }
    }
}

pub(crate) async fn follow_up(
    cx: &Context<'_>,
    env: &str,
    message: &str,
    sent: &mut Value,
) -> ToolResult<()> {
    if !matches!(sent["delivery"].as_str(), Some("started" | "queued")) {
        return Ok(());
    }
    let parent = &cx.scope.thread_id;
    let (Some(thread), Some(message_id), Some(run)) = (
        sent["threadId"].as_str(),
        sent["messageId"].as_str(),
        sent["runId"].as_str(),
    ) else {
        return Err(ToolError::refused("The remote send did not return a run."));
    };
    let key = format!(
        "remote-send:{}",
        token_digest(format!("{parent}\n{env}\n{thread}\n{message_id}"))
    );
    let _guard = cx.engine.reserve_request(&key).await;
    if let Some(task) = cx.store().task_for_request(parent, &key)? {
        sent["taskId"] = json!(task.task_id);
        return Ok(());
    }
    let Some(previous) = cx.store().finished_remote_task(parent, env, thread)? else {
        return Ok(());
    };
    let Some(mut remote) = previous.remote_child.clone() else {
        return Ok(());
    };
    let Some(owner) = cx.store().latest_run(parent, false)? else {
        return Ok(());
    };
    if previous.model.is_none() {
        return Ok(());
    }
    remote.run_id = TurnId::from_raw(run);
    remote.questions.clear();
    remote.parent_archived = false;
    let at = now_ms();
    let track = DelegatedTask {
        task_id: TaskId::new(),
        parent_run_id: Some(owner.turn_id),
        remote_child: Some(remote),
        remote_stop: None,
        after: Vec::new(),
        work: None,
        task: message.into(),
        status: DelegationStatus::Starting,
        mode: DelegationMode::Async,
        completion_wake: CompletionWake::Always,
        completion_delivery: None,
        summary: None,
        client_request_id: Some(key),
        created_at: at,
        updated_at: at,
        completed_at: None,
        ..previous
    };
    cx.store().insert_task(&track)?;
    cx.engine.publish_background(parent);
    sent["taskId"] = json!(track.task_id);
    follow::start(cx.engine, track.task_id);
    Ok(())
}
