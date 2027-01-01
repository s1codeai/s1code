pub mod attachments;
pub mod background;
pub mod capabilities;
pub mod environment;
mod guides;
mod html;
mod issues;
pub mod launch;
mod links;
pub mod manage;
pub mod messaging;
mod models;
mod preview;
mod project_tasks;
pub mod projects;
pub mod pull_requests;
pub mod queue;
pub mod search;
pub mod status;
pub mod target;
pub mod tasks;
pub mod text;
pub mod threads;
pub mod transfer;
pub mod user;
mod workstream;
pub mod worktrees;

use std::collections::BTreeSet;
use std::sync::Arc;

use rmcp::model::JsonObject;
use s1_protocol::ids::ThreadId;
use s1_protocol::item::DelegatedFrom;
use s1_protocol::model::{AgentInfo, PendingPermission, ThreadSummary, now_ms};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::error::{FailureCode, ToolError, ToolResult};
use super::registry::Scope;
use crate::engine::Engine;
use crate::store::{RunRow, Store, StoreResult};

s1_protocol::string_enum! {
    pub enum ToolName {
        OrchestratorCapabilities => "orchestrator_capabilities",
        DelegateTask => "delegate_task",
        TaskStatus => "task_status",
        TaskCancel => "task_cancel",
        ThreadList => "s1_thread_list",
        ThreadRead => "s1_thread_read",
        WorkspaceList => "s1_workspace_list",
        WorkspaceRead => "s1_workspace_read",
        WorkspaceClone => "s1_workspace_clone",
        ThreadSend => "s1_thread_send",
        ThreadWait => "s1_thread_wait",
        ThreadInterrupt => "s1_thread_interrupt",
        SubmitOutput => "s1_submit_output",
        Queue => "s1_queue",
        PendingRequest => "s1_pending_request",
        ThreadLaunch => "s1_thread_launch",
        CreateThreads => "create_threads",
        ThreadUpdate => "s1_thread_update",
        ThreadOrganize => "s1_thread_organize",
        ThreadConfigure => "s1_thread_configure",
        ThreadSearch => "s1_thread_search",
        ThreadTransfer => "s1_thread_transfer",
        WorktreeStatus => "s1_worktree_status",
        WorktreeList => "s1_worktree_list",
        WorktreeHandoff => "s1_worktree_handoff",
        AttachmentPrepareUpload => "s1_attachment_prepare_upload",
        AttachmentDiscard => "s1_attachment_discard",
        ThreadSendAttachments => "s1_thread_send_attachments",
        BackgroundWait => "s1_background_wait",
        LinkPullRequest => "link_pull_request",
        LinkPullRequests => "link_pull_requests",
        UnlinkPullRequest => "unlink_pull_request",
        UnlinkPullRequests => "unlink_pull_requests",
        ListThreadPullRequests => "list_thread_pull_requests",
        ReadPullRequest => "pull_request_read",
        CreatePullRequest => "pull_request_create",
        UpdatePullRequest => "pull_request_update",
        MergePullRequest => "pull_request_merge",
        RespondToPullRequest => "pull_request_respond",
        ReviewPullRequest => "pull_request_review",
        WatchPullRequest => "watch_pull_request",
        UnwatchPullRequest => "unwatch_pull_request",
        CiLogs => "ci_logs",
        CiRerun => "ci_rerun",
        ListIssues => "list_issues",
        ReadIssue => "read_issue",
        CreateIssue => "create_issue",
        CommentOnIssue => "comment_on_issue",
        SetIssueState => "set_issue_state",
        LinkIssue => "link_issue",
        UnlinkIssue => "unlink_issue",
        ListThreadIssues => "list_thread_issues",
        WorkspaceCreate => "s1_workspace_create",
        WorkspaceUpdate => "s1_workspace_update",
        WorkspaceDelete => "s1_workspace_delete",
        ThreadHandoff => "s1_thread_handoff",
        EnvironmentLinks => "s1_environment_links",
        EnvironmentLink => "s1_environment_link",
        EnvironmentUnlink => "s1_environment_unlink",
        EnvironmentRead => "s1_environment_read",
        EnvironmentPreferencesUpdate => "s1_environment_preferences_update",
        WritePullRequestGuides => "write_pull_request_guides",
        ReadPullRequestGuide => "read_pull_request_guide",
        SendToUser => "send_to_user",
        RequestSecret => "request_secret",
        PreviewOpen => "preview_open",
        PreviewStatus => "preview_status",
        PreviewSnapshot => "preview_snapshot",
        PreviewNavigate => "preview_navigate",
        PreviewAct => "preview_act",
        PreviewWaitFor => "preview_wait_for",
        HtmlRender => "html_render",
        WorkstreamPost => "project_post",
        WorkstreamAsk => "project_ask",
        WorkstreamMemory => "project_memory",
        WorkstreamFiles => "project_files",
        WorkstreamBrief => "project_brief",
        WorkstreamGoal => "project_goal",
        WorkstreamSchedule => "project_schedule",
        WorkstreamWatch => "project_watch",
        WorkstreamModels => "project_models",
        ProjectTasks => "project_tasks",
        ProjectReport => "project_report",
        ToolSearch => "tool_search",
    }
}

