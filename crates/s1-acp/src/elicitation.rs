use std::collections::{BTreeMap, HashSet};

use s1_protocol::item::{Question, QuestionOption};
use s1_provider::json::{non_blank, owned_text_of};
use serde_json::{Map, Value, json};

const YES: &str = "Yes";
const NO: &str = "No";

#[derive(Debug)]
enum Kind {
    Text {
        allows_empty: bool,
    },
    Number {
        integer: bool,
    },
    Boolean,
    Choice(Vec<Choice>),
    Multi {
        options: Vec<Choice>,
        min: usize,
        max: usize,
    },
}

#[derive(Debug)]
struct Choice {
    label: String,
    value: String,
}

#[derive(Debug)]
struct Field {
    id: String,
    kind: Kind,
    required: bool,
    other: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Form {
    fields: Vec<Field>,
}

fn titled(entry: &Value) -> Option<Choice> {
    let value = entry["const"].as_str()?.to_owned();
    let label = owned_text_of(entry, "title")
        .or_else(|| non_blank(&value).map(str::to_owned))
        .unwrap_or_else(|| format!("{value:?}"));
    Some(Choice { label, value })
}

fn plain(entry: &Value) -> Option<Choice> {
    let value = entry.as_str()?.to_owned();
    let label = non_blank(&value)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{value:?}"));
    Some(Choice { label, value })
}

fn choices(entries: &Value, parse: fn(&Value) -> Option<Choice>) -> Option<Vec<Choice>> {
    let options: Vec<Choice> = entries
        .as_array()
        .filter(|entries| !entries.is_empty())?
        .iter()
        .map(parse)
        .collect::<Option<_>>()?;
    let labels: HashSet<&str> = options.iter().map(|option| option.label.as_str()).collect();
    (labels.len() == options.len()).then_some(options)
}

fn count(property: &Value, key: &str) -> Option<usize> {
    property[key].as_u64().and_then(|n| usize::try_from(n).ok())
}

fn kind(property: &Value) -> Option<Kind> {
    match property["type"].as_str()? {
        "string" if property["oneOf"].is_array() => {
            choices(&property["oneOf"], titled).map(Kind::Choice)
        }
        "string" if property["enum"].is_array() => {
            choices(&property["enum"], plain).map(Kind::Choice)
        }
        "string" => Some(Kind::Text {
            allows_empty: count(property, "minLength").unwrap_or(0) == 0,
        }),
        "array" => {
            let items = &property["items"];
            let options = if items["anyOf"].is_array() {
                choices(&items["anyOf"], titled)?
            } else {
                choices(&items["enum"], plain)?
            };
            let min = count(property, "minItems").unwrap_or(0);
            let max = count(property, "maxItems").unwrap_or(options.len());
            (max > 0 && min <= max && min <= options.len()).then_some(Kind::Multi {
                options,
                min,
                max,
            })
        }
        "boolean" => Some(Kind::Boolean),
        "number" => Some(Kind::Number { integer: false }),
        "integer" => Some(Kind::Number { integer: true }),
        _ => None,
    }
}

fn options(kind: &Kind) -> Vec<QuestionOption> {
    let option = |label: &str| QuestionOption {
        label: label.to_owned(),
        description: label.to_owned(),
    };
    match kind {
        Kind::Choice(options) | Kind::Multi { options, .. } => {
            options.iter().map(|choice| option(&choice.label)).collect()
        }
        Kind::Boolean => vec![option(YES), option(NO)],
        Kind::Text { .. } | Kind::Number { .. } => Vec::new(),
    }
}

fn natural(id: &str) -> Vec<(String, u128)> {
    let mut parts = Vec::new();
    let mut rest = id;
    while !rest.is_empty() {
        let text_end = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (text, tail) = rest.split_at(text_end);
        let digits_end = tail
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(tail.len());
        let (digits, tail) = tail.split_at(digits_end);
        parts.push((text.to_owned(), digits.parse().unwrap_or(u128::MAX)));
        rest = tail;
    }
    parts
}

pub(crate) fn parse(schema: &Value, message: &str) -> Option<(Form, Vec<Question>)> {
    let properties = schema["properties"]
        .as_object()
        .filter(|properties| !properties.is_empty())?;
    let required: HashSet<&str> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut ids: Vec<&String> = properties.keys().collect();
    ids.sort_by_key(|id| natural(id));
    let mut fields = Vec::new();
    for id in ids {
        let property = &properties[id];
        if non_blank(id) != Some(id.as_str()) {
            return None;
        }
        fields.push(Field {
            id: id.clone(),
            kind: kind(property)?,
            required: required.contains(id.as_str()),
            other: None,
        });
    }
    let optional_text = |id: &str| {
        fields.iter().any(|field| {
            field.id == id && !field.required && matches!(field.kind, Kind::Text { .. })
        })
    };
    let companions: Vec<(usize, String)> = fields
        .iter()
        .enumerate()
        .filter(|(_, field)| matches!(field.kind, Kind::Choice(_) | Kind::Multi { .. }))
        .filter_map(|(index, field)| {
            [
                format!("{}__other", field.id),
                format!("{}_other", field.id),
            ]
            .into_iter()
            .find(|candidate| optional_text(candidate))
            .map(|companion| (index, companion))
        })
        .collect();
    for (index, companion) in companions {
        fields[index].other = Some(companion);
    }
    let folded: HashSet<String> = fields.iter().filter_map(|f| f.other.clone()).collect();
    fields.retain(|field| !folded.contains(&field.id));
    let questions = fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let property = &properties[&field.id];
            let title = owned_text_of(property, "title");
            let fallback = || format!("Question {}", index + 1);
            let (header, question) = match owned_text_of(property, "description") {
                Some(description) => (title.unwrap_or_else(fallback), description),
                None => (
                    fallback(),
                    title.unwrap_or_else(|| message.trim().to_owned()),
                ),
            };
            Question {
                id: field.id.clone(),
                header,
                question,
                options: options(&field.kind),
                multi_select: matches!(field.kind, Kind::Multi { .. }),
            }
        })
        .collect();
    Some((Form { fields }, questions))
}

