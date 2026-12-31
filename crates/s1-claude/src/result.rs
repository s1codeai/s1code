use std::path::Path;

use s1_protocol::event::Usage;
use s1_provider::json::str_of;
use serde_json::Value;

use crate::wire::CONVERSATION_NOT_FOUND;

pub const USAGE_LIMIT_TEXT: &str =
    "Claude usage limit reached. Send the message again once the limit resets.";
pub const CONTEXT_WINDOW_FULL_ERROR: &str = "Claude stopped: the prompt exceeds the model's context window. Run /compact or start a new thread.";

pub fn signed_out_message(config_dir: Option<&str>, cwd: &Path) -> String {
    let configuration = match config_dir {
        Some(dir) => format!(
            " from {}, with CLAUDE_CONFIG_DIR set to {}",
            quote_path(&cwd.display().to_string()),
            quote_path(dir)
        ),
        None => String::new(),
    };
    format!(
        "Claude could not authenticate. For subscription login, run `claude auth login` on this environment's machine{configuration}, then start a new thread. For API-key authentication, check this instance's configured credentials."
    )
}

pub fn quote_path(path: &str) -> String {
    serde_json::to_string(path).unwrap_or_else(|_| path.to_owned())
}

pub fn conversation_missing(frame: &Value) -> Option<String> {
    if str_of(frame, "type") != Some("result") || str_of(frame, "subtype") == Some("success") {
        return None;
    }
    frame
        .get("errors")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find(|e| e.starts_with(CONVERSATION_NOT_FOUND))
        .map(str::to_owned)
}

pub fn usage_from_result(frame: &Value) -> Usage {
    let usage = frame.get("usage");
    let field = |key: &str| usage.and_then(|u| u.get(key)).and_then(Value::as_u64);
    let input = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .iter()
    .filter_map(|k| field(k))
    .reduce(|a, b| a + b);
    let models = frame.get("modelUsage").and_then(Value::as_object);
    let single_model = models.is_none_or(|models| models.len() <= 1);
    Usage {
        input_tokens: input,
        output_tokens: field("output_tokens"),
        model_id: models
            .filter(|models| models.len() == 1)
            .and_then(|models| models.keys().next().cloned()),
        cache_read_tokens: input
            .filter(|_| single_model)
            .map(|_| field("cache_read_input_tokens").unwrap_or(0)),
        cache_write_tokens: input
            .filter(|_| single_model)
            .map(|_| field("cache_creation_input_tokens").unwrap_or(0)),
        cache_write_1h_tokens: usage
            .and_then(|u| u.pointer("/cache_creation/ephemeral_1h_input_tokens"))
            .and_then(Value::as_u64),
        reported_cost_nanos: frame
            .get("total_cost_usd")
            .and_then(Value::as_f64)
            .filter(|usd| usd.is_finite() && (0.0..=(i64::MAX as f64 / 1e9)).contains(usd))
            .map(|usd| (usd * 1e9).round() as u64),
        ..Usage::default()
    }
}

pub fn request_context(usage: Option<&Value>) -> Option<u64> {
    let usage = usage?;
    let total: u64 = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .iter()
    .filter_map(|k| usage.get(*k).and_then(Value::as_u64))
    .sum();
    (total > 0).then_some(total)
}

pub fn context_window(frame: &Value, model: Option<&str>) -> Option<u64> {
    let entries = frame.get("modelUsage")?.as_object()?;
    let window = |v: &Value| {
        v.get("contextWindow")
            .and_then(Value::as_u64)
            .filter(|w| *w > 0)
    };
    if let Some(model) = model.filter(|m| !m.is_empty()) {
        if let Some(w) = entries.get(model).and_then(window) {
            return Some(w);
        }
        if let Some(w) = entries
            .iter()
            .filter(|(k, _)| k.starts_with(model) || model.starts_with(k.as_str()))
            .find_map(|(_, v)| window(v))
        {
            return Some(w);
        }
    }
    entries.values().filter_map(window).max()
}

