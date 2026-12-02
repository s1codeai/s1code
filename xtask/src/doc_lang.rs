use std::{fs, path::Path};

use anyhow::{Context, Result};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::source::{LineIndex, files, relative};

const MIN_ENGLISH_WORDS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Audience {
    Owner,
    Agent,
}

fn audience(path: &str) -> Audience {
    let owner = path == "AGENTS.md"
        || path.starts_with("docs/research/")
        || path.starts_with("docs/spikes/")
        || path.starts_with("app/assets/")
        || path.starts_with("evals/")
        || path
            .strip_prefix("docs/")
            .is_some_and(|name| !name.contains('/') && name != "DEVELOPMENT.md");
    if owner {
        Audience::Owner
    } else {
        Audience::Agent
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

fn unquoted(text: &str) -> String {
    let mut out = String::new();
    let mut closing: Option<char> = None;
    for c in text.chars() {
        match closing {
            Some(end) if c == end => closing = None,
            Some(_) => {}
            None => match c {
                '「' => closing = Some('」'),
                '“' => closing = Some('”'),
                '"' => closing = Some('"'),
                _ => out.push(c),
            },
        }
    }
    out
}

fn english_words(text: &str) -> usize {
    unquoted(text)
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| word.len() >= 2)
        .count()
}

fn blocks(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut text = String::new();
    let mut start = None;
    let mut code = 0usize;
    for (event, range) in Parser::new_ext(source, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code += 1,
            Event::End(TagEnd::CodeBlock) => code = code.saturating_sub(1),
            Event::Text(chunk) if code == 0 => {
                start.get_or_insert(range.start);
                text.push_str(&chunk);
            }
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::TableCell) => text.push(' '),
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::Item,
            ) => {
                if let Some(offset) = start.take() {
                    found.push((offset, std::mem::take(&mut text)));
                }
                text.clear();
            }
            _ => {}
        }
    }
    found
}

fn scan(path: &str, source: &str) -> Vec<String> {
    let index = LineIndex::new(source);
    let audience = audience(path);
    blocks(source)
        .into_iter()
        .filter(|(_, text)| {
            let cjk = text.chars().any(is_cjk);
            match audience {
                Audience::Owner => !cjk && english_words(text) >= MIN_ENGLISH_WORDS,
                Audience::Agent => cjk,
            }
        })
        .map(|(offset, _)| {
            let line = index.position(offset).0;
            let hint = match audience {
                Audience::Owner => {
                    "owner-facing docs are written in Simplified Chinese; translate this block and keep code, paths and identifiers in backticks"
                }
                Audience::Agent => {
                    "agent-facing docs are written in English; move Chinese text into backticks only when quoting zh-CN copy"
                }
            };
            format!("{path}:{line}: {hint}")
        })
        .collect()
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for path in files(root, &[]) {
        if path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        let shown = relative(root, &path);
        if shown.starts_with("app/.nsh/") {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        problems.extend(scan(&shown, &source));
    }
    Ok(problems)
}

pub fn run(root: &Path) -> Result<bool> {
    let problems = check(root)?;
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!("check-doc-lang: ok");
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_audience() {
        for (path, expected) in [
            ("AGENTS.md", Audience::Owner),
            ("docs/ARCHITECTURE.md", Audience::Owner),
            ("docs/research/cursor-settings.md", Audience::Owner),
            ("docs/spikes/spike-a.md", Audience::Owner),
            ("docs/DEVELOPMENT.md", Audience::Agent),
            ("docs/prototype/notes.md", Audience::Agent),
            (".agents/skills/fix-bug/SKILL.md", Audience::Agent),
            ("evals/tool-trace/README.md", Audience::Owner),
            ("CLAUDE.md", Audience::Agent),
            ("app/assets/logo/README.md", Audience::Owner),
        ] {
            assert_eq!(audience(path), expected, "{path}");
        }
    }

    #[test]
    fn owner_docs_reject_english_prose() {
        let source = "# 架构\n\nThe daemon owns every piece of business logic and the client only renders it.\n";
        assert_eq!(scan("docs/ARCHITECTURE.md", source).len(), 1);
    }

    #[test]
    fn owner_docs_allow_terms_code_and_short_labels() {
        let source = "# 架构\n\nDaemon 通过 `s1-protocol` 推送事件，客户端只负责渲染 Claude Code 与 Codex 的输出。\n\n| Field | Type |\n| --- | --- |\n| `thread_id` | `ThreadId` |\n\n```sh\ncargo xtask lint and then run every test in the workspace again\n```\n\n- M2 close-out\n";
        assert!(scan("docs/ARCHITECTURE.md", source).is_empty());
    }

    #[test]
    fn owner_docs_allow_quoted_english_sources() {
        let source = "| 定位 | 「business logic is large and demanding: trading, editors, data-heavy tools」 |\n| --- | --- |\n";
        assert!(scan("docs/REVIEW.md", source).is_empty());
    }

    #[test]
    fn owner_docs_judge_table_rows_as_a_whole() {
        let source = "| Key | Label | 说明 |\n| --- | --- | --- |\n| `a` | Open pull requests and changes panels proactively in the app | 主动打开面板 |\n| `b` | Open pull requests and changes panels proactively in the app | Opens the panel without asking the user first every time |\n";
        assert_eq!(scan("docs/SETTINGS.md", source).len(), 1);
    }

    #[test]
    fn agent_docs_reject_chinese_outside_code() {
        let source = "# Skill\n\nRun the check, then 提交。\n\nQuote copy as `取消归档`.\n";
        assert_eq!(scan(".agents/skills/x/SKILL.md", source).len(), 1);
    }
}