impl ToolName {
    pub fn preview(self) -> bool {
        matches!(
            self,
            Self::PreviewOpen
                | Self::PreviewStatus
                | Self::PreviewSnapshot
                | Self::PreviewNavigate
                | Self::PreviewAct
                | Self::PreviewWaitFor
        )
    }

    pub fn linked_environment(self) -> bool {
        matches!(
            self,
            Self::EnvironmentLinks
                | Self::EnvironmentLink
                | Self::EnvironmentUnlink
                | Self::ThreadHandoff
        )
    }

    pub fn issue(self) -> bool {
        matches!(
            self,
            Self::ListIssues
                | Self::ReadIssue
                | Self::CreateIssue
                | Self::CommentOnIssue
                | Self::SetIssueState
                | Self::LinkIssue
                | Self::UnlinkIssue
                | Self::ListThreadIssues
        )
    }

    pub fn pull_request(self) -> bool {
        matches!(
            self,
            Self::LinkPullRequest
                | Self::LinkPullRequests
                | Self::UnlinkPullRequest
                | Self::UnlinkPullRequests
                | Self::ListThreadPullRequests
                | Self::ReadPullRequest
                | Self::CreatePullRequest
                | Self::UpdatePullRequest
                | Self::MergePullRequest
                | Self::RespondToPullRequest
                | Self::ReviewPullRequest
                | Self::WatchPullRequest
                | Self::UnwatchPullRequest
                | Self::CiLogs
                | Self::CiRerun
        )
    }
}

impl ToolName {
    pub fn peer_name(self) -> &'static str {
        match self {
            Self::WorkspaceList => "s1_project_list",
            Self::WorkspaceRead => "s1_project_read",
            Self::WorkspaceCreate => "s1_project_create",
            Self::WorkspaceUpdate => "s1_project_update",
            Self::WorkspaceDelete => "s1_project_delete",
            named => named.as_str(),
        }
    }

    pub fn from_peer(name: &str) -> Option<Self> {
        Self::parse(name).or_else(|| {
            Self::ALL
                .iter()
                .copied()
                .find(|tool| tool.peer_name() == name)
        })
    }
}

pub struct Context<'a> {
    pub engine: &'a Arc<Engine>,
    pub scope: &'a Scope,
    pub(crate) linked: Option<(&'a ThreadSummary, s1_protocol::peer::Access)>,
    pub(crate) known_questions: Option<Vec<s1_protocol::ids::RequestId>>,
    pub exposure: Option<s1_provider::ToolExposure>,
    pub(super) push_approval: super::push_approval::ClientInput<'a>,
}

