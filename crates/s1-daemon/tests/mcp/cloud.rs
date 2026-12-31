use s1_protocol::ErrorCode;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::SystemCode;
use s1_protocol::ops::{
    ThreadDelete, ThreadRef, ViewedImageParams, ViewedImageRead, WorkspaceFileParams,
    WorkspaceFileRead,
};
use s1_protocol::rpc::{Op, Request};

use super::*;

struct Cloud {
    h: Harness,
    token: String,
    task: TaskId,
    child: ThreadId,
    home: tempfile::TempDir,
}

impl Cloud {
    async fn delegated(pace: Duration) -> Self {
        Self::delegated_to(pace, json!({})).await
    }

    async fn delegated_to(pace: Duration, target: Value) -> Self {
        let h = paced_harness(pace, PermissionMode::FullAccess).await;
        let home = with_home(&h);
        start_parent_turn(&h).await;
        let token = token(&h);
        let started = call(
            &h,
            &token,
            "delegate_task",
            json!({ "task": "Check the build on macOS", "isolation": "cloud", "target": target }),
        )
        .await;
        let id = |key: &str| started[key].as_str().unwrap().to_owned();
        Self {
            task: TaskId::from_raw(id("taskId")),
            child: ThreadId::from_raw(id("childThreadId")),
            token,
            home,
            h,
        }
    }

    async fn until(&self, reached: impl Fn(&Store) -> bool) {
        let mut frames = self.h.engine.hub().subscribe_env();
        let store = self.h.engine.store().clone();
        until_published(&mut frames, || reached(&store)).await;
    }

    async fn until_working(&self) {
        let mut frames = self.h.engine.hub().subscribe_thread(&self.child);
        let store = self.h.engine.store().clone();
        until_published(&mut frames, || {
            store
                .timeline(&self.child)
                .unwrap()
                .iter()
                .any(|item| !matches!(item.body, ItemBody::UserMsg { .. }))
        })
        .await;
    }

    async fn ask<O: Op>(&self, params: &O::Params) -> Result<O::Output, ErrorCode> {
        let request = Request::new::<O>("1", params).unwrap();
        let reply = self.h.engine.handle(&request).await;
        reply
            .map(|value| serde_json::from_value(value).unwrap())
            .map_err(|error| error.code)
    }

    async fn read(&self, thread_id: &ThreadId, path: &str) -> Result<String, ErrorCode> {
        let params = WorkspaceFileParams {
            thread_id: thread_id.clone(),
            path: path.into(),
        };
        self.ask::<WorkspaceFileRead>(&params)
            .await
            .map(|file| file.text)
    }

    fn status(&self) -> DelegationStatus {
        self.h
            .engine
            .store()
            .task(&self.task)
            .unwrap()
            .unwrap()
            .status
    }

    fn notices(&self, wanted: SystemCode) -> usize {
        self.h
            .engine
            .store()
            .timeline(&self.child)
            .unwrap()
            .iter()
            .filter(|item| matches!(item.body, ItemBody::System { code, .. } if code == wanted))
            .count()
    }
}

#[tokio::test]
async fn a_cloud_task_is_a_child_thread_with_a_page_and_a_result() {
    let cloud = Cloud::delegated(Duration::from_millis(5)).await;
    cloud
        .until(|store| {
            store
                .thread(&cloud.child)
                .unwrap()
                .cloud
                .is_some_and(|run| run.url.is_some_and(|url| url.starts_with("https://")))
        })
        .await;
    cloud
        .until(|store| {
            let task = store.task(&cloud.task).unwrap().unwrap();
            task.completion_delivery == Some(CompletionDelivery::Delivered)
        })
        .await;
    let status = call(
        &cloud.h,
        &cloud.token,
        "task_status",
        json!({ "taskId": cloud.task }),
    )
    .await;
    assert_eq!(status["status"], "completed");
    assert!(status["summary"].is_string());
}

#[tokio::test]
async fn children_work_in_the_checkout_of_the_chat_that_sent_them_out() {
    let h = paced_harness(Duration::from_millis(40), PermissionMode::FullAccess).await;
    let checkout = tempfile::tempdir().unwrap();
    git(checkout.path(), &["init", "-q", "-b", "feature/panel"]).await;
    let path = checkout.path().to_str().unwrap();
    let store = h.engine.store().clone();
    store
        .set_worktree(&h.thread.thread_id, path, Some("feature/panel"))
        .unwrap();
    start_parent_turn(&h).await;
    let token = token(&h);
    for isolation in ["shared", "cloud"] {
        let started = call(
            &h,
            &token,
            "delegate_task",
            json!({ "task": "Check the panel", "isolation": isolation }),
        )
        .await;
        let child = ThreadId::from_raw(started["childThreadId"].as_str().unwrap());
        let child = store.thread(&child).unwrap();
        assert_eq!(child.worktree_path.as_deref(), Some(path), "{isolation}");
        assert_eq!(child.branch.as_deref(), Some("feature/panel"));
    }
}

