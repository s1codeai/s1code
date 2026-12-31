use std::collections::BTreeMap;

use s1_protocol::event::PermissionOutcome;
use s1_protocol::ids::{PostId, ThreadId};
use s1_protocol::item::{Item, ItemBody, ItemStatus, SecretStatus};
use s1_protocol::model::Timestamp;
use s1_protocol::ops::{
    PermissionResolveParams, QuestionAnswerParams, QuestionDismissParams, SecretAnswerParams,
    SecretReply,
};
use s1_protocol::permission::Decision;
use s1_protocol::workstream::ask::AskAbout;
use s1_protocol::workstream::feed::PostEdit;

use crate::secret;

pub enum Reply {
    Answers(BTreeMap<String, Vec<String>>),
    Decide(Decision),
    Secret(BTreeMap<String, String>),
    Skip,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Settlement {
    Answer(QuestionAnswerParams),
    Dismiss(QuestionDismissParams),
    Resolve(PermissionResolveParams),
    Secret(SecretAnswerParams),
    Post(PostId, PostEdit),
}

pub fn input_of(card: &Item) -> &Item {
    match &card.body {
        ItemBody::Ask { ask } => match &ask.about {
            AskAbout::Input { item } => item,
            AskAbout::Approval { .. } | AskAbout::Decision { .. } => card,
        },
        _ => card,
    }
}

pub fn settle(
    thread: &ThreadId,
    item: &Item,
    reply: Reply,
    at: Timestamp,
) -> Option<(Item, Settlement)> {
    if item.status.is_terminal() {
        return None;
    }
    let mut settled = item.clone();
    let settlement = if let ItemBody::Ask { ask } = &mut settled.body {
        let (status, settlement) = match &mut ask.about {
            AskAbout::Input { item } => {
                let settlement = settle_input(&ask.thread_id, item, reply)?;
                (item.status, settlement)
            }
            AskAbout::Approval {
                permission,
                outcome,
            } => {
                let Reply::Decide(decision) = reply else {
                    return None;
                };
                *outcome = Some(match decision {
                    Decision::Deny => PermissionOutcome::Denied,
                    Decision::AllowSession if permission.scope.is_some() => {
                        PermissionOutcome::ApprovedSession
                    }
                    Decision::AllowSession | Decision::AllowOnce => PermissionOutcome::ApprovedOnce,
                });
                let settlement = Settlement::Resolve(PermissionResolveParams {
                    request_id: permission.request_id.clone(),
                    decision,
                });
                (ItemStatus::Completed, settlement)
            }
            AskAbout::Decision {
                post_id,
                options,
                answer,
                ..
            } => {
                let edit = match reply {
                    Reply::Skip => PostEdit::Remove,
                    Reply::Answers(answers) => {
                        let text = answers.into_values().flatten().next()?;
                        let picked = options.iter().position(|option| option.label == text);
                        let edit = match picked.and_then(|index| u32::try_from(index).ok()) {
                            Some(option) => PostEdit::Pick { option },
                            None => PostEdit::Reply { text: text.clone() },
                        };
                        *answer = Some(text);
                        edit
                    }
                    Reply::Decide(_) | Reply::Secret(_) => return None,
                };
                (
                    ItemStatus::Completed,
                    Settlement::Post(post_id.clone(), edit),
                )
            }
        };
        settled.status = status;
        settlement
    } else {
        settle_input(thread, &mut settled, reply)?
    };
    settled.updated_at = at;
    Some((settled, settlement))
}

fn settle_input(asker: &ThreadId, item: &mut Item, reply: Reply) -> Option<Settlement> {
    let thread_id = asker.clone();
    let (status, settlement) = match (&mut item.body, reply) {
        (
            ItemBody::Question {
                request_id,
                answers: stored,
                ..
            },
            Reply::Answers(answers),
        ) => {
            *stored = Some(answers.clone());
            let params = QuestionAnswerParams {
                thread_id,
                request_id: request_id.clone(),
                answers,
            };
            (ItemStatus::Completed, Settlement::Answer(params))
        }
        (
            ItemBody::Question {
                request_id,
                by_message: true,
                ..
            },
            Reply::Skip,
        ) => {
            let params = QuestionDismissParams {
                thread_id,
                request_id: request_id.clone(),
            };
            (ItemStatus::Cancelled, Settlement::Dismiss(params))
        }
        (
            ItemBody::SecretRequest {
                fields,
                secret_status,
                ..
            },
            reply @ (Reply::Secret(_) | Reply::Skip),
        ) => {
            let answer = match reply {
                Reply::Secret(values) => secret::reply(fields.as_deref(), &values)?,
                _ => SecretReply::Decline,
            };
            *secret_status = match answer {
                SecretReply::Save { .. } => SecretStatus::Saved,
                SecretReply::Decline => SecretStatus::Declined,
            };
            let params = SecretAnswerParams {
                thread_id,
                item_id: item.item_id.clone(),
                answer,
            };
            (ItemStatus::Completed, Settlement::Secret(params))
        }
        _ => return None,
    };
    item.status = status;
    Some(settlement)
}

#[cfg(test)]
mod tests {
    use s1_protocol::event::ThreadEvent;
    use s1_protocol::ops::ThreadSubscription;
    use s1_protocol::rpc::EventFrame;
    use serde_json::{Value, json};

