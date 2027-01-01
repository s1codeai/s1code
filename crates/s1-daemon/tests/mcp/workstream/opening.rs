use s1_daemon::store::NewMessage;
use s1_protocol::event::StopReason;
use s1_protocol::ids::PostId;
use s1_protocol::item::{GOAL_TOOL, Item};
use s1_protocol::ops::{
    MessageDispatch, MessageDispatchParams, WorkstreamContentsGet, WorkstreamPostEdit,
};
use s1_protocol::settings::FollowUp;
use s1_protocol::workstream::feed::{FEED_PAGE, PostEdit, PostEditParams};
use s1_protocol::workstream::{GOAL_CHARS, InterfaceLanguage};

use super::lead::{Led, Session, captured_with, say};
use super::*;

const GOAL: &str = "Start in one second";

struct Opened {
    h: Harness,
    started: tokio::sync::mpsc::UnboundedReceiver<Session>,
    _home: tempfile::TempDir,
}

fn asked(h: &Harness, goal: Option<&str>, opening: bool) -> WorkstreamCreateParams {
    WorkstreamCreateParams {
        goal: goal.map(str::to_owned),
        opening: opening.then_some(InterfaceLanguage::Chinese),
        ..creation(h, PermissionMode::Auto, "one")
    }
}

impl Opened {
    async fn new(goal: Option<&str>, opening: bool) -> Self {
        Self::with(goal, opening, true).await
    }

    async fn with(goal: Option<&str>, opening: bool, steer: bool) -> Self {
        let (mut h, started) = captured_with(steer).await;
        let home = with_project_home(&h);
        h.thread = ask::<WorkstreamCreate>(&h.engine, &asked(&h, goal, opening))
            .await
            .unwrap();
        Self {
            h,
            started,
            _home: home,
        }
    }

    fn store(&self) -> &Store {
        self.h.engine.store()
    }

    fn items(&self) -> Vec<Item> {
        self.store().timeline(&self.h.thread.thread_id).unwrap()
    }

    async fn post(&self, token: &str) -> String {
        let question = json!({ "title": "Where do we begin?", "options": [{ "label": "Measure" }, { "label": "Plan" }] });
        let asked = call(&self.h, token, "project_ask", question).await;
        asked["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{asked}"))
            .to_owned()
    }

    async fn reply(&self, post: String, text: &str) {
        let params = PostEditParams {
            thread_id: self.h.thread.thread_id.clone(),
            post_id: PostId::from_raw(post),
            edit: PostEdit::Reply { text: text.into() },
            limit: FEED_PAGE,
        };
        ask::<WorkstreamPostEdit>(&self.h.engine, &params)
            .await
            .unwrap();
    }

    fn cards(&self) -> Vec<ItemStatus> {
        self.items()
            .iter()
            .filter(|item| matches!(item.body, ItemBody::Ask { .. }))
            .map(|item| item.status)
            .collect()
    }
}

async fn change(h: &Harness, goal: &str) -> Result<ThreadSummary, ErrorCode> {
    let params = WorkstreamUpdateParams {
        thread_id: h.thread.thread_id.clone(),
        change: WorkstreamChange::Goal(goal.into()),
    };
    ask::<WorkstreamUpdate>(&h.engine, &params).await
}

fn goal_of(h: &Harness) -> Option<String> {
    let thread = h.engine.store().thread(&h.thread.thread_id).unwrap();
    thread.workstream.unwrap().goal
}

#[tokio::test]
async fn a_goal_is_stored_and_never_sent_as_a_message_or_an_instruction() {
    let p = Opened::new(Some(" Start in\none second "), false).await;
    assert_eq!(goal_of(&p.h).as_deref(), Some(GOAL));
    assert!(p.items().is_empty());
    let id = &p.h.thread.thread_id;
    assert!(p.store().queued(id).unwrap().is_empty());
    let project = ThreadRef {
        thread_id: id.clone(),
    };
    let contents = ask::<WorkstreamContentsGet>(&p.h.engine, &project)
        .await
        .unwrap();
    assert_eq!(contents.brief, "");
}