impl Context<'_> {
    pub fn store(&self) -> &Store {
        self.engine.store()
    }

    pub fn caller(&self) -> ToolResult<ThreadSummary> {
        if let Some((linked, _)) = self.linked {
            return Ok(linked.clone());
        }
        self.store().thread(&self.scope.thread_id).map_err(|_| {
            ToolError::new(
                FailureCode::ThreadNotFound,
                "The calling thread was not found.",
            )
        })
    }

    pub(crate) fn project_chats(&self) -> ToolResult<BTreeSet<ThreadId>> {
        let Some(project) = self.store().workstream_root(&self.scope.thread_id)? else {
            return Ok(BTreeSet::new());
        };
        let chats = self.store().project_chats(&project)?;
        Ok(chats.into_iter().chain([project]).collect())
    }

    pub fn live_caller(&self) -> ToolResult<ThreadSummary> {
        if self.linked.is_some() {
            return self.caller();
        }
        let caller = self.caller()?;
        let active = active_run(self.store(), &caller.thread_id)?.is_some();
        if caller.archived || caller.agent_id != self.scope.agent_id || !active {
            return Err(ToolError::new(
                FailureCode::ParentNotActive,
                "The calling provider no longer owns an active thread run.",
            ));
        }
        Ok(caller)
    }

    pub fn environment_writer(&self) -> ToolResult<ThreadSummary> {
        let caller = self.live_caller()?;
        if Engine::may_change_environment(&caller) {
            Ok(caller)
        } else {
            Err(ToolError::new(
                FailureCode::CapabilityDenied,
                "Changing projects or environment settings needs a live full-access/default calling thread or a full-access client.",
            ))
        }
    }

    pub fn thread(&self, thread_id: &ThreadId, base: &str) -> ToolResult<ThreadSummary> {
        if let Ok(thread) = self.store().thread(thread_id) {
            return Ok(thread);
        }
        let linked = parse_thread_link(thread_id.as_str())
            .filter(|candidate| self.store().thread(candidate).is_ok());
        let message = match linked {
            Some(candidate) => format!(
                "`{thread_id}` is a thread link, not a thread id. Pass `{candidate}` instead."
            ),
            None => base.to_owned(),
        };
        Err(ToolError::new(FailureCode::ThreadNotFound, message))
    }

    pub fn own_or(&self, thread_id: Option<&ThreadId>) -> ThreadId {
        thread_id
            .cloned()
            .unwrap_or_else(|| self.scope.thread_id.clone())
    }

    pub fn authorize(
        &self,
        thread_id: &ThreadId,
        missing: &str,
    ) -> ToolResult<(ThreadSummary, ThreadSummary)> {
        let caller = self.live_caller()?;
        let target = self.thread(thread_id, missing)?;
        self.within_limits(&caller, &target)?;
        Ok((caller, target))
    }

    pub fn replay<T: DeserializeOwned>(&self, command: &str) -> ToolResult<Option<T>> {
        match self.store().receipt(command)? {
            Some(stored) => Ok(Some(serde_json::from_value(stored)?)),
            None => Ok(None),
        }
    }

    pub fn remember<T: Serialize>(&self, command: &str, result: &T) -> ToolResult<()> {
        self.store()
            .save_receipt(command, &serde_json::to_value(result)?, now_ms())?;
        Ok(())
    }

    pub fn within_limits(&self, caller: &ThreadSummary, target: &ThreadSummary) -> ToolResult<()> {
        if target.thread_id == caller.thread_id {
            return Ok(());
        }
        let limit = if target.parent_thread_id.as_ref() == Some(&caller.thread_id) {
            caller.child_permission_cap()
        } else {
            caller.permission_mode
        };
        let code = if target.permission_mode > limit {
            FailureCode::RuntimeModeEscalationDenied
        } else if target.interaction_mode > caller.interaction_mode {
            FailureCode::InteractionModeEscalationDenied
        } else {
            return Ok(());
        };
        Err(ToolError::new(
            code,
            format!(
                "Thread \"{}\" runs in {}/{}, above this caller's {}/{} limit. For linked calls, this limit is also capped by the link's approved access. This call does not create an approval request. Have the user act directly in the target thread through an authorized client.",
                target.thread_id,
                target.permission_mode,
                target.interaction_mode,
                limit,
                caller.interaction_mode
            ),
        ))
    }
}

impl<'a> Context<'a> {
    pub fn new(engine: &'a Arc<Engine>, scope: &'a Scope) -> Self {
        Self {
            engine,
            scope,
            linked: None,
            known_questions: None,
            exposure: None,
            push_approval: Default::default(),
        }
    }
}

