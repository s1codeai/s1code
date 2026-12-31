use serde_json::Value;

pub fn error_info_code(info: &Value) -> Option<String> {
    match info {
        Value::String(code) => Some(code.clone()),
        Value::Object(map) => map.keys().next().cloned(),
        _ => None,
    }
}

pub fn error_info_is_auth(info: &Value) -> bool {
    if info.as_str() == Some("unauthorized") {
        return true;
    }
    info.as_object()
        .and_then(|map| map.values().next())
        .and_then(|detail| detail.get("httpStatusCode"))
        .and_then(Value::as_i64)
        == Some(401)
}

pub fn is_archived_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    contains_word(&lower, "codex unarchive")
        || phrase_with_token(&lower, "session ", " is archived")
}

pub fn is_closing_error(message: &str) -> bool {
    phrase_with_token(&message.to_lowercase(), "thread ", " is closing")
}

pub fn is_active_writer_error(code: i64, message: &str) -> bool {
    code == -32600 && message.contains("already has an active writer")
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn boundary_before(text: &str, index: usize) -> bool {
    text[..index]
        .chars()
        .next_back()
        .is_none_or(|c| !is_word_char(c))
}

fn boundary_after(text: &str, index: usize) -> bool {
    text[index..]
        .chars()
        .next()
        .is_none_or(|c| !is_word_char(c))
}

fn contains_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle)
        .any(|(i, _)| boundary_before(text, i) && boundary_after(text, i + needle.len()))
}

fn phrase_with_token(text: &str, head: &str, tail: &str) -> bool {
    text.match_indices(head).any(|(i, _)| {
        if !boundary_before(text, i) {
            return false;
        }
        let rest = &text[i + head.len()..];
        let token_len = rest
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(rest.len(), |(n, _)| n);
        token_len > 0
            && rest[token_len..].starts_with(tail)
            && boundary_after(rest, token_len + tail.len())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resume_error_patterns() {
        assert!(is_archived_error(
            "session 019f-abc is archived; run `codex unarchive`"
        ));
        assert!(is_archived_error("Please run codex unarchive first"));
        assert!(!is_archived_error("session is archived"));
        assert!(is_closing_error("thread 019f is closing"));
        assert!(!is_closing_error("thread 019f is closingly"));
        assert!(is_active_writer_error(
            -32600,
            "thread 019f already has an active writer"
        ));
        assert!(!is_active_writer_error(
            -32603,
            "already has an active writer"
        ));
    }

    #[test]
    fn error_info_codes() {
        assert_eq!(
            error_info_code(&json!("serverOverloaded")).as_deref(),
            Some("serverOverloaded")
        );
        assert_eq!(
            error_info_code(&json!({ "responseTooManyFailedAttempts": { "httpStatusCode": 429 } }))
                .as_deref(),
            Some("responseTooManyFailedAttempts")
        );
        assert_eq!(error_info_code(&Value::Null), None);
        assert!(error_info_is_auth(&json!("unauthorized")));
        assert!(error_info_is_auth(
            &json!({ "httpConnectionFailed": { "httpStatusCode": 401 } })
        ));
        assert!(!error_info_is_auth(&json!("serverOverloaded")));
    }
}
