mod align;
mod changes;
mod check_app;
mod check_deps;
mod ci;
mod colors;
mod comments;
mod context;
mod controls;
mod dev_commands;
mod docs;
mod eval;
mod homes;
mod i18n;
mod icons;
mod item_pages;
mod lint_app;
mod live_tests;
mod public;
mod read_keys;
mod rebuilds;
mod source;
mod stale_copy;
mod steady_labels;
mod test_ids;

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask <check-comments | check-i18n | check-deps | check-homes | lint-app | test-app <file>... [--target web|macos] | dev-commands | check-docs | check-public | agent-context | check-icons | icons [write|check|sheet [name...]] | lint | check-app [static | tests [K/N]] | ci | mcp-tool-use>";

fn main() -> ExitCode {
    let task = env::args().nth(1);
    let root = workspace_root();
    let result = match task.as_deref() {
        Some("check-comments") => comments::run(&root),
        Some("check-i18n") => i18n::run(&root),
        Some("check-deps") => check_deps::run(&root),
        Some("lint-app") => lint_app::run(&root),
        Some("check-app") => check_app::run(&root, env::args().skip(2)),
        Some("lint") => ci::lint(&root),
        Some("dev-commands") => dev_commands::run(&root),
        Some("check-docs") => docs::run(&root),
        Some("check-public") => public::run(&root),
        Some("agent-context") => context::run(&root),
        Some("check-homes") => homes::run(&root),
        Some("check-icons") => icons::check_step(&root),
        Some("icons") => icons::run(&root, env::args().skip(2)),
        Some("test-app") => check_app::test_app(&root, env::args().skip(2)),
        Some("ci") => ci::run(&root),
        Some("mcp-tool-use") => eval::run(&root, env::args().skip(2)),
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("xtask: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(manifest).to_path_buf()
}
