use s1_protocol::item::{Question, QuestionOption};
use s1_provider::json::{owned_text_of, str_of};
use serde_json::Value;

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
    (!questions.is_empty()).then(|| (id.to_owned(), questions))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn async_messages_with_questions_become_questions() {
        let item = json!({
            "type": "agentMessage", "id": "call_ef", "text": "Which color?\n- Red\n- Blue",
            "phase": "final_answer", "delivery": "async",
            "questions": [{"title": "Which color?", "options": ["Red", "Blue"]}, {"title": " "}]
        });
        let (key, questions) = async_questions(&item).unwrap();
        assert_eq!(key, "call_ef");
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].question, "Which color?");
        assert_eq!(questions[0].options[1].label, "Blue");
        for plain in [
            json!({"type": "agentMessage", "id": "m", "delivery": null, "questions": null}),
            json!({"type": "agentMessage", "id": "m", "delivery": "async", "questions": []}),
        ] {
            assert!(async_questions(&plain).is_none());
        }
    }
}
