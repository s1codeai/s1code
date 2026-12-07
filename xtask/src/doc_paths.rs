use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use fancy_regex::Regex;

use crate::source::{LineIndex, files, relative};

const ROOTS: &[&str] = &[
    ".agents/", ".github/", "app/", "crates/", "docs/", "evals/", "scripts/", "tests/", "xtask/",
];
const GENERATED: &[&str] = &[
    "app/.nsh/",
    "app/shots/",
    "app/target/",
    "docs/icons/",
    "tests/web/node_modules/",
];
const GENERATED_DOCUMENT: &str = "docs/ROADMAP.md";
const UPSTREAM: &str = "T3";
const PLACEHOLDERS: &[char] = &['<', '*', '{', '…', '$', ' '];

static CODE_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`([^`\n]+)`").expect("code span pattern"));
static LOCATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(:\d+(-\d+)?)+$").expect("line suffix pattern"));

fn documents(path: &str) -> bool {
    path.ends_with(".md")
        && path != GENERATED_DOCUMENT
        && (path == "AGENTS.md"
            || path == "CLAUDE.md"
            || path.starts_with(".agents/")
            || path.starts_with(".github/")
            || path.starts_with("docs/"))
}

fn candidate(span: &str) -> Option<&str> {
    let path = LOCATION
        .find(span)
        .ok()
        .flatten()
        .map_or(span, |suffix| &span[..suffix.start()]);
    let path = path.split_once('#').map_or(path, |(file, _)| file);
    let inside = ROOTS.iter().any(|root| path.starts_with(root));
    let concrete = !path.contains(PLACEHOLDERS) && !generated(path);
    (inside && concrete).then_some(path.trim_end_matches('/'))
}

fn generated(path: &str) -> bool {
    GENERATED
        .iter()
        .any(|skip| path.starts_with(skip) || path == skip.trim_end_matches('/'))
}

fn cites_upstream(source: &str, offset: usize) -> bool {
    let line_start = source[..offset]
        .rfind('\n')
        .map_or(0, |newline| newline + 1);
    source[line_start..offset].contains(UPSTREAM)
}

fn missing(root: &Path, shown: &str, source: &str) -> Vec<String> {
    let lines = LineIndex::new(source);
    CODE_SPAN
        .captures_iter(source)
        .filter_map(Result::ok)
        .filter_map(|captures| captures.get(1))
        .filter(|span| !cites_upstream(source, span.start()))
        .filter_map(|span| candidate(span.as_str()).map(|path| (span.start(), path)))
        .filter(|(_, path)| !root.join(path).exists())
        .map(|(offset, path)| {
            let line = lines.position(offset).0;
            format!(
                "{shown}:{line}: `{path}` does not exist. Point at the current file or drop the reference."
            )
        })
        .collect()
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for path in files(root, &[root.join("app/.nsh")]) {
        let shown = relative(root, &path);
        if !documents(&shown) {
            continue;
        }
        let source = fs::read_to_string(&path).with_context(|| format!("reading {shown}"))?;
        problems.extend(missing(root, &shown, &source));
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_concrete_repository_paths_are_candidates() {
        for (span, expected) in [
            (
                "crates/s1-daemon/src/store.rs",
                Some("crates/s1-daemon/src/store.rs"),
            ),
            ("app/src/ui/", Some("app/src/ui")),
            ("xtask/src/main.rs:42", Some("xtask/src/main.rs")),
            ("docs/FRONTEND.md#7", Some("docs/FRONTEND.md")),
            ("app/*.test.tsx", None),
            ("crates/s1-daemon/src/mcp/{catalog.rs,tools/}", None),
            ("app/shots/walk-1.png", None),
            ("app/target", None),
            ("app/targets", Some("app/targets")),
            ("docs/roadmap/revisions/r<N>.toml", None),
            ("cargo xtask lint", None),
            ("apps/server/src/peer", None),
            ("~/.s1code", None),
        ] {
            assert_eq!(candidate(span), expected, "{span}");
        }
    }

    #[test]
    fn missing_paths_report_their_line() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let source = "见 `xtask/src/main.rs`。\n\n见 `xtask/src/gone.rs`。\n";
        assert_eq!(
            missing(root, "docs/X.md", source),
            vec![
                "docs/X.md:3: `xtask/src/gone.rs` does not exist. Point at the current file or drop the reference."
            ]
        );
    }

    #[test]
    fn upstream_paths_are_not_ours() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let source = "照 T3 `docs/user/subagents.md` 与 `docs/internals/05_remote.md`。\n";
        assert!(missing(root, "docs/X.md", source).is_empty());
    }

    #[test]
    fn only_owner_and_agent_documents_are_checked() {
        assert!(documents("AGENTS.md"));
        assert!(documents("docs/ARCHITECTURE.md"));
        assert!(documents(".agents/skills/fix-bug/SKILL.md"));
        assert!(!documents("docs/ROADMAP.md"));
        assert!(!documents("evals/tool-trace/README.md"));
    }
}
