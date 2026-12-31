use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::{
    align, colors, controls, item_pages, live_tests, read_keys, rebuilds, stale_copy,
    steady_labels, test_ids,
};

pub const OXLINT_VERSION: &str = "1.94.0";
const CONFIG: &str = "app/.oxlintrc.json";

fn installed_version() -> Option<String> {
    let output = Command::new("oxlint")
        .arg("--version")
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace().last().map(str::to_owned)
}

fn has_npx() -> bool {
    Command::new("npx")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn oxlint() -> Result<Command> {
    if installed_version().as_deref() == Some(OXLINT_VERSION) {
        return Ok(Command::new("oxlint"));
    }
    if has_npx() {
        let mut command = Command::new("npx");
        command.args(["--yes", &format!("oxlint@{OXLINT_VERSION}")]);
        return Ok(command);
    }
    bail!(
        "oxlint {OXLINT_VERSION} is required. Install Node.js so `npx` can fetch it, or put oxlint {OXLINT_VERSION} on PATH (https://oxc.rs/docs/guide/usage/linter.html)"
    )
}

pub fn run(root: &Path) -> Result<bool> {
    let status = oxlint()?
        .args(["--config", CONFIG, "--deny-warnings", "app"])
        .current_dir(root)
        .status()
        .context("starting oxlint")?;
    if !status.success() {
        eprintln!("lint-app: oxlint reported problems; see {CONFIG} for the rule set");
    }
    let live = live_tests::check(root)?;
    for problem in &live {
        eprintln!("{problem}");
    }
    let colors = colors::check(root)?;
    for problem in &colors {
        eprintln!("{problem}");
    }
    let controls = controls::check(root)?;
    for problem in &controls {
        eprintln!("{problem}");
    }
    let lines = align::check(root)?;
    for problem in &lines {
        eprintln!("{problem}");
    }
    let pages = item_pages::check(root)?;
    for problem in &pages {
        eprintln!("{problem}");
    }
    let ids = test_ids::check(root)?;
    for problem in &ids {
        eprintln!("{problem}");
    }
    let copy = stale_copy::check(root)?;
    for problem in &copy {
        eprintln!("{problem}");
    }
    let rebuilt = rebuilds::check(root)?;
    for problem in &rebuilt {
        eprintln!("{problem}");
    }
    let labels = steady_labels::check(root)?;
    let keys = read_keys::check(root)?;
    for problem in labels.iter().chain(&keys) {
        eprintln!("{problem}");
    }
    let passed = status.success()
        && live.is_empty()
        && colors.is_empty()
        && controls.is_empty()
        && lines.is_empty()
        && pages.is_empty()
        && ids.is_empty()
        && copy.is_empty()
        && rebuilt.is_empty()
        && labels.is_empty()
        && keys.is_empty();
    if passed {
        println!("lint-app: ok");
    }
    if !live.is_empty() {
        eprintln!("lint-app: {} live test problem(s)", live.len());
    }
    if !colors.is_empty() {
        eprintln!(
            "lint-app: {} color or radius role problem(s); see docs/FRONTEND.md#color",
            colors.len()
        );
    }
    if !controls.is_empty() {
        eprintln!(
            "lint-app: {} control size, corner or fill problem(s); see docs/FRONTEND.md#controls",
            controls.len()
        );
    }
    if !lines.is_empty() {
        eprintln!(
            "lint-app: {} alignment, scroll bar or static style problem(s); see docs/FRONTEND.md#text",
            lines.len()
        );
    }
    Ok(passed)
}
