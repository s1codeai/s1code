use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::{Actor, CreationSource, RemoteParent};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use serde_json::json;

use super::*;
use crate::mcp::{
    Scope as CallerScope, catalog,
    error::{FailureCode, ToolError, ToolResult},
    tools::{self, CallError, Context, ToolName},
};
use crate::store::{NewThread, REMOTE_PARENT};

fn allowed(tool: ToolName, access: Access) -> bool {
    use ToolName::*;
    matches!(
        tool,
        OrchestratorCapabilities
            | ThreadList
            | ThreadRead
            | ThreadWait
            | ThreadSearch
            | WorkspaceList
            | WorkspaceRead
            | EnvironmentRead
    ) || (access.limit().is_some()
        && matches!(
            tool,
            ThreadLaunch
                | ThreadSend
                | ThreadInterrupt
                | ThreadUpdate
                | ThreadConfigure
                | ThreadOrganize
                | PendingRequest
                | Queue
        ))
        || (access == Access::FullAccess
            && matches!(
                tool,
                EnvironmentPreferencesUpdate | WorkspaceCreate | WorkspaceUpdate | WorkspaceDelete
            ))
}

pub(crate) const DELEGATED_BY: &str = "delegatedBy";

fn failed(code: FailureCode, message: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":message}],"structuredContent":{"error":code}})
}

fn limits(
    headers: &http::HeaderMap,
    access: Access,
) -> Result<(PermissionMode, InteractionMode), AuthError> {
    let (mode, interaction) = headers
        .get(MODE_LIMIT)
        .and_then(|v| v.to_str().ok())
        .and_then(|pair| pair.split_once('/'))
        .ok_or(AuthError::Scope)?;
    let mode = PermissionMode::parse(mode).ok_or(AuthError::Scope)?;
    let interaction = InteractionMode::parse(interaction).ok_or(AuthError::Scope)?;
    Ok((
        mode.narrow(access.limit().unwrap_or(PermissionMode::ApprovalRequired)),
        interaction,
    ))
}

async fn worktree_base(engine: &Engine, args: &mut rmcp::model::JsonObject) -> ToolResult<()> {
    let project = args
        .get("projectId")
        .and_then(Value::as_str)
        .map(ProjectId::from_raw);
    let Some(strategy) = args.get_mut("workspaceStrategy") else {
        return Ok(());
    };
    if strategy["type"] != "worktree" || strategy.get("baseRef").is_some() {
        return Ok(());
    }
    let id = project.ok_or_else(|| ToolError::invalid("A worktree needs projectId."))?;
    let project = engine.store().project(&id)?;
    let branch = engine
        .git_at(std::path::Path::new(&project.workspace_root))
        .default_branch(crate::git::RemoteLookup::AskRemote)
        .await
        .map_err(|_| {
            ToolError::new(
                FailureCode::WorktreeUnavailable,
                "That machine could not read the default branch from the repository's remote. Check its network and Git sign-in there, or use the shared checkout.",
            )
        })?;
    let fetch = branch.remote.is_some();
    let base = branch.remote.map_or_else(
        || branch.name.clone(),
        |remote| format!("{remote}/{}", branch.name),
    );
    strategy["baseRef"] = json!(base);
    strategy["startFromOrigin"] = json!(fetch);
    Ok(())
}

fn wait_details(engine: &Engine, result: &Value) -> Result<Value, AuthError> {
    if result["timedOut"] != false {
        return Ok(Value::Null);
    }
    let Some(run) = result["resultRun"]["runId"]
        .as_str()
        .or_else(|| result["runId"].as_str())
    else {
        return Ok(Value::Null);
    };
    let thread = ThreadId::from_raw(result["threadId"].as_str().ok_or(AuthError::Request)?);
    let run = s1_protocol::ids::TurnId::from_raw(run);
    let result = match engine.store().finished_run(&run)? {
        Some(run) => crate::mcp::wake::run_result(engine.store(), &thread, &run)?,
        None => None,
    };
    let summary = result.map(|text| text.chars().take(120_000).collect::<String>());
    Ok(json!({"summary":summary}))
}

