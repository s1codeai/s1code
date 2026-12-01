use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::{check_deps, comments, i18n, lint_app};

enum Step {
    Cargo(&'static [&'static str]),
    Comments,
    I18n,
    Deps,
    LintApp,
}

const STEPS: [Step; 7] = [
    Step::Cargo(&["fmt", "--all", "--", "--check"]),
    Step::Cargo(&[
        "clippy",
        "--locked",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]),
    Step::Cargo(&["test", "--locked", "--workspace"]),
    Step::Comments,
    Step::I18n,
    Step::Deps,
    Step::LintApp,
];

impl Step {
    fn name(&self) -> String {
        match self {
            Step::Cargo(args) => format!("cargo {}", args.join(" ")),
            Step::Comments => "cargo xtask check-comments".to_owned(),
            Step::I18n => "cargo xtask check-i18n".to_owned(),
            Step::Deps => "cargo xtask check-deps".to_owned(),
            Step::LintApp => "cargo xtask lint-app".to_owned(),
        }
    }

    fn run(&self, root: &Path) -> Result<bool> {
        match self {
            Step::Cargo(args) => {
                let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
                let status = Command::new(cargo)
                    .args(*args)
                    .current_dir(root)
                    .status()
                    .with_context(|| format!("starting `{}`", self.name()))?;
                Ok(status.success())
            }
            Step::Comments => comments::run(root),
            Step::I18n => i18n::run(root),
            Step::Deps => check_deps::run(root),
            Step::LintApp => lint_app::run(root),
        }
    }
}

pub fn run(root: &Path) -> Result<bool> {
    for step in &STEPS {
        let name = step.name();
        println!("==> {name}");
        if !step.run(root)? {
            eprintln!("xtask ci: step `{name}` failed");
            return Ok(false);
        }
    }
    println!("xtask ci: all steps passed");
    Ok(true)
}
