use std::collections::BTreeSet;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, CallExpression, Expression, JSXAttribute, JSXAttributeName, JSXAttributeValue,
    JSXChild, JSXExpression, JSXText, ObjectExpression, ObjectPropertyKind, TemplateLiteral,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::source::LineIndex;

const TEXT_ATTRIBUTES: [&str; 5] = ["placeholder", "title", "label", "aria-label", "alt"];

pub struct Located {
    pub line: usize,
    pub col: usize,
    pub text: String,
}

pub enum Given {
    Nothing,
    Names(BTreeSet<String>),
    Unknown,
}

pub struct Call {
    pub at: Located,
    pub plural: bool,
    pub given: Given,
}

#[derive(Default)]
pub struct FileScan {
    pub keys: Vec<Located>,
    pub calls: Vec<Call>,
    pub problems: Vec<Located>,
}

fn names(object: &ObjectExpression<'_>) -> Given {
    let mut found = BTreeSet::new();
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return Given::Unknown;
        };
        let Some(name) = property.key.static_name() else {
            return Given::Unknown;
        };
        let Some(name) = name.as_str() else {
            return Given::Unknown;
        };
        found.insert(name.to_owned());
    }
    Given::Names(found)
}

fn given(call: &CallExpression<'_>, index: usize) -> Given {
    match call.arguments.get(index) {
        None => Given::Nothing,
        Some(Argument::ObjectExpression(object)) => names(object),
        Some(_) => Given::Unknown,
    }
}

pub fn scan(source: &str, kind: SourceType, dynamic_keys: bool) -> FileScan {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    let mut collector = Collector {
        index: LineIndex::new(source),
        dynamic_keys,
        found: FileScan::default(),
    };
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        let first = parsed.diagnostics.errors().next();
        let offset = first
            .and_then(|diagnostic| diagnostic.labels.first())
            .map_or(0, |label| label.offset() as usize);
        let message = first.map_or_else(
            || "unrecoverable syntax error".to_owned(),
            |diagnostic| diagnostic.message.to_string(),
        );
        collector.problem(offset, format!("parse error: {message}"));
        return collector.found;
    }
    collector.visit_program(&parsed.program);
    collector.found
}

struct Collector<'s> {
    index: LineIndex<'s>,
    dynamic_keys: bool,
    found: FileScan,
}

impl Collector<'_> {
    fn locate(&self, offset: usize, text: String) -> Located {
        let (line, col) = self.index.position(offset);
        Located { line, col, text }
    }

    fn problem(&mut self, offset: usize, message: String) {
        let located = self.locate(offset, message);
        self.found.problems.push(located);
    }

    fn key(&mut self, span: Span, key: String) {
        let located = self.locate(span.start as usize, key);
        self.found.keys.push(located);
    }

    fn translation_call(&mut self, name: &str, call: &CallExpression<'_>) {
        let first = call.arguments.first();
        let key = first.and_then(|argument| match argument {
            Argument::StringLiteral(literal) => Some(literal.value.display().to_string()),
            Argument::TemplateLiteral(template) if template.expressions.is_empty() => {
                Some(template_text(template))
            }
            _ => None,
        });
        let span = first.map_or(call.span, |argument| argument.span());
        if let Some(key) = &key
            && matches!(name, "t" | "tn")
        {
            let plural = name == "tn";
            let at = self.locate(span.start as usize, key.clone());
            let given = given(call, if plural { 2 } else { 1 });
            self.found.calls.push(Call { at, plural, given });
        }
        match key {
            Some(key) if name == "tn" => {
                self.key(span, format!("{key}.one"));
                self.key(span, format!("{key}.other"));
            }
            Some(key) => self.key(span, key),
            None if self.dynamic_keys => {}
            None => self.problem(
                span.start as usize,
                format!("{name}() key must be a string literal"),
            ),
        }
    }

    fn literal_text(&mut self, offset: usize, text: &str, context: &str) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            self.problem(
                offset,
                format!("user-facing text in {context}: \"{trimmed}\". Use t(key) with entries in both en and zh-CN."),
            );
        }
    }
}

fn template_text(template: &TemplateLiteral<'_>) -> String {
    template
        .quasis
        .iter()
        .map(|quasi| {
            quasi.value.cooked.map_or_else(
                || quasi.value.raw.to_string(),
                |cooked| cooked.display().to_string(),
            )
        })
        .collect()
}

fn literal_expression(expression: &JSXExpression<'_>) -> Option<(Span, String)> {
    match expression {
        JSXExpression::StringLiteral(literal) => {
            Some((literal.span, literal.value.display().to_string()))
        }
        JSXExpression::TemplateLiteral(template) => Some((template.span, template_text(template))),
        _ => None,
    }
}

