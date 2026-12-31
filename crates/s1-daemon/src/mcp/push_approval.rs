use rmcp::model::{
    ElicitRequest, ElicitRequestParams, ElicitResult, ElicitationAction, ElicitationSchema,
    InputRequest, InputRequiredResult, InputResponses,
};
use s1_protocol::pull_request::tools::{CreatePullRequestInput, PullRequestForgeFailureCode};
use s1_protocol::{
    PermissionMode, RpcError, model::ThreadSummary, source_control::SourceControlFailureReason,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::error::{FailureCode, FailureTag, ToolError};
use super::registry::PushApproval;
use super::tools::{CallError, Context};
use crate::git::{OpenedChangeRequest, PushHooks};

const KEY: &str = "push-hooks";
const UNAVAILABLE: &str =
    "This client cannot ask for approval to run the repository's push hooks. Nothing was pushed.";
const UNCONFIRMED: &str = "s1code has no approval from the person for this repository's push hooks. Nothing was pushed and no PR was opened. Call again to ask.";
const DECLINED: &str = "The person declined to run this repository's push hooks. Nothing was pushed and no PR was opened.";

fn refused(message: &str) -> ToolError {
    ToolError {
        tag: FailureTag::PullRequestForge,
        code: FailureCode::PullRequestForge(None.into()),
        message: message.to_owned(),
    }
}

fn push_failed(error: RpcError) -> ToolError {
    let reason = error.params.get("reason").and_then(Value::as_str);
    if error.params.get("operation").and_then(Value::as_str) == Some("pull_request") {
        return ToolError {
            tag: FailureTag::PullRequestForge,
            code: FailureCode::PullRequestForge(
                reason.and_then(SourceControlFailureReason::parse).into(),
            ),
            message: format!(
                "GitHub could not open the pull request ({})",
                reason.unwrap_or(error.code.as_str())
            ),
        };
    }
    let message = format!(
        "Could not prepare the branch for a pull request ({})",
        reason.unwrap_or(error.code.as_str())
    );
    refused(&message)
}

#[derive(Default)]
pub(super) struct ClientInput<'a> {
    pub form: bool,
    pub state: Option<&'a str>,
    pub responses: Option<&'a InputResponses>,
}

pub(super) async fn create(
    cx: &Context<'_>,
    thread: &ThreadSummary,
    input: &CreatePullRequestInput,
) -> Result<OpenedChangeRequest, CallError> {
    let client = &cx.push_approval;
    let registry = &cx.engine.mcp().registry;
    let arguments = Sha256::digest(serde_json::to_vec(input).map_err(ToolError::from)?).into();
    let approval = match (client.state, client.responses) {
        (None, None) => None,
        (Some(state), Some(responses)) if client.form => {
            let approval = registry
                .take_push_approval(cx.scope, state, arguments)
                .ok_or_else(|| refused(UNCONFIRMED))?;
            require_acceptance(responses)?;
            Some(approval)
        }
        _ => return Err(refused(UNCONFIRMED).into()),
    };
    let policy = if thread.permission_mode == PermissionMode::FullAccess {
        PushHooks::All
    } else {
        PushHooks::Approved(approval.as_ref().map(|approval| approval.digest.as_str()))
    };
    let result = cx
        .engine
        .create_agent_pull_request(&thread.thread_id, input, policy)
        .await;
    let error = match result {
        Ok(pull) => return Ok(pull),
        Err(error)
            if error.params.get("reason").and_then(Value::as_str)
                == Some("push_hooks_unapproved") =>
        {
            error
        }
        Err(error) => return Err(push_failed(error).into()),
    };
    if !client.form {
        return Err(ToolError {
            tag: FailureTag::PullRequestForge,
            code: FailureCode::PullRequestForge(
                PullRequestForgeFailureCode::PushHookApprovalUnavailable,
            ),
            message: UNAVAILABLE.to_owned(),
        }
        .into());
    }
    let attempts = approval.map_or(1, |approval| approval.attempts + 1);
    if attempts > 3 {
        return Err(refused("This repository's push hooks kept changing while approval was asked. Nothing was pushed.").into());
    }
    let digest = error
        .params
        .get("digest")
        .and_then(Value::as_str)
        .ok_or_else(|| refused(UNCONFIRMED))?;
    let state = registry
        .request_push_approval(
            cx.scope,
            PushApproval {
                arguments,
                digest: digest.to_owned(),
                attempts,
            },
        )
        .ok_or_else(|| refused(UNCONFIRMED))?;
    let message = question(&error, digest);
    let schema = ElicitationSchema::builder()
        .required_bool("approved")
        .build()
        .map_err(|_| refused(UNCONFIRMED))?;
    let request = ElicitRequest::new(ElicitRequestParams::FormElicitationParams {
        meta: None,
        message,
        requested_schema: schema,
    });
    let requests = [(KEY.to_owned(), InputRequest::Elicitation(request))].into();
    Err(CallError::InputRequired(InputRequiredResult::new(
        Some(requests),
        Some(state),
    )))
}

fn require_acceptance(responses: &InputResponses) -> Result<(), ToolError> {
    let result: ElicitResult = responses
        .get(KEY)
        .cloned()
        .and_then(|response| serde_json::from_value(response).ok())
        .ok_or_else(|| refused(UNCONFIRMED))?;
    if result.action == ElicitationAction::Accept
        && result
            .content
            .as_ref()
            .and_then(|content| content.get("approved"))
            .and_then(Value::as_bool)
            == Some(true)
    {
        return Ok(());
    }
    let message = if result.action == ElicitationAction::Decline
        || result.action == ElicitationAction::Accept
    {
        DECLINED
    } else {
        UNCONFIRMED
    };
    Err(refused(message))
}

fn question(error: &RpcError, digest: &str) -> String {
    let files = error
        .params
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|name| format!("{name:?}"));
    let commands = error
        .params
        .get("commands")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|command| {
            Some(format!(
                "{} ({:?})",
                command.get("name")?.as_str()?,
                command.get("command")?.as_str()?
            ))
        });
    let hooks: Vec<_> = files.chain(commands).collect();
    let branch = error
        .params
        .get("branch")
        .and_then(Value::as_str)
        .unwrap_or("this branch");
    let key: String = digest.chars().take(8).collect();
    format!(
        "Push {branch:?} and run this repository's hooks {} (contents {key})?",
        hooks.join(", ")
    )
}
