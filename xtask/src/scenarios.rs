use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use oxc_allocator::Allocator;
use oxc_ast::ast::{CallExpression, Expression, Statement};
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_span::SourceType;
use s1_provider::fake::scenario_names;
use serde_json::Value;

const FIXTURES: &str = "crates/s1-client-core/fixtures";
const TEST: &str = "app/Scenes.test.tsx";
const BOOKMARKS: [&str; 3] = ["delegate-running", "delegate-done", "inbox-pending"];

pub fn record(root: &Path) -> Result<bool> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args([
            "test",
            "-p",
            "s1-daemon",
            "--test",
            "scenarios",
            "record_scenarios",
            "--",
            "--ignored",
            "--exact",
        ])
        .current_dir(root)
        .status()
        .context("starting the Fake scene recorder")?;
    Ok(status.success())
}

pub fn check(root: &Path) -> Result<bool> {
    let commands: BTreeSet<_> = scenario_names()
        .map(|name| name.trim_start_matches('/').to_owned())
        .collect();
    let expected: BTreeSet<_> = commands
        .iter()
        .cloned()
        .chain(["approval".into()])
        .collect();
    let mut fixtures = BTreeSet::new();
    for entry in fs::read_dir(root.join(FIXTURES))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "jsonl") {
            fixtures.insert(path.file_stem().unwrap().to_string_lossy().into_owned());
        }
    }
    if !fixtures.contains("approval") {
        bail!(
            "missing compatibility fixture {FIXTURES}/approval.jsonl. Restore the original recording from Git."
        );
    }
    if fixtures != expected {
        let missing: Vec<_> = expected.difference(&fixtures).collect();
        let extra: Vec<_> = fixtures.difference(&expected).collect();
        bail!(
            "scene fixture mismatch (missing {missing:?}, extra {extra:?}). Run `cargo xtask record-scenarios`."
        );
    }

    let help = fs::read_to_string(root.join(FIXTURES).join("help.jsonl"))?;
    let actual = help_commands(&help)?;
    if actual != commands {
        bail!("/help differs from the Fake scenario catalog. Run `cargo xtask record-scenarios`.");
    }

    let expected: BTreeSet<_> = expected
        .into_iter()
        .chain(BOOKMARKS.map(str::to_owned))
        .collect();
    let tests = test_names(
        &fs::read_to_string(root.join(TEST)).with_context(|| format!("reading {TEST}"))?,
    )?;
    if tests != expected {
        let missing: Vec<_> = expected.difference(&tests).collect();
        let extra: Vec<_> = tests.difference(&expected).collect();
        bail!("{TEST}: scene coverage differs (missing {missing:?}, unregistered {extra:?})");
    }
    println!(
        "check-scenes: {} recordings and {} named App tests",
        fixtures.len(),
        expected.len()
    );
    Ok(true)
}

fn help_commands(source: &str) -> Result<BTreeSet<String>> {
    let mut commands = BTreeSet::new();
    for line in source.lines() {
        let frame: Value = serde_json::from_str(line)?;
        let Some(event) = frame.pointer("/msg/event") else {
            continue;
        };
        if event["type"].as_str() != Some("agent_msg") {
            continue;
        }
        let text = event["item"]["text"]
            .as_str()
            .context("/help agent message has no text")?;
        for line in text.lines().filter(|line| line.starts_with('-')) {
            let name = line
                .strip_prefix("- `/")
                .and_then(|line| line.split_once("`"))
                .context("unexpected /help listing format")?
                .0;
            if !commands.insert(name.to_owned()) {
                bail!("/help lists /{name} twice");
            }
        }
    }
    Ok(commands)
}

fn test_names(source: &str) -> Result<BTreeSet<String>> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::tsx()).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        bail!("{TEST}: use a parsable namedScenes table");
    }
    let registered = parsed.program.body.iter().any(|statement| {
        let Statement::ForOfStatement(each) = statement else {
            return false;
        };
        let Expression::Identifier(table) = &each.right else {
            return false;
        };
        let mut finder = TestRegistration::default();
        finder.visit_statement(&each.body);
        table.name == "namedScenes" && finder.found
    });
    if !registered {
        bail!("{TEST}: register tests by iterating namedScenes");
    }
    for statement in &parsed.program.body {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        for binding in &declaration.declarations {
            if binding
                .id
                .get_identifier_name()
                .is_some_and(|name| name == "namedScenes")
                && let Some(Expression::ArrayExpression(table)) =
                    binding.init.as_ref().map(Expression::get_inner_expression)
            {
                let mut scenes = BTreeSet::new();
                for row in &table.elements {
                    let tuple = row
                        .as_expression()
                        .and_then(|row| match row {
                            Expression::ArrayExpression(tuple) => Some(tuple),
                            _ => None,
                        })
                        .context("namedScenes must contain literal tuples")?;
                    let name = tuple
                        .elements
                        .first()
                        .and_then(|element| element.as_expression())
                        .and_then(|expr| match expr {
                            Expression::StringLiteral(literal) => {
                                literal.value.as_str().map(str::to_owned)
                            }
                            _ => None,
                        })
                        .context("namedScenes tuples must start with a literal scene name")?;
                    if !scenes.insert(name.clone()) {
                        bail!("{TEST}: duplicate scene test for {name}");
                    }
                }
                return Ok(scenes);
            }
        }
    }
    bail!("{TEST}: missing namedScenes table")
}

#[derive(Default)]
struct TestRegistration {
    found: bool,
}

impl<'a> Visit<'a> for TestRegistration {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if matches!(&call.callee, Expression::Identifier(name) if name.name == "test") {
            self.found = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_lint_rejects_a_missing_fixture() {
        let root = tempfile::tempdir().unwrap();
        let fixture_dir = root.path().join(FIXTURES);
        fs::create_dir_all(&fixture_dir).unwrap();
        let source_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(FIXTURES);
        for entry in fs::read_dir(source_dir).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() != "edit.jsonl" {
                fs::copy(entry.path(), fixture_dir.join(entry.file_name())).unwrap();
            }
        }
        let error = check(root.path()).unwrap_err().to_string();
        assert!(error.contains(r#"missing ["edit"]"#), "{error}");
        assert!(error.contains("cargo xtask record-scenarios"), "{error}");
    }
}
