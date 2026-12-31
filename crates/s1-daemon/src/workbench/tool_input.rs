use serde_json::Value;

const MAX_TEXT_BYTES: usize = 2_000;
const MAX_BYTES: usize = 16_000;
const HIDDEN: &str = "••••";
const SECRET_NAMES: [&str; 8] = [
    "password",
    "passwd",
    "secret",
    "token",
    "apikey",
    "authorization",
    "credential",
    "privatekey",
];

pub fn bound(input: &mut Value) {
    let mut left = MAX_BYTES;
    keep(input, &mut left);
}

fn is_secret(name: &str) -> bool {
    let name: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    SECRET_NAMES.iter().any(|secret| name.ends_with(secret))
}

fn keep(value: &mut Value, left: &mut usize) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
        Value::String(text) => {
            let limit = MAX_TEXT_BYTES.min(*left);
            if text.len() > limit {
                text.truncate(text.floor_char_boundary(limit));
                text.push('…');
            }
            *left = left.saturating_sub(text.len());
        }
        Value::Array(values) => values.retain_mut(|value| keep(value, left)),
        Value::Object(object) => object.retain(|name, value| {
            if value.is_string() && is_secret(name) {
                *value = HIDDEN.into();
            }
            *left = left.saturating_sub(name.len());
            keep(value, left)
        }),
    }
    true
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn stored_arguments_are_short_and_hold_no_secrets() {
        let mut input = json!({
            "title": "Parser",
            "api_key": "abc",
            "headers": {"Authorization": "Bearer abc"},
            "max_tokens": 200,
            "body": "é".repeat(4_000),
        });
        bound(&mut input);
        assert_eq!(input["title"], "Parser");
        assert_eq!(input["api_key"], HIDDEN);
        assert_eq!(input["headers"]["Authorization"], HIDDEN);
        assert_eq!(input["max_tokens"], 200);
        let body = input["body"].as_str().unwrap();
        assert!(body.len() <= MAX_TEXT_BYTES + '…'.len_utf8() && body.ends_with('…'));

        let mut rows = json!({ "rows": vec!["x".repeat(500); 1_000] });
        bound(&mut rows);
        let kept = rows["rows"].as_array().unwrap().len();
        assert!((20..40).contains(&kept), "{kept}");
    }
}
