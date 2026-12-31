use s1_protocol::item::{Question, QuestionOption};
use serde_json::Value;

use crate::json::text_of;

fn text(value: &Value, key: &str) -> String {
    text_of(value, key).unwrap_or_default().to_owned()
}

fn options(entry: &Value) -> Vec<QuestionOption> {
    entry
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|option| {
            let label = text(option, "label");
            if label.is_empty() {
                return None;
            }
            let description = Some(text(option, "description"))
                .filter(|description| !description.is_empty())
                .unwrap_or_else(|| label.clone());
            Some(QuestionOption { label, description })
        })
        .collect()
}

pub fn parse(input: &Value, id_key: Option<&str>, multi_select_key: Option<&str>) -> Vec<Question> {
    input
        .get("questions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, entry)| {
            let question = text(entry, "question");
            let id = match id_key {
                Some(key) => text(entry, key),
                None => question.clone(),
            };
            if id.is_empty() || question.is_empty() {
                return None;
            }
            Some(Question {
                id,
                header: Some(text(entry, "header"))
                    .filter(|header| !header.is_empty())
                    .unwrap_or_else(|| format!("Question {}", index + 1)),
                question,
                options: options(entry),
                multi_select: multi_select_key
                    .and_then(|key| entry.get(key))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn questions_fall_back_to_numbered_headers_and_label_descriptions() {
        let input = json!({"questions": [
            {"id": "env", "question": " Which? ", "multiSelect": true, "options": [{"label": "a"}, {"label": " "}]},
            {"id": "", "question": "No id"},
            {"question": ""}
        ]});
        let by_text = parse(&input, None, Some("multiSelect"));
        assert_eq!(by_text.len(), 2);
        assert_eq!(by_text[0].id, "Which?");
        assert_eq!(by_text[0].header, "Question 1");
        assert!(by_text[0].multi_select);
        assert_eq!(by_text[0].options[0].description, "a");
        assert_eq!(by_text[0].options.len(), 1);
        assert_eq!(by_text[1].header, "Question 2");
        let by_id = parse(&input, Some("id"), None);
        assert_eq!(by_id.len(), 1);
        assert_eq!(by_id[0].id, "env");
        assert!(!by_id[0].multi_select);
    }
}
