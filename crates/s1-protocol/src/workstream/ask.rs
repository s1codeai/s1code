use serde::{Deserialize, Serialize};

use super::feed::PostOption;
use crate::event::PermissionOutcome;
use crate::ids::{ItemId, PostId, ThreadId};
use crate::item::Item;
use crate::model::PendingPermission;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectAsk {
    pub thread_id: ThreadId,
    #[serde(flatten)]
    pub about: AskAbout,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", rename_all = "snake_case")]
pub enum AskAbout {
    Input {
        item: Box<Item>,
    },
    Approval {
        permission: Box<PendingPermission>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<PermissionOutcome>,
    },
    Decision {
        post_id: PostId,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<PostOption>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<String>,
    },
}

impl ProjectAsk {
    pub fn card_id(&self) -> ItemId {
        card_for(match &self.about {
            AskAbout::Input { item } => item.item_id.as_str(),
            AskAbout::Approval { permission, .. } => permission.request_id.as_str(),
            AskAbout::Decision { post_id, .. } => post_id.as_str(),
        })
    }
}

pub fn card_for(source: &str) -> ItemId {
    ItemId::from_raw(format!("{}ask_{source}", ItemId::PREFIX))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::item::ItemBody;

    #[test]
    fn a_card_is_stored_with_its_source_and_named_after_it() {
        let item = json!({
            "item_id": "itm_1", "turn_id": "trn_1", "status": "pending", "created_at": 1,
            "updated_at": 1, "kind": "question", "request_id": "prq_1", "questions": []
        });
        let permission = json!({
            "request_id": "prq_2", "thread_id": "thr_chat", "action": "execute", "created_at": 1
        });
        for (about, id) in [
            (json!({ "about": "input", "item": item }), "itm_ask_itm_1"),
            (
                json!({ "about": "approval", "permission": permission, "outcome": "approved_once" }),
                "itm_ask_prq_2",
            ),
            (
                json!({
                    "about": "decision", "post_id": "pst_1", "title": "Delete it?",
                    "options": [{ "label": "Yes", "detail": "It is rebuilt once" }], "answer": "Yes"
                }),
                "itm_ask_pst_1",
            ),
        ] {
            let mut ask = json!({ "thread_id": "thr_chat" });
            ask.as_object_mut()
                .unwrap()
                .extend(about.as_object().unwrap().clone());
            let body: ItemBody =
                serde_json::from_value(json!({ "kind": "ask", "ask": ask })).unwrap();
            assert_eq!(body.kind(), "ask");
            let stored = serde_json::to_value(&body).unwrap();
            for (key, value) in about.as_object().unwrap() {
                if key != "item" && key != "permission" {
                    assert_eq!(&stored["ask"][key], value, "{key}");
                }
            }
            let ItemBody::Ask { ask } = body else {
                panic!("a card");
            };
            assert_eq!(ask.card_id().as_str(), id);
        }
    }
}
