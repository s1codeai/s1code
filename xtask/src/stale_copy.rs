use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::changes;
use crate::i18n::{LOCALES, catalog_texts};
use crate::test_ids::test_sources;

const SHORTEST: usize = 6;

fn fragments(text: &str) -> impl Iterator<Item = &str> {
    text.split("%{")
        .enumerate()
        .map(|(i, part)| {
            if i == 0 {
                part
            } else {
                part.split_once('}').map_or(part, |(_, rest)| rest)
            }
        })
        .map(str::trim)
        .filter(|fragment| fragment.chars().count() >= SHORTEST)
        .filter(move |fragment| *fragment == text || !plain_word(fragment))
}

fn plain_word(fragment: &str) -> bool {
    fragment.chars().all(|c| c.is_ascii_alphabetic())
}

pub fn retired(before: &[String], now: &[String]) -> BTreeSet<String> {
    let current: BTreeSet<&str> = now.iter().map(String::as_str).collect();
    before
        .iter()
        .filter(|text| !current.contains(text.as_str()))
        .flat_map(|text| fragments(text))
        .filter(|fragment| !now.iter().any(|text| text.contains(fragment)))
        .map(str::to_owned)
        .collect()
}

fn joins_word(outside: Option<char>, edge: Option<char>) -> bool {
    outside.is_some_and(char::is_alphanumeric) && edge.is_some_and(char::is_alphanumeric)
}

fn calls(before: Option<char>, text: &str) -> bool {
    text.starts_with('(') && before.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

fn shows(line: &str, text: &str) -> bool {
    line.match_indices(text).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        !joins_word(before, text.chars().next())
            && !calls(before, text)
            && !joins_word(
                line[at + text.len()..].chars().next(),
                text.chars().next_back(),
            )
    })
}

pub fn stale(path: &str, source: &str, retired: &BTreeSet<String>) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .flat_map(|(i, line)| {
            retired
                .iter()
                .filter(move |text| shows(line, text))
                .map(move |text| {
                    format!(
                        "{path}:{}: the test expects \"{text}\", which {LOCALES} no longer has [stale-copy]. Match the new text or a testID.",
                        i + 1
                    )
                })
        })
        .collect()
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let Some(changes) = changes::since_upstream(root)? else {
        println!("stale-copy: skipped, no base for comparison");
        return Ok(Vec::new());
    };
    if !changes.touches(&[LOCALES]) {
        return Ok(Vec::new());
    }
    let before = changes.file_at_base(root, LOCALES)?;
    let now =
        fs::read_to_string(root.join(LOCALES)).with_context(|| format!("reading {LOCALES}"))?;
    let retired = retired(&catalog_texts(&before), &catalog_texts(&now));
    if retired.is_empty() {
        return Ok(Vec::new());
    }
    Ok(test_sources(root)?
        .iter()
        .flat_map(|(path, source)| stale(path, source, &retired))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|text| (*text).to_owned()).collect()
    }

    #[test]
    fn removed_and_reworded_texts_are_retired_unless_still_shown() {
        let before = texts(&[
            "Setting saved",
            "Connected via %{route}",
            "Pull request",
            "Open",
            "Keep me",
        ]);
        let now = texts(&["Connected", "Pull request merged", "Keep me"]);
        let found: Vec<_> = retired(&before, &now).into_iter().collect();
        assert_eq!(found, ["Connected via", "Setting saved"]);
    }

    #[test]
    fn a_single_word_beside_a_value_is_not_copy() {
        let before = texts(&[
            "%{count} monitor",
            "%{count} items queued",
            "archived",
            "Import %{count} projects and start",
            "Import",
        ]);
        let found: Vec<_> = retired(&before, &[]).into_iter().collect();
        assert_eq!(
            found,
            ["Import", "archived", "items queued", "projects and start"]
        );
        let kept = texts(&["Import %{count} projects and start"]);
        let found: Vec<_> = retired(&kept, &[]).into_iter().collect();
        assert_eq!(found, ["projects and start"]);
    }

    #[test]
    fn identifiers_containing_a_retired_word_are_not_copy() {
        let retired: BTreeSet<String> = ["Socket".to_owned(), "Database".to_owned()].into();
        let source = "const isDaemonSocket = (socket: PageSocket) => true;\nconst db = new Promise<IDBDatabase>(() => {});\nawait page.getByText(\"Socket\");\n";
        assert_eq!(
            stale("tests/web/a.spec.ts", source, &retired),
            [
                "tests/web/a.spec.ts:3: the test expects \"Socket\", which app/locales/app.yml no longer has [stale-copy]. Match the new text or a testID."
            ]
        );
    }

    #[test]
    fn a_call_argument_matching_a_retired_aside_is_not_copy() {
        let retired: BTreeSet<String> = ["(remote)".to_owned()].into();
        let source = "expect(draftOf(remote)).toBe(\"x\");\nawait expect(branch).toHaveText(\"main (remote)\");\n";
        assert_eq!(
            stale("app/a.test.ts", source, &retired),
            [
                "app/a.test.ts:2: the test expects \"(remote)\", which app/locales/app.yml no longer has [stale-copy]. Match the new text or a testID."
            ]
        );
    }

    #[test]
    fn stale_lines_name_the_retired_text() {
        let retired: BTreeSet<String> = ["Setting saved".to_owned()].into();
        assert_eq!(
            stale(
                "tests/web/settings.spec.ts",
                "await input.press(\"Enter\");\nawait expect(page.getByText(\"Setting saved\")).toBeVisible();\n",
                &retired
            ),
            [
                "tests/web/settings.spec.ts:2: the test expects \"Setting saved\", which app/locales/app.yml no longer has [stale-copy]. Match the new text or a testID."
            ]
        );
    }
}
