use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use fancy_regex::Regex;
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    CallExpression, Expression, JSXAttribute, JSXAttributeName, ObjectProperty, Statement,
    StringLiteral, TemplateLiteral, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::source::{LineIndex, files, relative};

const APP: &str = "app";
const SKIPPED: [&str; 3] = ["app/ext", "app/.nsh", "app/shots"];
const OUTSIDE_TESTS: [&str; 1] = ["tests/web"];
const JOINTS: [char; 3] = ['-', ':', '.'];

static SELECTOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bid:([A-Za-z0-9_.:-]+)").expect("id selector pattern"));
static BY_TEST_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"getByTestId\(\s*["'`]([A-Za-z0-9_.:-]+)"#).expect("getByTestId pattern")
});
static ID_HELPER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bconst\s+id\s*=\s*\([^)]*\)\s*=>\s*page\.getByTestId\(")
        .expect("Playwright id helper")
});
static BY_ID_HELPER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[^\w$.])id\(\s*["'`]([A-Za-z0-9_.:-]+)"#).expect("id helper call")
});

pub fn is_test(path: &str) -> bool {
    path.ends_with(".test.ts") || path.ends_with(".test.tsx") || path.ends_with(".spec.ts")
}

fn is_script(path: &str) -> bool {
    [".ts", ".tsx", ".js", ".mjs"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

struct Literals<'s> {
    source: &'s str,
    found: &'s mut BTreeSet<String>,
    naming: usize,
}

fn names_test_id(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "id" || name.contains("testid") || name.ends_with("prefix") || name == "cardid"
}

impl Literals<'_> {
    fn keep(&mut self, start: u32, end: u32) {
        if self.naming == 0 {
            return;
        }
        if let Some(text) = self.source.get(start as usize..end as usize) {
            self.found.insert(text.to_owned());
        }
    }
}

impl<'a> Visit<'a> for Literals<'_> {
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        let naming = matches!(&attribute.name, JSXAttributeName::Identifier(name) if names_test_id(name.name.as_str()));
        self.naming += usize::from(naming);
        walk::walk_jsx_attribute(self, attribute);
        self.naming -= usize::from(naming);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        let naming = property
            .key
            .static_name()
            .is_some_and(|name| name.as_str().is_some_and(names_test_id));
        self.naming += usize::from(naming);
        walk::walk_object_property(self, property);
        self.naming -= usize::from(naming);
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        let naming = matches!(statement, Statement::FunctionDeclaration(function)
            if function.id.as_ref().is_some_and(|id| names_test_id(id.name.as_str())));
        self.naming += usize::from(naming);
        walk::walk_statement(self, statement);
        self.naming -= usize::from(naming);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let naming = declarator
            .id
            .get_identifier_name()
            .is_some_and(|name| names_test_id(name.as_str()));
        self.naming += usize::from(naming);
        walk::walk_variable_declarator(self, declarator);
        self.naming -= usize::from(naming);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let naming = matches!(&call.callee, Expression::Identifier(callee) if names_test_id(callee.name.as_str()));
        self.naming += usize::from(naming);
        walk::walk_call_expression(self, call);
        self.naming -= usize::from(naming);
    }

    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        self.keep(literal.span.start + 1, literal.span.end.saturating_sub(1));
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        for quasi in &template.quasis {
            self.keep(quasi.span.start, quasi.span.end);
        }
        walk::walk_template_literal(self, template);
    }
}

fn literals(source: &str, kind: SourceType, found: &mut BTreeSet<String>) -> Result<(), String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    if parsed.fatal_error {
        return Err("unrecoverable syntax error".to_owned());
    }
    let mut literals = Literals {
        source,
        found,
        naming: 0,
    };
    literals.visit_program(&parsed.program);
    Ok(())
}

fn is_stem(literal: &str) -> bool {
    literal.len() >= 3 && (literal.starts_with(JOINTS) || literal.ends_with(JOINTS))
}

fn composed(id: &str, known: &BTreeSet<String>) -> bool {
    id.char_indices()
        .filter(|(_, ch)| JOINTS.contains(ch))
        .any(|(at, joint)| {
            known.contains(&id[..at]) || known.contains(&id[at + joint.len_utf8()..])
        })
}

fn defined(id: &str, known: &BTreeSet<String>) -> bool {
    let whole = id.trim_end_matches(JOINTS);
    known.contains(whole)
        || composed(whole, known)
        || known.iter().any(|literal| {
            (whole.len() < id.len() && literal.starts_with(id))
                || (is_stem(literal) && (id.starts_with(literal) || id.ends_with(literal)))
        })
}

fn references(source: &str) -> Result<Vec<(usize, String)>> {
    let shortcut = ID_HELPER.is_match(source)?.then_some(&*BY_ID_HELPER);
    let mut ids = Vec::new();
    for pattern in [&*SELECTOR, &*BY_TEST_ID].into_iter().chain(shortcut) {
        for captures in pattern.captures_iter(source) {
            if let Some(id) = captures?.get(1) {
                ids.push((id.start(), id.as_str().to_owned()));
            }
        }
    }
    Ok(ids)
}

