use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use fancy_regex::Regex;

use crate::source::{LineIndex, files, relative};

const PROTOCOL: &str = "crates/s1-protocol/src";

static ITEMS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\w+\s*:\s*Vec\s*<\s*Item\s*>").expect("items field pattern"));
static TURNS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b\w+\s*:\s*Vec\s*<\s*TurnSummary\s*>").expect("turns field pattern")
});
static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\w+)\s*(?:<[^{}]*>)?\s*$").expect("name pattern"));

#[derive(Debug, PartialEq, Eq)]
pub struct Missing {
    pub line: usize,
    pub name: String,
}

pub fn scan(source: &str) -> Vec<Missing> {
    let index = LineIndex::new(source);
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut found = Vec::new();
    for (offset, ch) in source.char_indices() {
        match ch {
            '{' => stack.push((offset, String::new())),
            '}' => {
                let Some((start, body)) = stack.pop() else {
                    continue;
                };
                let has = |pattern: &Regex| pattern.is_match(&body).unwrap_or(false);
                if has(&ITEMS) && !has(&TURNS) {
                    let head = &source[..start];
                    let name = NAME
                        .captures(head)
                        .ok()
                        .flatten()
                        .and_then(|captures| captures.get(1))
                        .map_or_else(|| "?".to_owned(), |name| name.as_str().to_owned());
                    found.push(Missing {
                        line: index.position(start).0,
                        name,
                    });
                }
            }
            _ => {
                if let Some((_, body)) = stack.last_mut() {
                    body.push(ch);
                }
            }
        }
    }
    found.sort_by_key(|missing| missing.line);
    found
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for path in files(&root.join(PROTOCOL), &[]) {
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let shown = relative(root, &path);
        problems.extend(scan(&source).into_iter().map(|missing| {
            format!(
                "{shown}:{}: `{}` carries `Vec<Item>` without `Vec<TurnSummary>` [items-with-turns]. The client folds items into their turns (Worked for, the footer, the file list) and shows items of a turn it has no summary for as an unfinished turn, so send the summaries of the turns these items belong to (`Store::turns_for`), as the thread snapshot does.",
                missing.line, missing.name
            )
        }));
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::{Missing, scan};

    #[test]
    fn items_need_their_turns() {
        let source =
            "pub struct HistoryPage {\n    pub items: Vec<Item>,\n    pub has_more: bool,\n}\n";
        assert_eq!(
            scan(source),
            vec![Missing {
                line: 1,
                name: "HistoryPage".to_owned()
            }]
        );
    }

    #[test]
    fn items_with_turns_pass() {
        let source = "pub struct HistoryPage {\n    pub items: Vec<Item>,\n    #[serde(default)]\n    pub turns: Vec<TurnSummary>,\n}\n";
        assert!(scan(source).is_empty());
    }

    #[test]
    fn enum_variants_are_checked_on_their_own() {
        let ok = "pub enum Sub {\n    Catchup { from_seq: u64 },\n    Snapshot {\n        items: Vec<Item>,\n        turns: Vec<TurnSummary>,\n    },\n}\n";
        assert!(scan(ok).is_empty());
        let bad = "pub enum Sub {\n    Snapshot { items: Vec<Item> },\n    Turns { turns: Vec<TurnSummary> },\n}\n";
        assert_eq!(
            scan(bad),
            vec![Missing {
                line: 2,
                name: "Snapshot".to_owned()
            }]
        );
    }

    #[test]
    fn other_vectors_are_ignored() {
        assert!(
            scan("pub struct A {\n    pub items: Vec<ItemId>,\n    pub list: Vec<Item2>,\n}\n")
                .is_empty()
        );
    }
}
