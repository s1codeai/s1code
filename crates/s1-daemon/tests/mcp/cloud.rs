use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::SystemCode;

use super::*;

struct Cloud {
    h: Harness,
    token: String,
    task: TaskId,
    child: ThreadId,
}

impl Cloud {
    async fn delegated(pace: Duration) -> Self {
        Self::delegated_to(pace, json!({})).await
    }

    async fn delegated_to(pace: Duration, target: Value) -> Self {
        let h = paced_harness(pace, PermissionMode::FullAccess).await;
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
