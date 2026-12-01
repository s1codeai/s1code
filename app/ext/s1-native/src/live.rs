use std::path::PathBuf;

use nsh_core::prelude::*;
use s1_client_core::net::{self, DaemonLaunch, Link, SessionConfig, SessionHandle, Update};
use s1_client_core::{ClientStore, FrameChange};
use s1_protocol::RpcError;
use s1_protocol::ids::{ClientMsgId, ProjectId, RequestId, ThreadId};
use s1_protocol::ops::{
    AgentRefresh, DaemonInfoGet, Empty, MessageSend, MessageSendParams, PermissionResolve,
    PermissionResolveParams, ProjectCreate, ProjectCreateParams, ProjectRef, ProjectRemove,
    ProjectUpdate, ProjectUpdateParams, QuestionAnswer, QuestionAnswerParams, RunCancel,
    SettingsUpdate, ThreadCreate, ThreadCreateParams, ThreadDelete, ThreadFreshContext,
    ThreadHistory, ThreadHistoryParams, ThreadRef, ThreadUpdate, ThreadUpdateParams,
};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::settings::SettingsUpdateParams;
use tokio::sync::mpsc;

use crate::publish::{post_environments, previous_threads, publish, publish_reset};
use crate::state::{STATE, SUBSCRIBERS, Source, replace};
use crate::views::{self, ActionResult, DaemonInfoView};

const HISTORY_PAGE: u32 = 50;

pub struct Live {
    pub store: ClientStore,
    pub session: SessionHandle,
    pub link: Link,
}

#[cfg(debug_assertions)]
fn dev_candidates(list: &mut Vec<PathBuf>) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    list.push(root.join("target/debug/s1-daemon"));
    list.push(root.join("target/release/s1-daemon"));
}

#[cfg(not(debug_assertions))]
fn dev_candidates(_list: &mut Vec<PathBuf>) {}

fn candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    {
        list.push(dir.join("s1-daemon"));
    }
    dev_candidates(&mut list);
    list
}

pub fn is_live() -> bool {
    STATE.with(|s| matches!(s.borrow().source, Source::Live(_)))
}

pub fn start() -> ActionResult {
    if is_live() {
        return ActionResult::ok();
    }
    let Some(home) = net::default_home() else {
        return ActionResult::failed("home_unknown");
    };
    let socket = std::env::var_os("S1_SOCKET")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| net::default_socket_path(&home));
    let program =
        net::find_program(&candidates(), "s1-daemon").unwrap_or_else(|| PathBuf::from("s1-daemon"));
    let config = SessionConfig {
        socket,
        launch: Some(DaemonLaunch::new(program, home)),
        client_name: "s1code".into(),
        client_version: env!("CARGO_PKG_VERSION").into(),
    };
    let (session, inbox) = net::channel();
    let (tx, rx) = mpsc::unbounded_channel();
    let thread = std::thread::Builder::new()
        .name("s1-session".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(net::run(config, inbox, tx));
        });
    if thread.is_err() {
        return ActionResult::failed("session_start_failed");
    }
    let previous = previous_threads();
    let generation = replace(Source::Live(Live {
        store: ClientStore::default(),
        session,
        link: Link::Connecting,
    }));
    publish_reset(previous);
    let watched: Vec<String> = SUBSCRIBERS.with(|s| {
        s.borrow()
            .items
            .keys()
            .map(|(_, thread)| thread.clone())
            .collect()
    });
    for thread in watched {
        watch(&thread);
    }
    spawn(pump(generation, rx));
    ActionResult::ok()
}

async fn pump(generation: u64, mut rx: mpsc::UnboundedReceiver<Update>) {
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        while let Ok(more) = rx.try_recv() {
            batch.push(more);
        }
        let Some((change, link_changed)) = apply(generation, batch) else {
            break;
        };
        if link_changed {
            post_environments();
        }
        publish(&change);
    }
}

