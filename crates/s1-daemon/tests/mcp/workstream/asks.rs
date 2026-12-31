use std::collections::BTreeMap;

use s1_protocol::event::{PermissionOutcome, StopReason};
use s1_protocol::item::SecretStatus;
use s1_protocol::ops::{
    CheckpointRollback, PermissionResolve, PermissionResolveParams, QuestionAnswer,
    QuestionAnswerParams, SecretAnswer, SecretAnswerParams, SecretReply, WorkstreamPostEdit,
};
use s1_protocol::permission::Decision;
use s1_protocol::workstream::ask::{AskAbout, ProjectAsk};
use s1_protocol::workstream::feed::{FEED_PAGE, PostEdit, PostEditParams};

use super::lead::{Led, say};
use super::*;

#[derive(Clone, Debug)]
struct Card {
    status: ItemStatus,
    place: usize,
    ask: ProjectAsk,
}

impl Card {
    fn text(&self) -> String {
        match &self.ask.about {
            AskAbout::Input { item } => match &item.body {
                ItemBody::Question { questions, .. } => questions[0].question.clone(),
                ItemBody::SecretRequest { label, .. } => label.clone(),
                other => panic!("{other:?}"),
            },
            AskAbout::Approval { permission, .. } => permission.command.clone().unwrap(),
            AskAbout::Decision { title, .. } => title.clone(),
        }
    }

    fn answers(&self) -> Vec<String> {
        let AskAbout::Input { item } = &self.ask.about else {
            panic!("{self:?}");
        };
        let ItemBody::Question { answers, .. } = &item.body else {
            panic!("{self:?}");
        };
        answers
            .iter()
            .flat_map(BTreeMap::values)
            .flatten()
            .cloned()
            .collect()
    }

    fn outcome(&self) -> Option<PermissionOutcome> {
        let AskAbout::Approval { outcome, .. } = &self.ask.about else {
            panic!("{self:?}");
        };
        *outcome
    }

    fn decision(&self) -> Option<&str> {
        let AskAbout::Decision { answer, .. } = &self.ask.about else {
            panic!("{self:?}");
        };
        answer.as_deref()
    }
}

fn timeline(store: &Store, project: &ThreadId) -> (Vec<String>, Vec<Card>) {
    let mut shown = Vec::new();
    let mut cards = Vec::new();
    for item in store.timeline(project).unwrap() {
        match item.body {
            ItemBody::AgentMsg { text } => shown.push(text),
            ItemBody::Ask { ask } => {
                let card = Card {
                    status: item.status,
                    place: shown.len(),
                    ask: *ask,
                };
                shown.push(format!("? {}", card.text()));
                cards.push(card);
            }
            _ => {}
        }
    }
    (shown, cards)
}

impl Led {
    fn id(&self) -> &ThreadId {
        &self.h.thread.thread_id
    }

    fn shown(&self) -> Vec<String> {
        timeline(self.h.engine.store(), self.id()).0
    }

    fn card(&self, text: &str) -> Card {
        let (_, cards) = timeline(self.h.engine.store(), self.id());
        cards
            .into_iter()
            .rev()
            .find(|card| card.text() == text)
            .unwrap_or_else(|| panic!("no card asks {text}"))
    }

    async fn until_card(&self, text: &str, status: ItemStatus) -> Card {
        let mut frames = self.h.engine.hub().subscribe_thread(self.id());
        let store = self.h.engine.store().clone();
        let project = self.id().clone();
        until_published(&mut frames, || {
            let (_, cards) = timeline(&store, &project);
            cards
                .iter()
                .any(|card| card.text() == text && card.status == status)
        })
        .await;
        self.card(text)
    }

    async fn post(&self, token: &str, title: &str) -> String {
        let args = json!({
            "action": "post", "kind": "ask", "title": title,
            "options": [{ "label": "Delete it", "detail": "It is rebuilt once" }, { "label": "Keep it" }]
        });
        let posted = call(&self.h, token, "project_post", args).await;
        posted["id"].as_str().unwrap().to_owned()
    }

