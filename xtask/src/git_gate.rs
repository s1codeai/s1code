use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use fancy_regex::Regex;

use crate::source::{LineIndex, files, relative};

const DAEMON: &str = "crates/s1-daemon/src";
const GATE: &str = "crates/s1-daemon/src/git/process.rs";

static GIT_SPAWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\bCommand\s*::\s*new\s*\(\s*"git"\s*\)"#).expect("git spawn pattern")
});

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for path in files(&root.join(DAEMON), &[]) {
        let name = relative(root, &path);
        if name == GATE || path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let text = fs::read_to_string(&path).with_context(|| format!("reading {name}"))?;
        problems.extend(spawns(&name, &text));
    }
    Ok(problems)
}

fn spawns(name: &str, text: &str) -> Vec<String> {
    let lines = LineIndex::new(text);
    GIT_SPAWN
        .find_iter(text)
        .filter_map(Result::ok)
        .map(|found| {
            let (line, col) = lines.position(found.start());
            format!(
                "{name}:{line}:{col}: start git through `crate::git::process::GitCommand` ({GATE})"
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::spawns;

    #[test]
    fn flags_direct_git_spawns() {
        let text = "fn a() {\n    let c = tokio::process::Command::new(\"git\");\n}\n";
        assert_eq!(
            spawns("x.rs", text),
            vec![
                "x.rs:2:29: start git through `crate::git::process::GitCommand` (crates/s1-daemon/src/git/process.rs)"
            ]
        );
        assert_eq!(spawns("x.rs", "Command :: new( \"git\" )").len(), 1);
    }

    #[test]
    fn ignores_other_programs() {
        assert!(spawns("x.rs", "Command::new(\"ps\"); Command::new(git)").is_empty());
    }
}