    use super::*;
    use crate::ClientStore;

    fn project() -> ThreadId {
        ThreadId::from_raw("thr_project")
    }

    fn item(id: &str, body: Value) -> Item {
        let mut value = json!({
            "item_id": id, "turn_id": "trn_1", "status": "pending", "created_at": 1, "updated_at": 1
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    }

    fn question(by_message: bool) -> Value {
        json!({
            "kind": "question", "request_id": "prq_1", "by_message": by_message,
            "questions": [{ "id": "week", "header": "", "question": "Which week?" }]
        })
    }

    fn from_chat(body: Value) -> Item {
        let asked = serde_json::to_value(item("itm_source", body)).unwrap();
        item(
            "itm_card",
            json!({ "kind": "ask", "ask": { "thread_id": "thr_chat", "about": "input", "item": asked } }),
        )
    }

    fn decision() -> Item {
        item(
            "itm_card",
            json!({ "kind": "ask", "ask": {
                "thread_id": "thr_project", "about": "decision", "post_id": "pst_1", "title": "Delete it?",
                "options": [{ "label": "Delete it" }, { "label": "Keep it" }]
            }}),
        )
    }

    fn answers(text: &str) -> Reply {
        Reply::Answers(BTreeMap::from([("week".into(), vec![text.into()])]))
    }

    fn settled(item: &Item, reply: Reply) -> (Item, Settlement) {
        settle(&project(), item, reply, 9).unwrap()
    }

    fn about(item: &Item) -> &AskAbout {
        let ItemBody::Ask { ask } = &item.body else {
            panic!("{item:?}");
        };
        &ask.about
    }

    #[test]
    fn an_answer_goes_to_whoever_asked() {
        for (asked, asker) in [
            (item("itm_card", question(false)), "thr_project"),
            (from_chat(question(false)), "thr_chat"),
        ] {
            let (shown, settlement) = settled(&asked, answers("This one"));
            assert_eq!(shown.status, ItemStatus::Completed);
            let Settlement::Answer(params) = settlement else {
                panic!("{settlement:?}");
            };
            assert_eq!(params.thread_id.as_str(), asker);
            assert_eq!(params.answers["week"], ["This one"]);
        }
    }

    #[test]
    fn a_decision_sends_the_option_or_the_words() {
        for (text, edit) in [
            ("Keep it", PostEdit::Pick { option: 1 }),
            (
                "Ask me in May",
                PostEdit::Reply {
                    text: "Ask me in May".into(),
                },
            ),
        ] {
            let (shown, settlement) = settled(&decision(), answers(text));
            assert_eq!(settlement, Settlement::Post("pst_1".into(), edit));
            assert!(
                matches!(about(&shown), AskAbout::Decision { answer: Some(answer), .. } if answer == text)
            );
        }
        let (shown, settlement) = settled(&decision(), Reply::Skip);
        assert_eq!(
            settlement,
            Settlement::Post("pst_1".into(), PostEdit::Remove)
        );
        assert_eq!(shown.status, ItemStatus::Completed);
        assert!(matches!(
            about(&shown),
            AskAbout::Decision { answer: None, .. }
        ));
    }

    #[test]
    fn only_a_question_that_does_not_block_can_be_skipped() {
        assert!(settle(&project(), &from_chat(question(false)), Reply::Skip, 9).is_none());
        let (shown, settlement) = settled(&from_chat(question(true)), Reply::Skip);
        assert_eq!(shown.status, ItemStatus::Cancelled);
        assert!(matches!(settlement, Settlement::Dismiss(_)));
    }

    #[test]
    fn a_secret_never_enters_the_card() {
        let asked = from_chat(json!({
            "kind": "secret_request", "label": "Token", "reason": "", "secret_status": "pending"
        }));
        let values = BTreeMap::from([(secret::SINGLE_KEY.to_owned(), "hunter2".to_owned())]);
        let (shown, settlement) = settled(&asked, Reply::Secret(values));
        assert!(matches!(settlement, Settlement::Secret(_)));
        assert!(!serde_json::to_string(&shown).unwrap().contains("hunter2"));
        let AskAbout::Input { item } = about(&shown) else {
            panic!("{shown:?}");
        };
        assert!(matches!(
            item.body,
            ItemBody::SecretRequest {
                secret_status: SecretStatus::Saved,
                ..
            }
        ));
        assert!(settle(&project(), &asked, Reply::Secret(BTreeMap::new()), 9).is_none());
    }

    fn opened(asked: &Item) -> ClientStore {
        let mut store = ClientStore::default();
        store.apply_subscription(
            project(),
            ThreadSubscription::Snapshot {
                snapshot_seq: 1,
                items: vec![asked.clone()],
                turns: Vec::new(),
                has_more: false,
                git_action_progress: Vec::new(),
            },
        );
        store
    }

    fn shown(store: &ClientStore) -> &Item {
        let id = "itm_card".into();
        store.thread(&project()).unwrap().item(&id).unwrap()
    }

    fn receive(store: &mut ClientStore, seq: u64, item: Item) {
        let event = ThreadEvent::for_item(item);
        store.apply_frame(&EventFrame::thread(project(), seq, &event));
    }

    #[test]
    fn a_choice_shows_at_once_and_a_refusal_takes_it_back() {
        let asked = decision();
        let mut store = opened(&asked);
        let id = asked.item_id.clone();
        let picked = store.settle_ask(&project(), &id, answers("Keep it"), 9);
        assert!(picked.is_some_and(|(_, change)| change.threads.len() == 1));
        assert_eq!(shown(&store).status, ItemStatus::Completed);
        assert!(store.cached_thread(&project()).is_none());
        assert!(
            store
                .settle_ask(&project(), &id, answers("Delete it"), 9)
                .is_none()
        );
        store.take_back_ask(&project(), &id).unwrap();
        assert_eq!(shown(&store), &asked);
        assert!(store.take_back_ask(&project(), &id).is_none());
    }

    #[test]
    fn what_the_daemon_settled_wins_over_a_late_refusal() {
        let asked = decision();
        let mut store = opened(&asked);
        let id = asked.item_id.clone();
        store
            .settle_ask(&project(), &id, answers("Keep it"), 9)
            .unwrap();
        let mut renamed = asked.clone();
        let ItemBody::Ask { ask } = &mut renamed.body else {
            panic!("{renamed:?}");
        };
        let AskAbout::Decision { title, .. } = &mut ask.about else {
            panic!("{renamed:?}");
        };
        *title = "Delete it now?".into();
        receive(&mut store, 2, renamed.clone());
        assert_eq!(shown(&store).status, ItemStatus::Completed);
        let (elsewhere, _) = settled(&renamed, answers("Delete it"));
        receive(&mut store, 3, elsewhere.clone());
        assert_eq!(shown(&store), &elsewhere);
        assert!(store.take_back_ask(&project(), &id).is_none());
        assert_eq!(shown(&store), &elsewhere);
    }
}
