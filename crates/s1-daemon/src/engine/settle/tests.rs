use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use s1_protocol::event::{EnvEvent::ThreadUpserted, StopReason, TurnTrigger, Usage};
use s1_protocol::ids::{ClientMsgId, TurnId};
use s1_protocol::model::Organization;
use s1_protocol::pull_request::{PullRequestState, ThreadPullRequestLink};
use s1_protocol::settings::{Settings, SettingsUpdateParams};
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
async fn auto_settlement_reacts_to_settings_and_honors_put_back() {
    let (engine, thread) = fixture();
    let mut events = engine.hub().subscribe_env();
    engine.start_auto_settlement();
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_settle_after_days: Some(Some(7.try_into().unwrap())),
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
    assert!(seen.organization.settled());
    assert_eq!(seen.updated_at, thread.updated_at);
    let active = engine.write_settled(&seen, false).unwrap();
    engine.auto_settle(&active, &engine.settings()).unwrap();
    let saved = engine.store().thread(&thread.thread_id).unwrap();
    assert!(!saved.organization.settled());
}

#[tokio::test(start_paused = true)]
async fn auto_settlement_requires_a_real_merge_after_the_last_request() {
    let (engine, mut thread) = fixture();
    let policy = Settings {
        sidebar_auto_settle_on_merge: true,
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
            sidebar_auto_settle_on_merge: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    engine
        .store()
        .update_pull_requests(id, |t| t.pull_requests = vec![link(1, Some(3 * DAY))])
        .unwrap();
    engine
        .auto_settle(&engine.store().thread(id).unwrap(), &engine.settings())
        .unwrap();
    assert!(engine.store().thread(id).unwrap().organization.settled());
    engine
        .store()
        .enqueue(
            id,
            &ClientMsgId::new(),
            NewMessage::text("Continue".to_owned()),
            10 * DAY,
        )
        .unwrap();
    assert!(!engine.store().thread(id).unwrap().organization.settled());
}

#[tokio::test(start_paused = true)]
async fn auto_settlement_does_not_race_active_threads_or_use_stale_rows() {
    let (engine, thread) = fixture();
    engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_settle_after_days: Some(Some(7.try_into().unwrap())),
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
    engine.auto_settle(&thread, &engine.settings()).unwrap();
    engine.auto_settle(&pinned, &engine.settings()).unwrap();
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
    engine.auto_settle(&current, &engine.settings()).unwrap();
    assert!(!engine.store().thread(id).unwrap().organization.settled());
    engine
        .store()
        .end_turn(&turn, StopReason::EndTurn, Usage::default(), 9 * DAY)
        .unwrap();
    assert!(!engine.auto_settle(&current, &engine.settings()).unwrap());
}

#[tokio::test(start_paused = true)]
async fn auto_settlement_keeps_watches_and_rechecks_the_policy_before_writing() {
    let (engine, thread) = fixture();
    let saved = engine
        .update_settings(SettingsUpdateParams {
            sidebar_auto_settle_after_days: Some(Some(3.try_into().unwrap())),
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
    assert!(!engine.auto_settle(&watching, &saved).unwrap());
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
            sidebar_auto_settle_after_days: Some(None),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!engine.auto_settle(&idle, &saved).unwrap());
    assert!(!engine.store().thread(id).unwrap().organization.settled());
}

#[test]
fn settling_clears_pins_and_snoozes_like_t3() {
    let organization = Organization {
        pinned_at: Some(1),
        pin_order_key: Some("n".into()),
        snoozed_until: Some(10),
        snoozed_at: Some(2),
        ..Organization::default()
    };
    let mut settled = organization;
    settled.settle(5);
    assert!(settled.settled());
    assert_eq!(settled.settled_at, Some(5));
    assert_eq!(settled.pinned_at, None);
    assert_eq!(settled.snoozed_until, None);
}

#[test]
fn putting_a_settled_thread_back_records_when_once() {
    let mut organization = Organization::default();
    organization.settle(5);
    assert!(organization.unsettle(7));
    assert!(!organization.settled());
    assert_eq!(organization.settled_at, None);
    assert_eq!(organization.unsettled_at, Some(7));
    assert!(!organization.unsettle(9));
    assert_eq!(organization.unsettled_at, Some(7));
}
