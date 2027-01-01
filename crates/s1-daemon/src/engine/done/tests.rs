use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use s1_protocol::event::{EnvEvent::ThreadUpserted, StopReason, ThreadEvent, TurnTrigger, Usage};
use s1_protocol::ids::{ClientMsgId, TurnId};
use s1_protocol::model::Organization;
use s1_protocol::permission::PermissionMode;
use s1_protocol::pull_request::{PullRequestState, ThreadPullRequestLink};
use s1_protocol::settings::{Settings, SettingsUpdateParams};
use s1_protocol::workstream::{Workstream, WorkstreamLook};
use s1_provider::{AgentRegistry, Env};

use super::*;
use crate::agent::launcher::Launcher;
use crate::clock::Clock;
use crate::forge::pull_requests::timestamp;
use crate::store::{NewMessage, Store, fixtures::new_thread};

const DAY: i64 = 86_400_000;

fn fixture() -> (Arc<Engine>, ThreadSummary) {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let launcher = Arc::new(Launcher::new(AgentRegistry::empty(), Env::new()));
    let engine = Engine::with_clock(
        store.clone(),
        launcher,
        "auto-done",
        Clock::fixed(UNIX_EPOCH + Duration::from_secs(864_000)),
    );
    let project = store
        .create_project("/project", "Project", None, 1)
        .unwrap();
    let thread = store
        .create_thread(new_thread(project.project_id), DAY)
        .unwrap();
    (engine, thread)
}

fn link(number: u32, merged_at: Option<i64>) -> ThreadPullRequestLink {
    serde_json::from_value(serde_json::json!({
        "host":"github.com", "repository":"example/repo", "number":number,
        "url":format!("https://github.com/example/repo/pull/{number}"),
        "source":"manual", "linked_at":timestamp(2 * DAY),
        "snapshot":{"state":if merged_at.is_some() {"merged"} else {"open"}, "title":"Review",
            "head_branch":"topic", "base_branch":"main", "is_draft":false,
            "synced_at":timestamp(4 * DAY), "merged_at":merged_at.map(timestamp)}
    }))
    .unwrap()
}

#[tokio::test(start_paused = true)]
async fn auto_done_reacts_to_settings_and_honors_put_back() {
    let (engine, thread) = fixture();
    let mut events = engine.hub().subscribe_env();
    engine.start_auto_done();
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_done_after_days: Some(Some(7.try_into().unwrap())),
            ..Default::default()
        })
        .await
        .unwrap();
    let seen = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Some(ThreadUpserted { thread }) = events.recv().await.unwrap().env_event() {
                break thread;
            }
        }
    })
    .await
    .unwrap();
    assert!(seen.organization.is_done());
    assert_eq!(seen.updated_at, thread.updated_at);
    let active = engine.write_done(&seen, false).unwrap();
    engine.auto_done(&active, &engine.settings()).unwrap();
    let saved = engine.store().thread(&thread.thread_id).unwrap();
    assert!(!saved.organization.is_done());
}

#[tokio::test(start_paused = true)]
async fn auto_done_requires_a_real_merge_after_the_last_request() {
    let (engine, mut thread) = fixture();
    let policy = Settings {
        sidebar_auto_done_on_merge: true,
        ..Settings::default()
    };
    thread.pull_requests = vec![link(1, Some(3 * DAY)), link(2, None)];
    assert!(!automatic::due(&thread, &policy, DAY, 10 * DAY));
    thread.pull_requests[1].snapshot = None;
    assert!(!automatic::due(&thread, &policy, DAY, 10 * DAY));
    thread.pull_requests[1] = link(2, Some(4 * DAY));
    assert!(automatic::due(&thread, &policy, DAY, 10 * DAY));
    thread.latest_user_message_at = Some(5 * DAY);
    assert!(!automatic::due(&thread, &policy, DAY, 10 * DAY));
    thread.latest_user_message_at = None;
    thread.pull_requests = vec![link(1, Some(DAY))];
    assert!(!automatic::due(&thread, &policy, DAY, 10 * DAY));
    thread.pull_requests[0].snapshot.as_mut().unwrap().state = PullRequestState::Closed;
    assert!(!automatic::due(&thread, &policy, DAY, 10 * DAY));
    let id = &thread.thread_id;
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_done_on_merge: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    engine
        .store()
        .update_pull_requests(id, |t| t.pull_requests = vec![link(1, Some(3 * DAY))])
        .unwrap();
    engine
        .auto_done(&engine.store().thread(id).unwrap(), &engine.settings())
        .unwrap();
    assert!(engine.store().thread(id).unwrap().organization.is_done());
    engine
        .store()
        .enqueue(
            id,
            &ClientMsgId::new(),
            NewMessage::text("Continue".to_owned()),
            10 * DAY,
        )
        .unwrap();
    assert!(!engine.store().thread(id).unwrap().organization.is_done());
}