pub fn delegated_from(sender: &ThreadSummary) -> DelegatedFrom {
    DelegatedFrom {
        parent_thread_id: sender.thread_id.clone(),
        agent_id: sender.agent_id.clone(),
    }
}

pub fn active_run(store: &Store, thread: &ThreadId) -> StoreResult<Option<RunRow>> {
    Ok(store.latest_run(thread, false)?.filter(RunRow::is_active))
}

pub fn last_finished_run(store: &Store, thread: &ThreadId) -> StoreResult<Option<RunRow>> {
    store.latest_run(thread, true)
}

pub fn pending_permissions_for(
    store: &Store,
    thread: &ThreadId,
) -> StoreResult<Vec<PendingPermission>> {
    Ok(store
        .pending_permissions()?
        .into_iter()
        .filter(|permission| permission.thread_id == *thread)
        .collect())
}

pub fn parse_thread_link(text: &str) -> Option<ThreadId> {
    let start = text.find("s1-thread://v")?;
    let href: &str = text[start..]
        .split(|c: char| c.is_whitespace() || c == '>' || c == ')')
        .next()?;
    let path = href.strip_prefix("s1-thread://")?;
    let id = match path.split_once('/')? {
        ("v1", id) => id,
        ("v2", rest) => rest.split_once('/')?.1,
        _ => return None,
    };
    (!id.is_empty() && !id.contains('/')).then(|| ThreadId::from_raw(id))
}

#[derive(Debug)]
pub enum CallError {
    Arguments(String),
    Failed(ToolError),
    InputRequired(rmcp::model::InputRequiredResult),
}

impl From<ToolError> for CallError {
    fn from(error: ToolError) -> Self {
        Self::Failed(error)
    }
}

pub async fn call(
    cx: &Context<'_>,
    tool: ToolName,
    mut args: JsonObject,
) -> Result<Value, CallError> {
    let Some(origin) = cx.engine.remote.get() else {
        return scoped(cx, tool, args).await;
    };
    let host = origin.identity.id.to_string();
    let local = |params: &mut JsonObject| {
        if params.get("environmentId").and_then(Value::as_str) == Some(&host) {
            params.remove("environmentId");
        }
    };
    if tool == ToolName::DelegateTask
        && let Some(target) = args.get_mut("target")
    {
        if let Some(raw) = target.as_str() {
            let parsed = serde_json::from_str(raw)
                .map_err(|error| CallError::Arguments(error.to_string()))?;
            *target = Value::Object(parsed);
        }
        if let Some(target) = target.as_object_mut() {
            local(target);
        }
    }
    if !is_link_operation(tool) {
        local(&mut args)
    }
    super::HOST_ID.scope(host, scoped(cx, tool, args)).await
}

async fn scoped(cx: &Context<'_>, tool: ToolName, args: JsonObject) -> Result<Value, CallError> {
    if let Some(fence) = links::fence(cx, tool, &args)? {
        return crate::store::PEER_SESSION
            .scope(fence, dispatch(cx, tool, args))
            .await;
    }
    dispatch(cx, tool, args).await
}

fn is_link_operation(tool: ToolName) -> bool {
    matches!(
        tool,
        ToolName::EnvironmentUnlink | ToolName::EnvironmentLink | ToolName::ThreadHandoff
    )
}

fn forward_target(tool: ToolName, args: &JsonObject) -> Option<String> {
    if is_link_operation(tool) {
        return None;
    }
    args.get("environmentId")
        .and_then(Value::as_str)
        .filter(|id| *id != super::LOCAL_ENVIRONMENT)
        .map(str::to_owned)
}

async fn dispatch(cx: &Context<'_>, tool: ToolName, args: JsonObject) -> Result<Value, CallError> {
    if let Some(id) = forward_target(tool, &args) {
        return crate::remote::peer::mcp::forward(cx, tool, &id, args, Value::Null).await;
    }
    run_here(cx, tool, args).await
}