impl<'a> Visit<'a> for Collector<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = &call.callee {
            let name = callee.name.as_str();
            if matches!(name, "t" | "tn" | "settingText") {
                self.translation_call(name, call);
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_jsx_text(&mut self, text: &JSXText<'a>) {
        let value = text.value.as_str();
        let leading = value.len() - value.trim_start().len();
        self.literal_text(text.span.start as usize + leading, value, "JSX");
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        if let JSXChild::ExpressionContainer(container) = child
            && let Some((span, text)) = literal_expression(&container.expression)
        {
            self.literal_text(span.start as usize, &text, "JSX expression");
        }
        walk::walk_jsx_child(self, child);
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        if let JSXAttributeName::Identifier(name) = &attribute.name
            && TEXT_ATTRIBUTES.contains(&name.name.as_str())
        {
            let literal = match &attribute.value {
                Some(JSXAttributeValue::StringLiteral(literal)) => {
                    Some((literal.span, literal.value.display().to_string()))
                }
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    literal_expression(&container.expression)
                }
                _ => None,
            };
            if let Some((span, text)) = literal {
                let context = format!("`{}` attribute", name.name.as_str());
                self.literal_text(span.start as usize, &text, &context);
            }
        }
        walk::walk_jsx_attribute(self, attribute);
    }
}

#[cfg(test)]
mod tests {
    use oxc_span::SourceType;

    use super::scan;

    fn texts(items: &[super::Located]) -> Vec<String> {
        items
            .iter()
            .map(|item| format!("{}:{} {}", item.line, item.col, item.text))
            .collect()
    }

    #[test]
    fn settings_row_declarations_register_their_translation_keys() {
        let found = scan(
            r#"const entry = settingText("settings.key.toggleTerminal");"#,
            SourceType::ts(),
            false,
        );
        assert_eq!(found.keys.len(), 1);
        assert_eq!(found.keys[0].text, "settings.key.toggleTerminal");
    }

    #[test]
    fn collects_literal_keys_and_plural_keys() {
        let source = concat!(
            "const a = t(\"approval.run\", { agent });\n",
            "const b = tn('thread.count', n, { n });\n",
            "const c = t(`plain.template`);\n",
            "const d = i18n.t(\"member.ignored\");\n",
        );
        let found = scan(source, SourceType::ts(), false);
        assert!(found.problems.is_empty());
        assert_eq!(
            texts(&found.keys),
            [
                "1:13 approval.run",
                "2:14 thread.count.one",
                "2:14 thread.count.other",
                "3:13 plain.template",
            ]
        );
    }

    #[test]
    fn rejects_dynamic_keys_outside_helpers() {
        let source = "t(key);\nt(`a.${b}`);\ntn(name, 1);\nt();\n";
        let found = scan(source, SourceType::ts(), false);
        assert_eq!(
            texts(&found.problems),
            [
                "1:3 t() key must be a string literal",
                "2:3 t() key must be a string literal",
                "3:4 tn() key must be a string literal",
                "4:1 t() key must be a string literal",
            ]
        );
        assert!(scan(source, SourceType::ts(), true).problems.is_empty());
    }

    #[test]
    fn rejects_user_facing_literals_in_tsx() {
        let source = concat!(
            "export const A = () => (\n",
            "  <View title=\"Settings\" aria-label={'Close'} alt=\"\" testID=\"x\">\n",
            "    Hello\n",
            "    {\"World\"}\n",
            "    {\" \"}\n",
            "    <Input placeholder={`Search`} label={t(\"field.name\")} />\n",
            "  </View>\n",
            ");\n",
        );
        let found = scan(source, SourceType::tsx(), false);
        assert_eq!(
            texts(&found.problems),
            [
                "2:15 user-facing text in `title` attribute: \"Settings\". Use t(key) with entries in both en and zh-CN.",
                "2:38 user-facing text in `aria-label` attribute: \"Close\". Use t(key) with entries in both en and zh-CN.",
                "3:5 user-facing text in JSX: \"Hello\". Use t(key) with entries in both en and zh-CN.",
                "4:6 user-facing text in JSX expression: \"World\". Use t(key) with entries in both en and zh-CN.",
                "6:25 user-facing text in `placeholder` attribute: \"Search\". Use t(key) with entries in both en and zh-CN.",
            ]
        );
        assert_eq!(texts(&found.keys), ["6:44 field.name"]);
    }

    #[test]
    fn reports_parse_errors() {
        let found = scan("const = ;", SourceType::ts(), false);
        assert_eq!(found.problems.len(), 1);
        assert!(found.problems[0].text.starts_with("parse error"));
    }
}
