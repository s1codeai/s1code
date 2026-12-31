use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use anyhow::Result;
use fancy_regex::Regex;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::Document;
use crate::source::{LineIndex, files, relative};

const ROOTS: &[&str] = &[
    ".agents/", ".github/", "app/", "crates/", "docs/", "evals/", "infra/", "scripts/", "tests/",
    "xtask/",
];
const GENERATED: &[&str] = &[
    "app/.nsh/",
    "app/shots/",
    "app/target/",
    "docs/icons/",
    "tests/web/node_modules/",
];
const PLACEHOLDERS: &[char] = &['<', '*', '{', '…', '$', ' '];
const CITING: &[&str] = &[".github", "scripts", "xtask/src"];
const OWN_TESTS: &str = "xtask/src/docs";

static CODE_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`([^`\n]+)`").expect("code span pattern"));
static LOCATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(:\d+(-\d+)?)+$").expect("line suffix pattern"));
static CITATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b((?:docs/[A-Z-]+|AGENTS|README)\.md)(?:#([\w-]+))?").expect("citation pattern")
});

type Anchors = BTreeMap<String, BTreeSet<String>>;

fn slug(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

fn anchors(source: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut heading: Option<String> = None;
    for event in Parser::new_ext(source, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
            Event::Text(text) | Event::Code(text) => {
                if let Some(heading) = &mut heading {
                    heading.push_str(&text);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                let base = slug(&heading.take().unwrap_or_default());
                let count = seen.entry(base.clone()).or_default();
                found.insert(match count {
                    0 => base,
                    _ => format!("{base}-{count}"),
                });
                *count += 1;
            }
            _ => {}
        }
    }
    found
}

fn candidate(span: &str) -> Option<&str> {
    let path = LOCATION
        .find(span)
        .ok()
        .flatten()
        .map_or(span, |suffix| &span[..suffix.start()]);
    let path = path.split_once('#').map_or(path, |(file, _)| file);
    let inside = ROOTS.iter().any(|root| path.starts_with(root));
    let generated = GENERATED
        .iter()
        .any(|skip| path.starts_with(skip) || path == skip.trim_end_matches('/'));
    (inside && !generated && !path.contains(PLACEHOLDERS)).then_some(path.trim_end_matches('/'))
}

fn folder(document: &str) -> &Path {
    Path::new(document).parent().unwrap_or(Path::new(""))
}

fn normalized(path: &Path) -> String {
    let mut parts = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(name) => parts.push(name),
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    parts.to_string_lossy().replace('\\', "/")
}

fn missing_paths(root: &Path, document: &Document) -> Vec<String> {
    let Document { path: shown, text } = document;
    let lines = LineIndex::new(text);
    CODE_SPAN
        .captures_iter(text)
        .filter_map(Result::ok)
        .filter_map(|captures| captures.get(1))
        .filter_map(|span| candidate(span.as_str()).map(|path| (span.start(), path)))
        .filter(|(_, path)| {
            !root.join(path).exists() && !root.join(folder(shown)).join(path).exists()
        })
        .map(|(offset, path)| {
            format!(
                "{shown}:{}: `{path}` does not exist. Point at the current file or drop the reference.",
                lines.position(offset).0
            )
        })
        .collect()
}

fn broken_links(root: &Path, document: &Document, known: &Anchors) -> Vec<String> {
    let Document { path: shown, text } = document;
    let lines = LineIndex::new(text);
    let mut problems = Vec::new();
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter() {
        let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = event else {
            continue;
        };
        if dest_url.contains("://") || dest_url.starts_with("mailto:") {
            continue;
        }
        let (file, anchor) = dest_url
            .split_once('#')
            .map_or((&*dest_url, None), |(file, anchor)| (file, Some(anchor)));
        let target = if file.is_empty() {
            shown.clone()
        } else {
            normalized(&folder(shown).join(file))
        };
        let line = lines.position(range.start).0;
        if !root.join(&target).exists() {
            problems.push(format!("{shown}:{line}: the link to {target} is dead."));
        } else if let Some(anchor) = anchor
            && known.get(&target).is_none_or(|have| !have.contains(anchor))
        {
            problems.push(format!(
                "{shown}:{line}: {target} has no heading `#{anchor}`."
            ));
        }
    }
    problems
}