fn caller_context(
    engine: &Engine,
    session: &str,
    permission_mode: PermissionMode,
    interaction_mode: InteractionMode,
) -> (s1_protocol::model::ThreadSummary, CallerScope) {
    let agent_id = engine
        .agents()
        .first()
        .map(|agent| agent.agent_id.clone())
        .unwrap_or_default();
    let scope = CallerScope {
        thread_id: ThreadId::from_raw(format!("peer:{session}")),
        provider_session_id: format!("peer:{session}"),
        agent_id: agent_id.clone(),
        subagent: false,
        role: crate::mcp::Role::Chat,
        capabilities: Default::default(),
    };
    let caller = NewThread {
        project_id: ProjectId::from_raw("peer"),
        parent_thread_id: None,
        title: "Linked machine".to_owned(),
        agent_id,
        model_id: None,
        effort: None,
        service_tier: None,
        permission_mode,
        interaction_mode,
        created_by: Actor::Agent,
        creation_source: CreationSource::Mcp,
    }
    .summary(scope.thread_id.clone(), engine.clock().now_ms());
    (caller, scope)
}

struct Invocation<'a> {
    engine: &'a Arc<Engine>,
    access: Access,
    session: String,
    headers: &'a http::HeaderMap,
}

impl Invocation<'_> {
    async fn call(&self, params: &Value) -> Result<Value, AuthError> {
        let name = params["name"].as_str().ok_or(AuthError::Request)?;
        let Some(tool) = ToolName::from_peer(name).filter(|t| allowed(*t, self.access)) else {
            return Ok(failed(
                FailureCode::CapabilityDenied,
                "This link does not permit that operation.",
            ));
        };
        let (permission_mode, interaction_mode) = limits(self.headers, self.access)?;
        let definition = catalog::definition(tool.as_str()).ok_or(AuthError::Request)?;
        let arguments = params["arguments"]
            .as_object()
            .cloned()
            .ok_or(AuthError::Request)?;
        let mut args =
            catalog::normalize_arguments(definition, arguments).map_err(|_| AuthError::Request)?;
        if args
            .get("environmentId")
            .and_then(Value::as_str)
            .is_some_and(|id| id != crate::mcp::LOCAL_ENVIRONMENT)
        {
            return Err(AuthError::Scope);
        }
        if tool == ToolName::ThreadList && !args.contains_key("projectId") {
            args.insert("allProjects".into(), Value::Bool(true));
        }
        if tool == ToolName::ThreadLaunch
            && !args.get("projectId").is_some_and(Value::is_string)
            && args.get("scratch").and_then(Value::as_bool) != Some(true)
        {
            return Err(AuthError::Request);
        }
        if tool == ToolName::ThreadLaunch
            && let Err(error) = worktree_base(self.engine, &mut args).await
        {
            return Ok(failed(error.code, &error.message));
        }
        let (caller, scope) = caller_context(
            self.engine,
            &self.session,
            permission_mode,
            interaction_mode,
        );
        let mut context = Context::new(self.engine, &scope);
        context.linked = Some((&caller, self.access));
        if tool == ToolName::ThreadWait
            && let Some(known) = params["_meta"].get("knownQuestions")
        {
            context.known_questions =
                Some(serde_json::from_value(known.clone()).map_err(|_| AuthError::Request)?);
        }
        let delegated_by = params["_meta"]
            .get(DELEGATED_BY)
            .filter(|_| tool == ToolName::ThreadLaunch)
            .map(|parent| RemoteParent::deserialize(parent).map_err(|_| AuthError::Request))
            .transpose()?;
        let call = tools::call(&context, tool, args);
        let result = match delegated_by {
            Some(parent) => REMOTE_PARENT.scope(parent, call).await,
            None => call.await,
        };
        let mut body = match result {
            Ok(value) => value,
            Err(CallError::Failed(error)) => {
                return Ok(failed(error.code, &error.message));
            }
            Err(CallError::Arguments(_) | CallError::InputRequired(_)) => {
                return Err(AuthError::Request);
            }
        };
        if let Some(object) = body.as_object_mut() {
            if object.contains_key("environmentId") {
                object.insert(
                    "environmentId".into(),
                    json!(
                        self.engine
                            .remote
                            .get()
                            .ok_or(AuthError::Unavailable)?
                            .identity
                            .id
                            .to_string()
                    ),
                );
            }
            object.remove("currentThreadId");
        }
        let mut output = json!({"isError":false,"content":[],"structuredContent":body});
        if tool == ToolName::ThreadWait {
            output["_meta"] = wait_details(self.engine, &output["structuredContent"])?;
        }
        Ok(output)
    }
}

