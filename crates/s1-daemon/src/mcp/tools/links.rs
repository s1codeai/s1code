use super::*;
use crate::mcp::{error::ToolError, time::IsoTime};
use serde_json::json;

pub(super) fn denied() -> ToolError {
    ToolError::new(
        FailureCode::CapabilityDenied,
        "A restricted machine link can change only threads started through that link.",
    )
}

pub(super) fn fence(
    cx: &Context<'_>,
    tool: ToolName,
    args: &JsonObject,
) -> ToolResult<Option<String>> {
    use ToolName::*;
    let session = match cx.linked {
        Some((caller, _))
            if caller.permission_mode != s1_protocol::permission::PermissionMode::FullAccess =>
        {
            Some(cx.scope.provider_session_id.clone())
        }
        Some(_) => None,
        None => cx.store().peer_session_for_thread(&cx.scope.thread_id)?,
    };
    let Some(session) = session else {
        return Ok(None);
    };
    if args
        .get("environmentId")
        .and_then(Value::as_str)
        .is_some_and(|id| id != super::super::LOCAL_ENVIRONMENT)
        || args
            .get("target")
            .and_then(|target| target.get("environmentId"))
            .is_some()
    {
        return Err(denied());
    }
    if matches!(tool, ThreadLaunch | CreateThreads | DelegateTask) {
        return Ok(Some(session));
    }
    if matches!(
        tool,
        ThreadRead
            | ThreadList
            | ThreadSearch
            | ThreadWait
            | ProjectRead
            | ProjectList
            | EnvironmentRead
            | OrchestratorCapabilities
            | ToolSearch
            | BackgroundWait
            | SubmitOutput
            | TaskStatus
            | TaskCancel
            | AttachmentPrepareUpload
            | AttachmentDiscard
            | SendToUser
            | RequestSecret
            | HtmlRender
            | WorktreeStatus
            | WorktreeList
    ) {
        return Ok(None);
    }
    if matches!(
        tool,
        ThreadSend
            | ThreadSendAttachments
            | ThreadUpdate
            | ThreadOrganize
            | ThreadInterrupt
            | ThreadConfigure
            | Queue
            | PendingRequest
            | WorkflowStop
    ) {
        let thread = args
            .get("threadId")
            .and_then(Value::as_str)
            .map(ThreadId::from_raw)
            .unwrap_or_else(|| cx.scope.thread_id.clone());
        if cx.store().peer_session_for_thread(&thread)?.as_deref() == Some(&session) {
            return Ok(Some(session));
        }
    }
    Err(denied())
}

pub(super) async fn list(cx: &Context<'_>) -> ToolResult<Value> {
    cx.live_caller()?;
    let origin = cx
        .engine
        .remote
        .get()
        .ok_or_else(ToolError::linked_environments_off)?;
    let links = origin
        .peers
        .list(cx.engine)
        .await
        .map_err(|_| ToolError::refused("Could not read machine links."))?;
    let links: Vec<_> = links
        .into_iter()
        .map(|link| {
            json!({
                "environmentId": link.environment_id,
                "label": link.label,
                "status": link.status,
                "access": link.access,
                "expiresAt": IsoTime(link.expires_at),
                "lastError": link.last_error,
            })
        })
        .collect();
    Ok(json!({
        "environmentId": origin.identity.id.to_string(),
        "label": cx.engine.name(),
        "links": links,
        "notListed": "Missing or expired: s1_environment_link. Unreachable is still linked. Keep the grant.",
        "routing": "Local tools see only this host. Ask if ambiguous. Pass environmentId for queries. On a writable link use delegate_task with target.environmentId and report here. For folders outside projects set target.scratch:true. Only move the chat on explicit request.",
    }))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Unlink {
    environment_id: String,
}

pub(super) async fn remove(cx: &Context<'_>, args: Unlink) -> ToolResult<Value> {
    cx.environment_writer()?;
    let origin = cx
        .engine
        .remote
        .get()
        .ok_or_else(ToolError::linked_environments_off)?;
    let removed = origin
        .peers
        .remove(cx.engine, &args.environment_id, None)
        .await
        .map_err(|_| ToolError::refused("Could not remove the machine link."))?;
    Ok(json!({"removed":removed.removed,"endedThere":removed.ended_there}))
}
