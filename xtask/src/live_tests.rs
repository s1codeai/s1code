use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{Argument, CallExpression, Expression, ObjectExpression, ObjectPropertyKind};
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
    let mut finder = Finder {
        index: LineIndex::new(source),
        found: Vec::new(),
    };
    finder.visit_program(&parsed.program);
    Ok(finder.found)
}

struct Finder<'s> {
    index: LineIndex<'s>,
    found: Vec<Open>,
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if is_open(call) {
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

fn is_open(call: &CallExpression<'_>) -> bool {
    matches!(&call.callee, Expression::Identifier(identifier) if identifier.name == "open")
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

fn describe(shown: &str, open: &Open) -> Option<String> {
    let Open { line, col, verdict } = open;
    match verdict {
        Verdict::Scene => None,
        Verdict::Live(reason) => Some(format!(
            "{shown}:{line}:{col}: open() connects to the live daemon and the user's real data in ~/.s1code because {reason}. Give it a literal scene, for example storage: {{ scene: \"final\" }}. A test that must be live goes in {TABLE} and runs only through the isolated script scripts/shots.sh."
        )),
        Verdict::Unknown(reason) => Some(format!(
            "{shown}:{line}:{col}: cannot confirm that open() uses a scene because {reason}. Write storage: {{ scene: \"final\" }} as an object literal inside the open() call, after any spread."
        )),
    }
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
        let found = match opens(&source, kind) {
            Ok(found) => found,
            Err(message) => {
                problems.push(format!("{shown}: parse error: {message}"));
                continue;
            }
        };
        let risky: Vec<String> = found
            .iter()
            .filter_map(|open| describe(&shown, open))
            .collect();
        if risky.is_empty() {
            continue;
        }
        if !LIVE_TESTS.contains(&shown.as_str()) {
            problems.extend(risky);
        }
        live_files.push(shown);
    }
    for listed in LIVE_TESTS {
        if !live_files.iter().any(|file| file == listed) {
            problems.push(format!(
                "{listed}: listed in {TABLE} but every open() in it uses a scene. Remove it from the list."
            ));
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
    fn other_calls_are_ignored() {
        assert!(verdicts(r#"window.open("https://example.com"); app.open("x", {});"#).is_empty());
    }
}
