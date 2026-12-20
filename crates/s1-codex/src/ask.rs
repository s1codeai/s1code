use std::collections::BTreeMap;

use s1_protocol::item::{Question, QuestionOption};
use s1_provider::json::{owned_text_of, str_of};
use serde_json::Value;

pub const KEY_PREFIX: &str = "async:";

pub fn async_questions(item: &Value) -> Option<(String, Vec<Question>)> {
    if str_of(item, "type") != Some("agentMessage") || str_of(item, "delivery") != Some("async") {
        return None;
    }
    let id = str_of(item, "id")?;
    let questions: Vec<Question> = item["questions"]
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let question = owned_text_of(entry, "title")?;
            let options = entry["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|label| !label.trim().is_empty())
                .map(|label| QuestionOption {
                    label: label.to_owned(),
                    description: label.to_owned(),
                })
                .collect();
            Some(Question {
                id: index.to_string(),
                header: format!("Question {}", index + 1),
                question,
                options,
                multi_select: false,
            })
        })
        .collect();
    (!questions.is_empty()).then(|| (format!("{KEY_PREFIX}{id}"), questions))
}

pub fn reply(questions: &[Question], answers: &BTreeMap<String, Vec<String>>) -> Option<String> {
    let replies: Vec<String> = questions
        .iter()
        .filter_map(|question| {
            let chosen: Vec<&str> = answers
                .get(&question.id)?
                .iter()
                .map(|answer| answer.trim())
                .filter(|answer| !answer.is_empty())
                .collect();
            (!chosen.is_empty()).then(|| format!("{}\n{}", question.question, chosen.join(", ")))
        })
        .collect();
    (!replies.is_empty()).then(|| replies.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn async_messages_with_questions_become_questions_answered_by_message() {
        let item = json!({
            "type": "agentMessage", "id": "call_ef", "text": "Which color?\n- Red\n- Blue",
            "phase": "final_answer", "delivery": "async",
            "questions": [{"title": "Which color?", "options": ["Red", "Blue"]}, {"title": " "}]
        });
        let (key, questions) = async_questions(&item).unwrap();
        assert_eq!(key, "async:call_ef");
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].question, "Which color?");
        assert_eq!(questions[0].options[1].label, "Blue");
        let answers = BTreeMap::from([("0".to_owned(), vec!["Blue".to_owned()])]);
        assert_eq!(
            reply(&questions, &answers).as_deref(),
            Some("Which color?\nBlue")
        );
        assert_eq!(reply(&questions, &BTreeMap::new()), None);
        for plain in [
            json!({"type": "agentMessage", "id": "m", "delivery": null, "questions": null}),
            json!({"type": "agentMessage", "id": "m", "delivery": "async", "questions": []}),
        ] {
            assert!(async_questions(&plain).is_none());
        }
    }
}