    async fn edit(&self, post: &str, edit: PostEdit) -> Result<(), ErrorCode> {
        let params = PostEditParams {
            thread_id: self.id().clone(),
            post_id: post.into(),
            edit,
            limit: FEED_PAGE,
        };
        ask::<WorkstreamPostEdit>(&self.h.engine, &params)
            .await
            .map(drop)
    }

    async fn answer(&self, card: &Card, answer: &str) -> Result<(), ErrorCode> {
        let AskAbout::Input { item } = &card.ask.about else {
            panic!("{card:?}");
        };
        let ItemBody::Question {
            request_id,
            questions,
            ..
        } = &item.body
        else {
            panic!("{card:?}");
        };
        let params = QuestionAnswerParams {
            thread_id: card.ask.thread_id.clone(),
            request_id: request_id.clone(),
            answers: BTreeMap::from([(questions[0].id.clone(), vec![answer.to_owned()])]),
        };
        ask::<QuestionAnswer>(&self.h.engine, &params)
            .await
            .map(drop)
    }

    async fn decide(&self, card: &Card, decision: Decision) {
        let AskAbout::Approval { permission, .. } = &card.ask.about else {
            panic!("{card:?}");
        };
        let params = PermissionResolveParams {
            request_id: permission.request_id.clone(),
            decision,
        };
        ask::<PermissionResolve>(&self.h.engine, &params)
            .await
            .unwrap();
    }

    fn chat_named(&self, title: &str) -> ThreadSummary {
        let store = self.h.engine.store();
        store
            .tasks_for_parent(self.id())
            .unwrap()
            .into_iter()
            .map(|task| store.thread(&task.child_thread_id.unwrap()).unwrap())
            .find(|chat| chat.title == title)
            .unwrap()
    }
}

#[tokio::test]
async fn what_the_user_must_settle_is_a_card_where_it_was_asked_and_stays_there() {
    let mut p = Led::new().await;
    p.lead.says("first", "Two things to settle.");
    p.until_said("Two things to settle.").await;
    let post = p.post(&p.token, "Delete the old cache?").await;
    p.lead.says("second", "I am measuring now.");
    p.until_said("I am measuring now.").await;
    p.lead.wants_to_run("cargo bench");
    p.until_card("cargo bench", ItemStatus::Pending).await;
    let chat = p.send_out("Measure startup").await;
    chat.asks("Which week?");
    p.until_card("Which week?", ItemStatus::Pending).await;
    let other = p.send_out("Check the tables").await;
    other.wants_to_run("cargo test");
    p.until_card("cargo test", ItemStatus::Pending).await;

    let order = [
        "Two things to settle.",
        "? Delete the old cache?",
        "I am measuring now.",
        "? cargo bench",
        "? Which week?",
        "? cargo test",
    ];
    assert_eq!(p.shown(), order);
    let measuring = p.chat_named("Measure startup").thread_id;
    let checking = p.chat_named("Check the tables").thread_id;
    for (text, asker) in [
        ("Delete the old cache?", p.id()),
        ("cargo bench", p.id()),
        ("Which week?", &measuring),
        ("cargo test", &checking),
    ] {
        assert_eq!(&p.card(text).ask.thread_id, asker, "{text}");
    }

    p.answer(&p.card("Which week?"), "This one").await.unwrap();
    p.decide(&p.card("cargo test"), Decision::AllowSession)
        .await;
    p.decide(&p.card("cargo bench"), Decision::Deny).await;
    p.edit(&post, PostEdit::Pick { option: 1 }).await.unwrap();
    let settled = ItemStatus::Completed;
    let answered = p.until_card("Which week?", settled).await;
    assert_eq!(answered.answers(), ["This one"]);
    let allowed = p.until_card("cargo test", settled).await;
    assert_eq!(allowed.outcome(), Some(PermissionOutcome::ApprovedSession));
    let denied = p.until_card("cargo bench", settled).await;
    assert_eq!(denied.outcome(), Some(PermissionOutcome::Denied));
    let decided = p.until_card("Delete the old cache?", settled).await;
    assert_eq!(decided.decision(), Some("Keep it"));
    assert_eq!(p.shown()[..order.len()], order);
}