#[tokio::test(start_paused = true)]
async fn a_project_is_never_done_by_itself() {
    let (engine, thread) = fixture();
    let id = &thread.thread_id;
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_done_after_days: Some(Some(1.try_into().unwrap())),
            sidebar_auto_done_on_merge: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    engine
        .store()
        .update_pull_requests(id, |t| t.pull_requests = vec![link(1, Some(3 * DAY))])
        .unwrap();
    let chat = engine.store().thread(id).unwrap();
    let stream = Workstream::new(WorkstreamLook::default(), PermissionMode::Auto);
    let project = ThreadSummary {
        workstream: Some(Box::new(stream)),
        ..chat.clone()
    };
    assert!(!engine.auto_done(&project, &engine.settings()).unwrap());
    assert!(!engine.store().thread(id).unwrap().organization.is_done());
    assert!(engine.auto_done(&chat, &engine.settings()).unwrap());
}

#[tokio::test(start_paused = true)]
async fn auto_done_does_not_race_active_threads_or_use_stale_rows() {
    let (engine, thread) = fixture();
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_done_after_days: Some(Some(7.try_into().unwrap())),
            ..Default::default()
        })
        .await
        .unwrap();
    let id = &thread.thread_id;
    let mut org = thread.organization.clone();
    org.pinned_at = Some(2 * DAY);
    let pinned = engine
        .store()
        .set_organization(id, &org, UpdatedAt::Keep, 2 * DAY)
        .unwrap();
    engine.auto_done(&thread, &engine.settings()).unwrap();
    engine.auto_done(&pinned, &engine.settings()).unwrap();
    assert_eq!(engine.store().thread(id).unwrap(), pinned);
    engine
        .store()
        .set_organization(id, &thread.organization, UpdatedAt::Keep, 2 * DAY)
        .unwrap();
    let current = engine.store().thread(id).unwrap();
    let turn = TurnId::new();
    engine
        .store()
        .start_turn(id, &turn, TurnTrigger::User, DAY)
        .unwrap();
    engine.auto_done(&current, &engine.settings()).unwrap();
    assert!(!engine.store().thread(id).unwrap().organization.is_done());
    engine
        .store()
        .end_turn(&turn, StopReason::EndTurn, Usage::default(), 9 * DAY)
        .unwrap();
    assert!(!engine.auto_done(&current, &engine.settings()).unwrap());
}

#[tokio::test(start_paused = true)]
async fn auto_done_keeps_watches_and_rechecks_the_policy_before_writing() {
    let (engine, thread) = fixture();
    let saved = engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_done_after_days: Some(Some(3.try_into().unwrap())),
            ..Default::default()
        })
        .await
        .unwrap();
    let id = &thread.thread_id;
    let open = link(1, None);
    let identity = open.identity.clone();
    engine
        .store()
        .update_pull_requests(id, |row| row.pull_requests.push(open))
        .unwrap();
    engine
        .set_pull_request_watch(id, identity.clone(), true, None, None)
        .unwrap();
    let watching = engine.store().thread(id).unwrap();
    assert!(automatic::due(&watching, &saved, DAY, 10 * DAY));
    assert!(!engine.auto_done(&watching, &saved).unwrap());
    assert!(
        engine.store().thread(id).unwrap().pull_requests[0]
            .watch
            .is_some()
    );
    engine
        .set_pull_request_watch(id, identity, false, None, None)
        .unwrap();
    let idle = engine.store().thread(id).unwrap();
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_done_after_days: Some(None),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!engine.auto_done(&idle, &saved).unwrap());
    assert!(!engine.store().thread(id).unwrap().organization.is_done());
}

#[test]
fn marking_done_clears_pins_and_snoozes() {
    let organization = Organization {
        pinned_at: Some(1),
        pin_order_key: Some("n".into()),
        snoozed_until: Some(10),
        snoozed_at: Some(2),
        ..Organization::default()
    };
    let mut done = organization;
    done.mark_done(5);
    assert!(done.is_done());
    assert_eq!(done.done_at, Some(5));
    assert_eq!(done.pinned_at, None);
    assert_eq!(done.snoozed_until, None);
}

#[test]
fn putting_a_done_thread_back_records_when_once() {
    let mut organization = Organization::default();
    organization.mark_done(5);
    assert!(organization.reopen(7));
    assert!(!organization.is_done());
    assert_eq!(organization.done_at, None);
    assert_eq!(organization.reopened_at, Some(7));
    assert!(!organization.reopen(9));
    assert_eq!(organization.reopened_at, Some(7));
}