async fn run_here(cx: &Context<'_>, tool: ToolName, args: JsonObject) -> Result<Value, CallError> {
    match tool {
        ToolName::OrchestratorCapabilities => encode(capabilities::run(cx, decode(args)?).await),
        ToolName::DelegateTask => encode(tasks::delegate(cx, decode(args)?).await),
        ToolName::TaskStatus => encode(tasks::status(cx, decode(args)?)),
        ToolName::TaskCancel => encode(tasks::cancel(cx, decode(args)?)),
        ToolName::WorkstreamMemory => encode(workstream::memory(cx, &decode(args)?)),
        ToolName::WorkstreamPost => encode(workstream::post(cx, decode(args)?).await),
        ToolName::WorkstreamAsk => encode(workstream::ask(cx, decode(args)?).await),
        ToolName::WorkstreamFiles => encode(workstream::files(cx, decode(args)?).await),
        ToolName::WorkstreamBrief => encode(workstream::brief(cx, &decode(args)?)),
        ToolName::WorkstreamGoal => encode(workstream::goal(cx, decode(args)?).await),
        ToolName::WorkstreamSchedule => encode(workstream::schedules(cx, decode(args)?).await),
        ToolName::WorkstreamWatch => encode(workstream::watches(cx, decode(args)?).await),
        ToolName::WorkstreamModels => encode(models::models(cx, decode(args)?)),
        ToolName::ProjectTasks => encode(project_tasks::tasks(cx, decode(args)?).await),
        ToolName::ProjectReport => encode(project_tasks::report(cx, decode(args)?).await),
        ToolName::ThreadList => encode(threads::list(cx, decode(args)?)),
        ToolName::ThreadRead => encode(threads::read(cx, decode(args)?)),
        ToolName::WorkspaceList => encode(projects::list(cx, decode(args)?).await),
        ToolName::WorkspaceRead => encode(projects::read(cx, decode(args)?).await),
        ToolName::WorkspaceClone => encode(projects::clone(cx, decode(args)?).await),
        ToolName::ThreadSend => encode(messaging::send(cx, decode(args)?).await),
        ToolName::ThreadWait => encode(messaging::wait(cx, decode(args)?).await),
        ToolName::ThreadInterrupt => encode(messaging::interrupt(cx, decode(args)?)),
        ToolName::SubmitOutput => encode(messaging::submit_output(cx, decode(args)?)),
        ToolName::Queue => encode(queue::queue(cx, decode(args)?)),
        ToolName::PendingRequest => encode(queue::pending_request(cx, decode(args)?).await),
        ToolName::ThreadLaunch => encode(launch::launch(cx, decode(args)?).await),
        ToolName::CreateThreads => encode(launch::create_threads(cx, decode(args)?).await),
        ToolName::ThreadUpdate => encode(manage::update(cx, decode(args)?).await),
        ToolName::ThreadOrganize => encode(manage::organize(cx, decode(args)?).await),
        ToolName::ThreadConfigure => encode(manage::configure(cx, decode(args)?).await),
        ToolName::ThreadSearch => encode(search::search(cx, decode(args)?)),
        ToolName::ThreadTransfer => encode(transfer::transfer(cx, decode(args)?).await),
        ToolName::WorktreeStatus => encode(worktrees::status(cx, decode(args)?).await),
        ToolName::WorktreeList => encode(worktrees::list(cx, decode(args)?).await),
        ToolName::WorktreeHandoff => encode(worktrees::handoff(cx, decode(args)?).await),
        ToolName::AttachmentPrepareUpload => encode(attachments::prepare_upload(cx, decode(args)?)),
        ToolName::AttachmentDiscard => encode(attachments::discard(cx, decode(args)?)),
        ToolName::ThreadSendAttachments => {
            encode(attachments::send_attachments(cx, decode(args)?).await)
        }
        ToolName::BackgroundWait => encode(background::background_wait(cx, decode(args)?)),
        ToolName::LinkPullRequest => encode(pull_requests::link(cx, decode(args)?).await),
        ToolName::LinkPullRequests => encode(pull_requests::link_many(cx, decode(args)?)),
        ToolName::UnlinkPullRequest => encode(pull_requests::unlink(cx, decode(args)?).await),
        ToolName::UnlinkPullRequests => encode(pull_requests::unlink_many(cx, decode(args)?)),
        ToolName::ListThreadPullRequests => encode(pull_requests::list(cx, decode(args)?)),
        ToolName::ReadPullRequest => encode(pull_requests::read(cx, decode(args)?).await),
        ToolName::CreatePullRequest => encode(Ok(pull_requests::create(cx, decode(args)?).await?)),
        ToolName::UpdatePullRequest => encode(pull_requests::update(cx, decode(args)?).await),
        ToolName::MergePullRequest => encode(pull_requests::merge(cx, decode(args)?).await),
        ToolName::RespondToPullRequest => encode(pull_requests::respond(cx, decode(args)?).await),
        ToolName::ReviewPullRequest => encode(pull_requests::review(cx, decode(args)?).await),
        ToolName::WatchPullRequest => encode(pull_requests::watch(cx, decode(args)?).await),
        ToolName::UnwatchPullRequest => encode(pull_requests::unwatch(cx, decode(args)?).await),
        ToolName::CiLogs => encode(pull_requests::ci_logs(cx, decode(args)?).await),
        ToolName::CiRerun => encode(pull_requests::ci_rerun(cx, decode(args)?).await),
        ToolName::ListIssues => encode(issues::list(cx, decode(args)?).await),
        ToolName::ReadIssue => encode(issues::read(cx, decode(args)?).await),
        ToolName::CreateIssue => encode(issues::create(cx, decode(args)?).await),
        ToolName::CommentOnIssue => encode(issues::comment(cx, decode(args)?).await),
        ToolName::SetIssueState => encode(issues::set_state(cx, decode(args)?).await),
        ToolName::LinkIssue => encode(issues::link(cx, decode(args)?).await),
        ToolName::UnlinkIssue => encode(issues::unlink(cx, decode(args)?).await),
        ToolName::ListThreadIssues => encode(issues::list_thread(cx, decode(args)?)),
        ToolName::WorkspaceCreate => encode(projects::create(cx, decode(args)?).await),
        ToolName::WorkspaceUpdate => encode(projects::update(cx, decode(args)?).await),
        ToolName::WorkspaceDelete => encode(projects::delete(cx, decode(args)?).await),
        ToolName::ThreadHandoff => crate::remote::peer::handoff::propose(cx, decode(args)?)
            .await
            .map_err(Into::into),
        ToolName::EnvironmentLinks => links::list(cx).await.map_err(Into::into),
        ToolName::EnvironmentLink => crate::remote::peer::cards::request(cx, decode(args)?)
            .await
            .map_err(Into::into),
        ToolName::EnvironmentUnlink => links::remove(cx, decode(args)?).await.map_err(Into::into),
        ToolName::EnvironmentRead => encode(environment::read(cx, decode(args)?)),
        ToolName::EnvironmentPreferencesUpdate => {
            encode(environment::update_preferences(cx, decode(args)?).await)
        }
        ToolName::WritePullRequestGuides => encode(guides::write(cx, decode(args)?).await),
        ToolName::ReadPullRequestGuide => encode(guides::read(cx, decode(args)?).await),
        ToolName::SendToUser => encode(user::send_to_user(cx, decode(args)?).await),
        ToolName::RequestSecret => encode(user::request_secret(cx, decode(args)?).await),
        ToolName::PreviewOpen => plain(preview::open(cx, decode(args)?).await),
        ToolName::PreviewStatus => plain(preview::status(cx, decode(args)?).await),
        ToolName::PreviewSnapshot => plain(preview::snapshot(cx, decode(args)?).await),
        ToolName::PreviewNavigate => plain(preview::navigate(cx, decode(args)?).await),
        ToolName::PreviewAct => plain(preview::act(cx, decode(args)?).await),
        ToolName::PreviewWaitFor => plain(preview::wait_for(cx, decode(args)?).await),
        ToolName::HtmlRender => encode(html::render(cx, decode(args)?).await),
        ToolName::ToolSearch => encode(super::exposure::search(cx, decode(args)?)),
    }
}