#[tokio::test]
async fn only_an_asked_for_opening_runs_and_a_retry_does_not_add_a_second() {
    let mut p = Opened::new(Some(GOAL), true).await;
    let again = ask::<WorkstreamCreate>(&p.h.engine, &asked(&p.h, Some(GOAL), true))
        .await
        .unwrap();
    assert_eq!(again.thread_id, p.h.thread.thread_id);
    let mut lead = p.started.recv().await.unwrap();
    assert!(lead.instructions.contains("## Project goal") && lead.instructions.contains(GOAL));
    let prompt = lead.prompted().await;
    let project = p.store().project(&p.h.thread.project_id).unwrap();
    let workspace = format!("Workspace: {}\n", project.workspace_root);
    for part in [
        "This is your opening turn.",
        "Name: Speed up launch\n",
        "Goal: Start in one second\n",
        workspace.as_str(),
        "Interface language: zh-CN\n",
        "Ask one question with `project_ask`",
    ] {
        assert!(prompt.contains(part), "{part}\n{prompt}");
    }
    let said: Vec<_> = p
        .items()
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::UserMsg { client_msg_id, .. } => client_msg_id,
            _ => None,
        })
        .collect();
    assert_eq!(said, [ClientMsgId::opening()]);
    let id = &p.h.thread.thread_id;
    let thread = p.store().thread(id).unwrap();
    assert!(thread.latest_user_message_at.is_none());
    lead.end(StopReason::EndTurn, None);
    until_run_ended(&p.h, id).await;
    assert!(p.store().queued(id).unwrap().is_empty());
    assert_eq!(p.store().runs(id).unwrap().len(), 1);
}

#[tokio::test]
async fn an_opening_that_had_not_started_runs_after_a_restart() {
    let mut p = Led::new().await;
    let id = p.h.thread.thread_id.clone();
    let opening = NewMessage {
        own_turn: true,
        ..NewMessage::text("This is your opening turn.")
    };
    let store = p.h.engine.store().clone();
    store
        .enqueue(&id, &ClientMsgId::opening(), opening, 1)
        .unwrap();
    p.restart().await;
    let mut lead = p.started().await;
    assert!(lead.prompted().await.contains("This is your opening turn."));
}

#[tokio::test]
async fn a_message_from_the_user_withdraws_an_opening_that_has_not_started() {
    let p = Led::new().await;
    let id = p.h.thread.thread_id.clone();
    let store = p.h.engine.store();
    let opening = NewMessage {
        own_turn: true,
        ..NewMessage::text("Open the Project")
    };
    store
        .enqueue(&id, &ClientMsgId::opening(), opening, 1)
        .unwrap();
    say(&p.h, "Fix the sidebar").await;
    let waiting = store.queued(&id).unwrap();
    assert!(
        waiting
            .iter()
            .all(|entry| entry.client_msg_id != Some(ClientMsgId::opening())),
        "{waiting:?}"
    );
}

#[tokio::test]
async fn a_message_during_the_opening_closes_its_question_and_an_answer_keeps_it() {
    for answers in [false, true] {
        let mut p = Opened::new(None, true).await;
        let mut lead = p.started.recv().await.unwrap();
        assert!(!lead.instructions.contains("## Project goal"));
        assert!(lead.prompted().await.contains("Goal: none\n"));
        let token = token(&p.h);
        let post = p.post(&token).await;
        assert_eq!(p.cards(), [ItemStatus::Pending]);
        if answers {
            p.reply(post, "Measure").await;
            assert_eq!(p.cards(), [ItemStatus::Completed]);
        } else {
            say(&p.h, "Fix the sidebar").await;
            assert_eq!(p.cards(), [ItemStatus::Cancelled]);
        }
    }
}

async fn is_refused_a_question(p: &Opened) {
    let question = json!({ "title": "Where do we begin?" });
    let refused = call(&p.h, &token(&p.h), "project_ask", question).await;
    assert!(
        refused.to_string().contains("The user has written to you"),
        "{refused}"
    );
}

#[tokio::test]
async fn words_sent_during_the_opening_join_its_turn_and_no_question_follows_them() {
    let mut p = Opened::new(None, true).await;
    let id = p.h.thread.thread_id.clone();
    let mut lead = p.started.recv().await.unwrap();
    lead.prompted().await;
    let queued = MessageSendParams {
        follow_up: Some(FollowUp::Queue),
        ..message(&id, "Fix the sidebar")
    };
    ask::<MessageSend>(&p.h.engine, &queued).await.unwrap();
    assert!(
        lead.prompted().await.contains("Fix the sidebar"),
        "the words wait behind the opening"
    );
    assert!(p.store().queued(&id).unwrap().is_empty());
    is_refused_a_question(&p).await;
    assert!(p.cards().is_empty());
}

#[tokio::test]
async fn an_agent_that_takes_no_words_during_a_turn_hears_them_right_after_the_opening() {
    for asks_first in [false, true] {
        let mut p = Opened::with(None, true, false).await;
        let id = p.h.thread.thread_id.clone();
        let mut lead = p.started.recv().await.unwrap();
        lead.prompted().await;
        if asks_first {
            p.post(&token(&p.h)).await;
        }
        say(&p.h, "Fix the sidebar").await;
        assert_eq!(p.store().queued(&id).unwrap().len(), 1);
        is_refused_a_question(&p).await;
        let closed = asks_first.then_some(ItemStatus::Cancelled);
        assert_eq!(p.cards(), Vec::from_iter(closed));
        lead.end(StopReason::EndTurn, None);
        assert!(lead.prompted().await.ends_with("Fix the sidebar"));
        assert_eq!(p.store().runs(&id).unwrap().len(), 2);
        p.post(&token(&p.h)).await;
        assert_eq!(p.cards().last(), Some(&ItemStatus::Pending));
    }
}

