mod ci;
mod comments;
mod eval;
mod i18n;
mod source;

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask <check-comments | check-i18n | ci | mcp-tool-use [--help]>";

fn main() -> ExitCode {
    let task = env::args().nth(1);
    let root = workspace_root();
    let result = match task.as_deref() {
        Some("check-comments") => comments::run(&root),
        Some("check-i18n") => i18n::run(&root),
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
