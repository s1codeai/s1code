use std::sync::LazyLock;

use fancy_regex::Regex;

use super::{Document, blocks};
use crate::source::LineIndex;

static HISTORY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:PR|pull request|issue)s? ?#\d+|\(#\d+\)|\b20\d\d-\d\d-\d\d\b")
        .expect("history pattern")
});

pub fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

pub fn check(document: &Document) -> Vec<String> {
    let index = LineIndex::new(&document.text);
    let mut problems = Vec::new();
    for block in blocks(&document.text) {
        let mut report = |message: &str| {
            let line = index.position(block.offset).0;
            problems.push(format!("{}:{line}: {message}", document.path));
        };
        if block.prose.chars().any(is_cjk) {
            report(
                "Documents are in English. Put Chinese in a code span only to quote the interface.",
            );
        }
        if HISTORY.is_match(&block.prose).unwrap_or(false) {
            report(
                "Describe how it is now. Pull request numbers and dates belong in the Git history.",
            );
        }
        if block.prose.contains('§') {
            report("Section numbers go stale. Link to the heading, as in `docs/FRONTEND.md#text`.");
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        check(&Document {
            path: "docs/X.md".into(),
            text: text.into(),
        })
        .iter()
        .map(|problem| problem.split(' ').take(4).collect::<Vec<_>>().join(" "))
        .collect()
    }

    #[test]
    fn chinese_is_allowed_only_as_quoted_copy() {
        assert_eq!(
            lines(
                "# Skill\n\nRun the check, then 提交。\n\nQuote copy as `取消归档`.\n\n```sh\necho 好\n```\n"
            ),
            ["docs/X.md:3: Documents are in"]
        );
    }

    #[test]
    fn history_and_section_numbers_are_refused() {
        assert_eq!(
            lines("Fixed in PR #109.\n\n- Moved (#12)\n\nSince 2026-12-07.\n\nSee §7.\n"),
            [
                "docs/X.md:1: Describe how it",
                "docs/X.md:3: Describe how it",
                "docs/X.md:5: Describe how it",
                "docs/X.md:7: Section numbers go",
            ]
        );
        assert!(
            lines("Version `X.Y.Z-nightly.YYYYMMDD.N`, color `#123456`, measured on 30 December 2026.\n")
                .is_empty()
        );
    }
}
