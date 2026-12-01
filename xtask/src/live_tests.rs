use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, CallExpression, Expression, ImportDeclarationSpecifier, ObjectExpression,
    ObjectPropertyKind, Statement,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};

use crate::source::{LineIndex, files, relative};

pub const LIVE_TESTS: &[&str] = &["app/visual/polish.test.tsx", "app/visual/settings.test.tsx"];
const SCENES: [&str; 3] = ["live", "manual", "final"];
const TABLE: &str = "LIVE_TESTS in xtask/src/live_tests.rs";

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Scene,
    Live(String),
    Unknown(&'static str),
}

#[derive(Debug)]
pub struct Open {
    pub line: usize,
    pub col: usize,
    pub verdict: Verdict,
}

pub fn opens(source: &str, kind: SourceType) -> Result<Vec<Open>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        let message = parsed.diagnostics.errors().next().map_or_else(
            || "unrecoverable syntax error".to_owned(),
            |error| error.message.to_string(),
        );
        return Err(message);
    }
    let mut names = vec!["open"];
    for statement in &parsed.program.body {
        if let Statement::ImportDeclaration(import) = statement
            && import.source.value == "nsh/test"
        {
            for specifier in import.specifiers.iter().flatten() {
                match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(binding)
                        if binding.imported.name() == "open" =>
                    {
                        names.push(binding.local.name.as_str())
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {
                        return Err(
                            "use a named open import from nsh/test so its scene can be checked"
                                .into(),
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    let mut finder = Finder {
        names,
        index: LineIndex::new(source),
        found: Vec::new(),
    };
    finder.visit_program(&parsed.program);
    Ok(finder.found)
}

struct Finder<'s> {
    names: Vec<&'s str>,
    index: LineIndex<'s>,
    found: Vec<Open>,
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if matches!(&call.callee, Expression::Identifier(identifier) if self.names.contains(&identifier.name.as_str()))
        {
            let (line, col) = self.index.position(call.span().start as usize);
            self.found.push(Open {
                line,
                col,
                verdict: verdict(call),
            });
        }
        walk::walk_call_expression(self, call);
    }
}

enum Lookup<'b, 'a> {
    Found(&'b Expression<'a>),
    Missing,
    Hidden(&'static str),
}

struct Key {
    name: &'static str,
    spread_before: &'static str,
    spread_after: &'static str,
}

const STORAGE: Key = Key {
    name: "storage",
    spread_before: "a spread or computed key in the options may set storage",
    spread_after: "a spread or computed key after storage may replace it",
};

const SCENE: Key = Key {
    name: "scene",
    spread_before: "a spread or computed key in storage may set scene",
    spread_after: "a spread or computed key after scene may replace it",
};

fn lookup<'b, 'a>(object: &'b ObjectExpression<'a>, key: &Key) -> Lookup<'b, 'a> {
    let mut value = None;
    let mut spread_seen = false;
    let mut spread_later = false;
    for property in &object.properties {
        let dynamic = match property {
            ObjectPropertyKind::ObjectProperty(property) => {
                if property.key.is_specific_static_name(key.name) {
                    value = Some(&property.value);
                    spread_later = false;
                }
                property.key.static_name().is_none()
            }
            ObjectPropertyKind::SpreadProperty(_) => true,
        };
        if dynamic {
            spread_seen = true;
            if value.is_some() {
                spread_later = true;
            }
        }
    }
    match value {
        Some(_) if spread_later => Lookup::Hidden(key.spread_after),
        Some(value) => Lookup::Found(value),
        None if spread_seen => Lookup::Hidden(key.spread_before),
        None => Lookup::Missing,
    }
}

fn verdict(call: &CallExpression<'_>) -> Verdict {
    let Some(options) = call.arguments.get(1) else {
        return Verdict::Live("it has no options, so no storage".to_owned());
    };
    let Argument::ObjectExpression(options) = options else {
        return Verdict::Unknown("its options are not an object literal");
    };
    let storage = match lookup(options, &STORAGE) {
        Lookup::Found(Expression::ObjectExpression(storage)) => storage,
        Lookup::Found(_) => return Verdict::Unknown("storage is not an object literal"),
        Lookup::Missing => return Verdict::Live("it has no storage".to_owned()),
        Lookup::Hidden(reason) => return Verdict::Unknown(reason),
    };
    let scene = match lookup(storage, &SCENE) {
        Lookup::Found(scene) => scene,
        Lookup::Missing => return Verdict::Live("storage has no scene".to_owned()),
        Lookup::Hidden(reason) => return Verdict::Unknown(reason),
    };
    match literal(scene) {
        Some(name) if SCENES.contains(&name.as_str()) => Verdict::Scene,
        Some(name) => Verdict::Live(format!(
            "scene \"{name}\" is not one of {}",
            SCENES.join(", ")
        )),
        None => Verdict::Unknown("scene is not a string literal"),
    }
}

fn literal(expression: &Expression<'_>) -> Option<String> {
    match expression {
        Expression::StringLiteral(literal) => literal.value.as_str().map(str::to_owned),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .iter()
            .map(|quasi| {
                quasi
                    .value
                    .cooked
                    .and_then(|cooked| cooked.as_str().map(str::to_owned))
            })
            .collect(),
        _ => None,
    }
}

pub fn shots_command(shown: &str) -> String {
    let name = shown.rsplit('/').next().unwrap_or(shown);
    format!("scripts/shots.sh {}", name.trim_end_matches(".test.tsx"))
}

fn describe(shown: &str, open: &Open) -> Option<String> {
    let Open { line, col, verdict } = open;
    let runner = if LIVE_TESTS.contains(&shown) {
        shots_command(shown)
    } else {
        format!("cargo xtask test-app {shown}")
    };
    match verdict {
        Verdict::Scene => None,
        Verdict::Live(reason) => Some(format!(
            "{shown}:{line}:{col}: open() connects to the live daemon and the user's real data in ~/.s1code because {reason}. Give it a literal scene, for example storage: {{ scene: \"final\" }}. A test that must be live goes in {TABLE} and runs only through the isolated script scripts/shots.sh."
        )),
        Verdict::Unknown(reason) => Some(format!(
            "{shown}:{line}:{col}: cannot confirm that open() uses a scene because {reason}. Write storage: {{ scene: \"final\" }} as an object literal inside the open() call, after any spread. Then run {runner}."
        )),
    }
}

pub fn check_file(root: &Path, path: &Path) -> Result<Vec<String>> {
    let shown = relative(root, path);
    let source = fs::read_to_string(path).with_context(|| format!("reading {shown}"))?;
    let kind = SourceType::from_path(path)?;
    let found = match opens(&source, kind) {
        Ok(found) => found,
        Err(message) => return Ok(vec![format!("{shown}: {message}")]),
    };
    let registered = LIVE_TESTS.contains(&shown.as_str());
    let mut problems = Vec::new();
    for open in &found {
        if registered && matches!(open.verdict, Verdict::Live(_)) {
            continue;
        }
        if let Some(problem) = describe(&shown, open) {
            problems.push(problem);
        }
    }
    if registered && found.iter().all(|open| open.verdict == Verdict::Scene) {
        problems.push(format!(
            "{shown}: scene-only file. Remove it from {TABLE} and use cargo xtask test-app {shown}."
        ));
    }
    Ok(problems)
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let app = root.join("app");
    let mut problems = Vec::new();
    for listed in LIVE_TESTS {
        if !root.join(listed).is_file() {
            problems.push(format!(
                "{listed}: missing registered file. Restore it for {} or remove it from {TABLE}.",
                shots_command(listed)
            ));
        }
    }
    for path in files(&app, &[app.join("ext"), app.join(".nsh")]) {
        let shown = relative(root, &path);
        if shown.ends_with(".test.tsx") || shown.ends_with(".test.ts") {
            problems.extend(check_file(root, &path)?);
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use oxc_span::SourceType;

    use super::{Verdict, opens};

    fn verdicts(source: &str) -> Vec<Verdict> {
        opens(source, SourceType::tsx())
            .unwrap()
            .into_iter()
            .map(|open| open.verdict)
            .collect()
    }

    fn one(source: &str) -> Verdict {
        let mut found = verdicts(source);
        assert_eq!(found.len(), 1, "{source}");
        found.remove(0)
    }

    #[test]
    fn literal_scenes_are_safe() {
        for source in [
            r#"open("./App.tsx", { ...wide, storage: { scene: "final" } });"#,
            r#"open("./App.tsx", { storage: { locale: "zh-CN", scene: "manual" } });"#,
            r#"open("./App.tsx", { storage: { ...base, scene: `live` } });"#,
            r#"open("./App.tsx", { storage: { ["locale"]: "en", scene: "final" } });"#,
            r#"open("./App.tsx", { storage: { ["scene"]: "final" } });"#,
        ] {
            assert_eq!(one(source), Verdict::Scene, "{source}");
        }
    }

    #[test]
    fn missing_or_invalid_scenes_are_live() {
        for source in [
            r#"open("../App.tsx", { width: 1200, storage: {} });"#,
            r#"open("../App.tsx", { width: 1200 });"#,
            r#"open("../App.tsx");"#,
            r#"open("../App.tsx", { storage: { locale: "en" } });"#,
            r#"open("../App.tsx", { storage: { scene: "typo" } });"#,
        ] {
            assert!(matches!(one(source), Verdict::Live(_)), "{source}");
        }
    }

    #[test]
    fn unconfirmable_options_are_rejected() {
        for source in [
            r#"open("../App.tsx", options);"#,
            r#"open("../App.tsx", { ...size, storage });"#,
            r#"open("../App.tsx", { ...size });"#,
            r#"open("../App.tsx", { storage: { scene: "final" }, ...override });"#,
            r#"open("../App.tsx", { storage: { ...base } });"#,
            r#"open("../App.tsx", { storage: { scene: "final", ...override } });"#,
            r#"open("../App.tsx", { storage: { scene: mode } });"#,
            r#"open("../App.tsx", { storage: { scene: `${mode}` } });"#,
            r#"open("../App.tsx", { storage: { scene: "final", [key]: "typo" } });"#,
            r#"open("../App.tsx", { storage: { [key]: "final" } });"#,
            r#"open("../App.tsx", { storage: { scene: "final" }, [key]: {} });"#,
            r#"open("../App.tsx", { [key]: { scene: "final" } });"#,
        ] {
            assert!(matches!(one(source), Verdict::Unknown(_)), "{source}");
        }
    }

    #[test]
    fn checks_aliased_open_even_when_imported_after_the_call() {
        assert!(matches!(
            one("launch('App'); import { open as launch } from 'nsh/test';"),
            Verdict::Live(_)
        ));
    }

    #[test]
    fn diagnoses_missing_scene_only_and_ambiguous_registered_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = root.join(super::LIVE_TESTS[0]);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        assert!(
            super::check(root)
                .unwrap()
                .iter()
                .all(|s| s.contains("missing registered file"))
        );
        for (source, hint) in [
            (
                "open('App', {storage: {scene: 'final'}});",
                "cargo xtask test-app",
            ),
            ("open('App', settings);", "cannot confirm"),
        ] {
            std::fs::write(&file, source).unwrap();
            let problems = super::check_file(root, &file).unwrap();
            assert_eq!(problems.len(), 1);
            assert!(problems[0].contains(hint));
        }
        std::fs::write(&file, "open('App');").unwrap();
        assert!(super::check_file(root, &file).unwrap().is_empty());
    }

    #[test]
    fn other_calls_are_ignored() {
        assert!(verdicts(r#"window.open("https://example.com"); app.open("x", {});"#).is_empty());
    }
}
