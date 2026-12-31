use std::collections::HashSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrowFunctionBody, BindingPattern, Expression, FunctionBody, JSXExpressionContainer,
    LogicalOperator, ObjectExpression, ObjectPropertyKind, Statement, UnaryOperator,
    VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};

use crate::source::{LineIndex, files, relative};

const SOURCES: [&str; 3] = ["computed", "linkedSignal", "signal"];
const SETTLED: [&str; 2] = ["isNarrow", "isWide"];
const PLAIN: [&str; 10] = [
    "AgentLogo",
    "FileIcon",
    "GitHubLogo",
    "Icon",
    "LabelDot",
    "MenuCount",
    "RemoteMark",
    "StatusLine",
    "Tip",
    "Txt",
];

#[derive(Debug, PartialEq, Eq)]
struct Finding {
    line: usize,
    col: usize,
    condition: String,
}

#[derive(Default)]
struct Values {
    names: HashSet<String>,
    helpers: HashSet<String>,
}

impl<'a> Visit<'a> for Values {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(name) = &declarator.id {
            match &declarator.init {
                Some(Expression::CallExpression(call)) => {
                    if let Expression::Identifier(source) = &call.callee
                        && SOURCES.contains(&source.name.as_str())
                    {
                        self.names.insert(name.name.to_string());
                    }
                }
                Some(Expression::ArrowFunctionExpression(helper)) => {
                    let answers = match &helper.body {
                        ArrowFunctionBody::FunctionBody(body) => returns_element(body),
                        value => value.as_expression().is_some_and(element),
                    };
                    if answers {
                        self.helpers.insert(name.name.to_string());
                    }
                }
                _ => {}
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if let Statement::FunctionDeclaration(function) = statement
            && let (Some(name), Some(body)) = (&function.id, &function.body)
            && returns_element(body)
        {
            self.helpers.insert(name.name.to_string());
        }
        walk::walk_statement(self, statement);
    }
}

fn returns_element(body: &FunctionBody<'_>) -> bool {
    body.statements.iter().any(|statement| {
        matches!(statement, Statement::ReturnStatement(value) if value.argument.as_ref().is_some_and(element))
    })
}

fn element(expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::JSXElement(element) => {
            !PLAIN.contains(&element.opening_element.name.to_string().as_str())
        }
        Expression::JSXFragment(_) => true,
        _ => false,
    }
}

impl Values {
    fn settle(&self, condition: &Expression<'_>) -> bool {
        match condition.get_inner_expression() {
            Expression::Identifier(_) => true,
            Expression::UnaryExpression(not) if not.operator == UnaryOperator::LogicalNot => {
                self.settle(&not.argument)
            }
            Expression::CallExpression(call) if call.arguments.is_empty() => {
                matches!(&call.callee, Expression::Identifier(name)
                    if SETTLED.contains(&name.name.as_str()) || self.names.contains(name.name.as_str()))
            }
            _ => false,
        }
    }

    fn build(&self, expression: &Expression<'_>) -> bool {
        match expression.get_inner_expression() {
            Expression::CallExpression(call) => {
                matches!(&call.callee, Expression::Identifier(name)
                    if self.helpers.contains(name.name.as_str()))
            }
            Expression::ConditionalExpression(choice) => {
                self.build(&choice.consequent) || self.build(&choice.alternate)
            }
            Expression::LogicalExpression(both) => {
                both.operator == LogicalOperator::And && self.build(&both.right)
            }
            Expression::ObjectExpression(object) => parts(object).any(|part| self.build(part)),
            _ => element(expression),
        }
    }

    fn conditions<'e, 'a>(
        &self,
        expression: &'e Expression<'a>,
        found: &mut Vec<&'e Expression<'a>>,
    ) {
        match expression.get_inner_expression() {
            Expression::ConditionalExpression(choice) => {
                if self.build(expression) {
                    found.push(&choice.test);
                }
                self.conditions(&choice.consequent, found);
                self.conditions(&choice.alternate, found);
            }
            Expression::LogicalExpression(both) if both.operator == LogicalOperator::And => {
                if self.build(expression) {
                    found.push(&both.left);
                }
                self.conditions(&both.right, found);
            }
            Expression::ObjectExpression(object) => {
                for part in parts(object) {
                    self.conditions(part, found);
                }
            }
            _ => {}
        }
    }
}

fn parts<'e, 'a>(object: &'e ObjectExpression<'a>) -> impl Iterator<Item = &'e Expression<'a>> {
    object.properties.iter().filter_map(|property| {
        if let ObjectPropertyKind::ObjectProperty(part) = property {
            Some(&part.value)
        } else {
            None
        }
    })
}