async fn keep(engine: &Arc<Engine>, rules: serde_json::Value) {
    let update = serde_json::from_value(serde_json::json!({ "chat_retention": rules })).unwrap();
    engine.update_settings(update).await.unwrap();
}

fn archived_at(engine: &Engine, thread: &ThreadSummary) -> Option<i64> {
    let row = engine.store().thread(&thread.thread_id).unwrap();
    row.archived_at
}

#[tokio::test]
async fn done_chats_are_archived_by_default_and_deleted_only_on_request() {
    let (engine, thread) = fixture();
    let id = &thread.thread_id;
    let mut done = thread.organization.clone();
    done.mark_done(10 * DAY - 40 * DAY);
    engine
        .store()
        .set_organization(id, &done, UpdatedAt::Keep, DAY)
        .unwrap();
    engine.archive_done_chats().unwrap();
    assert!(archived_at(&engine, &thread).is_some_and(|at| at >= 10 * DAY));

    engine.delete_expired_chats().await.unwrap();
    assert!(engine.store().thread(id).is_ok());
    keep(&engine, serde_json::json!({"delete_after_days": 1})).await;
    engine.delete_expired_chats().await.unwrap();
    assert!(engine.store().thread(id).is_ok());

    let restored = engine
        .update_thread(&ThreadUpdateParams {
            archived: Some(false),
            ..ThreadUpdateParams::new(id.clone())
        })
        .await
        .unwrap();
    assert!(!restored.archived && !restored.organization.is_done());
    engine.archive_done_chats().unwrap();
    assert_eq!(archived_at(&engine, &thread), None);
}

#[tokio::test]
async fn never_archiving_leaves_old_done_chats_alone() {
    let (engine, thread) = fixture();
    keep(&engine, serde_json::json!({"archive_after_days": null})).await;
    let mut done = thread.organization.clone();
    done.mark_done(-100 * DAY);
    engine
        .store()
        .set_organization(&thread.thread_id, &done, UpdatedAt::Keep, DAY)
        .unwrap();
    engine.archive_done_chats().unwrap();
    assert_eq!(archived_at(&engine, &thread), None);
    for days in [0, 3651] {
        let update = serde_json::from_value(
            serde_json::json!({"chat_retention":{"delete_after_days":days}}),
        )
        .unwrap();
        assert!(engine.update_settings(update).await.is_err());
    }
}

#[tokio::test]
async fn deleting_an_archived_chat_takes_its_subagents_and_an_open_one_leaves_them() {
    let (engine, parent) = fixture();
    let store = engine.store();
    let subagent = || {
        let child = crate::store::NewThread {
            parent_thread_id: Some(parent.thread_id.clone()),
            ..new_thread(parent.project_id.clone())
        };
        store.create_thread(child, DAY).unwrap().thread_id
    };
    let hidden = subagent();
    let archive = ThreadUpdateParams {
        archived: Some(true),
        ..ThreadUpdateParams::new(parent.thread_id.clone())
    };
    engine.update_thread(&archive).await.unwrap();
    engine.delete_thread(&parent.thread_id).await.unwrap();
    assert!(store.thread(&hidden).is_err());

    let open = store
        .create_thread(new_thread(parent.project_id.clone()), DAY)
        .unwrap();
    let child = crate::store::NewThread {
        parent_thread_id: Some(open.thread_id.clone()),
        ..new_thread(parent.project_id.clone())
    };
    let child = store.create_thread(child, DAY).unwrap().thread_id;
    engine.delete_thread(&open.thread_id).await.unwrap();
    assert!(store.thread(&child).is_ok());
}

#[tokio::test(start_paused = true)]
async fn a_shorter_limit_archives_at_once_and_slims_what_it_archived() {
    let (engine, thread) = fixture();
    let id = &thread.thread_id;
    let store = engine.store();
    let event = ThreadEvent::TurnProgress {
        turn_id: TurnId::new(),
        model_id: None,
        stream_ms: 1,
        stream_tokens: 1,
    };
    let last = store.append(id, &event, DAY).unwrap();
    let mut done = thread.organization.clone();
    done.mark_done(5 * DAY);
    store
        .set_organization(id, &done, UpdatedAt::Keep, DAY)
        .unwrap();
    let mut events = engine.hub().subscribe_env();
    engine.start_chat_retention();
    keep(&engine, serde_json::json!({"archive_after_days": 1})).await;
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Some(ThreadUpserted { thread }) = events.recv().await.unwrap().env_event()
                && thread.archived_at.is_some()
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    while !store.unpruned().unwrap().is_empty() {
        tokio::task::yield_now().await;
    }
    assert!(store.replay(id, last - 1, 10).unwrap().is_none());
}