fn decode<T: DeserializeOwned>(args: JsonObject) -> Result<T, CallError> {
    serde_json::from_value(Value::Object(args)).map_err(|err| CallError::Arguments(err.to_string()))
}

fn plain(result: ToolResult<Value>) -> Result<Value, CallError> {
    result.map_err(Into::into)
}

fn encode<T: Serialize>(result: ToolResult<T>) -> Result<Value, CallError> {
    let value = result?;
    serde_json::to_value(value).map_err(|err| ToolError::refused(err.to_string()).into())
}

s1_protocol::string_enum! {
    pub enum DriverKind {
        Acp => "acp",
        Agy => "agy",
        ClaudeAgent => "claudeAgent",
        Codex => "codex",
        Dsh => "dsh",
        Fake => "fake",
        Grok => "grok",
        Opencode => "opencode",
        Pi => "pi",
    }
}

impl DriverKind {
    pub fn effort_option(self) -> &'static str {
        match self {
            Self::Codex => "reasoningEffort",
            Self::ClaudeAgent
            | Self::Fake
            | Self::Agy
            | Self::Acp
            | Self::Dsh
            | Self::Grok
            | Self::Pi
            | Self::Opencode => "effort",
        }
    }
}

pub fn driver_kind(agent: &AgentInfo) -> DriverKind {
    match agent.kind {
        s1_protocol::AgentKind::Acp => DriverKind::Acp,
        s1_protocol::AgentKind::Agy => DriverKind::Agy,
        s1_protocol::AgentKind::Claude => DriverKind::ClaudeAgent,
        s1_protocol::AgentKind::Codex => DriverKind::Codex,
        s1_protocol::AgentKind::Dsh => DriverKind::Dsh,
        s1_protocol::AgentKind::Fake => DriverKind::Fake,
        s1_protocol::AgentKind::Grok => DriverKind::Grok,
        s1_protocol::AgentKind::Opencode => DriverKind::Opencode,
        s1_protocol::AgentKind::Pi => DriverKind::Pi,
    }
}