fn broken_citations(shown: &str, text: &str, known: &Anchors) -> Vec<String> {
    let lines = LineIndex::new(text);
    CITATION
        .captures_iter(text)
        .filter_map(Result::ok)
        .filter_map(|captures| Some((captures.get(1)?, captures.get(2))))
        .filter_map(|(file, anchor)| {
            let line = lines.position(file.start()).0;
            let file = file.as_str();
            let Some(have) = known.get(file) else {
                return Some(format!("{shown}:{line}: {file} does not exist."));
            };
            let anchor = anchor?.as_str();
            (!have.contains(anchor))
                .then(|| format!("{shown}:{line}: {file} has no heading `#{anchor}`."))
        })
        .collect()
}

pub fn check(root: &Path, documents: &[Document]) -> Result<Vec<String>> {
    let known: Anchors = documents
        .iter()
        .map(|document| (document.path.clone(), anchors(&document.text)))
        .collect();
    let mut problems = Vec::new();
    for document in documents {
        problems.extend(missing_paths(root, document));
        problems.extend(broken_links(root, document, &known));
    }
    for folder in CITING {
        for path in files(&root.join(folder), &[root.join(OWN_TESTS)]) {
            let shown = relative(root, &path);
            if shown.ends_with(".md") {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&path) {
                problems.extend(broken_citations(&shown, &text, &known));
            }
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(path: &str, text: &str) -> Document {
        Document {
            path: path.into(),
            text: text.into(),
        }
    }

    #[test]
    fn only_concrete_repository_paths_are_candidates() {
        for (span, expected) in [
            (
                "crates/s1-daemon/src/store.rs",
                Some("crates/s1-daemon/src/store.rs"),
            ),
            ("app/src/ui/", Some("app/src/ui")),
            ("xtask/src/main.rs:42", Some("xtask/src/main.rs")),
            ("docs/FRONTEND.md#text", Some("docs/FRONTEND.md")),
            ("app/*.test.tsx", None),
            ("crates/s1-daemon/src/mcp/{catalog.rs,tools/}", None),
            ("app/shots/walk-1.png", None),
            ("app/target", None),
            ("app/targets", Some("app/targets")),
            ("cargo xtask lint", None),
            ("~/.s1code", None),
        ] {
            assert_eq!(candidate(span), expected, "{span}");
        }
    }

    #[test]
    fn a_missing_path_is_reported_with_its_line() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let text = "See `xtask/src/main.rs`.\n\nSee `xtask/src/gone.rs`.\n";
        assert_eq!(
            missing_paths(root, &document("docs/X.md", text)),
            [
                "docs/X.md:3: `xtask/src/gone.rs` does not exist. Point at the current file or drop the reference."
            ]
        );
    }

    #[test]
    fn links_need_a_file_and_a_heading() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("docs")).unwrap();
        fs::write(dir.path().join("docs/A.md"), "").unwrap();
        fs::write(dir.path().join("docs/B.md"), "").unwrap();
        let target = document("docs/B.md", "# Press & pointer\n\n## Twice\n\n## Twice\n");
        let known = Anchors::from([(target.path.clone(), anchors(&target.text))]);
        let text = "[a](./B.md#press--pointer) [b](B.md#twice-1) [c](https://x.dev/#y)\n\n[d](B.md#gone)\n\n[e](../GONE.md)\n";
        assert_eq!(
            broken_links(dir.path(), &document("docs/A.md", text), &known),
            [
                "docs/A.md:3: docs/B.md has no heading `#gone`.",
                "docs/A.md:5: the link to GONE.md is dead.",
            ]
        );
    }

    #[test]
    fn code_may_only_cite_documents_and_headings_that_exist() {
        let known = Anchors::from([("docs/B.md".into(), BTreeSet::from(["closing".into()]))]);
        let text = "docs/B.md#closing\ndocs/B.md#opening\n(docs/B.md)\n(docs/GONE.md)\n";
        assert_eq!(
            broken_citations("xtask/src/homes.rs", text, &known),
            [
                "xtask/src/homes.rs:2: docs/B.md has no heading `#opening`.",
                "xtask/src/homes.rs:4: docs/GONE.md does not exist.",
            ]
        );
    }
}