struct Scanner<'s> {
    source: &'s str,
    index: LineIndex<'s>,
    values: Values,
    found: Vec<Finding>,
}

impl<'a> Visit<'a> for Scanner<'_> {
    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        let mut decides = Vec::new();
        if let Some(expression) = container.expression.as_expression() {
            self.values.conditions(expression, &mut decides);
        }
        for condition in decides {
            if self.values.settle(condition) {
                continue;
            }
            let span = condition.span();
            let (line, col) = self.index.position(span.start as usize);
            self.found.push(Finding {
                line,
                col,
                condition: self.source[span.start as usize..span.end as usize].to_owned(),
            });
        }
        walk::walk_jsx_expression_container(self, container);
    }
}

fn scan(source: &str) -> Result<Vec<Finding>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::tsx()).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        return Err("syntax error".to_owned());
    }
    let mut values = Values::default();
    values.visit_program(&parsed.program);
    let mut scanner = Scanner {
        source,
        index: LineIndex::new(source),
        values,
        found: Vec::new(),
    };
    scanner.visit_program(&parsed.program);
    Ok(scanner.found)
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for path in files(&root.join("app/src"), &[]) {
        let shown = relative(root, &path);
        if !shown.ends_with(".tsx") || shown.ends_with(".test.tsx") {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        match scan(&source) {
            Ok(found) => problems.extend(found.into_iter().map(|finding| {
                format!(
                    "{shown}:{}:{}: `{}` decides whether an element is there [rebuilt-element]. The element is built again whenever something the condition reads changes, even if the answer stays the same: an open menu closes and typed text is lost. Use `<If when={{…}}>`, or decide with a `computed` where the prop has to stay undefined.",
                    finding.line, finding.col, finding.condition
                )
            })),
            Err(message) => problems.push(format!("{shown}: parse error: {message}")),
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::scan;

    fn conditions(source: &str) -> Vec<String> {
        scan(source)
            .unwrap()
            .into_iter()
            .map(|finding| finding.condition)
            .collect()
    }

    #[test]
    fn a_condition_that_only_stays_true_builds_the_element_again() {
        for (source, condition) in [
            (
                "<Page scope={several() ? (<Scope />) : undefined} />",
                "several()",
            ),
            (
                "<Row editor={isRenaming(key(), \"row\") ? <NameField /> : undefined} />",
                "isRenaming(key(), \"row\")",
            ),
            (
                "<Row actions={props.menu ? <Menu /> : undefined} />",
                "props.menu",
            ),
            (
                "<Row body={mode() === \"custom\" ? <TextField /> : undefined} />",
                "mode() === \"custom\"",
            ),
            (
                "<Row trailing={!open() ? undefined : <Button />} />",
                "!open()",
            ),
            (
                "<View>{items().length > 0 && <Menu />}</View>",
                "items().length > 0",
            ),
            (
                "<View>{open() ? <><Menu /></> : undefined}</View>",
                "open()",
            ),
            (
                "<Row mark={pinned() ? { action: <Button /> } : undefined} />",
                "pinned()",
            ),
            (
                "<Row mark={{ rest: size(), action: pinned() ? <Button /> : undefined }} />",
                "pinned()",
            ),
            (
                "function Row() { const more = () => (<Menu />); return <Item actions={props.id ? more() : undefined} />; }",
                "props.id",
            ),
            (
                "const Row = () => { function more(name) { if (!name) return null; return <Menu />; } return <Item actions={wide() && more(name)} />; };",
                "wide()",
            ),
        ] {
            assert_eq!(conditions(source), [condition], "{source}");
        }
    }

    #[test]
    fn a_value_that_only_reports_changes_keeps_the_element() {
        for declared in [
            "const several = computed(() => machines().length > 1);",
            "const several = signal(false);",
            "const several = linkedSignal(() => props.open);",
        ] {
            let source = format!(
                "function Page() {{ {declared} return <Row a={{several() ? <Menu /> : undefined}} b={{!several() ? undefined : <Menu />}} />; }}"
            );
            assert!(conditions(&source).is_empty(), "{source}");
        }
        for source in [
            "<View>{onMac && <Menu />}</View>",
            "<Row actions={<If when={props.menu}><Menu /></If>} />",
        ] {
            assert!(conditions(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn marks_without_state_may_be_built_again() {
        for source in [
            "<Row tooltip={props.tip ? <Tip label={props.tip} /> : undefined} />",
            "<Row trailing={pinned(row()) ? <Icon name=\"pin\" /> : undefined} />",
            "<Row trailing={wide() ? size() : undefined} />",
            "function Row() { const mark = () => <Icon name=\"pin\" />; return <Item leading={wide() ? mark() : undefined} />; }",
        ] {
            assert!(conditions(source).is_empty(), "{source}");
        }
    }
}