#[tokio::test]
async fn a_request_that_ends_without_an_answer_leaves_a_mark() {
    let mut p = Led::new().await;
    let taken_back = p.post(&p.token, "Delete the old cache?").await;
    let skipped = p.post(&p.token, "Rename the crate?").await;
    let chat = p.send_out("Measure startup").await;
    chat.asks("Which week?");
    p.until_card("Which week?", ItemStatus::Pending).await;
    let other = p.send_out("Check the tables").await;
    other.wants_to_run("cargo test");
    p.until_card("cargo test", ItemStatus::Pending).await;
    let last = p.send_out("Tidy up").await;
    last.asks("Which folder?");
    p.until_card("Which folder?", ItemStatus::Pending).await;

    let remove = json!({ "action": "remove", "id": taken_back });
    call(&p.h, &p.token, "project_post", remove).await;
    p.until_card("Delete the old cache?", ItemStatus::Cancelled)
        .await;
    p.edit(&skipped, PostEdit::Remove).await.unwrap();
    let skipped = p
        .until_card("Rename the crate?", ItemStatus::Completed)
        .await;
    assert_eq!(skipped.decision(), None);
    chat.end(StopReason::Failed, None);
    p.until_card("Which week?", ItemStatus::Cancelled).await;
    let stopped = ThreadRef {
        thread_id: p.chat_named("Check the tables").thread_id,
    };
    ask::<RunCancel>(&p.h.engine, &stopped).await.unwrap();
    let gone = p.until_card("cargo test", ItemStatus::Cancelled).await;
    assert_eq!(gone.outcome(), Some(PermissionOutcome::Cancelled));
    let deleted = ThreadRef {
        thread_id: p.chat_named("Tidy up").thread_id,
    };
    ask::<ThreadDelete>(&p.h.engine, &deleted).await.unwrap();
    p.until_card("Which folder?", ItemStatus::Cancelled).await;
}

#[tokio::test]
async fn a_chat_that_asks_an_idle_project_adds_its_card_at_the_end() {
    let mut p = Led::new().await;
    let chat = p.send_out("Measure startup").await;
    p.lead.end(StopReason::EndTurn, Some("On it."));
    until_run_ended(&p.h, p.id()).await;
    let post = p
        .post(
            &token_for(&p.h, &p.chat_named("Measure startup")),
            "Keep the old numbers?",
        )
        .await;
    assert_eq!(p.shown(), ["On it.", "? Keep the old numbers?"]);
    let args = json!({ "action": "edit", "id": post, "title": "Keep the numbers of May?" });
    let edited = call(&p.h, &p.token, "project_post", args).await;
    assert_eq!(p.card("Keep the numbers of May?").place, 1, "{edited}");
    let reply = PostEdit::Reply {
        text: "Only the median".into(),
    };
    p.edit(&post, reply).await.unwrap();
    let card = p.card("Keep the numbers of May?");
    assert_eq!(card.decision(), Some("Only the median"));
    assert_eq!(
        card.ask.thread_id,
        p.chat_named("Measure startup").thread_id
    );
    drop(chat);
}

#[tokio::test]
async fn a_second_answer_is_refused_and_changes_nothing() {
    let p = Led::new().await;
    let post = p.post(&p.token, "Delete the old cache?").await;
    p.edit(&post, PostEdit::Pick { option: 0 }).await.unwrap();
    let late = PostEdit::Reply {
        text: "No, wait".into(),
    };
    let refused = p.edit(&post, late).await;
    assert_eq!(refused.unwrap_err(), ErrorCode::AlreadyResolved);
    assert_eq!(
        p.card("Delete the old cache?").decision(),
        Some("Delete it")
    );
}

