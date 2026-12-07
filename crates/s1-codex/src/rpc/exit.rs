use s1_provider::output::{C1Controls, strip_vt};

use super::STDERR_EXCERPT_MAX_CHARS;

pub fn exit_message(code: Option<i32>, stderr_tail: &str) -> String {
    let base = match code {
        Some(code) => format!("Codex App Server process exited with code {code}"),
        None => "Codex App Server process exited".to_owned(),
    };
    match stderr_excerpt(stderr_tail) {
        Some(excerpt) => format!("{base}: {excerpt}"),
        None => base,
    }
}

pub(super) fn is_error_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    let head_len = lower.chars().take_while(|c| c.is_ascii_lowercase()).count();
    let (head, rest) = lower.split_at(head_len);
    let named = head.ends_with("error") || head == "fatal";
    if !named {
        return false;
    }
    let rest = rest
        .strip_prefix(' ')
        .filter(|r| r.starts_with('['))
        .unwrap_or(rest);
    let rest = match rest.strip_prefix('[') {
        Some(inner) => match inner.find(']') {
            Some(end) if end > 0 => &inner[end + 1..],
            _ => return false,
        },
        None => rest,
    };
    rest.strip_prefix(':').is_some_and(|after| {
        after
            .trim_start()
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace())
    })
}

pub(super) fn is_exit_summary(line: &str) -> bool {
    let lower = line.to_lowercase();
    let trimmed = lower.strip_suffix('.').unwrap_or(&lower);
    let digits = trimmed
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .count();
    if digits == 0 {
        return false;
    }
    let head = trimmed[..trimmed.len() - digits].trim_end();
    if head.len() == trimmed.len() - digits {
        return false;
    }
    ["exit status", "exit code", "exited with code"]
        .iter()
        .any(|phrase| {
            head.ends_with(phrase)
                && head[..head.len() - phrase.len()]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric() && c != '_')
        })
}

pub fn stderr_excerpt(tail: &str) -> Option<String> {
    let lines: Vec<String> = strip_vt(tail, C1Controls::Keep)
        .split('\n')
        .map(|line| {
            line.strip_suffix('\r')
                .unwrap_or(line)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect();
    let last = lines.last()?;
    let error_index = lines.iter().rposition(|l| is_error_line(l));
    let index = match error_index {
        Some(index) if !is_exit_summary(last) => index,
        _ => lines.len() - 1,
    };
    let line = &lines[index];
    let excerpt = if is_exit_summary(line) {
        lines[index.saturating_sub(2)..=index].join(" | ")
    } else {
        line.clone()
    };
    let count = excerpt.chars().count();
    if count <= STDERR_EXCERPT_MAX_CHARS {
        return Some(excerpt);
    }
    if &excerpt != line {
        let keep: String = excerpt
            .chars()
            .skip(count - (STDERR_EXCERPT_MAX_CHARS - 1))
            .collect();
        Some(format!("…{keep}"))
    } else {
        let keep: String = excerpt.chars().take(STDERR_EXCERPT_MAX_CHARS - 1).collect();
        Some(format!("{keep}…"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpt_prefers_last_error_line() {
        let tail = "\u{1b}[31mstarting\u{1b}[0m\nError: config invalid\n    at foo (x.js:1)\n";
        assert_eq!(
            stderr_excerpt(tail).as_deref(),
            Some("Error: config invalid")
        );
        let summary = "a\nb\nreal failure\nprocess exited with code 3\n";
        assert_eq!(
            stderr_excerpt(summary).as_deref(),
            Some("b | real failure | process exited with code 3")
        );
        assert_eq!(stderr_excerpt("  \n"), None);
        assert_eq!(
            exit_message(Some(3), "error: boom\n"),
            "Codex App Server process exited with code 3: error: boom"
        );
        assert_eq!(exit_message(None, ""), "Codex App Server process exited");
        assert!(is_error_line("Error [ERR_MODULE_NOT_FOUND]: nope"));
        assert!(is_error_line("TypeError: x"));
        assert!(!is_error_line("errors are fine"));
    }
}
