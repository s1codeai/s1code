use serde_json::Value;

pub fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub fn non_blank(text: &str) -> Option<&str> {
    Some(text.trim()).filter(|text| !text.is_empty())
}

pub fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    str_of(value, key).and_then(non_blank)
}

pub fn owned_text_of(value: &Value, key: &str) -> Option<String> {
    text_of(value, key).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn text_fields_are_trimmed_and_blank_ones_dropped() {
        let value = json!({"name": " a ", "blank": "  ", "count": 3});
        assert_eq!(str_of(&value, "name"), Some(" a "));
        assert_eq!(str_of(&value, "count"), None);
        assert_eq!(text_of(&value, "name"), Some("a"));
        assert_eq!(text_of(&value, "blank"), None);
        assert_eq!(owned_text_of(&value, "name").as_deref(), Some("a"));
        assert_eq!(non_blank(" \n"), None);
    }
}
