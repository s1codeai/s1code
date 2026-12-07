use s1_protocol::ids::ThreadId;
use serde_json::Value;

use crate::store::QueuedMessage;

fn is_currency_symbol(c: char) -> bool {
    matches!(
        c,
        '$' | '¢'..='¥'
            | '֏'
            | '؋'
            | '৲'
            | '৳'
            | '৻'
            | '૱'
            | '௹'
            | '฿'
            | '៛'
            | '\u{20A0}'..='\u{20C0}'
            | '꠸'
            | '﷼'
            | '﹩'
            | '＄'
            | '￠'
            | '￡'
            | '￥'
            | '￦'
    )
}

fn starts_with_command(text: &str) -> bool {
    let mut chars = text.trim_start().chars();
    match chars.next() {
        Some('/') => true,
        Some(c) if is_currency_symbol(c) => chars
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-'))
            .any(|c| c.is_ascii_alphabetic()),
        _ => false,
    }
}

pub fn with_sender_note(sender: Option<&ThreadId>, text: &str) -> String {
    let Some(sender) = sender else {
        return text.to_owned();
    };
    if starts_with_command(text) {
        return text.to_owned();
    }
    let note = format!(
        "[s1code: the agent in s1code thread {} sent this message, not the user.]",
        Value::String(sender.to_string())
    );
    if text.is_empty() {
        note
    } else {
        format!("{note}\n\n{text}")
    }
}

pub fn output_instructions(schema: &Value) -> String {
    [
        "A program reads the result of this turn, not a person.".to_owned(),
        "When the work is done, call the `s1_submit_output` tool once with `json` set to JSON text matching this JSON Schema:".to_owned(),
        schema.to_string(),
        "If you could not finish, still submit, with the fields that say so. A rejected submission names what did not fit: correct it and submit again.".to_owned(),
    ]
    .join("\n")
}

pub fn provider_text(
    entry: &QueuedMessage,
    lookup: impl Fn(&str) -> Option<crate::runtime::context::ThreadRecord>,
) -> String {
    let sender = entry
        .delegated_from
        .as_ref()
        .map(|from| &from.parent_thread_id);
    let text = with_sender_note(
        sender,
        &crate::runtime::context::project(&entry.text, entry.context.as_ref(), lookup),
    );
    match &entry.output_schema {
        Some(schema) if !starts_with_command(&entry.text) => {
            format!("{text}\n\n{}", output_instructions(schema))
        }
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sender_note_follows_t3_and_spares_commands() {
        let sender = ThreadId::from_raw("thr_A");
        assert_eq!(
            with_sender_note(Some(&sender), "Review it"),
            "[s1code: the agent in s1code thread \"thr_A\" sent this message, not the user.]\n\nReview it"
        );
        assert_eq!(with_sender_note(Some(&sender), "/compact"), "/compact");
        assert_eq!(
            with_sender_note(Some(&sender), "$deploy now"),
            "$deploy now"
        );
        assert_ne!(with_sender_note(Some(&sender), "$5 budget"), "$5 budget");
        assert_eq!(with_sender_note(None, "hi"), "hi");
    }

    #[test]
    fn output_instructions_match_t3() {
        assert_eq!(
            output_instructions(&json!({ "type": "object" })),
            "A program reads the result of this turn, not a person.\nWhen the work is done, call the `s1_submit_output` tool once with `json` set to JSON text matching this JSON Schema:\n{\"type\":\"object\"}\nIf you could not finish, still submit, with the fields that say so. A rejected submission names what did not fit: correct it and submit again."
        );
    }
}
