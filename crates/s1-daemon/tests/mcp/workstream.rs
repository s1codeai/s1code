use s1_protocol::ErrorCode;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::model::ThreadStatus;
use s1_protocol::model_selection::ModelSelection;
use s1_protocol::ops::{
    MessageSend, MessageSendParams, RunCancel, ThreadCreateParams, ThreadDelete, ThreadRef,
    WorkspaceStrategy, WorkstreamCreate, WorkstreamUpdate,
};
use s1_protocol::rpc::{Op, Request};
use s1_protocol::workstream::{
    WorkstreamChange, WorkstreamColor, WorkstreamCreateParams, WorkstreamLook,
    WorkstreamUpdateParams,
};

use super::*;

#[path = "workstream/asks.rs"]
mod asks;
#[path = "workstream/feed.rs"]
mod feed;
#[path = "workstream/lead.rs"]
mod lead;
#[path = "workstream/opening.rs"]
mod opening;
#[path = "workstream/shared.rs"]
mod shared;
#[path = "workstream/tasks.rs"]
mod tasks;
#[path = "workstream/weight.rs"]
mod weight;

const BLOCKED: &str = "inbox-question";

async fn ask<O: Op>(engine: &Arc<Engine>, params: &O::Params) -> Result<O::Output, ErrorCode> {
    let request = Request::new::<O>("1", params).unwrap();
    engine
        .handle(&request)
        .await
        .map(|value| serde_json::from_value(value).unwrap())
        .map_err(|error| error.code)
}

async fn head(dir: &std::path::Path) -> String {
    let output = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .await
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

struct Project {
    h: Harness,
    token: String,
    home: tempfile::TempDir,
}

fn with_project_home(h: &Harness) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    h.engine.set_paths(DaemonPaths {
        home: canonicalize(home.path()).unwrap(),
        ..Default::default()
    });
    home
}

fn message(thread: &ThreadId, text: &str) -> MessageSendParams {
    MessageSendParams {
        follow_up: None,
        thread_id: thread.clone(),
        client_msg_id: ClientMsgId::new(),
        text: text.into(),
        title_seed: None,
        fresh_context: false,
        context: None,
        attachments: Vec::new(),
    }
}

impl Project {
    async fn new(mode: PermissionMode) -> Self {
        Self::paced(Duration::from_millis(20), mode).await
    }

    async fn paced(pace: Duration, mode: PermissionMode) -> Self {
        let mut h = paced_harness(pace, mode).await;
        let home = with_project_home(&h);
        h.thread = create(&h, mode, "project-1").await.unwrap();
        start_parent_turn(&h).await;
        let token = token(&h);
        Self { h, token, home }
    }

    fn id(&self) -> &ThreadId {
        &self.h.thread.thread_id
    }

    async fn until_shown(&self, reached: impl Fn(&Store) -> bool) {
        let mut events = self.h.engine.hub().subscribe_env();
        let store = self.h.engine.store().clone();
        until_published(&mut events, || reached(&store)).await;
    }

    async fn change(&self, change: WorkstreamChange) -> Result<ThreadSummary, ErrorCode> {
        ask::<WorkstreamUpdate>(
            &self.h.engine,
            &WorkstreamUpdateParams {
                thread_id: self.h.thread.thread_id.clone(),
                change,
            },
        )
        .await
    }

    async fn send_out(&self, role: &str) -> (TaskId, ThreadId) {
        let started = call(
            &self.h,
            &self.token,
            "delegate_task",
            json!({ "task": "Pick storage", "role": role, "target": { "model": BLOCKED } }),
        )
        .await;
        let id = |key: &str| {
            started[key]
                .as_str()
                .unwrap_or_else(|| panic!("{started}"))
                .to_owned()
        };
        (
            TaskId::from_raw(id("taskId")),
            ThreadId::from_raw(id("childThreadId")),
        )
    }

    fn thread(&self, id: &ThreadId) -> ThreadSummary {
        self.h.engine.store().thread(id).unwrap()
    }

    async fn until(&self, reached: impl Fn(&Store) -> bool) {
        let mut changes = self.h.engine.notices().subscribe();
        let store = self.h.engine.store().clone();
        until_noticed(&mut changes, || reached(&store)).await;
    }

    async fn until_asking(&self, child: &ThreadId) {
        self.until(|store| store.thread(child).unwrap().pending_request.is_some())
            .await;
    }
}

