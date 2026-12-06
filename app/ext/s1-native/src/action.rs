use s1_protocol::RpcError;
use s1_protocol::ids::{ProjectId, RequestId, ThreadId};
use s1_protocol::ops::{
    AgentRefresh, DaemonInfoGet, Empty, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ProjectEnsureScratch, ProjectRef,
    ProjectRemove, ProjectUpdate, ProjectUpdateParams, QuestionAnswer, QuestionAnswerParams,
    RunCancel, SettingsUpdate, ThreadCreate, ThreadCreateParams, ThreadDelete, ThreadFork,
    ThreadRef, ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::settings::SettingsUpdateParams;
use s1_protocol::workbench::ThreadForkParams;

use crate::failure::{ActionResult, FailureCode};
use crate::session::{self, Session};
use crate::views::{self, DaemonInfoView};

pub struct NewThread {
    pub initial_message: Option<String>,
    pub workspace_strategy: Option<s1_protocol::ops::WorkspaceStrategy>,
    pub interaction_mode: s1_protocol::task::InteractionMode,
    pub project_id: String,
    pub agent_id: String,
    pub permission_mode: PermissionMode,
    pub model: String,
    pub effort: String,
    pub service_tier: Option<String>,
    pub title: String,
}

#[derive(Default)]
pub struct ThreadPatch {
    pub agent_id: Option<String>,
    pub interaction_mode: Option<s1_protocol::task::InteractionMode>,
    pub permission_mode: Option<PermissionMode>,
    pub title: Option<String>,
    pub archived: Option<bool>,
    pub pinned: Option<bool>,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub service_tier: Option<String>,
}

pub enum Action {
    UpdateSettings(Box<SettingsUpdateParams>),
    RefreshAgents,
    RefreshProvider(String),
    RestartDaemon,
    CreateProject {
        workspace_root: String,
    },
    EnsureScratchProject,
    UpdateProject {
        project_id: String,
        name: Option<String>,
        default_agent_id: Option<String>,
    },
    RemoveProject {
        project_id: String,
    },
    CreateThread(NewThread),
    MoveToWorktree {
        thread_id: String,
    },
    CancelSetup(String),
    RetrySetup(String),
    UseLocal(String),
    RestoreWorktree {
        thread_id: String,
    },
    UpdateThread {
        thread_id: String,
        patch: ThreadPatch,
    },
    DeleteThread {
        thread_id: String,
    },
    ForkThread {
        parent_thread_id: String,
        title: Option<String>,
    },
    SendMessage {
        thread_id: String,
        text: String,
        fresh_context: bool,
        initial: bool,
        context: Option<s1_protocol::context::MessageContext>,
    },
    CancelRun {
        thread_id: String,
    },
    Answer {
        thread_id: String,
        request_id: String,
        answers: Vec<views::AnswerView>,
    },
    Resolve {
        request_id: String,
        decision: Decision,
    },
}

pub fn failed(error: RpcError) -> ActionResult {
    let mut result = ActionResult::failed(error.code);
    if matches!(
        error.code,
        s1_protocol::ErrorCode::WorktreeFetchFailed | s1_protocol::ErrorCode::WorktreeCreateFailed
    ) {
        result.detail = error
            .params
            .get("detail")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
    }
    result
}

fn done<T>(result: Result<T, RpcError>) -> ActionResult {
    match result {
        Ok(_) => ActionResult::ok(),
        Err(error) => failed(error),
    }
}

fn thread_ref(thread_id: String) -> ThreadRef {
    ThreadRef {
        thread_id: ThreadId::from_raw(thread_id),
    }
}

fn optional(value: String) -> Option<String> {
    Some(value).filter(|v| !v.trim().is_empty())
}

pub async fn perform(session: Session, action: Action) -> ActionResult {
    match action {
        Action::UpdateSettings(params) => done(session.request::<SettingsUpdate>(&params).await),
        Action::RefreshAgents => done(session.request::<AgentRefresh>(&Empty {}).await),
        Action::RefreshProvider(instance_id) => {
            use s1_protocol::ops::{ProviderRefresh, ProviderRefreshParams};
            done(
                session
                    .request::<ProviderRefresh>(&ProviderRefreshParams { instance_id })
                    .await,
            )
        }
        Action::RestartDaemon => restart_daemon(session).await,
        Action::CreateProject { workspace_root } => create_project(session, workspace_root).await,
        Action::EnsureScratchProject => {
            match session.request::<ProjectEnsureScratch>(&Empty {}).await {
                Ok(project) => ActionResult::with_id(project.project_id.to_string()),
                Err(error) => failed(error),
            }
        }
        Action::UpdateProject {
            project_id,
            name,
            default_agent_id,
        } => {
            let params = ProjectUpdateParams {
                project_id: ProjectId::from_raw(project_id),
                name,
                default_agent_id,
            };
            done(session.request::<ProjectUpdate>(&params).await)
        }
        Action::RemoveProject { project_id } => {
            let params = ProjectRef {
                project_id: ProjectId::from_raw(project_id),
            };
            done(session.request::<ProjectRemove>(&params).await)
        }
        Action::CreateThread(new) => create_thread(session, new).await,
        Action::MoveToWorktree { thread_id } => {
            let params = s1_protocol::worktree::ThreadMoveToWorktreeParams {
                thread_id: ThreadId::from_raw(thread_id),
                branch: None,
                base_ref: None,
                start_from_origin: None,
            };
            done(
                session
                    .request::<s1_protocol::ops::ThreadMoveToWorktree>(&params)
                    .await,
            )
        }
        Action::CancelSetup(id) => done(
            session
                .request::<s1_protocol::ops::WorktreeSetupCancel>(&thread_ref(id))
                .await,
        ),
        Action::RetrySetup(id) => done(
            session
                .request::<s1_protocol::ops::WorktreeSetupRetry>(&thread_ref(id))
                .await,
        ),
        Action::UseLocal(id) => done(
            session
                .request::<s1_protocol::ops::WorktreeSetupLocal>(&thread_ref(id))
                .await,
        ),
        Action::RestoreWorktree { thread_id } => done(
            session
                .request::<s1_protocol::ops::WorktreeRestore>(&thread_ref(thread_id))
                .await,
        ),
        Action::UpdateThread { thread_id, patch } => {
            let params = ThreadUpdateParams {
                thread_id: ThreadId::from_raw(thread_id),
                title: patch.title,
                permission_mode: patch.permission_mode,
                model_id: patch.model_id,
                effort: patch.effort,
                service_tier: patch.service_tier,
                agent_id: patch.agent_id,
                archived: patch.archived,
                interaction_mode: patch.interaction_mode,
                pinned: patch.pinned,
            };
            done(session.request::<ThreadUpdate>(&params).await)
        }
        Action::DeleteThread { thread_id } => {
            match session
                .request::<ThreadDelete>(&thread_ref(thread_id))
                .await
            {
                Ok(deleted) => deleted
                    .worktree_path
                    .map_or_else(ActionResult::ok, ActionResult::with_id),
                Err(error) => failed(error),
            }
        }
        Action::ForkThread {
            parent_thread_id,
            title,
        } => fork_thread(session, parent_thread_id, title).await,
        Action::SendMessage {
            thread_id,
            text,
            fresh_context,
            initial,
            context,
        } => send_message(session, thread_id, text, fresh_context, initial, context).await,
        Action::CancelRun { thread_id } => {
            done(session.request::<RunCancel>(&thread_ref(thread_id)).await)
        }
        Action::Answer {
            thread_id,
            request_id,
            answers,
        } => done(
            session
                .request::<QuestionAnswer>(&QuestionAnswerParams {
                    thread_id: ThreadId::from_raw(thread_id),
                    request_id: RequestId::from_raw(request_id),
                    answers: answers
                        .into_iter()
                        .map(|a| (a.question_id, a.values))
                        .collect(),
                })
                .await,
        ),
        Action::Resolve {
            request_id,
            decision,
        } => {
            let params = PermissionResolveParams {
                request_id: RequestId::from_raw(request_id),
                decision,
            };
            done(session.request::<PermissionResolve>(&params).await)
        }
    }
}

async fn create_project(session: Session, workspace_root: String) -> ActionResult {
    let params = ProjectCreateParams {
        workspace_root,
        name: None,
        default_agent_id: None,
    };
    match session.request::<ProjectCreate>(&params).await {
        Ok(project) => ActionResult::with_id(project.project_id.to_string()),
        Err(error) => failed(error),
    }
}

async fn create_thread(session: Session, new: NewThread) -> ActionResult {
    let params = ThreadCreateParams {
        workspace_strategy: new.workspace_strategy,
        project_id: ProjectId::from_raw(new.project_id),
        agent_id: new.agent_id,
        title: optional(new.title),
        permission_mode: Some(new.permission_mode),
        model_id: optional(new.model),
        effort: if new.service_tier.is_some() {
            Some(new.effort)
        } else {
            optional(new.effort)
        },
        service_tier: new.service_tier.and_then(optional),
        interaction_mode: Some(new.interaction_mode),
    };
    let result = if matches!(
        params.workspace_strategy,
        Some(s1_protocol::ops::WorkspaceStrategy::Worktree { .. })
    ) {
        session
            .request::<s1_protocol::ops::ThreadProvision>(
                &s1_protocol::ops::ThreadProvisionParams {
                    create: params,
                    initial_message: new.initial_message,
                },
            )
            .await
    } else {
        session.request::<ThreadCreate>(&params).await
    };
    match result {
        Ok(thread) => ActionResult::with_id(thread.thread_id.to_string()),
        Err(error) => failed(error),
    }
}

async fn fork_thread(
    session: Session,
    parent_thread_id: String,
    title: Option<String>,
) -> ActionResult {
    let params = ThreadForkParams {
        parent_thread_id: ThreadId::from_raw(parent_thread_id),
        title: title.and_then(optional),
    };
    match session.request::<ThreadFork>(&params).await {
        Ok(thread) => ActionResult::with_id(thread.thread_id.to_string()),
        Err(error) => failed(error),
    }
}

async fn send_message(
    session: Session,
    thread_id: String,
    text: String,
    fresh_context: bool,
    initial: bool,
    context: Option<s1_protocol::context::MessageContext>,
) -> ActionResult {
    let thread_id = ThreadId::from_raw(thread_id);
    let client_msg_id = if initial {
        s1_protocol::ids::ClientMsgId::initial(&thread_id)
    } else {
        session::client_msg_id(&session)
    };
    let params = MessageSendParams {
        thread_id,
        client_msg_id,
        text,
        fresh_context,
        context,
    };
    match session.request::<MessageSend>(&params).await {
        Ok(accepted) => ActionResult::with_id(accepted.item_id.to_string()),
        Err(error) => failed(error),
    }
}

async fn restart_daemon(session: Session) -> ActionResult {
    let Some(info) = daemon_info(session).await else {
        return ActionResult::failed(FailureCode::Disconnected);
    };
    let status = std::process::Command::new("kill")
        .arg("-TERM")
        .arg(info.pid.to_string())
        .status();
    match status {
        Ok(s) if s.success() => ActionResult::ok(),
        _ => ActionResult::failed(FailureCode::RestartFailed),
    }
}

pub async fn daemon_info(session: Session) -> Option<DaemonInfoView> {
    session
        .request::<DaemonInfoGet>(&Empty {})
        .await
        .ok()
        .map(|info| views::daemon_info(&info))
}