pub fn terminal_result_error(reason: Option<&str>, hint: Option<&str>) -> Option<String> {
    let text = match reason? {
        "api_error" => {
            return Some(
                hint.unwrap_or("Claude gave up after repeated API errors.")
                    .to_owned(),
            );
        }
        "malformed_tool_use_exhausted" => "Claude gave up after repeated malformed tool calls.",
        "budget_exhausted" => "Claude stopped: the turn's token budget was exhausted.",
        "structured_output_retry_exhausted" => {
            "Claude could not produce the requested structured output."
        }
        "tool_deferred_unavailable" => {
            "Claude could not resume a deferred tool call: the tool is no longer available."
        }
        "turn_setup_failed" => "Claude could not start the turn.",
        "blocking_limit" => return Some(hint.unwrap_or(CONTEXT_WINDOW_FULL_ERROR).to_owned()),
        "rapid_refill_breaker" => {
            "Claude stopped: the context refilled too quickly after compaction."
        }
        "prompt_too_long" => CONTEXT_WINDOW_FULL_ERROR,
        "image_error" => "Claude stopped: an image in the conversation could not be processed.",
        "model_error" => "Claude stopped: the model returned an error.",
        _ => return None,
    };
    Some(text.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalStatus {
    Completed,
    Interrupted,
    Cancelled,
    Failed,
}

pub fn api_error_status(frame: &Value) -> Option<u64> {
    frame.get("api_error_status").and_then(Value::as_u64)
}

pub fn is_success(frame: &Value) -> bool {
    str_of(frame, "subtype") == Some("success")
}

pub fn is_error_flag(frame: &Value) -> bool {
    frame.get("is_error").and_then(Value::as_bool) == Some(true)
}

pub fn result_errors(frame: &Value) -> Vec<&str> {
    frame
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| errors.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

pub fn terminal_status(frame: &Value, hint: Option<&str>) -> TerminalStatus {
    let reason = str_of(frame, "terminal_reason");
    if matches!(reason, Some("aborted_tools" | "aborted_streaming")) {
        return TerminalStatus::Interrupted;
    }
    if is_success(frame) {
        let status = api_error_status(frame);
        return if status == Some(529)
            || status == Some(429)
            || terminal_result_error(reason, hint).is_some()
            || (is_error_flag(frame) && hint.is_some())
        {
            TerminalStatus::Failed
        } else {
            TerminalStatus::Completed
        };
    }
    let text = result_errors(frame).join("\n").to_lowercase();
    if text.contains("interrupt") {
        TerminalStatus::Interrupted
    } else if text.contains("cancel") {
        TerminalStatus::Cancelled
    } else {
        TerminalStatus::Failed
    }
}

pub fn failure_message(frame: &Value, hint: Option<&str>) -> Option<String> {
    let success = is_success(frame);
    let is_error = is_error_flag(frame);
    let errors = result_errors(frame);
    let listed = if success && !is_error {
        None
    } else {
        errors
            .iter()
            .find(|e| !e.starts_with("[ede_diagnostic]"))
            .map(|e| (*e).to_owned())
    };
    let result_text = str_of(frame, "result").unwrap_or_default();
    let reason = str_of(frame, "terminal_reason");
    let api_error_message =
        (success && reason == Some("api_error") && result_text.trim().starts_with("API Error:"))
            .then(|| result_text.chars().take(500).collect::<String>());
    let status = api_error_status(frame);
    let structured = if success && status == Some(529) {
        Some("Claude API is overloaded (529). Try again shortly.".to_owned())
    } else if success && status == Some(429) {
        Some("Claude API rate limit reached. Try again later.".to_owned())
    } else {
        terminal_result_error(reason, hint.or(api_error_message.as_deref()))
    };
    if !success {
        return Some(listed.or(structured).unwrap_or_else(|| errors.join("\n")));
    }
    if !is_error && structured.is_none() {
        return None;
    }
    Some(
        listed
            .or(structured)
            .or_else(|| hint.map(str::to_owned))
            .unwrap_or_else(|| result_text.to_owned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn conversation_missing_is_detected() {
        let frame = json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["No conversation found with session ID: 7c1d"]});
        assert_eq!(
            conversation_missing(&frame).as_deref(),
            Some("No conversation found with session ID: 7c1d")
        );
        assert!(conversation_missing(&json!({"type": "result", "subtype": "success"})).is_none());
    }
}