async fn create(
    h: &Harness,
    mode: PermissionMode,
    command: &str,
) -> Result<ThreadSummary, ErrorCode> {
    ask::<WorkstreamCreate>(&h.engine, &creation(h, mode, command)).await
}

fn creation(h: &Harness, mode: PermissionMode, command: &str) -> WorkstreamCreateParams {
    WorkstreamCreateParams {
        command_id: ClientMsgId::from_raw(command),
        create: ThreadCreateParams {
            workspace_strategy: None,
            project_id: h.thread.project_id.clone(),
            agent_id: "fake".into(),
            title: Some("Speed up launch".into()),
            permission_mode: Some(mode),
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        },
        look: WorkstreamLook {
            icon: Some("bolt".into()),
            color: Some(WorkstreamColor::Blue),
        },
        fallback_model: None,
        goal: None,
        opening: None,
    }
}

#[tokio::test]
async fn a_project_is_a_thread_with_its_own_settings() {
    let h = paced_harness(Duration::ZERO, PermissionMode::Auto).await;
    let made = create(&h, PermissionMode::Auto, "one").await.unwrap();
    let again = create(&h, PermissionMode::Auto, "one").await.unwrap();
    assert_eq!(made.thread_id, again.thread_id);
    let stream = again.workstream.unwrap();
    assert_eq!(stream.look.icon.as_deref(), Some("bolt"));
    assert_eq!(stream.child_permission, PermissionMode::Auto);
    assert_eq!(stream.child_limit, 3);
    assert!(!stream.paused);

    let in_worktree = WorkstreamCreateParams {
        create: ThreadCreateParams {
            workspace_strategy: Some(WorkspaceStrategy::Worktree {
                base_ref: "main".into(),
                branch: None,
                start_from_origin: None,
            }),
            ..creation(&h, PermissionMode::Auto, "two").create
        },
        ..creation(&h, PermissionMode::Auto, "two")
    };
    let refused = ask::<WorkstreamCreate>(&h.engine, &in_worktree).await;
    assert_eq!(refused.unwrap_err(), ErrorCode::InvalidParams);

    let change = |id: &ThreadId, change: WorkstreamChange| WorkstreamUpdateParams {
        thread_id: id.clone(),
        change,
    };
    let model = ModelSelection {
        agent_id: "fake".into(),
        ..Default::default()
    };
    let changed = ask::<WorkstreamUpdate>(
        &h.engine,
        &change(&made.thread_id, WorkstreamChange::ChildModel(Some(model))),
    )
    .await
    .unwrap();
    let stream = changed.workstream.unwrap();
    assert_eq!(stream.child_model.unwrap().agent_id, "fake");
    assert_eq!(stream.look.icon.as_deref(), Some("bolt"));
    for (id, bad, code) in [
        (
            &made.thread_id,
            WorkstreamChange::ChildLimit(0),
            ErrorCode::InvalidParams,
        ),
        (
            &made.thread_id,
            WorkstreamChange::ChildModel(Some(ModelSelection {
                agent_id: "nope".into(),
                ..Default::default()
            })),
            ErrorCode::AgentNotFound,
        ),
        (
            &h.thread.thread_id,
            WorkstreamChange::Paused(true),
            ErrorCode::NotFound,
        ),
    ] {
        let refused = ask::<WorkstreamUpdate>(&h.engine, &change(id, bad)).await;
        assert_eq!(refused.unwrap_err(), code);
    }
}

#[tokio::test]
async fn chats_past_the_limit_wait_for_a_slot() {
    let p = Project::new(PermissionMode::FullAccess).await;
    p.change(WorkstreamChange::ChildLimit(2)).await.unwrap();
    let (first, first_chat) = p.send_out("review").await;
    let (_, second_chat) = p.send_out("review").await;
    let (third, third_chat) = p.send_out("review").await;
    p.until_asking(&first_chat).await;
    p.until_asking(&second_chat).await;
    let waiting = p.thread(&third_chat);
    assert!(waiting.awaiting_slot);
    assert_eq!(waiting.status, ThreadStatus::Idle);
    assert!(p.h.engine.store().runs(&third_chat).unwrap().is_empty());

    let cancelled = call(
        &p.h,
        &p.token,
        "task_cancel",
        json!({ "taskId": first.as_str() }),
    )
    .await;
    assert!(cancelled["status"].is_string(), "{cancelled}");
    p.until_asking(&third_chat).await;
    assert!(!p.thread(&third_chat).awaiting_slot);

    let (fourth, fourth_chat) = p.send_out("review").await;
    p.change(WorkstreamChange::ChildLimit(3)).await.unwrap();
    p.until_asking(&fourth_chat).await;
    let store = p.h.engine.store();
    for task in [&third, &fourth] {
        let status = store.task(task).unwrap().unwrap().status;
        assert_eq!(status, DelegationStatus::Starting);
    }
}

