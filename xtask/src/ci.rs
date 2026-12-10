use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::{
    check_app, check_deps, comments, dev_commands, doc_lang, homes, i18n, icons, lint_app, roadmap,
};

pub const PRODUCTION_LINTS: [&str; 8] = [
    "-D",
    "warnings",
    "-D",
    "clippy::too_many_lines",
    "-D",
    "clippy::unwrap_used",
    "-D",
    "clippy::match_wildcard_for_single_variants",
];

const PRODUCTION_CLIPPY: [&str; 6] = ["clippy", "--locked", "--workspace", "--lib", "--bins", "--"];

enum Step {
    Cargo(&'static [&'static str]),
    ProductionClippy,
    DevCommands,
    Docs,
    Roadmap,
    Icons,
    Comments,
    I18n,
    Deps,
    Homes,
    LintApp,
    Typecheck,
}

const CARGO_STEPS: [Step; 3] = [
    Step::ProductionClippy,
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

const STATIC_STEPS: [Step; 12] = [
    Step::Cargo(&["fmt", "--all", "--", "--check"]),
    Step::Cargo(&["fmt", "--check", "--manifest-path", check_app::NATIVE]),
    Step::DevCommands,
    Step::Docs,
    Step::Roadmap,
    Step::Icons,
    Step::Comments,
    Step::I18n,
    Step::Deps,
    Step::Homes,
    Step::LintApp,
    Step::Typecheck,
];

impl Step {
    fn cargo(&self, root: &Path, args: &[&str]) -> Result<bool> {
        let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let status = Command::new(cargo)
            .args(args)
            .current_dir(root)
            .status()
            .with_context(|| format!("starting `{}`", self.name()))?;
        Ok(status.success())
    }

    fn name(&self) -> String {
        match self {
            Step::Cargo(args) => format!("cargo {}", args.join(" ")),
            Step::ProductionClippy => format!(
                "cargo {} {}",
                PRODUCTION_CLIPPY.join(" "),
                PRODUCTION_LINTS.join(" ")
            ),
            Step::DevCommands => "cargo xtask dev-commands".to_owned(),
            Step::Docs => "cargo xtask check-docs".to_owned(),
            Step::Roadmap => "cargo xtask roadmap check".to_owned(),
            Step::Icons => "cargo xtask check-icons".to_owned(),
            Step::Comments => "cargo xtask check-comments".to_owned(),
            Step::I18n => "cargo xtask check-i18n".to_owned(),
            Step::Deps => "cargo xtask check-deps".to_owned(),
            Step::Homes => "cargo xtask check-homes".to_owned(),
            Step::LintApp => "cargo xtask lint-app".to_owned(),
            Step::Typecheck => {
                "nsh check app (when app/ or the crates s1-native uses changed)".to_owned()
            }
        }
    }

    fn run(&self, root: &Path) -> Result<bool> {
        match self {
            Step::Cargo(args) => self.cargo(root, args),
            Step::ProductionClippy => self.cargo(
                root,
                &[&PRODUCTION_CLIPPY[..], &PRODUCTION_LINTS[..]].concat(),
            ),
            Step::DevCommands => dev_commands::run(root),
            Step::Docs => doc_lang::run(root),
            Step::Roadmap => roadmap::check_step(root),
            Step::Icons => icons::check_step(root),
            Step::Comments => comments::run(root),
            Step::I18n => i18n::run(root),
            Step::Deps => check_deps::run(root),
            Step::Homes => homes::run(root),
            Step::LintApp => lint_app::run(root),
            Step::Typecheck => check_app::typecheck_changes(root),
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