fn apply(generation: u64, batch: Vec<Update>) -> Option<(FrameChange, bool)> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.generation != generation {
            return None;
        }
        let Source::Live(live) = &mut s.source else {
            return None;
        };
        let mut change = FrameChange::default();
        let mut link_changed = false;
        for update in batch {
            let next = match update {
                Update::Link(link) => {
                    link_changed |= live.link != link;
                    live.link = link;
                    continue;
                }
                Update::Snapshot(snapshot) => live.store.reset_env(snapshot),
                Update::Event(frame) => live.store.apply_frame(&frame),
                Update::Subscribed(thread, subscription) => {
                    live.store.apply_subscription(thread, subscription)
                }
            };
            change.merge(next);
        }
        Some((change, link_changed))
    })
}

fn with_live<T>(f: impl FnOnce(&mut Live) -> T) -> Option<T> {
    STATE.with(|s| match &mut s.borrow_mut().source {
        Source::Live(live) => Some(f(live)),
        _ => None,
    })
}

pub fn session() -> Option<SessionHandle> {
    with_live(|live| live.session.clone())
}

pub fn watch(thread_id: &str) {
    with_live(|live| {
        let id = ThreadId::from_raw(thread_id);
        let after = live
            .store
            .thread(&id)
            .map(|t| t.last_seq)
            .filter(|seq| *seq > 0);
        live.session.watch(id, after);
    });
}

pub fn unwatch(thread_id: &str) {
    with_live(|live| live.session.unwatch(ThreadId::from_raw(thread_id)));
}

fn failed(error: RpcError) -> ActionResult {
    ActionResult::failed(error.code.as_str())
}

fn done<T>(result: Result<T, RpcError>) -> ActionResult {
    match result {
        Ok(_) => ActionResult::ok(),
        Err(error) => failed(error),
    }
}

