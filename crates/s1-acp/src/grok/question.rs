use std::collections::BTreeMap;

use s1_protocol::item::{Question, QuestionOption};
use s1_provider::json::{non_blank, owned_text_of, text_of};
use serde_json::{Map, Value, json};

const OTHER: &str = "Other";

#[derive(Debug)]
struct Asked {
    id: String,
    question: String,
    labels: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Asks(Vec<Asked>);

pub(crate) fn parse(params: &Value) -> Option<(Asks, Vec<Question>)> {
    let mut asked = Vec::new();
    let mut questions = Vec::new();
    for entry in params["questions"].as_array()? {
        let question = text_of(entry, "question")?.to_owned();
        let id = owned_text_of(entry, "id").unwrap_or_else(|| question.clone());
        let options: Vec<_> = entry["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|option| {
                Some(QuestionOption {
                    label: owned_text_of(option, "label")?,
                    description: owned_text_of(option, "description").unwrap_or_default(),
                })
            })
            .collect();
        asked.push(Asked {
            id: id.clone(),
            question: question.clone(),
            labels: options.iter().map(|option| option.label.clone()).collect(),
        });
        questions.push(Question {
            id,
            header: String::new(),
            question,
            options,
            multi_select: entry["multiSelect"] == true || entry["multi_select"] == true,
        });
    }
    (!questions.is_empty()).then_some((Asks(asked), questions))
}

impl Asks {
    pub(crate) fn response(&self, answers: &BTreeMap<String, Vec<String>>) -> Value {
        let mut picked = Map::new();
        let mut annotations = Map::new();
        for asked in &self.0 {
            let given: Vec<_> = answers
                .get(&asked.id)
                .into_iter()
                .flatten()
                .filter_map(|value| non_blank(value))
                .collect();
            if given.is_empty() {
                continue;
            }
            let (mut labels, notes): (Vec<_>, Vec<_>) = given
                .into_iter()
                .partition(|value| asked.labels.iter().any(|label| label == value));
            if labels.is_empty() {
                labels.push(OTHER);
            }
            if !notes.is_empty() {
                annotations.insert(asked.question.clone(), json!({"notes": notes.join("\n")}));
            }
            picked.insert(asked.question.clone(), json!(labels));
        }
        if picked.is_empty() {
            return cancelled();
        }
        let mut response = json!({"outcome": "accepted", "answers": picked});
        if !annotations.is_empty() {
            response["annotations"] = Value::Object(annotations);
        }
        response
    }
}

pub(crate) fn cancelled() -> Value {
    json!({"outcome": "cancelled"})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked() -> (Asks, Vec<Question>) {
        parse(&json!({"questions": [
            {"question": "Which color?", "id": "color", "multiSelect": false, "options": [
                {"label": "Red", "description": "warm", "id": "r"},
                {"label": "Blue", "description": "", "id": "b"}
            ]},
            {"question": "Which sizes?", "multiSelect": true, "options": [{"label": "S"}, {"label": "L"}]}
        ]}))
        .unwrap()
    }

    fn answers(pairs: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        pairs
            .iter()
            .map(|(id, values)| {
                let values = values.iter().map(|value| (*value).to_owned()).collect();
                ((*id).to_owned(), values)
            })
            .collect()
    }

    #[test]
    fn questions_keep_the_id_grok_sends_and_fall_back_to_the_text() {
        let (_, questions) = asked();
        assert_eq!(questions[0].id, "color");
        assert_eq!(questions[1].id, "Which sizes?");
        assert_eq!(questions[0].options[0].description, "warm");
        assert!(questions[1].multi_select && !questions[0].multi_select);
        assert!(parse(&json!({"questions": []})).is_none());
    }

    #[test]
    fn answers_go_back_by_question_text_with_typed_text_as_notes() {
        let (asks, _) = asked();
        assert_eq!(
            asks.response(&answers(&[
                ("color", &["Teal"]),
                ("Which sizes?", &["S", "L", "XL"])
            ])),
            json!({
                "outcome": "accepted",
                "answers": {"Which color?": ["Other"], "Which sizes?": ["S", "L"]},
                "annotations": {
                    "Which color?": {"notes": "Teal"},
                    "Which sizes?": {"notes": "XL"}
                }
            })
        );
        assert_eq!(
            asks.response(&answers(&[("color", &["Red"])])),
            json!({"outcome": "accepted", "answers": {"Which color?": ["Red"]}})
        );
        assert_eq!(asks.response(&BTreeMap::new()), cancelled());
    }
}
