use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::changes;

const BUDGET: &str = "crates/s1-daemon/agent-context-budget.json";

fn growth(before: &str, now: &str) -> Result<Vec<String>> {
    let sizes = |text: &str| {
        serde_json::from_str::<BTreeMap<String, u64>>(text)
            .with_context(|| format!("reading {BUDGET}"))
    };
    let before = sizes(before)?;
    Ok(sizes(now)?
        .into_iter()
        .filter_map(|(name, bytes)| {
            let old = *before.get(&name)?;
            (bytes > old).then(|| format!("{name} {old} -> {bytes} (+{})", bytes - old))
        })
        .collect())
}

pub fn run(root: &Path) -> Result<bool> {
    let before =
        changes::since_upstream(root)?.and_then(|changes| changes.file_at_base(root, BUDGET).ok());
    let grown = match before {
        Some(before) => growth(&before, &fs::read_to_string(root.join(BUDGET))?)?,
        None => Vec::new(),
    };
    if grown.is_empty() {
        println!("agent-context: not larger than on main");
    } else {
        println!(
            "agent-context: larger than on main: {}. CI refuses this. Cut the text, or tell the developer that the pull request needs the label agent-context-increase.",
            grown.join(", ")
        );
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::growth;

    #[test]
    fn only_a_size_that_grew_is_named() {
        let before = r#"{"claude": 10, "codex": 20, "tools": 30}"#;
        let now = r#"{"claude": 12, "codex": 19, "tools": 30, "new": 5}"#;
        assert_eq!(growth(before, now).unwrap(), ["claude 10 -> 12 (+2)"]);
        assert!(growth(before, "{}").unwrap().is_empty());
        assert!(growth(before, "[]").is_err());
    }
}