#[tokio::test]
async fn a_failed_child_wakes_its_parent_with_the_reason() {
    let model = json!({ "model": "auth" });
    let cloud = Cloud::delegated_to(Duration::from_millis(40), model).await;
    let mut frames = cloud
        .h
        .engine
        .hub()
        .subscribe_thread(&cloud.h.thread.thread_id);
    let store = cloud.h.engine.store().clone();
    until_published(&mut frames, || {
        let told = store.timeline(&cloud.h.thread.thread_id).unwrap();
        told.iter().any(|item| {
            matches!(&item.body, ItemBody::UserMsg { text, .. }
                if text.contains("[failed]:") && text.ends_with("Sign in to continue"))
        })
    })
    .await;
}

#[tokio::test]
async fn a_cloud_task_that_never_started_says_why_and_what_to_do() {
    let model = json!({ "model": "cloud-refused" });
    let cloud = Cloud::delegated_to(Duration::ZERO, model).await;
    cloud.until(|_| cloud.status().is_terminal()).await;
    let reason = "branch \"feature/panel\" is not on origin";
    let status = call(
        &cloud.h,
        &cloud.token,
        "task_status",
        json!({ "taskId": cloud.task }),
    )
    .await;
    assert_eq!(status["status"], "failed");
    let summary = status["summary"].as_str().unwrap();
    assert!(summary.starts_with(reason), "{summary}");
    assert!(summary.contains("Do not start it from a shell or a browser instead."));
    let read = call(
        &cloud.h,
        &cloud.token,
        "s1_thread_read",
        json!({ "threadId": cloud.child, "view": "activity" }),
    )
    .await;
    let texts: Vec<_> = read["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["text"].as_str())
        .collect();
    assert!(
        texts.iter().any(|text| text.starts_with(reason)),
        "{texts:?}"
    );
}

#[tokio::test]
async fn a_cloud_task_outlives_a_daemon_restart() {
    let cloud = Cloud::delegated(Duration::from_millis(40)).await;
    cloud.until_working().await;
    cloud.h.engine.shutdown().await;
    cloud.h.engine.recover().unwrap();
    assert!(!cloud.status().is_terminal());
    cloud.until(|_| cloud.status().is_terminal()).await;

    assert_eq!(cloud.status(), DelegationStatus::Completed);
    let store = cloud.h.engine.store();
    assert_eq!(store.runs(&cloud.child).unwrap().len(), 1);
    assert_eq!(cloud.notices(SystemCode::Interrupted), 0);
    assert!(
        store
            .timeline(&cloud.child)
            .unwrap()
            .iter()
            .all(|item| item.status.is_terminal())
    );
}

#[tokio::test]
async fn cancelling_a_cloud_task_stops_it() {
    let cloud = Cloud::delegated(Duration::from_millis(40)).await;
    cloud.until_working().await;
    call(
        &cloud.h,
        &cloud.token,
        "task_cancel",
        json!({ "taskId": cloud.task }),
    )
    .await;
    cloud.until(|_| cloud.status().is_terminal()).await;
    assert_eq!(cloud.status(), DelegationStatus::Cancelled);
}

#[tokio::test]
async fn a_message_joins_the_turn_the_cloud_agent_is_working_on() {
    let cloud = Cloud::delegated_to(Duration::from_millis(5), json!({ "model": "steer" })).await;
    cloud.until_working().await;
    let sent = call(
        &cloud.h,
        &cloud.token,
        "s1_thread_send",
        json!({ "threadId": cloud.child, "message": "Look at the linker first", "mode": "steer" }),
    )
    .await;
    assert_eq!(sent["delivery"], "steered", "{sent}");
    cloud.until(|_| cloud.status().is_terminal()).await;
    let store = cloud.h.engine.store();
    let runs = store.runs(&cloud.child).unwrap();
    assert_eq!(runs.len(), 1);
    assert!(store.timeline(&cloud.child).unwrap().iter().any(|item| {
        item.turn_id == runs[0].turn_id
            && matches!(&item.body, ItemBody::UserMsg { text, .. } if text == "Look at the linker first")
    }));
}

#[tokio::test]
async fn cloud_tasks_need_a_provider_with_cloud_agents_and_full_access() {
    let h = paced_harness(Duration::ZERO, PermissionMode::Auto).await;
    start_parent_turn(&h).await;
    let token = token(&h);
    let refused = call(
        &h,
        &token,
        "delegate_task",
        json!({ "task": "Check the build", "isolation": "cloud" }),
    )
    .await;
    assert!(
        refused.to_string().contains("needs a full-access thread"),
        "{refused}"
    );
    let listed = call(&h, &token, "orchestrator_capabilities", json!({})).await;
    assert_eq!(
        listed["providers"][0]["isolations"],
        json!(["shared", "worktree", "cloud"])
    );
}

#[tokio::test]
async fn a_follow_up_continues_the_same_cloud_agent() {
    let cloud = Cloud::delegated(Duration::from_millis(5)).await;
    cloud.until(|_| cloud.status().is_terminal()).await;
    let store = cloud.h.engine.store().clone();
    let page = store.thread(&cloud.child).unwrap().cloud;
    let session = store.agent_session(&cloud.child).unwrap();
    assert!(session.is_some());

    cloud
        .h
        .engine
        .send_message(
            &cloud.child,
            &ClientMsgId::from_raw("follow-up"),
            s1_daemon::store::NewMessage::text("And on Windows?"),
        )
        .unwrap();
    cloud
        .until(|store| {
            let runs = store.runs(&cloud.child).unwrap();
            runs.len() == 2 && runs[1].ended_at.is_some()
        })
        .await;
    assert_eq!(store.agent_session(&cloud.child).unwrap(), session);
    assert_eq!(store.thread(&cloud.child).unwrap().cloud, page);
    assert!(store.transfers_touching(&cloud.child).unwrap().is_empty());
}

#[tokio::test]
async fn files_of_the_cloud_machine_open_from_their_local_copies() {
    let cloud = Cloud::delegated_to(Duration::ZERO, json!({ "model": "cloud-files" })).await;
    cloud.until(|_| cloud.status().is_terminal()).await;
    let parent = &cloud.h.thread.thread_id;
    for thread in [&cloud.child, parent] {
        let report = cloud.read(thread, "/opt/cursor/artifacts/report.md").await;
        assert!(report.unwrap().starts_with("# Connection report"));
    }
    let nested = cloud.read(&cloud.child, "artifacts/report.html").await;
    assert!(nested.unwrap().contains("Parser report"));

    let looked_at = cloud
        .h
        .engine
        .store()
        .timeline(&cloud.child)
        .unwrap()
        .into_iter()
        .find(|item| item.viewed_image().is_some())
        .unwrap();
    let image = cloud
        .ask::<ViewedImageRead>(&ViewedImageParams {
            thread_id: cloud.child.clone(),
            item_id: looked_at.item_id,
        })
        .await
        .unwrap();
    assert_eq!(image.mime_type, "image/png");
}

#[tokio::test]
async fn a_path_of_the_cloud_machine_never_opens_this_machines_file() {
    let cloud = Cloud::delegated_to(Duration::ZERO, json!({ "model": "cloud-files" })).await;
    cloud.until(|_| cloud.status().is_terminal()).await;
    let here = cloud.home.path().join("here.md");
    std::fs::write(&here, "local").unwrap();
    for path in [
        here.to_str().unwrap(),
        "/opt/cursor/artifacts/connection_test.mp4",
        "/opt/cursor/artifacts/../../../here.md",
        "~/here.md",
    ] {
        let read = cloud.read(&cloud.child, path).await;
        assert_eq!(read, Err(ErrorCode::NotFound), "{path}");
    }
}

#[tokio::test]
async fn a_result_says_where_the_copies_are_and_deleting_the_chat_removes_them() {
    let cloud = Cloud::delegated_to(Duration::ZERO, json!({ "model": "cloud-files" })).await;
    cloud.until(|_| cloud.status().is_terminal()).await;
    let copies = cloud
        .home
        .path()
        .join("cloud-files")
        .join(cloud.child.as_str());
    let status = call(
        &cloud.h,
        &cloud.token,
        "task_status",
        json!({ "taskId": cloud.task }),
    )
    .await;
    let summary = status["summary"].as_str().unwrap();
    assert!(summary.contains(copies.to_str().unwrap()), "{summary}");
    assert!(copies.join("opt/cursor/artifacts/report.md").is_file());

    let deleted = ThreadRef {
        thread_id: cloud.child.clone(),
    };
    cloud.ask::<ThreadDelete>(&deleted).await.unwrap();
    assert!(!copies.exists());
}
