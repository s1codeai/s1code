use std::collections::HashSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BindingPattern, CallExpression, ConditionalExpression, Expression, JSXAttributeItem,
    JSXAttributeValue, JSXOpeningElement, LogicalExpression, LogicalOperator, ReturnStatement,
    VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};

use crate::source::{LineIndex, files, relative};

const SIZED: [&str; 3] = ["cut", "fill", "wrap"];

#[derive(Debug, PartialEq, Eq)]
struct Finding {
    line: usize,
    col: usize,
    label: String,
}

#[derive(Default)]
struct Choices {
    found: usize,
    returns: usize,
}

impl<'a> Visit<'a> for Choices {
    fn visit_conditional_expression(&mut self, choice: &ConditionalExpression<'a>) {
        self.found += 1;
        walk::walk_conditional_expression(self, choice);
    }

    fn visit_logical_expression(&mut self, both: &LogicalExpression<'a>) {
        let either = matches!(
            both.operator,
            LogicalOperator::Coalesce | LogicalOperator::Or
        );
        let blank = matches!(&both.right, Expression::StringLiteral(text) if text.value.is_empty());
        if either && !blank {
            self.found += 1;
        }
        walk::walk_logical_expression(self, both);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::ComputedMemberExpression(table) = &call.callee
            && !matches!(table.expression, Expression::StringLiteral(_))
        {
            self.found += 1;
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        self.returns += 1;
        walk::walk_return_statement(self, statement);
    }
}

impl Choices {
    fn several(&self) -> bool {
        self.found > 0 || self.returns > 1
    }
}

fn chooses(expression: &Expression<'_>) -> bool {
    let mut choices = Choices::default();
    choices.visit_expression(expression);
    choices.several()
}

#[derive(Default)]
struct Texts {
    changing: HashSet<String>,
}

impl<'a> Visit<'a> for Texts {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(name) = &declarator.id
            && let Some(init) = &declarator.init
        {
            let body = match init {
                Expression::CallExpression(call) => call
                    .arguments
                    .first()
                    .and_then(|argument| argument.as_expression()),
                other => Some(other),
            };
            if let Some(body @ Expression::ArrowFunctionExpression(_)) = body
                && chooses(body)
            {
                self.changing.insert(name.name.to_string());
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

struct Scanner<'s> {
    source: &'s str,
    index: LineIndex<'s>,
    texts: Texts,
    found: Vec<Finding>,
}

impl Scanner<'_> {
    fn changes(&self, label: &Expression<'_>) -> bool {
        if let Expression::CallExpression(call) = label.get_inner_expression()
            && let Expression::Identifier(name) = &call.callee
        {
            return call.arguments.is_empty() && self.texts.changing.contains(name.name.as_str());
        }
        chooses(label)
    }
}

impl<'a> Visit<'a> for Scanner<'_> {
    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        if element.name.to_string() == "Button" {
            let named = |wanted: &str| {
                element.attributes.iter().find_map(|item| match item {
                    JSXAttributeItem::Attribute(attribute)
                        if attribute
                            .name
                            .as_identifier()
                            .is_some_and(|name| name.name == wanted) =>
                    {
                        Some(attribute)
                    }
                    _ => None,
                })
            };
            let reserved =
                named("labels").is_some() || SIZED.iter().any(|name| named(name).is_some());
            if let Some(attribute) = named("label").filter(|_| !reserved)
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(label) = container.expression.as_expression()
                && self.changes(label)
            {
                let span = label.span();
                let (line, col) = self.index.position(span.start as usize);
                self.found.push(Finding {
                    line,
                    col,
                    label: self.source[span.start as usize..span.end as usize].to_owned(),
                });
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }
}

fn scan(source: &str) -> Result<Vec<Finding>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::tsx()).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        return Err("syntax error".to_owned());
    }
    let mut texts = Texts::default();
    texts.visit_program(&parsed.program);
    let mut scanner = Scanner {
        source,
        index: LineIndex::new(source),
        texts,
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
                    "{shown}:{}:{}: `label={{{}}}` changes and the button changes its width with it [steady-label]. List every text it can show in `labels={{[…]}}`, so it takes the width of the longest one from the start, or cut a name of unknown length with `cut`.",
                    finding.line, finding.col, finding.label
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

    fn labels(source: &str) -> Vec<String> {
        scan(source)
            .unwrap()
            .into_iter()
            .map(|finding| finding.label)
            .collect()
    }

    #[test]
    fn a_label_with_several_texts_needs_room_for_all_of_them() {
        for (source, label) in [
            (
                "<Button label={busy() ? t(\"stop\") : t(\"start\")} />",
                "busy() ? t(\"stop\") : t(\"start\")",
            ),
            (
                "const text = () => open() ? t(\"hide\") : t(\"show\"); const row = <Button label={text()} />;",
                "text()",
            ),
            (
                "const text = computed(() => { if (open()) return t(\"hide\"); return t(\"show\"); }); const row = <Button label={text()} />;",
                "text()",
            ),
            ("<Button label={labels[state()]()} />", "labels[state()]()"),
            (
                "<Button label={props.label ?? t(\"save\")} />",
                "props.label ?? t(\"save\")",
            ),
        ] {
            assert_eq!(labels(source), [label], "{source}");
        }
    }

    #[test]
    fn one_text_a_reserved_width_or_a_filled_row_is_fine() {
        for source in [
            "<Button label={t(\"save\")} />",
            "<Button label={props.label} />",
            "<Button label={choice()?.confirm ?? \"\"} />",
            "<Button label={`${icons[kind()].mark} ${count()}`} />",
            "const name = (stop) => stop ? stop.title : t(\"end\"); const row = <Button label={name(next())} />;",
            "<Button label={busy() ? a : b} labels={[a, b]} />",
            "<Button label={busy() ? a : b} fill />",
            "<IconButton label={busy() ? a : b} />",
        ] {
            assert!(labels(source).is_empty(), "{source}");
        }
    }
}