fn stale(shown: &str, source: &str, known: &BTreeSet<String>) -> Result<Vec<String>> {
    let lines = LineIndex::new(source);
    let mut found: Vec<_> = references(source)?
        .into_iter()
        .filter(|(_, id)| !defined(id, known))
        .map(|(offset, id)| {
            let line = lines.position(offset).0;
            format!(
                "{shown}:{line}: no component sets testID `{id}` [test-ids]. Use the current id, or delete the assertion if the element is gone."
            )
        })
        .collect();
    found.sort();
    Ok(found)
}

pub fn test_sources(root: &Path) -> Result<Vec<(String, String)>> {
    let skipped: Vec<_> = SKIPPED.iter().map(|path| root.join(path)).collect();
    let mut tests = Vec::new();
    for start in [APP].iter().chain(OUTSIDE_TESTS.iter()) {
        for path in files(&root.join(start), &skipped) {
            let shown = relative(root, &path);
            if is_test(&shown) || (*start != APP && is_script(&shown)) {
                let source =
                    fs::read_to_string(&path).with_context(|| format!("reading {shown}"))?;
                tests.push((shown, source));
            }
        }
    }
    Ok(tests)
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let skipped: Vec<_> = SKIPPED.iter().map(|path| root.join(path)).collect();
    let mut known = BTreeSet::new();
    for path in files(&root.join(APP), &skipped) {
        let shown = relative(root, &path);
        if !is_script(&shown) || is_test(&shown) {
            continue;
        }
        let source = fs::read_to_string(&path).with_context(|| format!("reading {shown}"))?;
        let kind = SourceType::from_path(&path)?;
        literals(&source, kind, &mut known)
            .map_err(|message| anyhow::anyhow!("{shown}: {message}"))?;
    }
    let mut problems = Vec::new();
    for (shown, source) in test_sources(root)? {
        problems
            .extend(stale(&shown, &source, &known).with_context(|| format!("checking {shown}"))?);
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(source: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        literals(source, SourceType::tsx(), &mut found).unwrap();
        found
    }

    #[test]
    fn ids_are_literals_templates_or_a_known_part_joined_to_another() {
        let ids = known(
            "const a = <View testID=\"sidebar\" class=\"more-menu\" />;\nconst b = <View testID={`thread-${id}`} />;\nconst c = <Rule testPrefix=\"worktree-budget\" />;\nconst d = [{ id: \"add-to-chat\", icon: \"git-status\" }];\nconst e = scopedTestId(scope, \"composer\");\nfunction paneTestId(pane) { return `tab-file-${pane.path}`; }\n",
        );
        for id in [
            "sidebar",
            "thread-thr_1",
            "thread-",
            "worktree-budget-days",
            "diff-add-to-chat",
            "side-composer",
            "tab-file-src",
        ] {
            assert!(defined(id, &ids), "{id}");
        }
        for id in ["side", "more-menu", "git-status", "threads"] {
            assert!(!defined(id, &ids), "{id}");
        }
    }

    #[test]
    fn selectors_and_playwright_lookups_are_references() {
        let source = "await app.press(\"id:approval-dock >> id:approval-once\");\npage.getByTestId(\"env-menu\");\nawait app.press(`id:thread-${id}`);\n";
        let ids: Vec<_> = references(source)
            .unwrap()
            .into_iter()
            .map(|(_, id)| id)
            .collect();
        assert_eq!(
            ids,
            ["approval-dock", "approval-once", "thread-", "env-menu"]
        );
    }

    #[test]
    fn stale_references_name_their_line() {
        let ids = known("const a = <View testID=\"sidebar\" />;");
        assert_eq!(
            stale(
                "app/A.test.tsx",
                "shows(\"id:sidebar\");\nshows(\"id:gone\");\n",
                &ids
            )
            .unwrap(),
            vec![
                "app/A.test.tsx:2: no component sets testID `gone` [test-ids]. Use the current id, or delete the assertion if the element is gone."
            ]
        );
    }

    #[test]
    fn playwright_shortcuts_report_missing_ids_but_ignore_unrelated_functions() {
        let path = "tests/web/a.spec.ts";
        let source = "const id = (key: string) => page.getByTestId(key);\nawait id(\"missing\").click();\nrecord.id(\"other\");\n";
        let found = stale(path, source, &BTreeSet::new()).unwrap();
        assert_eq!(
            found,
            [
                "tests/web/a.spec.ts:2: no component sets testID `missing` [test-ids]. Use the current id, or delete the assertion if the element is gone."
            ]
        );
        assert!(
            stale(
                path,
                "const id = (s: string) => s; id(\"ok\");",
                &BTreeSet::new()
            )
            .unwrap()
            .is_empty()
        );
    }
}