#[tokio::test]
async fn an_answer_given_by_the_project_is_marked_as_its_own() {
    let mut p = Led::new().await;
    let chat = p.send_out("Measure startup").await;
    chat.asks("Which week?");
    let asked = p.until_card("Which week?", ItemStatus::Pending).await;
    let AskAbout::Input { item } = &asked.ask.about else {
        panic!("{asked:?}");
    };
    let ItemBody::Question { request_id, .. } = &item.body else {
        panic!("{asked:?}");
    };
    let args = json!({
        "action": "respond", "threadId": asked.ask.thread_id, "requestId": request_id,
        "answers": { "week": "This one" }
    });
    call(&p.h, &p.token, "s1_pending_request", args).await;
    let card = p.until_card("Which week?", ItemStatus::Completed).await;
    let AskAbout::Input { item } = &card.ask.about else {
        panic!("{card:?}");
    };
    assert!(matches!(
        item.body,
        ItemBody::Question {
            answered_by_agent: true,
            ..
        }
    ));
}

#[tokio::test]
async fn a_secret_a_chat_asks_for_is_a_card_that_never_holds_the_value() {
    let mut p = Led::new().await;
    let _chat = p.send_out("Try the checkout").await;
    let token = token_for(&p.h, &p.chat_named("Try the checkout"));
    let args = json!({ "label": "Staging token", "reason": "Sign in to staging." });
    let asking = call(&p.h, &token, "request_secret", args);
    let answering = async {
        let card = p.until_card("Staging token", ItemStatus::Pending).await;
        let AskAbout::Input { item } = &card.ask.about else {
            panic!("{card:?}");
        };
        let params = SecretAnswerParams {
            thread_id: card.ask.thread_id.clone(),
            item_id: item.item_id.clone(),
            answer: SecretReply::Save {
                secret: Some("hunter2-staging".into()),
                values: None,
            },
        };
        ask::<SecretAnswer>(&p.h.engine, &params).await.unwrap();
        p.until_card("Staging token", ItemStatus::Completed).await
    };
    let (answer, card) = tokio::join!(asking, answering);
    assert!(answer["secretRef"].is_string(), "{answer}");
    let AskAbout::Input { item } = &card.ask.about else {
        panic!("{card:?}");
    };
    assert!(matches!(
        item.body,
        ItemBody::SecretRequest {
            secret_status: SecretStatus::Saved,
            ..
        }
    ));
    let store = p.h.engine.store();
    for thread in [p.id(), &card.ask.thread_id] {
        let events = store.events_after(thread, 0, 10_000).unwrap();
        let kept = serde_json::to_string(&events).unwrap();
        assert!(!kept.contains("hunter2"), "{kept}");
    }
}

#[tokio::test]
async fn an_open_card_returns_after_the_chat_goes_back_to_an_earlier_message() {
    let mut p = Led::new().await;
    p.lead.can_go_back();
    p.lead.end(StopReason::EndTurn, Some("Ready."));
    until_run_ended(&p.h, p.id()).await;
    say(&p.h, "Look at the cache").await;
    p.lead.prompted().await;
    let open = p.post(&p.token, "Delete the old cache?").await;
    let settled = p.post(&p.token, "Rename the crate?").await;
    p.edit(&settled, PostEdit::Remove).await.unwrap();
    p.lead.end(StopReason::EndTurn, Some("Two questions."));
    until_run_ended(&p.h, p.id()).await;
    let turn = p.h.engine.store().runs(p.id()).unwrap()[1].turn_id.clone();
    let back = s1_protocol::checkpoint::CheckpointRollbackParams {
        thread_id: p.id().clone(),
        turn_id: turn,
        restore_files: false,
    };
    ask::<CheckpointRollback>(&p.h.engine, &back).await.unwrap();
    p.until_card("Delete the old cache?", ItemStatus::Pending)
        .await;
    assert_eq!(p.shown(), ["Ready.", "? Delete the old cache?"]);
    p.edit(&open, PostEdit::Pick { option: 0 }).await.unwrap();
    assert_eq!(
        p.card("Delete the old cache?").decision(),
        Some("Delete it")
    );
}
