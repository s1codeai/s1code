use nsh_core::prelude::*;
use s1_protocol::event::PermissionOutcome;
use s1_protocol::item::{Item, ItemBody, ItemStatus, SecretStatus};
use s1_protocol::workstream::ask::AskAbout;
use s1_protocol::workstream::feed::PostOption;

use super::item::{
    AnswerView, QuestionOptionView, QuestionView, SecretRequestView, answer_views, secret_request,
};
use super::thread::{ApprovalView, approval};
use crate::bridge::Bridge;

const DECISION: &str = "decision";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum AskOutcome {
    Waiting,
    Answered,
    AnsweredByAgent,
    Skipped,
    AllowedOnce,
    AllowedSession,
    Denied,
    Saved,
    Declined,
    Ended,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AskView {
    pub outcome: AskOutcome,
    pub note: Option<String>,
    pub questions: Vec<QuestionView>,
    pub answers: Vec<AnswerView>,
    pub skippable: bool,
    pub approval: Option<ApprovalView>,
    pub secret: Option<SecretRequestView>,
}

impl AskView {
    fn new(outcome: AskOutcome) -> Self {
        Self {
            outcome,
            note: None,
            questions: Vec::new(),
            answers: Vec::new(),
            skippable: false,
            approval: None,
            secret: None,
        }
    }
}

fn input_outcome(item: &Item, closed: bool) -> AskOutcome {
    if !item.status.is_terminal() {
        return if closed {
            AskOutcome::Ended
        } else {
            AskOutcome::Waiting
        };
    }
    match (&item.body, item.status) {
        (ItemBody::SecretRequest { secret_status, .. }, _) => match secret_status {
            SecretStatus::Saved => AskOutcome::Saved,
            SecretStatus::Declined => AskOutcome::Declined,
            SecretStatus::Pending | SecretStatus::Cancelled => AskOutcome::Ended,
        },
        (
            ItemBody::Question {
                by_message: true, ..
            },
            ItemStatus::Cancelled,
        ) => AskOutcome::Skipped,
        (
            ItemBody::Question {
                answered_by_agent: true,
                ..
            },
            ItemStatus::Completed,
        ) => AskOutcome::AnsweredByAgent,
        (_, ItemStatus::Completed) => AskOutcome::Answered,
        _ => AskOutcome::Ended,
    }
}

fn input(item: &Item, closed: bool) -> Option<AskView> {
    let mut view = AskView::new(input_outcome(item, closed));
    match &item.body {
        ItemBody::Question {
            questions,
            answers,
            by_message,
            ..
        } => {
            view.questions = questions.clone().bridge();
            view.answers = answer_views(answers.as_ref());
            view.skippable = *by_message;
        }
        ItemBody::SecretRequest { .. } => view.secret = secret_request(&item.body),
        _ => return None,
    }
    Some(view)
}

fn option_view(option: &PostOption) -> QuestionOptionView {
    QuestionOptionView {
        label: option.label.clone(),
        description: option.detail.clone().unwrap_or_default(),
    }
}

pub fn view(env_id: &str, card: &Item) -> Option<AskView> {
    let closed = card.status.is_terminal();
    let ItemBody::Ask { ask } = &card.body else {
        return input(card, closed);
    };
    match &ask.about {
        AskAbout::Input { item } => input(item, closed),
        AskAbout::Approval {
            permission,
            outcome,
        } => {
            let outcome = match outcome {
                Some(PermissionOutcome::ApprovedOnce) => AskOutcome::AllowedOnce,
                Some(PermissionOutcome::ApprovedSession) => AskOutcome::AllowedSession,
                Some(PermissionOutcome::Denied) => AskOutcome::Denied,
                Some(PermissionOutcome::Expired | PermissionOutcome::Cancelled) => {
                    AskOutcome::Ended
                }
                None if closed => AskOutcome::Ended,
                None => AskOutcome::Waiting,
            };
            let mut view = AskView::new(outcome);
            view.approval = Some(approval(env_id, permission));
            Some(view)
        }
        AskAbout::Decision {
            title,
            body,
            options,
            answer,
            ..
        } => {
            let mut view = AskView::new(match (card.status, answer) {
                (ItemStatus::Pending | ItemStatus::Running, _) => AskOutcome::Waiting,
                (ItemStatus::Completed, Some(_)) => AskOutcome::Answered,
                (ItemStatus::Completed, None) => AskOutcome::Skipped,
                (ItemStatus::Failed | ItemStatus::Cancelled, _) => AskOutcome::Ended,
            });
            view.skippable = true;
            view.note.clone_from(body);
            view.questions = vec![QuestionView {
                id: DECISION.into(),
                question: title.clone(),
                options: options.iter().map(option_view).collect(),
                ..QuestionView::default()
            }];
            view.answers = answer
                .iter()
                .map(|answer| AnswerView {
                    question_id: DECISION.into(),
                    values: vec![answer.clone()],
                })
                .collect();
            Some(view)
        }
    }
}

pub fn blocks(thread_id: &str, card: &Item) -> Option<bool> {
    let stops = match &card.body {
        ItemBody::Ask { ask } => {
            ask.thread_id.as_str() == thread_id && matches!(ask.about, AskAbout::Approval { .. })
        }
        ItemBody::Question { by_message, .. } => !by_message,
        ItemBody::SecretRequest { .. } => true,
        _ => false,
    };
    stops.then(|| !card.status.is_terminal())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn card(status: &str, body: Value) -> Item {
        let mut value = json!({
            "item_id": "itm_1", "turn_id": "trn_1", "status": status, "created_at": 1, "updated_at": 1
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    }

    fn asked(status: &str, about: Value) -> Item {
        let mut ask = json!({ "thread_id": "thr_chat" });
        ask.as_object_mut()
            .unwrap()
            .extend(about.as_object().unwrap().clone());
        card(status, json!({ "kind": "ask", "ask": ask }))
    }

    fn outcome(card: &Item) -> AskOutcome {
        view("env", card).unwrap().outcome
    }

    #[test]
    fn every_way_a_request_can_end_is_named() {
        let question = |status: &str, more: Value| {
            let mut body = json!({ "kind": "question", "request_id": "prq_1", "questions": [] });
            body.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            card(status, body)
        };
        for (item, expected) in [
            (question("pending", json!({})), AskOutcome::Waiting),
            (question("completed", json!({})), AskOutcome::Answered),
            (
                question("completed", json!({ "answered_by_agent": true })),
                AskOutcome::AnsweredByAgent,
            ),
            (question("cancelled", json!({})), AskOutcome::Ended),
            (
                question("cancelled", json!({ "by_message": true })),
                AskOutcome::Skipped,
            ),
        ] {
            assert_eq!(outcome(&item), expected);
            let inner = serde_json::to_value(&item).unwrap();
            let status = inner["status"].as_str().unwrap().to_owned();
            let mirrored = asked(&status, json!({ "about": "input", "item": inner }));
            assert_eq!(outcome(&mirrored), expected);
        }
        let left = serde_json::to_value(question("pending", json!({}))).unwrap();
        let gone = asked("cancelled", json!({ "about": "input", "item": left }));
        assert_eq!(outcome(&gone), AskOutcome::Ended);

        let decision = |status: &str, answer: Value| {
            asked(
                status,
                json!({ "about": "decision", "post_id": "pst_1", "title": "Delete it?", "answer": answer }),
            )
        };
        for (item, expected) in [
            (decision("pending", Value::Null), AskOutcome::Waiting),
            (decision("completed", json!("Yes")), AskOutcome::Answered),
            (decision("completed", Value::Null), AskOutcome::Skipped),
            (decision("cancelled", Value::Null), AskOutcome::Ended),
        ] {
            assert_eq!(outcome(&item), expected);
        }

        let permission = |status: &str, ended: Value| {
            asked(
                status,
                json!({ "about": "approval", "outcome": ended, "permission": {
                    "request_id": "prq_1", "thread_id": "thr_chat", "action": "execute", "created_at": 1
                }}),
            )
        };
        for (item, expected) in [
            (permission("pending", Value::Null), AskOutcome::Waiting),
            (
                permission("completed", json!("approved_once")),
                AskOutcome::AllowedOnce,
            ),
            (
                permission("completed", json!("approved_session")),
                AskOutcome::AllowedSession,
            ),
            (permission("completed", json!("denied")), AskOutcome::Denied),
            (permission("cancelled", json!("expired")), AskOutcome::Ended),
            (permission("cancelled", Value::Null), AskOutcome::Ended),
        ] {
            assert_eq!(outcome(&item), expected);
        }

        for (saved, expected) in [
            ("pending", AskOutcome::Waiting),
            ("saved", AskOutcome::Saved),
            ("declined", AskOutcome::Declined),
            ("cancelled", AskOutcome::Ended),
        ] {
            let status = if saved == "pending" {
                "pending"
            } else {
                "completed"
            };
            let secret = json!({
                "kind": "secret_request", "label": "Token", "reason": "", "secret_status": saved
            });
            assert_eq!(outcome(&card(status, secret)), expected);
        }
    }

    #[test]
    fn only_what_the_project_itself_waits_for_blocks_it() {
        let question = |by_message: bool| {
            json!({
                "kind": "question", "request_id": "prq_1", "questions": [], "by_message": by_message
            })
        };
        let stops = |thread: &str, item: &Item| blocks(thread, item);
        assert_eq!(
            stops("thr_project", &card("pending", question(false))),
            Some(true)
        );
        assert_eq!(
            stops("thr_project", &card("completed", question(false))),
            Some(false)
        );
        assert_eq!(stops("thr_project", &card("pending", question(true))), None);
        let permission = asked(
            "pending",
            json!({ "about": "approval", "permission": {
                "request_id": "prq_1", "thread_id": "thr_chat", "action": "execute", "created_at": 1
            }}),
        );
        assert_eq!(stops("thr_chat", &permission), Some(true));
        assert_eq!(stops("thr_project", &permission), None);
        let asker = |thread: &str| crate::view::item::layout(thread, &permission).child_thread_id;
        assert_eq!(asker("thr_project").as_deref(), Some("thr_chat"));
        assert_eq!(asker("thr_chat"), None);
        let inner = serde_json::to_value(card("pending", question(false))).unwrap();
        let from_chat = asked("pending", json!({ "about": "input", "item": inner }));
        assert_eq!(stops("thr_project", &from_chat), None);
    }
}