pub(super) async fn handle(
    engine: &Arc<Engine>,
    headers: &http::HeaderMap,
    body: &[u8],
) -> Result<Reply, AuthError> {
    let origin = engine.remote.get().ok_or(AuthError::Unavailable)?;
    let mut changes = origin.invalidation.subscribe();
    let now = engine.clock().now_ms();
    let (access, session, mut expires) = oauth::authorize(engine, headers)?;
    let request: Value = decode(body, false)?;
    if request["jsonrpc"] != "2.0" {
        return Err(AuthError::Request);
    }
    let id = &request["id"];
    let result = match request["method"].as_str() {
        Some("ping") => json!({}),
        Some("initialize") => {
            json!({"protocolVersion":"2025-11-25","serverInfo":{"name":"s1code","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{}}})
        }
        Some("notifications/initialized") => return Ok(empty(StatusCode::ACCEPTED)),
        Some("tools/list") => {
            json!({"tools":catalog::definitions().iter().filter(|t|ToolName::parse(&t.name).is_some_and(|t|allowed(t,access))).collect::<Vec<_>>()})
        }
        Some("tools/call") => {
            if now + LINK_MS - expires >= 24 * 60 * 60_000 {
                expires = engine.store().renew_peer(&session, now, now + LINK_MS)?;
            }
            let invocation = Invocation {
                engine,
                access,
                session,
                headers,
            };
            let mut running = std::pin::pin!(invocation.call(&request["params"]));
            let deadline =
                tokio::time::sleep(Duration::from_millis(expires.saturating_sub(now) as u64));
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                        biased;
                        change=changes.changed()=>{
                            change.map_err(|_|AuthError::Unavailable)?;
                            oauth::authorize(engine,headers)?;
                        }
                        ()=&mut deadline=>return Err(AuthError::Invalid),
                        result=&mut running=>break match result {
                    Ok(value)=>value,
                    Err(AuthError::Request)=>failed(FailureCode::InvalidRequest,"The peer call has invalid arguments."),
                    Err(AuthError::Scope)=>failed(FailureCode::CapabilityDenied,"This machine link does not permit that operation."),
                    Err(error)=>return Err(error),
                },
                    }
            }
        }
        Some(_) | None => return Err(AuthError::Request),
    };
    let mut response = json(json!({"jsonrpc":"2.0","id":id,"result":result}))?;
    response.headers_mut().insert(
        LINK_EXPIRY,
        header::HeaderValue::from_str(&crate::mcp::time::IsoTime(expires).format())
            .map_err(|_| AuthError::Unavailable)?,
    );
    Ok(response)
}

pub(crate) fn forward_error(result: &Value) -> ToolError {
    let code = match result["structuredContent"]["error"].as_str() {
        Some("capability_denied") => FailureCode::CapabilityDenied,
        Some("runtime_mode_escalation_denied") => FailureCode::RuntimeModeEscalationDenied,
        Some("interaction_mode_escalation_denied") => FailureCode::InteractionModeEscalationDenied,
        Some("thread_not_found") => FailureCode::ThreadNotFound,
        Some("model_unavailable") => FailureCode::ModelUnavailable,
        Some("provider_unavailable") => FailureCode::ProviderUnavailable,
        Some("project_not_found") => FailureCode::ProjectNotFound,
        Some("target_required") => FailureCode::TargetRequired,
        Some("worktree_unavailable") => FailureCode::WorktreeUnavailable,
        Some("invalid_request") => FailureCode::InvalidRequest,
        Some(_) | None => FailureCode::OrchestrationError,
    };
    let detail = result["content"][0]["text"]
        .as_str()
        .unwrap_or("The other machine refused this tool call.");
    ToolError::new(code, detail.chars().take(1024).collect::<String>())
}

pub(crate) fn link_error(error: Failure) -> ToolError {
    let advice = match error {
        Failure::Unreachable => {
            "The machine is still linked but did not answer. It may be asleep or offline. Keep the grant. Check the result before repeating any action."
        }
        Failure::WrongEnvironment => {
            "A different machine answered or the environmentId is invalid. Verify the target with s1_environment_links before continuing."
        }
        Failure::Refused => {
            "The grant expired or was revoked. Check s1_environment_links and request a new grant with s1_environment_link if needed."
        }
        Failure::NoAddress => {
            "This machine is not linked. Check s1_environment_links, then use s1_environment_link with the user's hint."
        }
        Failure::InsecureRoute => "The link requires a protected connection.",
        Failure::Incompatible => {
            "The machines could not agree on a protocol. Check both s1code versions."
        }
        Failure::Storage => {
            "Could not read or save the machine link. Check the source machine's storage."
        }
        Failure::NoPermission => {
            return ToolError::new(
                FailureCode::CapabilityDenied,
                "This link does not grant that permission.",
            );
        }
        Failure::SelfLink => "This is the current machine. Use its local tools.",
        Failure::AlreadyLinked => "Reuse this machine's environmentId from s1_environment_links.",
        Failure::ThreadMissing => {
            return ToolError::new(
                FailureCode::ThreadNotFound,
                "Check the thread id on the requested machine.",
            );
        }
    };
    ToolError::refused(format!("Linked machine request failed ({error}). {advice}"))
}

fn point_at_peer(value: &mut Value, id: &str) {
    if let Some(link) = value.get_mut("link")
        && let Some(label) = link.as_str()
    {
        *link =
            Value::String(label.replace("s1-thread://v2/local/", &format!("s1-thread://v2/{id}/")));
    }
}

pub(crate) async fn forward(
    cx: &Context<'_>,
    tool: ToolName,
    id: &str,
    mut args: rmcp::model::JsonObject,
    meta: Value,
) -> Result<Value, CallError> {
    let origin = cx
        .engine
        .remote
        .get()
        .ok_or_else(ToolError::linked_environments_off)?;
    if cx.linked.is_some() || !allowed(tool, Access::FullAccess) {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "This tool is unavailable through a machine link.",
        )
        .into());
    }
    let caller = cx.live_caller()?;
    let limit = format!("{}/{}", caller.permission_mode, caller.interaction_mode);
    args.remove("environmentId");
    if let Some(key) = args.get_mut("clientRequestId")
        && let Some(text) = key.as_str()
    {
        *key = Value::String(format!(
            "fwd:{}",
            dpop::digest(format!("{}\n{text}", cx.scope.provider_session_id))
        ));
    }
    let message = if tool == ToolName::ThreadSend {
        args.get("message")
            .and_then(Value::as_str)
            .map(str::to_owned)
    } else {
        None
    };
    let result = origin
        .peers
        .call(
            cx.engine,
            id,
            tool.peer_name(),
            Value::Object(args),
            &limit,
            meta,
        )
        .await
        .map_err(link_error)?;
    if result["isError"] == true {
        return Err(forward_error(&result).into());
    }
    let mut body = result
        .get("structuredContent")
        .filter(|body| body.is_object())
        .cloned()
        .ok_or_else(|| ToolError::refused("Invalid response from linked machine."))?;
    if let Some(message) = message {
        tools::tasks::remote::follow_up(cx, id, &message, &mut body).await?;
    }
    point_at_peer(&mut body, id);
    if let Some(thread) = body.get_mut("thread") {
        point_at_peer(thread, id);
    }
    if let Some(items) = body.get_mut("threads").and_then(Value::as_array_mut) {
        for thread in items {
            point_at_peer(thread, id);
        }
    }
    Ok(body)
}
