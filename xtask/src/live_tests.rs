use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{Argument, CallExpression, Expression, ObjectExpression, ObjectPropertyKind};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};

use crate::source::{LineIndex, files, relative};

const LIVE_TESTS: &[&str] = &["app/visual/settings.test.tsx"];
const TABLE: &str = "LIVE_TESTS in xtask/src/live_tests.rs";

pub fn live_opens(source: &str, kind: SourceType) -> Result<Vec<(usize, usize)>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        let message = parsed.diagnostics.errors().next().map_or_else(
            || "unrecoverable syntax error".to_owned(),
            |error| error.message.to_string(),
        );
        return Err(message);
    }
    let mut finder = Finder {
        index: LineIndex::new(source),
        found: Vec::new(),
    };
    finder.visit_program(&parsed.program);
    Ok(finder.found)
}

struct Finder<'s> {
    index: LineIndex<'s>,
    found: Vec<(usize, usize)>,
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if is_open(call) && connects_live(call) {
            self.found
                .push(self.index.position(call.span().start as usize));
        }
        walk::walk_call_expression(self, call);
    }
}

fn is_open(call: &CallExpression<'_>) -> bool {
    matches!(&call.callee, Expression::Identifier(identifier) if identifier.name == "open")
}

fn connects_live(call: &CallExpression<'_>) -> bool {
    let Some(options) = call.arguments.get(1) else {
        return true;
    };
    let Argument::ObjectExpression(options) = options else {
        return false;
    };
    let mut storage = None;
    for property in &options.properties {
        match property {
            ObjectPropertyKind::ObjectProperty(property) => {
                if property.key.is_specific_static_name("storage") {
                    storage = Some(&property.value);
                }
            }
            ObjectPropertyKind::SpreadProperty(_) => {}
        }
    }
    match storage {
        None => true,
        Some(Expression::ObjectExpression(storage)) => lacks_scene(storage),
        Some(_) => false,
    }
}

fn lacks_scene(storage: &ObjectExpression<'_>) -> bool {
    let mut scene = false;
    for property in &storage.properties {
        match property {
            ObjectPropertyKind::ObjectProperty(property) => {
                if property.key.is_specific_static_name("scene") {
                    scene = true;
                }
            }
            ObjectPropertyKind::SpreadProperty(_) => return false,
        }
    }
    !scene
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let app = root.join("app");
    let mut problems = Vec::new();
    let mut live_files = Vec::new();
    for path in files(&app, &[app.join("ext"), app.join(".nsh")]) {
        let shown = relative(root, &path);
        if !shown.ends_with(".test.tsx") && !shown.ends_with(".test.ts") {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let kind = SourceType::from_path(&path)
            .with_context(|| format!("unknown source type for {}", path.display()))?;
        let opens = match live_opens(&source, kind) {
            Ok(opens) => opens,
            Err(message) => {
                problems.push(format!("{shown}: parse error: {message}"));
                continue;
            }
        };
        if opens.is_empty() {
            continue;
        }
        live_files.push(shown.clone());
        if LIVE_TESTS.contains(&shown.as_str()) {
            continue;
        }
        for (line, col) in opens {
            problems.push(format!(
                "{shown}:{line}:{col}: open() without a `scene` in storage connects to the live daemon and the user's real data in ~/.s1code. Give it a scene, for example storage: {{ scene: \"final\" }}. A test that must be live goes in {TABLE} and runs only through an isolated script such as scripts/settings-shots.sh."
            ));
        }
    }
    for listed in LIVE_TESTS {
        if !live_files.iter().any(|file| file == listed) {
            problems.push(format!(
                "{listed}: listed in {TABLE} but has no live open(). Remove it from the list."
            ));
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use oxc_span::SourceType;

    use super::live_opens;

    fn opens(source: &str) -> usize {
        live_opens(source, SourceType::tsx()).unwrap().len()
    }

    #[test]
    fn scene_storage_is_not_live() {
        assert_eq!(
            opens(r#"open("./App.tsx", { ...wide, storage: { scene: "final" } });"#),
            0
        );
        assert_eq!(
            opens(r#"open("./App.tsx", { storage: { locale: "zh-CN", scene: "manual" } });"#),
            0
        );
    }

    #[test]
    fn missing_scene_is_live() {
        assert_eq!(
            opens(r#"open("../App.tsx", { width: 1200, storage: {} });"#),
            1
        );
        assert_eq!(opens(r#"open("../App.tsx", { width: 1200 });"#), 1);
        assert_eq!(opens(r#"open("../App.tsx");"#), 1);
        assert_eq!(
            opens(r#"open("../App.tsx", { storage: { locale: "en" } });"#),
            1
        );
    }

    #[test]
    fn storage_built_elsewhere_is_not_judged() {
        assert_eq!(opens(r#"open("../App.tsx", { ...size, storage });"#), 0);
        assert_eq!(opens(r#"open("../App.tsx", { storage: { ...base } });"#), 0);
        assert_eq!(opens(r#"open("../App.tsx", options);"#), 0);
    }

    #[test]
    fn other_calls_are_ignored() {
        assert_eq!(
            opens(r#"window.open("https://example.com"); app.open("x", {});"#),
            0
        );
    }
}