#[tokio::test]
async fn a_client_cannot_send_words_under_a_name_kept_for_s1code() {
    let p = Opened::new(None, false).await;
    let id = &p.h.thread.thread_id;
    let revision = p.h.thread.organization.configuration;
    for name in ["s1-wake:opening", "s1-wake:done:1:ptk_1"] {
        let forged = MessageSendParams {
            client_msg_id: ClientMsgId::from_raw(name),
            ..message(id, "Fix the sidebar")
        };
        let sent = ask::<MessageSend>(&p.h.engine, &forged).await;
        assert_eq!(sent.unwrap_err(), ErrorCode::InvalidParams);
        let dispatched = MessageDispatchParams {
            configuration: revision,
            transition: None,
            message: forged,
        };
        let sent = ask::<MessageDispatch>(&p.h.engine, &dispatched).await;
        assert_eq!(sent.unwrap_err(), ErrorCode::InvalidParams);
    }
    assert!(p.items().is_empty());
    assert!(p.store().queued(id).unwrap().is_empty());
}

#[tokio::test]
async fn one_length_rule_holds_for_the_dialog_the_settings_and_the_tool() {
    let p = Led::new().await;
    let long = "x".repeat(GOAL_CHARS + 1);
    let params = WorkstreamCreateParams {
        command_id: ClientMsgId::from_raw("two"),
        ..asked(&p.h, Some(&long), true)
    };
    let refused = ask::<WorkstreamCreate>(&p.h.engine, &params).await;
    assert_eq!(refused.unwrap_err(), ErrorCode::WorkstreamRefused);
    let refused = change(&p.h, &long).await;
    assert_eq!(refused.unwrap_err(), ErrorCode::WorkstreamRefused);
    let refused = call(&p.h, &p.token, "project_goal", json!({ "goal": long })).await;
    assert!(refused.to_string().contains("300 characters"), "{refused}");
    assert_eq!(goal_of(&p.h), None);

    let most = "x".repeat(GOAL_CHARS);
    change(&p.h, &most).await.unwrap();
    assert_eq!(goal_of(&p.h), Some(most));
    change(&p.h, "  ").await.unwrap();
    assert_eq!(goal_of(&p.h), None);
}

#[tokio::test]
async fn the_lead_hears_a_changed_goal_in_its_next_turn_and_a_task_chat_never_does() {
    let mut p = Led::new().await;
    let id = p.h.thread.thread_id.clone();
    change(&p.h, GOAL).await.unwrap();
    let mut chat = p.send_out("Read the log").await;
    assert!(!chat.instructions.contains(GOAL));
    p.lead.end(StopReason::EndTurn, None);
    until_run_ended(&p.h, &id).await;
    say(&p.h, "Go on").await;
    let told = p.lead.prompted().await;
    assert!(
        told.contains("- The user's goal for this Project is now: Start in one second"),
        "{told}"
    );

    let saved = call(
        &p.h,
        &p.token,
        "project_goal",
        json!({ "goal": "Start at once" }),
    )
    .await;
    assert!(saved["message"].as_str().unwrap().starts_with("Saved."));
    let store = p.h.engine.store();
    let lines: Vec<_> = store
        .timeline(&id)
        .unwrap()
        .into_iter()
        .filter_map(|item| match item.body {
            ItemBody::Generic { tool, target, .. } if tool == GOAL_TOOL => target,
            _ => None,
        })
        .collect();
    assert_eq!(lines, ["Start at once"]);
    p.lead.end(StopReason::EndTurn, None);
    until_run_ended(&p.h, &id).await;
    say(&p.h, "And now?").await;
    let told = p.lead.prompted().await;
    assert!(!told.contains("goal"), "{told}");

    let threads = store.threads().unwrap();
    let child = threads
        .iter()
        .find(|thread| thread.parent_thread_id.as_ref() == Some(&id))
        .unwrap();
    chat.end(StopReason::EndTurn, None);
    until_run_ended(&p.h, &child.thread_id).await;
    ask::<MessageSend>(&p.h.engine, &message(&child.thread_id, "Is it done?"))
        .await
        .unwrap();
    let told = chat.prompted().await;
    assert!(!told.contains("goal"), "{told}");
}