#[tokio::test]
async fn one_chat_at_a_time_edits_the_shared_folder() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let (first, first_chat) = p.send_out("implementation").await;
    let (_, second_chat) = p.send_out("implementation").await;
    let (_, reader) = p.send_out("research").await;
    p.until_asking(&first_chat).await;
    p.until_asking(&reader).await;
    assert!(p.thread(&second_chat).awaiting_slot);
    call(
        &p.h,
        &p.token,
        "task_cancel",
        json!({ "taskId": first.as_str() }),
    )
    .await;
    p.until_asking(&second_chat).await;
}

#[tokio::test]
async fn a_paused_project_starts_nothing_until_it_resumes() {
    let p = Project::new(PermissionMode::FullAccess).await;
    p.change(WorkstreamChange::Paused(true)).await.unwrap();
    let (_, held) = p.send_out("review").await;
    let (_, asked) = p.send_out("review").await;
    ask::<MessageSend>(&p.h.engine, &message(&asked, "Start with this one"))
        .await
        .unwrap();
    p.until_asking(&asked).await;
    assert!(p.thread(&held).awaiting_slot);
    p.change(WorkstreamChange::Paused(false)).await.unwrap();
    p.until_asking(&held).await;
}

#[tokio::test]
async fn stopping_a_project_leaves_its_chats_running() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let (task, chat) = p.send_out("review").await;
    p.until_asking(&chat).await;
    let project = ThreadRef {
        thread_id: p.h.thread.thread_id.clone(),
    };
    ask::<RunCancel>(&p.h.engine, &project).await.unwrap();
    until_run_ended(&p.h, &p.h.thread.thread_id).await;
    let row = p.h.engine.store().task(&task).unwrap().unwrap();
    assert!(!row.status.is_terminal());
    assert!(p.thread(&chat).pending_request.is_some());

    let child = ThreadRef {
        thread_id: chat.clone(),
    };
    ask::<RunCancel>(&p.h.engine, &child).await.unwrap();
    p.until(|store| store.task(&task).unwrap().unwrap().status.is_terminal())
        .await;
}

#[tokio::test]
async fn deleting_a_project_deletes_its_chats() {
    let p = Project::new(PermissionMode::FullAccess).await;
    let (_, asking) = p.send_out("review").await;
    p.until_asking(&asking).await;
    p.change(WorkstreamChange::Paused(true)).await.unwrap();
    let (_, waiting) = p.send_out("review").await;
    let other = sibling(&p.h);
    let project = ThreadRef {
        thread_id: p.h.thread.thread_id.clone(),
    };
    ask::<ThreadDelete>(&p.h.engine, &project).await.unwrap();
    let store = p.h.engine.store();
    for gone in [&project.thread_id, &asking, &waiting] {
        assert!(store.thread(gone).is_err());
    }
    assert!(store.thread(&other.thread_id).is_ok());
}

#[tokio::test]
async fn stopping_a_waiting_chat_reports_it_as_cancelled() {
    let p = Project::new(PermissionMode::FullAccess).await;
    p.change(WorkstreamChange::Paused(true)).await.unwrap();
    let (task, chat) = p.send_out("review").await;
    let child = ThreadRef {
        thread_id: chat.clone(),
    };
    ask::<RunCancel>(&p.h.engine, &child).await.unwrap();
    p.until(|store| {
        store.task(&task).unwrap().unwrap().completion_delivery
            == Some(CompletionDelivery::Delivered)
    })
    .await;
    let row = p.h.engine.store().task(&task).unwrap().unwrap();
    assert_eq!(row.status, DelegationStatus::Cancelled);
    assert!(!p.thread(&chat).awaiting_slot);
    assert!(p.h.engine.store().queued(&chat).unwrap().is_empty());
}

