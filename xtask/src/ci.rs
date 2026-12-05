use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::{
    check_app, check_deps, comments, dev_commands, doc_lang, i18n, icons, lint_app, roadmap,
};

enum Step {
    Cargo(&'static [&'static str]),
    DevCommands,
    DocLang,
    Roadmap,
    Icons,
    Comments,
    I18n,
    Deps,
    LintApp,
}

const CARGO_STEPS: [Step; 2] = [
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
];

const STATIC_STEPS: [Step; 10] = [
    Step::Cargo(&["fmt", "--all", "--", "--check"]),
    Step::Cargo(&["fmt", "--check", "--manifest-path", check_app::NATIVE]),
    Step::DevCommands,
    Step::DocLang,
    Step::Roadmap,
    Step::Icons,
    Step::Comments,
    Step::I18n,
    Step::Deps,
    Step::LintApp,
];

impl Step {
    fn name(&self) -> String {
        match self {
            Step::Cargo(args) => format!("cargo {}", args.join(" ")),
            Step::DevCommands => "cargo xtask dev-commands".to_owned(),
            Step::DocLang => "cargo xtask check-doc-lang".to_owned(),
            Step::Roadmap => "cargo xtask roadmap check".to_owned(),
            Step::Icons => "cargo xtask check-icons".to_owned(),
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
            Step::DevCommands => dev_commands::run(root),
            Step::DocLang => doc_lang::run(root),
            Step::Roadmap => roadmap::check_step(root),
            Step::Icons => icons::check_step(root),
            Step::Comments => comments::run(root),
            Step::I18n => i18n::run(root),
            Step::Deps => check_deps::run(root),
            Step::LintApp => lint_app::run(root),
        }
    }
}

pub fn run(root: &Path) -> Result<bool> {
    Ok(lint(root)? && run_steps(root, &CARGO_STEPS)?)
}

pub fn lint(root: &Path) -> Result<bool> {
    run_steps(root, &STATIC_STEPS)
}

fn run_steps(root: &Path, steps: &[Step]) -> Result<bool> {
    for step in steps {
        let name = step.name();
        println!("==> {name}");
        if !step.run(root)? {
            eprintln!("xtask: step `{name}` failed");
            return Ok(false);
        }
    }
    Ok(true)
}
