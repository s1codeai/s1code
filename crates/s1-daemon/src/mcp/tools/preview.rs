use std::sync::Arc;

use s1_protocol::browser::{INCOGNITO, OpenParams, Owner};
use s1_protocol::ids::BrowserId;
use s1_protocol::task::InteractionMode;
use s1_protocol::{ErrorCode, RpcError};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::Context;
use crate::browser::automation::{self, Session, Step, Wait};
use crate::browser::{Actor, Tab};
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::mcp::registry::Capability;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Open {
    url: String,
    tab_id: Option<BrowserId>,
    open: Option<bool>,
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
        ErrorCode::BrowserControlled => "Human control. Wait for release before using the tab.",
        ErrorCode::BrowserBlocked => "Use an allowed HTTP(S) address and profile.",
        ErrorCode::BrowserClosed => "No live tab in this thread. Check preview_status.",
        ErrorCode::BrowserInstallFailed => {
            "The project host could not install the verified headless browser. Check its network or set S1_BROWSER_EXECUTABLE."
        }
        ErrorCode::BrowserUnavailable => {
            "Install Chromium on the project host or set S1_BROWSER_EXECUTABLE."
        }
        ErrorCode::BrowserTimeout => "Check preview_status before another action.",
        _other => "Check preview_snapshot before acting again.",
    };
    ToolError::new(FailureCode::OperationFailed, format!("{code}. {message}"))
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
    if let Err(error) = check(cx, false) {
        tab.give_up(Actor::Agent);
        return Err(error);
    }
    Ok(session)
}

pub(super) fn status(cx: &Context<'_>, input: Status) -> ToolResult<Value> {
    check(cx, false)?;
    if let Some(id) = input.tab_id {
        return Ok(automation::status(&tab(cx, &id)?.page(Uuid::nil())));
    }
    let tabs = cx
        .engine
        .browsers
        .pages(&cx.scope.thread_id, Uuid::nil(), None);
    let settings = cx.engine.settings().browser;
    Ok(
        json!({"tabs":tabs.tabs.iter().map(automation::status).collect::<Vec<_>>(),
        "profiles":settings.profiles,"defaultProfile":settings.default_profile,"privateProfile":INCOGNITO}),
    )
}

pub(super) async fn open(cx: &Context<'_>, input: Open) -> ToolResult<Value> {
    check(cx, false)?;
    let thread = &cx.scope.thread_id;
    let host = &cx.engine.browsers;
    let show = input.open.unwrap_or(true);
    let url = s1_protocol::browser::web_url(&input.url)
        .ok_or_else(|| problem(ErrorCode::BrowserBlocked.into()))?;
    let existing = if let Some(id) = input.tab_id {
        let page = tab(cx, &id)?.page(Uuid::nil());
        if input.profile.as_deref().is_some_and(|p| p != page.profile) {
            return Err(ToolError::invalid("Open a new tab to change profile."));
        }
        Some(page)
    } else if input.reuse_existing_tab != Some(false) {
        let profile = input.profile.as_deref().unwrap_or(INCOGNITO);
        host.pages(thread, Uuid::nil(), None)
            .tabs
            .into_iter()
            .rev()
            .find(|p| {
                p.owner == Owner::Agent
                    && p.profile == profile
                    && !p.recording
                    && p.dialog.is_none()
            })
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
            profile: Some(input.profile.unwrap_or_else(|| INCOGNITO.into())),
            width: 1280,
            height: 800,
            pixel_ratio: 1,
        };
        let page = cx
            .engine
            .open_browser(params, Actor::Agent)
            .await
            .map_err(problem)?;
        (host.get(thread, &page.tab_id).map_err(problem)?, false)
    };
    let session = claim(cx, &target).await?;
    if show {
        host.show(&target);
    }
    session
        .controlled(async {
            if navigate {
                session.navigate(url.as_str()).await?;
            }
            session.view(false, false, false).await
        })
        .await
        .map_err(problem)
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
            .any(|step| matches!(step, Step::Release | Step::Close))
    {
        return Err(ToolError::invalid(
            "Pass 1–20 steps. Release or close can only be last.",
        ));
    }
    check(cx, input.steps.iter().any(|step| !step.passive()))?;
    let target = tab(cx, &input.tab_id)?;
    let session = claim(cx, &target).await?;
    for (position, step) in input.steps.iter().enumerate() {
        check(cx, !step.passive())?;
        match step {
            Step::Release => {
                target.give_up(Actor::Agent);
                return Ok(automation::status(&target.page(Uuid::nil())));
            }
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
