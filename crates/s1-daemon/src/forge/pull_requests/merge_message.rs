use std::sync::LazyLock;

use regex::Regex;

static FENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^ {0,3}(`{3,}|~{3,})([^\r\n]*)$").expect("valid Markdown fence pattern")
});
static TRAILER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^co-authored-by:([^\r\n]*)<([^<>]*)>$")
        .expect("valid co-author trailer pattern")
});
static COPILOT_BOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]+\+copilot@users\.noreply\.github\.com$")
        .expect("valid Copilot bot email pattern")
});
static AGENT_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\[([^\[\]\r\n]+)\]\(https://(?:claude\.ai|claude\.com|www\.anthropic\.com|chatgpt\.com|openai\.com|cursor\.com|github\.com|opencode\.ai|x\.ai|antigravity\.google)(?:/[^\s)\[\]]*)?\)").expect("valid agent link pattern")
});
static GENERATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:🤖\s*)?generated (?:with|by)\s+(?:claude(?: code)?|codex|cursor|github copilot|copilot|opencode|grok|antigravity)[.!]?$").expect("valid agent attribution pattern")
});

fn is_agent_author(text: &str) -> bool {
    let Some(author) = TRAILER.captures(text) else {
        return false;
    };
    let email = author[2].to_ascii_lowercase();
    match email.as_str() {
        "noreply@anthropic.com"
        | "claude@anthropic.com"
        | "noreply@openai.com"
        | "codex@openai.com"
        | "cursoragent@cursor.com"
        | "copilot@github.com" => true,
        "noreply@github.com" => {
            let name = author[1].trim();
            name.eq_ignore_ascii_case("copilot") || name.eq_ignore_ascii_case("github copilot")
        }
        other => COPILOT_BOT.is_match(other),
    }
}

fn text_line(line: &str) -> &str {
    line.strip_suffix("\r\n")
        .or_else(|| line.strip_suffix('\n'))
        .unwrap_or(line)
}

fn is_blank(line: &str) -> bool {
    line.bytes().all(|byte| matches!(byte, b' ' | b'\t'))
}

fn without_list_marker(text: &str) -> &str {
    match text.strip_prefix(['-', '*']) {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
        Some(_) | None => text,
    }
}

pub(super) fn remove_agent_credits(message: &str) -> String {
    let mut fence: Option<&str> = None;
    let mut removed = false;
    let mut kept = Vec::new();
    for raw_line in message.split_inclusive('\n') {
        let line = text_line(raw_line);
        if line.starts_with("    ") || line.starts_with('\t') {
            kept.push(raw_line);
            continue;
        }
        if let Some(delimiter) = FENCE.captures(line) {
            let (_, [marker, remainder]) = delimiter.extract();
            match fence {
                None if marker.starts_with('~') || !remainder.contains('`') => fence = Some(marker),
                Some(open) if marker.starts_with(open) && is_blank(remainder) => fence = None,
                Some(_) | None => {}
            }
            kept.push(raw_line);
            continue;
        }
        let text = without_list_marker(line.trim());
        if fence.is_none()
            && (is_agent_author(text) || GENERATED.is_match(&AGENT_LINK.replace_all(text, "$1")))
        {
            removed = true;
        } else {
            kept.push(raw_line);
        }
    }
    if !removed {
        return message.to_owned();
    }
    while kept.len() > 1
        && kept.last().is_some_and(|line| {
            let line = line.strip_suffix('\n').unwrap_or(line);
            is_blank(line.strip_suffix('\r').unwrap_or(line))
        })
    {
        kept.pop();
    }
    let result = kept.concat();
    text_line(&result).to_owned()
}

#[cfg(test)]
mod tests {
    use super::remove_agent_credits;

    #[test]
    fn agent_credits_preserve_prose_humans_code_and_line_endings() {
        let trailer = "Co-authored-by: Claude <noreply@anthropic.com>";
        let example = format!(
            "Example:\n\n```text\n{trailer}\n```\n\n> {trailer}\n\n    {trailer}\n\n{trailer}"
        );
        let cases = [
            (
                "Details about Claude support.\n\n\nCo-authored-by: Alice <alice@example.com>\nCo-authored-by: Claude <noreply@anthropic.com>\n* Co-authored-by: Codex <noreply@openai.com>\nco-authored-by: Cursor <cursoragent@cursor.com>\nCo-authored-by: Copilot <copilot@github.com>\nCo-Authored-By:\tGitHub Copilot   <NOREPLY@GITHUB.COM>\n\n🤖 Generated with [Claude Code](https://claude.ai/code)",
                "Details about Claude support.\n\n\nCo-authored-by: Alice <alice@example.com>",
            ),
            (
                "Details\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-Authored-By: Claude <noreply@anthropic.com>",
                "Details",
            ),
            (
                "Fix parser\n\nCo-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>\nCo-authored-by: Copilot <175728472+Copilot@users.noreply.github.com>\nCo-authored-by: copilot-swe-agent[bot] <198982749+Copilot@users.noreply.github.com>\nCo-authored-by: Sam <4821+copilot-fan@users.noreply.github.com>",
                "Fix parser\n\nCo-authored-by: Sam <4821+copilot-fan@users.noreply.github.com>",
            ),
            (
                "Details\r\n\r\nCo-authored-by: Claude <noreply@anthropic.com>\r\nCo-authored-by: Alice <alice@example.com>",
                "Details\r\n\r\nCo-authored-by: Alice <alice@example.com>",
            ),
            (example.as_str(), example.rsplit_once("\n\n").unwrap().0),
        ];
        for (message, expected) in cases {
            assert_eq!(remove_agent_credits(message), expected);
        }
        let unchanged = "Co-authored-by: Claude <claude@example.com>\nCo-authored-by: Alice <noreply@github.com>\nCo-authored-by: Release Bot <release@example.com>\nGenerated by our new Claude integration.\nGenerated with [Claude Code](https://example.com)\n";
        assert_eq!(remove_agent_credits(unchanged), unchanged);
    }
}