pub async fn create_project(session: SessionHandle, workspace_root: String) -> ActionResult {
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

fn optional(value: String) -> Option<String> {
    Some(value).filter(|v| !v.trim().is_empty())
}

pub struct NewThread {
    pub project_id: String,
    pub agent_id: String,
    pub permission_mode: String,
    pub model: String,
    pub effort: String,
    pub title: String,
}

pub async fn create_thread(session: SessionHandle, new: NewThread) -> ActionResult {
    let NewThread {
        project_id,
        agent_id,
        permission_mode,
        model,
        effort,
        title,
    } = new;
    let Some(mode) = PermissionMode::parse(&permission_mode) else {
        return ActionResult::failed("unknown_permission_mode");
    };
    let params = ThreadCreateParams {
        project_id: ProjectId::from_raw(project_id),
        agent_id,
        title: Some(title).filter(|t| !t.trim().is_empty()),
        permission_mode: Some(mode),
        model_id: optional(model),
        effort: optional(effort),
        interaction_mode: None,
    };
    match session.request::<ThreadCreate>(&params).await {
        Ok(thread) => ActionResult::with_id(thread.thread_id.to_string()),
        Err(error) => failed(error),
    }
}

pub async fn send_message(session: SessionHandle, thread_id: String, text: String) -> ActionResult {
    let params = MessageSendParams {
        thread_id: ThreadId::from_raw(thread_id),
        client_msg_id: ClientMsgId::new(),
        text,
    };
    match session.request::<MessageSend>(&params).await {
        Ok(accepted) => ActionResult::with_id(accepted.item_id.to_string()),
        Err(error) => failed(error),
    }
}

pub async fn cancel_run(session: SessionHandle, thread_id: String) -> ActionResult {
    done(
        session
            .request::<RunCancel>(&ThreadRef {
                thread_id: ThreadId::from_raw(thread_id),
            })
            .await,
    )
}

pub async fn fresh_context(session: SessionHandle, thread_id: String) -> ActionResult {
    done(
        session
            .request::<ThreadFreshContext>(&ThreadRef {
                thread_id: ThreadId::from_raw(thread_id),
            })
            .await,
    )
}

#[derive(Default)]
pub struct ThreadPatch {
    pub permission_mode: Option<PermissionMode>,
    pub title: Option<String>,
    pub archived: Option<bool>,
    pub model_id: Option<String>,
    pub effort: Option<String>,
}

pub async fn update_thread(
    session: SessionHandle,
    thread_id: String,
    patch: ThreadPatch,
) -> ActionResult {
    let params = ThreadUpdateParams {
        thread_id: ThreadId::from_raw(thread_id),
        title: patch.title,
        permission_mode: patch.permission_mode,
        model_id: patch.model_id,
        effort: patch.effort,
        agent_id: None,
        archived: patch.archived,
        interaction_mode: None,
    };
    done(session.request::<ThreadUpdate>(&params).await)
}

pub async fn delete_thread(session: SessionHandle, thread_id: String) -> ActionResult {
    done(
        session
            .request::<ThreadDelete>(&ThreadRef {
                thread_id: ThreadId::from_raw(thread_id),
            })
            .await,
    )
}

pub async fn update_settings(session: SessionHandle, patch: String) -> ActionResult {
    let Ok(params) = serde_json::from_str::<SettingsUpdateParams>(&patch) else {
        return ActionResult::failed("invalid_params");
    };
    done(session.request::<SettingsUpdate>(&params).await)
}

pub async fn refresh_agents(session: SessionHandle) -> ActionResult {
    done(session.request::<AgentRefresh>(&Empty {}).await)
}

pub async fn daemon_info(session: SessionHandle) -> Option<DaemonInfoView> {
    session
        .request::<DaemonInfoGet>(&Empty {})
        .await
        .ok()
        .map(|info| views::daemon_info(&info))
}

pub async fn update_project(
    session: SessionHandle,
    project_id: String,
    name: Option<String>,
    default_agent_id: Option<String>,
) -> ActionResult {
    let params = ProjectUpdateParams {
        project_id: ProjectId::from_raw(project_id),
        name,
        default_agent_id,
    };
    done(session.request::<ProjectUpdate>(&params).await)
}

pub async fn remove_project(session: SessionHandle, project_id: String) -> ActionResult {
    done(
        session
            .request::<ProjectRemove>(&ProjectRef {
                project_id: ProjectId::from_raw(project_id),
            })
            .await,
    )
}

pub async fn resolve(session: SessionHandle, request_id: String, decision: &str) -> ActionResult {
    let decision = match decision {
        "deny" => Decision::Deny,
        "allow_once" => Decision::AllowOnce,
        "allow_session" => Decision::AllowSession,
        _ => return ActionResult::failed("unknown_decision"),
    };
    let params = PermissionResolveParams {
        request_id: RequestId::from_raw(request_id),
        decision,
    };
    done(session.request::<PermissionResolve>(&params).await)
}

pub async fn answer_question(
    session: SessionHandle,
    thread_id: String,
    request_id: String,
    answers: Vec<views::AnswerView>,
) -> ActionResult {
    let params = QuestionAnswerParams {
        thread_id: ThreadId::from_raw(thread_id),
        request_id: RequestId::from_raw(request_id),
        answers: answers
            .into_iter()
            .map(|answer| (answer.question_id, answer.values))
            .collect(),
    };
    done(session.request::<QuestionAnswer>(&params).await)
}

pub async fn load_older(session: SessionHandle, thread_id: String) -> ActionResult {
    let id = ThreadId::from_raw(thread_id);
    let before = with_live(|live| {
        live.store
            .thread(&id)
            .filter(|t| t.has_more_before)
            .and_then(|t| t.item_ids().first().cloned())
    })
    .flatten();
    let Some(before_item) = before else {
        return ActionResult::ok();
    };
    let params = ThreadHistoryParams {
        thread_id: id.clone(),
        before_item,
        limit: HISTORY_PAGE,
    };
    match session.request::<ThreadHistory>(&params).await {
        Ok(page) => {
            let change =
                with_live(|live| live.store.prepend_history(&id, page.items, page.has_more));
            if let Some(change) = change {
                publish(&change);
            }
            ActionResult::ok()
        }
        Err(error) => failed(error),
    }
}

pub fn has_more(thread_id: &str) -> bool {
    with_live(|live| {
        live.store
            .thread(&ThreadId::from_raw(thread_id))
            .is_some_and(|t| t.has_more_before)
    })
    .unwrap_or(false)
}