#[tokio::test]
async fn chats_use_the_permission_and_model_chosen_for_the_project() {
    let p = Project::new(PermissionMode::ApprovalRequired).await;
    let model = ModelSelection {
        agent_id: "fake".into(),
        model_id: BLOCKED.into(),
        ..Default::default()
    };
    p.change(WorkstreamChange::ChildModel(Some(model)))
        .await
        .unwrap();
    let wider = json!({ "task": "x", "runtimeMode": "full-access" });
    let refused = call(&p.h, &p.token, "delegate_task", wider.clone()).await;
    assert_eq!(refused["code"], "runtime_mode_escalation_denied");
    p.change(WorkstreamChange::ChildPermission(PermissionMode::Auto))
        .await
        .unwrap();
    let refused = call(&p.h, &p.token, "delegate_task", wider).await;
    assert_eq!(refused["code"], "runtime_mode_escalation_denied");
    let started = call(&p.h, &p.token, "delegate_task", json!({ "task": "x" })).await;
    assert_eq!(started["model"], BLOCKED, "{started}");
    let chat = ThreadId::from_raw(started["childThreadId"].as_str().unwrap());
    assert_eq!(p.thread(&chat).permission_mode, PermissionMode::Auto);
    p.until_asking(&chat).await;
    let read = json!({ "threadId": chat.as_str() });
    let read = call(&p.h, &p.token, "s1_thread_read", read).await;
    assert_eq!(read["thread"]["threadId"], chat.as_str(), "{read}");
}

#[tokio::test]
async fn a_worktree_is_made_only_when_its_chat_starts() {
    let p = Project::paced(Duration::from_millis(400), PermissionMode::FullAccess).await;
    let store = p.h.engine.store().clone();
    let root = std::path::PathBuf::from(
        &store
            .project(&p.h.thread.project_id)
            .unwrap()
            .workspace_root,
    );
    git(&root, &["init", "-q", "-b", "main"]).await;
    let commit = async |message: &str| {
        let user = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let rest = ["commit", "-q", "--allow-empty", "-m", message];
        git(&root, &[&user[..], &rest[..]].concat()).await;
        head(&root).await
    };
    commit("first").await;
    p.change(WorkstreamChange::Paused(true)).await.unwrap();
    let started = call(
        &p.h,
        &p.token,
        "delegate_task",
        json!({ "task": "Pick storage", "isolation": "worktree", "target": { "model": BLOCKED } }),
    )
    .await;
    let chat = ThreadId::from_raw(started["childThreadId"].as_str().unwrap());
    let waiting = p.thread(&chat);
    assert!(waiting.awaiting_slot);
    assert!(waiting.worktree_path.is_none());
    let newest = commit("second").await;
    p.change(WorkstreamChange::Paused(false)).await.unwrap();
    p.until_asking(&chat).await;
    let path = std::path::PathBuf::from(p.thread(&chat).worktree_path.unwrap());
    assert_eq!(head(&path).await, newest);

    p.change(WorkstreamChange::Paused(true)).await.unwrap();
    let dropped = call(
        &p.h,
        &p.token,
        "delegate_task",
        json!({ "task": "Pick storage", "isolation": "worktree", "target": { "model": BLOCKED } }),
    )
    .await;
    let dropped = ThreadId::from_raw(dropped["childThreadId"].as_str().unwrap());
    let child = ThreadRef {
        thread_id: dropped.clone(),
    };
    ask::<ThreadDelete>(&p.h.engine, &child).await.unwrap();
    assert!(store.thread(&dropped).is_err());
}

#[tokio::test]
async fn waiting_chats_survive_a_daemon_restart() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness_in(
        store.clone(),
        dir,
        Duration::from_millis(20),
        PermissionMode::FullAccess,
    )
    .await;
    h.thread = create(&h, PermissionMode::FullAccess, "project-1")
        .await
        .unwrap();
    start_parent_turn(&h).await;
    let p = Project {
        token: token(&h),
        home: with_project_home(&h),
        h,
    };
    p.change(WorkstreamChange::ChildLimit(1)).await.unwrap();
    let (running, running_chat) = p.send_out("review").await;
    let (_, waiting_chat) = p.send_out("review").await;
    p.until_asking(&running_chat).await;

    let engine = Engine::new(
        store.clone(),
        common::fake_launcher(Duration::from_millis(20)),
        "test",
    );
    engine.refresh_agents().await;
    engine.recover().unwrap();
    let interrupted = store.task(&running).unwrap().unwrap();
    assert_eq!(interrupted.status, DelegationStatus::Interrupted);
    assert!(store.thread(&waiting_chat).unwrap().awaiting_slot);
    let mut changes = engine.notices().subscribe();
    engine.start_mcp().await.unwrap();
    until_noticed(&mut changes, || {
        store
            .thread(&waiting_chat)
            .unwrap()
            .pending_request
            .is_some()
    })
    .await;
}
