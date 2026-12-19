use std::sync::Arc;

use s1_protocol::browser::{
    BrowserIssue, BrowserSource, INCOGNITO, OpenParams, PreviewNotice, RuntimeAction,
};
use s1_protocol::ids::BrowserId;
use s1_protocol::task::InteractionMode;
use s1_protocol::{ErrorCode, RpcError};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Context;
use crate::browser::Tab;
use crate::browser::automation::{self, Session, Step, Wait};
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::mcp::registry::Capability;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Open {
    url: String,
    tab_id: Option<BrowserId>,
    show: Option<bool>,
    reuse_existing_tab: Option<bool>,
    profile: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Status {
    tab_id: Option<BrowserId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Navigate {
    tab_id: BrowserId,
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Snapshot {
    tab_id: BrowserId,
    #[serde(default)]
    include_image: bool,
    #[serde(default)]
    full_page: bool,
    #[serde(default)]
    logs: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Act {
    tab_id: BrowserId,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WaitFor {
    tab_id: BrowserId,
    #[serde(flatten)]
    condition: Wait,
}

fn check(cx: &Context<'_>, interact: bool) -> ToolResult<()> {
    let thread = cx.live_caller()?;
    if !cx.scope.has(Capability::Browser)
        || !cx
            .engine
            .settings()
            .browser
            .allows_agent(&thread.project_id)
        || (interact && thread.interaction_mode == InteractionMode::Plan)
    {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "Browser access is restricted for this thread or mode.",
        ));
    }
    Ok(())
}

fn problem(error: RpcError) -> ToolError {
    let code = error
        .params
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or(error.code.as_str());
    let message = match error.code {
        ErrorCode::BrowserBlocked => "Use an allowed HTTP(S) address and profile.",
        ErrorCode::BrowserClosed => "No live tab in this thread. Check preview_status.",
        ErrorCode::BrowserInstallFailed => {
            "The project host could not install the verified headless browser. Check its network or set S1_BROWSER_EXECUTABLE."
        }
        ErrorCode::BrowserUnavailable => "Stop and ask the user to choose a browser in Settings.",
        ErrorCode::BrowserTimeout => "Check preview_status before another action.",
        _other => "Check preview_snapshot before acting again.",
    };
    let failure = if error.code == ErrorCode::BrowserUnavailable {
        FailureCode::BrowserUnavailable
    } else {
        FailureCode::OperationFailed
    };
    ToolError::new(failure, format!("{code}. {message}"))
}

fn tab(cx: &Context<'_>, id: &BrowserId) -> ToolResult<Arc<Tab>> {
    check(cx, false)?;
    cx.engine
        .browsers
        .get(&cx.scope.thread_id, id)
        .map_err(problem)
}

async fn claim<'a>(cx: &Context<'_>, tab: &'a Arc<Tab>) -> ToolResult<Session<'a>> {
    let session = Session::claim(tab).await.map_err(problem)?;
    check(cx, false)?;
    Ok(session)
}

pub(super) async fn status(cx: &Context<'_>, input: Status) -> ToolResult<Value> {
    check(cx, false)?;
    let settings = cx.engine.settings().browser;
    let connected = settings.source == BrowserSource::Connected;
    let runtime = cx
        .engine
        .browser_runtime(RuntimeAction::Status)
        .await
        .map_err(problem)?;
    let mut issue = runtime.issue;
    if connected
        && cx
            .engine
            .browser_runtime(RuntimeAction::Test {
                endpoint: settings.endpoint.clone(),
            })
            .await
            .is_err()
    {
        issue = Some(BrowserIssue::ConnectionFailed);
    }
    let mut result = if let Some(id) = input.tab_id {
        automation::status(&tab(cx, &id)?.snapshot())
    } else {
        let tabs = cx.engine.browsers.pages(&cx.scope.thread_id);
        let mut result = json!({"tabs":tabs.iter().map(automation::status).collect::<Vec<_>>()});
        if !connected {
            result["profiles"] = json!(settings.profiles);
            result["defaultProfile"] = json!(settings.default_profile);
            result["privateProfile"] = json!(INCOGNITO);
        }
        result
    };
    result["source"] = json!(settings.source);
    result["available"] = json!(issue.is_none());
    if let Some(reason) = issue {
        result["reason"] = json!(reason);
    }
    Ok(result)
}

pub(super) async fn open(cx: &Context<'_>, input: Open) -> ToolResult<Value> {
    check(cx, false)?;
    let thread = &cx.scope.thread_id;
    let host = &cx.engine.browsers;
    let show = input.show.unwrap_or(false);
    let settings = cx.engine.settings().browser;
    let connected = settings.source == BrowserSource::Connected;
    if connected && input.profile.is_some() {
        return Err(ToolError::invalid(
            "A connected browser uses its own profile.",
        ));
    }
    let url = s1_protocol::browser::web_url(&input.url)
        .ok_or_else(|| problem(ErrorCode::BrowserBlocked.into()))?;
    let existing = if let Some(id) = input.tab_id {
        let page = tab(cx, &id)?.snapshot();
        if input
            .profile
            .as_deref()
            .is_some_and(|p| Some(p) != page.profile.as_deref())
        {
            return Err(ToolError::invalid("Open a new tab to change profile."));
        }
        Some(page)
    } else if input.reuse_existing_tab != Some(false) {
        let profile = input
            .profile
            .as_deref()
            .unwrap_or(&settings.default_profile);
        host.pages(thread)
            .into_iter()
            .rev()
            .find(|p| (connected || p.profile.as_deref() == Some(profile)) && p.dialog.is_none())
    } else {
        None
    };
    let (target, navigate) = if let Some(page) = existing {
        (
            host.get(thread, &page.tab_id).map_err(problem)?,
            page.url != url.as_str(),
        )
    } else {
        let params = OpenParams {
            thread_id: thread.clone(),
            address: url.to_string(),
            profile: input.profile,
            width: 1280,
            height: 800,
            pixel_ratio: 1,
        };
        let page = cx.engine.open_browser(params).await.map_err(|error| {
            if error.code == ErrorCode::BrowserUnavailable
                && let Some(reason) = error
                    .params
                    .get("reason")
                    .and_then(Value::as_str)
                    .and_then(BrowserIssue::parse)
            {
                host.notify(thread, PreviewNotice::Unavailable { reason });
            }
            problem(error)
        })?;
        (host.get(thread, &page.tab_id).map_err(problem)?, false)
    };
    let session = claim(cx, &target).await?;
    if show {
        host.notify(
            thread,
            PreviewNotice::Show {
                url: url.to_string(),
            },
        );
    }
    let mut snapshot = session
        .controlled(async {
            if navigate {
                session.navigate(url.as_str()).await?;
            }
            session.view(false, false, false).await
        })
        .await
        .map_err(problem)?;
    if show {
        snapshot["show"] = json!(true);
    }
    Ok(snapshot)
}

pub(super) async fn navigate(cx: &Context<'_>, input: Navigate) -> ToolResult<Value> {
    let target = tab(cx, &input.tab_id)?;
    let session = claim(cx, &target).await?;
    session
        .controlled(async {
            session.navigate(&input.url).await?;
            session.view(false, false, false).await
        })
        .await
        .map_err(problem)
}

pub(super) async fn snapshot(cx: &Context<'_>, input: Snapshot) -> ToolResult<Value> {
    let target = tab(cx, &input.tab_id)?;
    let session = claim(cx, &target).await?;
    session
        .controlled(session.view(input.full_page, input.include_image, input.logs))
        .await
        .map_err(problem)
}

pub(super) async fn wait_for(cx: &Context<'_>, input: WaitFor) -> ToolResult<Value> {
    let target = tab(cx, &input.tab_id)?;
    let session = claim(cx, &target).await?;
    session
        .controlled(async {
            session.wait(&input.condition).await?;
            session.view(false, false, false).await
        })
        .await
        .map_err(problem)
}

pub(super) async fn act(cx: &Context<'_>, input: Act) -> ToolResult<Value> {
    let count = input.steps.len();
    if !(1..=20).contains(&count)
        || input.steps[..count - 1]
            .iter()
            .any(|step| matches!(step, Step::Close))
    {
        return Err(ToolError::invalid(
            "Pass 1–20 steps. Close can only be last.",
        ));
    }
    check(cx, input.steps.iter().any(|step| !step.passive()))?;
    let target = tab(cx, &input.tab_id)?;
    let session = claim(cx, &target).await?;
    for (position, step) in input.steps.iter().enumerate() {
        check(cx, !step.passive())?;
        match step {
            Step::Close => {
                session.close().await.map_err(problem)?;
                return Ok(json!({"tabId":input.tab_id,"closed":true}));
            }
            _action => session
                .controlled(session.step(step))
                .await
                .map_err(|error| {
                    let mut failure = problem(error);
                    failure.message = format!(
                        "Stopped at step {} of {count}. {}",
                        position + 1,
                        failure.message
                    );
                    failure
                })?,
        }
    }
    session
        .controlled(session.view(false, false, false))
        .await
        .map_err(problem)
}