fn find<'a>(options: &'a [Choice], label: &str) -> Option<&'a Choice> {
    options.iter().find(|option| option.label == label)
}

fn number(text: &str, integer: bool) -> Option<Value> {
    if integer {
        text.parse::<i64>().ok().map(Value::from)
    } else {
        text.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Value::from)
    }
}

impl Field {
    fn answer(&self, values: &[&str], content: &mut Map<String, Value>) -> bool {
        let mut put = |key: &str, value: Value| {
            content.insert(key.to_owned(), value);
            true
        };
        match &self.kind {
            Kind::Text { .. } if !values.is_empty() => put(&self.id, json!(values.join(", "))),
            Kind::Text { allows_empty: true } if self.required => put(&self.id, json!("")),
            Kind::Text { .. } => false,
            Kind::Number { integer } => values
                .first()
                .and_then(|text| number(text, *integer))
                .is_some_and(|value| put(&self.id, value)),
            Kind::Boolean => match values.first() {
                Some(&YES) => put(&self.id, json!(true)),
                Some(&NO) => put(&self.id, json!(false)),
                _ => false,
            },
            Kind::Choice(options) => {
                let first = values.first();
                match (
                    first.and_then(|label| find(options, label)),
                    first,
                    &self.other,
                ) {
                    (Some(choice), _, _) => put(&self.id, json!(choice.value)),
                    (None, Some(text), Some(other)) => put(other, json!(text)),
                    _ => false,
                }
            }
            Kind::Multi { options, min, max } => {
                let mut picked: Vec<&str> = Vec::new();
                let mut typed: Vec<&str> = Vec::new();
                for value in values {
                    match find(options, value) {
                        Some(choice) if !picked.contains(&choice.value.as_str()) => {
                            picked.push(&choice.value)
                        }
                        Some(_) => {}
                        None => typed.push(value),
                    }
                }
                if let (Some(other), false) = (&self.other, typed.is_empty()) {
                    put(other, json!(typed.join(", ")));
                }
                let fits = picked.len() >= *min && picked.len() <= *max;
                let answered = !picked.is_empty() || (typed.is_empty() && self.required);
                fits && answered && put(&self.id, json!(picked))
            }
        }
    }
}

