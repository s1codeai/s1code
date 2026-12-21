use std::collections::BTreeMap;

use s1_protocol::item::{Question, QuestionOption};
use s1_provider::json::owned_text_of;
use serde_json::{Map, Value, json};

use crate::http::Client;

pub(crate) const SKIPPED: &str = "The user skipped this question. Continue without an answer.";
pub(crate) const UNSHOWN: &str =
    "This client cannot display the question. Continue without an answer.";

pub(crate) fn questions(form: &Value) -> Option<Vec<Question>> {
    let fields = form["fields"]
        .as_array()
        .filter(|fields| !fields.is_empty())?;
    fields
        .iter()
        .enumerate()
        .map(|(index, field)| question(index, field))
        .collect()
}

fn question(index: usize, field: &Value) -> Option<Question> {
    let multi_select = match field["type"].as_str()? {
        "string" => false,
        "multiselect" => true,
        _ => return None,
    };
    let conditional = field["when"]
        .as_array()
        .is_some_and(|when| !when.is_empty());
    if field["hidden"] == true || conditional {
        return None;
    }
    let id = owned_text_of(field, "key")?;
    let header = owned_text_of(field, "title").unwrap_or_else(|| format!("Question {}", index + 1));
    let options = field["options"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|option| {
            let label = label(option);
            QuestionOption {
                description: owned_text_of(option, "description").unwrap_or_else(|| label.clone()),
                label,
            }
        })
        .collect();
    Some(Question {
        id,
        question: owned_text_of(field, "description").unwrap_or_else(|| header.clone()),
        header,
        options,
        multi_select,
    })
}

fn label(option: &Value) -> String {
    owned_text_of(option, "label")
        .or_else(|| owned_text_of(option, "value"))
        .unwrap_or_else(|| "Option".into())
}

fn value_of(field: &Value, answer: &str) -> Value {
    field["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|option| label(option) == answer)
        .map_or_else(|| json!(answer), |option| option["value"].clone())
}

pub(crate) fn answer(form: &Value, answers: &BTreeMap<String, Vec<String>>) -> Map<String, Value> {
    let mut answer = Map::new();
    for field in form["fields"].as_array().into_iter().flatten() {
        let Some((key, chosen)) = field["key"]
            .as_str()
            .and_then(|key| answers.get(key).map(|chosen| (key, chosen)))
        else {
            continue;
        };
        let values: Vec<Value> = chosen
            .iter()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(|value| value_of(field, value))
            .collect();
        if field["type"] == "multiselect" {
            answer.insert(key.to_owned(), Value::Array(values));
        } else if let [single] = values.as_slice() {
            answer.insert(key.to_owned(), single.clone());
        } else if !values.is_empty() {
            let joined: Vec<&str> = values.iter().filter_map(Value::as_str).collect();
            answer.insert(key.to_owned(), json!(joined.join(", ")));
        }
    }
    answer
}

fn path(form: &Value) -> Option<String> {
    let asker = form["sessionID"].as_str()?;
    let id = form["id"].as_str()?;
    Some(format!("/api/session/{asker}/form/{id}"))
}

pub(crate) async fn reply(client: &Client, form: &Value, answer: Map<String, Value>) {
    if let Some(path) = path(form) {
        let _ = client
            .post_json(&format!("{path}/reply"), json!({"answer": answer}))
            .await;
    }
}

pub(crate) async fn cancel(client: &Client, form: &Value, message: Option<&str>) {
    let Some(path) = path(form) else {
        return;
    };
    let query = message
        .map(|message| {
            let encoded: String =
                url::form_urlencoded::byte_serialize(message.as_bytes()).collect();
            format!("?message={encoded}")
        })
        .unwrap_or_default();
    let _ = client
        .request(http::Method::DELETE, &format!("{path}{query}"), None)
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded_form() -> Value {
        include_str!("../tests/fixtures/opencode-2.5.1-question-reply.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|event| event["type"] == "form.created")
            .unwrap()["data"]["form"]
            .clone()
    }

    #[test]
    fn question_forms_become_questions() {
        let questions = questions(&recorded_form()).unwrap();
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].id, "q0");
        assert_eq!(questions[0].header, "Color");
        assert_eq!(questions[0].question, "Which color do you want?");
        assert!(!questions[0].multi_select);
        assert_eq!(questions[0].options[1].label, "Blue");
        assert_eq!(questions[0].options[1].description, "Choose blue.");
        assert!(questions[1].multi_select);
        assert_eq!(questions[1].options.len(), 3);
    }

    #[test]
    fn forms_with_fields_a_question_cannot_hold_are_not_shown() {
        for field in [
            json!({"key": "token", "type": "external", "url": "https://x"}),
            json!({"key": "n", "type": "integer"}),
            json!({"key": "ok", "type": "boolean"}),
            json!({"key": "h", "type": "string", "hidden": true}),
            json!({"key": "w", "type": "string", "when": [{"key": "ok", "equals": true}]}),
        ] {
            assert_eq!(
                questions(&json!({"fields": [field.clone()]})),
                None,
                "{field}"
            );
        }
        assert_eq!(questions(&json!({"fields": []})), None);
    }

    #[test]
    fn answers_send_option_values_and_custom_text() {
        let form = json!({"fields": [
            {"key": "q0", "type": "string", "options": [{"value": "red", "label": "Red"}]},
            {"key": "q1", "type": "multiselect", "options": [
                {"value": "s", "label": "Small"}, {"value": "m", "label": "Medium"}
            ]},
            {"key": "q2", "type": "string", "options": [{"value": "a", "label": "A"}]},
            {"key": "q3", "type": "multiselect", "options": [{"value": "s", "label": "Small"}]},
            {"key": "q4", "type": "string"}
        ]});
        let answers = BTreeMap::from([
            ("q0".into(), vec!["Red".into()]),
            ("q1".into(), vec!["Medium".into(), "Something else".into()]),
            ("q2".into(), vec!["  Mine ".into()]),
            ("q3".into(), vec![]),
            ("unknown".into(), vec!["x".into()]),
        ]);
        assert_eq!(
            Value::Object(answer(&form, &answers)),
            json!({"q0": "red", "q1": ["m", "Something else"], "q2": "Mine", "q3": []})
        );
    }
}
