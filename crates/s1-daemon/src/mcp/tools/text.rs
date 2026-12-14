use serde_json::Value;
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

const SUBAGENT_TITLE_MAX: usize = 72;
const SUBAGENT_TITLE_KEEP: usize = 69;
const OUTPUT_SCHEMA_MAX_CHARS: usize = 32_000;

pub fn first_line_title(text: &str) -> Option<String> {
    text.split(['\r', '\n', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

pub fn truncate_utf16(text: &str, max: usize, keep: usize) -> String {
    if text.encode_utf16().count() <= max {
        return text.to_owned();
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut length = 0;
    let mut next = "";
    for grapheme in text.graphemes(true) {
        let units = grapheme.encode_utf16().count();
        if length + units > keep {
            next = grapheme;
            break;
        }
        kept.push(grapheme);
        length += units;
    }
    while !kept.is_empty() && next.chars().next().is_some_and(is_combining_mark) {
        next = kept.pop().unwrap_or_default();
    }
    format!("{}...", kept.concat())
}

pub fn subagent_title(
    parent_title: &str,
    title: Option<&str>,
    prompt: &str,
    ordinal: usize,
) -> String {
    let detail = title
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .or_else(|| Some(prompt.trim()).filter(|prompt| !prompt.is_empty()));
    match detail {
        Some(detail) => truncate_utf16(detail, SUBAGENT_TITLE_MAX, SUBAGENT_TITLE_KEEP),
        None => format!("{parent_title} subagent {ordinal}"),
    }
}

fn is_provider_command(text: &str) -> bool {
    let command = text.trim().to_lowercase();
    command == "/compact"
        || command == "/logout"
        || command == "/goal"
        || command
            .strip_prefix("/goal")
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

pub fn output_request_problem(schema: &Value, text: &str) -> Option<&'static str> {
    if is_provider_command(text) {
        return Some("A command cannot be asked for a result. Ask for it in a message.");
    }
    if schema.to_string().chars().count() > OUTPUT_SCHEMA_MAX_CHARS {
        return Some("The output schema is larger than 32000 characters.");
    }
    if jsonschema::draft202012::new(schema).is_err() {
        return Some("The output schema is not a usable JSON Schema.");
    }
    None
}

pub fn cut_graphemes(text: &str, limit: usize) -> (&str, bool) {
    let mut starts = Vec::new();
    let mut count = 0;
    for (index, grapheme) in text.grapheme_indices(true) {
        count += grapheme.chars().count();
        if count > limit {
            let mut end = index;
            while end > 0 && text[end..].chars().next().is_some_and(is_combining_mark) {
                end = starts.pop().unwrap_or(0);
            }
            return (&text[..end], true);
        }
        starts.push(index);
    }
    (text, false)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn text_is_cut_at_whole_graphemes_like_t3() {
        assert_eq!(cut_graphemes("abc", 3), ("abc", false));
        assert_eq!(cut_graphemes("abcd", 3), ("abc", true));
        assert_eq!(cut_graphemes("ab🇯🇵", 3), ("ab", true));
        assert_eq!(cut_graphemes("aé", 2), ("aé", false));
        assert_eq!(cut_graphemes("ae\u{301}", 2), ("a", true));
    }

    #[test]
    fn titles_are_cut_between_whole_graphemes_like_t3() {
        let flag = format!("{}\u{1f1ef}\u{1f1f5} and more", "a".repeat(76));
        assert_eq!(
            truncate_utf16(&flag, 80, 77),
            format!("{}...", "a".repeat(76))
        );
        let myanmar = format!("{}\u{1000}\u{102c} and more work.", "a".repeat(76));
        assert_eq!(
            truncate_utf16(&myanmar, 80, 77),
            format!("{}...", "a".repeat(76))
        );
        assert_eq!(truncate_utf16("short", 80, 77), "short");
        let plain = "b".repeat(90);
        assert_eq!(
            truncate_utf16(&plain, 80, 77),
            format!("{}...", "b".repeat(77))
        );
    }

    #[test]
    fn output_requests_are_checked_like_t3() {
        let schema = json!({ "type": "object" });
        assert_eq!(
            output_request_problem(&schema, " /Compact "),
            Some("A command cannot be asked for a result. Ask for it in a message.")
        );
        assert_eq!(
            output_request_problem(&schema, "/goal ship it"),
            Some("A command cannot be asked for a result. Ask for it in a message.")
        );
        assert_eq!(output_request_problem(&schema, "Summarize"), None);
        assert_eq!(
            output_request_problem(&json!({ "type": 5 }), "Summarize"),
            Some("The output schema is not a usable JSON Schema.")
        );
        let huge = json!({ "description": "x".repeat(OUTPUT_SCHEMA_MAX_CHARS) });
        assert_eq!(
            output_request_problem(&huge, "Summarize"),
            Some("The output schema is larger than 32000 characters.")
        );
    }
}