pub fn agent_ready(agent: &AgentInfo) -> bool {
    agent.available && agent.status == s1_protocol::AgentStatus::Ready
}

pub fn unavailable_reason(agent: &AgentInfo) -> String {
    format!("{} is unavailable ({})", agent.name, agent.status.as_str())
}

pub fn effective_model(engine: &Engine, thread: &ThreadSummary) -> Option<String> {
    thread.model_id.clone().or_else(|| {
        engine
            .settings()
            .agent_or_default(&thread.agent_id)
            .default_model
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_round_trip() {
        for tool in ToolName::ALL {
            assert_eq!(ToolName::parse(tool.as_str()), Some(*tool));
        }
        assert_eq!(
            ToolName::parse("s1_environment_links"),
            Some(ToolName::EnvironmentLinks)
        );
    }

    #[test]
    fn linked_machines_keep_the_names_that_older_versions_know() {
        for &tool in ToolName::ALL {
            assert_eq!(ToolName::from_peer(tool.peer_name()), Some(tool));
            assert_eq!(ToolName::from_peer(tool.as_str()), Some(tool));
        }
        assert_eq!(ToolName::WorkspaceList.peer_name(), "s1_project_list");
        assert_eq!(ToolName::from_peer("s1_project_nope"), None);
    }

    #[test]
    fn thread_links_name_their_thread() {
        assert_eq!(
            parse_thread_link("<s1-thread://v1/thr_ABC>"),
            Some(ThreadId::from_raw("thr_ABC"))
        );
        assert_eq!(
            parse_thread_link("see [Fix login](s1-thread://v2/local/thr_ABC) now"),
            Some(ThreadId::from_raw("thr_ABC"))
        );
        assert_eq!(parse_thread_link("thr_ABC"), None);
        assert_eq!(
            crate::mcp::thread_link(&ThreadId::from_raw("thr_A"), Some("Fix [login]\nflow")),
            "[Fix login flow](s1-thread://v2/local/thr_A)"
        );
        assert_eq!(
            crate::mcp::thread_link(&ThreadId::from_raw("thr_A"), None),
            "<s1-thread://v2/local/thr_A>"
        );
    }

    #[test]
    fn driver_kinds_serialize() {
        for kind in [DriverKind::ClaudeAgent, DriverKind::Codex, DriverKind::Fake] {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
        }
    }
}