pub(crate) fn response(form: &Form, answers: &BTreeMap<String, Vec<String>>) -> Value {
    if answers.is_empty() {
        return json!({"action": "cancel"});
    }
    let mut content = Map::new();
    for field in &form.fields {
        let values: Vec<&str> = answers
            .get(&field.id)
            .into_iter()
            .flatten()
            .filter_map(|value| non_blank(value))
            .collect();
        let answered = field.answer(&values, &mut content);
        let typed_other = field
            .other
            .as_ref()
            .is_some_and(|other| content.contains_key(other));
        if field.required && !answered && !typed_other {
            return json!({"action": "cancel"});
        }
    }
    json!({"action": "accept", "content": content})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded() -> Value {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/agy-question.json")).unwrap();
        fixture["elicitation"].clone()
    }

    fn answers(pairs: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        pairs
            .iter()
            .map(|(id, values)| {
                (
                    (*id).to_owned(),
                    values.iter().map(|value| (*value).to_owned()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn agy_forms_fold_write_ins_into_their_questions() {
        let request = recorded();
        let (form, questions) = parse(
            &request["requestedSchema"],
            request["message"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].id, "q1");
        assert_eq!(questions[0].header, "Question 1");
        assert_eq!(questions[0].question, "Which color do you want?");
        assert_eq!(questions[0].options[1].label, "Blue");
        assert!(!questions[0].multi_select);
        assert!(questions[1].multi_select);
        assert_eq!(questions[1].options.len(), 3);

        assert_eq!(
            response(&form, &answers(&[("q1", &["Blue"]), ("q2", &["Small"])])),
            request_reply()
        );
        assert_eq!(
            response(
                &form,
                &answers(&[("q1", &["Green"]), ("q2", &["Small", "Large", "Tiny"])])
            ),
            json!({"action": "accept", "content": {
                "q1_other": "Green", "q2": ["1", "3"], "q2_other": "Tiny"
            }})
        );
        assert_eq!(
            response(&form, &BTreeMap::new()),
            json!({"action": "cancel"})
        );
    }

    fn request_reply() -> Value {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/agy-question.json")).unwrap();
        fixture["recordedReply"].clone()
    }

    #[test]
    fn typed_fields_follow_the_schema_and_required_misses_cancel() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "title": "Name", "description": "Who?"},
                "count": {"type": "integer"},
                "ok": {"type": "boolean"},
                "tag": {"type": "string", "enum": ["a", "b"]}
            },
            "required": ["count"]
        });
        let (form, questions) = parse(&schema, "Fill").unwrap();
        assert_eq!(questions[0].question, "Fill");
        assert_eq!(questions[1].header, "Name");
        assert_eq!(questions[1].question, "Who?");
        assert_eq!(questions[2].options[0].label, "Yes");
        assert_eq!(
            response(
                &form,
                &answers(&[
                    ("name", &["Ann"]),
                    ("count", &["3"]),
                    ("ok", &["No"]),
                    ("tag", &["z"])
                ])
            ),
            json!({"action": "accept", "content": {"name": "Ann", "count": 3, "ok": false}})
        );
        assert_eq!(
            response(&form, &answers(&[("count", &["three"])])),
            json!({"action": "cancel"})
        );
    }

    #[test]
    fn numbered_fields_keep_their_numeric_order() {
        let properties: Map<String, Value> = ["q10", "q2", "q1", "q1_other"]
            .into_iter()
            .map(|id| (id.to_owned(), json!({"type": "string", "enum": ["a"]})))
            .collect();
        let (_, questions) =
            parse(&json!({"type": "object", "properties": properties}), "").unwrap();
        let ids: Vec<&str> = questions.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(ids, ["q1", "q1_other", "q2", "q10"]);
    }

    #[test]
    fn schemas_a_question_cannot_hold_are_refused() {
        for property in [
            json!({"type": "object"}),
            json!({"type": "string", "enum": ["a", " a"]}),
            json!({"type": "array", "items": {"type": "string", "enum": ["a"]}, "maxItems": 0}),
            json!({"type": "array", "items": {"type": "string", "enum": ["a"]}, "minItems": 2}),
        ] {
            let schema = json!({"type": "object", "properties": {"x": property.clone()}});
            assert!(parse(&schema, "").is_none(), "{property}");
        }
        assert!(parse(&json!({"type": "object", "properties": {}}), "").is_none());
        assert!(
            parse(
                &json!({"type": "object", "properties": {" x": {"type": "string"}}}),
                ""
            )
            .is_none()
        );
    }
}
