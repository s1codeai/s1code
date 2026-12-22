use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BindingPattern, Expression, IdentifierReference, JSXAttribute, JSXAttributeItem,
    JSXAttributeName, JSXAttributeValue, JSXExpression, JSXOpeningElement, ObjectExpression,
    ObjectPropertyKind, StringLiteral, TemplateLiteral, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::colors::{focus_stop, is_view, utility, words};
use crate::source::{LineIndex, files, relative};

const SOURCES: &str = "app/src";
const LIBRARY: &str = "app/src/ui/";
const STATES: [&str; 9] = [
    "hover",
    "group-hover",
    "active",
    "selected",
    "group-selected",
    "checked",
    "aria-expanded",
    "aria-selected",
    "aria-checked",
];
const STATE_NAMES: [&str; 4] = ["selected", "active", "hovered", "pressed"];
const LENGTHS: [&str; 24] = [
    "width",
    "height",
    "minWidth",
    "minHeight",
    "maxWidth",
    "maxHeight",
    "padding",
    "paddingTop",
    "paddingRight",
    "paddingBottom",
    "paddingLeft",
    "margin",
    "marginTop",
    "marginRight",
    "marginBottom",
    "marginLeft",
    "gap",
    "rowGap",
    "columnGap",
    "top",
    "right",
    "bottom",
    "left",
    "inset",
];
const HEIGHTS: [&str; 3] = ["h-", "min-h-", "size-"];
const SMALLEST_CONTROL: f32 = 4.0;
const TALLEST_CONTROL: f32 = 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    RawSize,
    Corner,
    Fill,
    Height,
}

impl Rule {
    fn id(self) -> &'static str {
        match self {
            Self::RawSize => "raw-size",
            Self::Corner => "corner-home",
            Self::Fill => "control-fill",
            Self::Height => "control-height",
        }
    }

    fn advice(self) -> &'static str {
        match self {
            Self::RawSize => {
                "Outside app/src/ui a length is a step of the 4 px scale (`h-7`, `max-w-80`). An odd value belongs to a named style in app/src/ui/styles.ts"
            }
            Self::Corner => {
                "Outside app/src/ui a corner comes from `corner.*` in app/src/ui/control.ts, so its radius and its continuous curve stay together; only `rounded-full` and `rounded-none` are written directly"
            }
            Self::Fill => {
                "Outside app/src/ui a hover, open or selected fill comes from a component (IconButton, Button, Pressable, ListItem, SplitRow) or a named style such as `rowHover` in app/src/ui/styles.ts"
            }
            Self::Height => {
                "A pressable View takes its height, corner and icon size from one step of `control` in app/src/ui/control.ts, or is a component in app/src/ui"
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Finding {
    line: usize,
    col: usize,
    rule: Rule,
    text: String,
}

#[derive(Default)]
struct Constants {
    text: HashMap<String, Vec<(usize, usize)>>,
}

impl<'a> Visit<'a> for Constants {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(name), Some(value)) =
            (&declarator.id, &declarator.init)
        {
            let spans = match value {
                Expression::StringLiteral(literal) => vec![inside(literal)],
                Expression::TemplateLiteral(template) => quasis(template),
                _ => Vec::new(),
            };
            if !spans.is_empty() {
                self.text.insert(name.name.to_string(), spans);
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

struct Scanner<'s> {
    source: &'s str,
    index: LineIndex<'s>,
    constants: HashMap<String, Vec<(usize, usize)>>,
    pressable: bool,
    found: Vec<Finding>,
}

impl Scanner<'_> {
    fn report(&mut self, at: usize, rule: Rule, text: &str) {
        let (line, col) = self.index.position(at);
        let finding = Finding {
            line,
            col,
            rule,
            text: text.to_owned(),
        };
        if !self.found.contains(&finding) {
            self.found.push(finding);
        }
    }

    fn check_text(&mut self, start: usize, end: usize) {
        let source = self.source;
        let Some(text) = source.get(start..end) else {
            return;
        };
        for (at, word) in words(text) {
            if let Some(rule) = broken(word, self.pressable) {
                self.report(start + at, rule, word);
            }
        }
    }

    fn check_style(&mut self, style: &ObjectExpression) {
        let source = self.source;
        for (name, value) in properties(style) {
            let span = oxc_span::GetSpan::span(value);
            let (start, end) = (span.start as usize, span.end as usize);
            let text = source.get(start..end).unwrap_or_default();
            if !text.parse::<f32>().is_ok_and(|length| length != 0.0) {
                continue;
            }
            if name.ends_with("Radius") {
                self.report(start, Rule::Corner, text);
            } else if LENGTHS.contains(&name.as_str()) {
                self.report(start, Rule::RawSize, text);
            }
        }
    }

    fn check_states(&mut self, classes: &ObjectExpression) {
        let source = self.source;
        for property in &classes.properties {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                continue;
            };
            let key = oxc_span::GetSpan::span(&property.key);
            let value = oxc_span::GetSpan::span(&property.value);
            let condition = source
                .get(value.start as usize..value.end as usize)
                .unwrap_or_default();
            if !condition
                .split(|letter: char| !letter.is_alphanumeric())
                .any(|word| STATE_NAMES.contains(&word))
            {
                continue;
            }
            let start = key.start as usize;
            let text = source.get(start..key.end as usize).unwrap_or_default();
            for (at, word) in words(text) {
                if word.starts_with("bg-surface-") {
                    self.report(start + at, Rule::Fill, word);
                }
            }
        }
    }
}

impl<'a> Visit<'a> for Scanner<'_> {
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        let (start, end) = inside(literal);
        self.check_text(start, end);
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        for (start, end) in quasis(template) {
            self.check_text(start, end);
        }
        walk::walk_template_literal(self, template);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if !self.pressable {
            return;
        }
        let spans = self.constants.get(identifier.name.as_str()).cloned();
        for (start, end) in spans.unwrap_or_default() {
            self.check_text(start, end);
        }
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        let pressable = is_view(element) && (focus_stop(element) || has(element, "onPress"));
        for item in &element.attributes {
            let JSXAttributeItem::Attribute(attribute) = item else {
                self.visit_jsx_attribute_item(item);
                continue;
            };
            let name = name_of(attribute);
            if name == "style"
                && let Some(style) = object(attribute)
            {
                self.check_style(style);
            }
            if name == "classList"
                && let Some(classes) = object(attribute)
            {
                self.check_states(classes);
            }
            if plain_text(attribute) && !sets_class(name) {
                continue;
            }
            self.pressable = pressable && matches!(name, "class" | "classList");
            self.visit_jsx_attribute(attribute);
            self.pressable = false;
        }
    }
}

fn inside(literal: &StringLiteral) -> (usize, usize) {
    let start = literal.span.start as usize + 1;
    let end = (literal.span.end as usize).saturating_sub(1).max(start);
    (start, end)
}

fn quasis(template: &TemplateLiteral) -> Vec<(usize, usize)> {
    template
        .quasis
        .iter()
        .map(|quasi| (quasi.span.start as usize, quasi.span.end as usize))
        .collect()
}

fn name_of<'n>(attribute: &'n JSXAttribute) -> &'n str {
    match &attribute.name {
        JSXAttributeName::Identifier(name) => name.name.as_str(),
        JSXAttributeName::NamespacedName(_) => "",
    }
}

fn has(element: &JSXOpeningElement, wanted: &str) -> bool {
    element.attributes.iter().any(|item| {
        matches!(item, JSXAttributeItem::Attribute(attribute) if name_of(attribute) == wanted)
    })
}

fn object<'o, 'a>(attribute: &'o JSXAttribute<'a>) -> Option<&'o ObjectExpression<'a>> {
    match &attribute.value {
        Some(JSXAttributeValue::ExpressionContainer(container)) => match &container.expression {
            JSXExpression::ObjectExpression(object) => Some(object),
            _ => None,
        },
        _ => None,
    }
}

fn properties<'o, 'a>(
    object: &'o ObjectExpression<'a>,
) -> impl Iterator<Item = (String, &'o Expression<'a>)> {
    object.properties.iter().filter_map(|property| {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        Some((
            property.key.static_name()?.as_str()?.to_owned(),
            &property.value,
        ))
    })
}

fn plain_text(attribute: &JSXAttribute) -> bool {
    match &attribute.value {
        Some(JSXAttributeValue::StringLiteral(_)) => true,
        Some(JSXAttributeValue::ExpressionContainer(container)) => matches!(
            container.expression,
            JSXExpression::StringLiteral(_) | JSXExpression::TemplateLiteral(_)
        ),
        _ => false,
    }
}

fn sets_class(name: &str) -> bool {
    name == "class" || name == "classList" || name.ends_with("Class")
}

fn broken(word: &str, pressable: bool) -> Option<Rule> {
    let class = utility(word);
    let variants = &word[..word.len() - class.len()];
    if raw_length(class) {
        return Some(Rule::RawSize);
    }
    if let Some(value) = class.strip_prefix("rounded-") {
        return (!matches!(value, "full" | "none")).then_some(Rule::Corner);
    }
    if class.starts_with("bg-") && variants.split(':').any(|state| STATES.contains(&state)) {
        return Some(Rule::Fill);
    }
    (pressable && control_height(class)).then_some(Rule::Height)
}

fn raw_length(class: &str) -> bool {
    class.split_once('[').is_some_and(|(name, rest)| {
        name.ends_with('-')
            && rest
                .strip_suffix("px]")
                .is_some_and(|value| value.parse::<f32>().is_ok())
    })
}

fn control_height(class: &str) -> bool {
    HEIGHTS
        .iter()
        .filter_map(|prefix| class.strip_prefix(prefix))
        .filter_map(|step| step.parse::<f32>().ok())
        .any(|step| (SMALLEST_CONTROL..=TALLEST_CONTROL).contains(&step))
}

fn scan(source: &str, kind: SourceType) -> Result<Vec<Finding>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        let message = parsed.diagnostics.errors().next().map_or_else(
            || "unrecoverable syntax error".to_owned(),
            |error| error.message.to_string(),
        );
        return Err(message);
    }
    let mut constants = Constants::default();
    constants.visit_program(&parsed.program);
    let mut scanner = Scanner {
        source,
        index: LineIndex::new(source),
        constants: constants.text,
        pressable: false,
        found: Vec::new(),
    };
    scanner.visit_program(&parsed.program);
    Ok(scanner.found)
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for path in files(&root.join(SOURCES), &[]) {
        let shown = relative(root, &path);
        if shown.starts_with(LIBRARY) || !(shown.ends_with(".ts") || shown.ends_with(".tsx")) {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let kind = SourceType::from_path(&path)
            .with_context(|| format!("unknown source type for {}", path.display()))?;
        match scan(&source, kind) {
            Ok(found) => problems.extend(found.into_iter().map(|finding| {
                format!(
                    "{shown}:{}:{}: `{}` breaks [{}]. {}.",
                    finding.line,
                    finding.col,
                    finding.text,
                    finding.rule.id(),
                    finding.rule.advice()
                )
            })),
            Err(message) => problems.push(format!("{shown}: parse error: {message}")),
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use oxc_span::SourceType;

    use super::{Rule, scan};

    fn rules(source: &str) -> Vec<Rule> {
        scan(source, SourceType::tsx())
            .expect("valid source")
            .into_iter()
            .map(|finding| finding.rule)
            .collect()
    }

    #[test]
    fn lengths_stay_on_the_scale() {
        assert_eq!(rules(r#"<View class="h-[30px]" />"#), [Rule::RawSize]);
        assert_eq!(
            rules("const row = `gap-[5px] ${corner.row} -ml-[7px]`;"),
            [Rule::RawSize, Rule::RawSize]
        );
        assert_eq!(
            rules(r#"<View classList={{ "hover:max-w-[320px]": wide() }} />"#),
            [Rule::RawSize]
        );
        assert_eq!(
            rules(r#"<View class="h-7 max-w-80 w-[200%] @[480px]:flex min-h-0.5" />"#),
            []
        );
    }

    #[test]
    fn corners_come_from_the_table() {
        assert_eq!(
            rules(r#"<View class="rounded-(--radius-row) bg-surface-2" />"#),
            [Rule::Corner]
        );
        assert_eq!(
            rules(r#"const half = "rounded-l-(--radius-row)";"#),
            [Rule::Corner]
        );
        assert_eq!(
            rules("<View class={`rounded-full size-2 ${corner.row}`} />"),
            []
        );
    }

    #[test]
    fn state_fills_come_from_the_library() {
        assert_eq!(
            rules(r#"<View class="group-hover:bg-surface-2 aria-expanded:bg-surface-3" />"#),
            [Rule::Fill, Rule::Fill]
        );
        assert_eq!(
            rules(r#"<View classList={{ "hover:bg-surface-2": !open() }} />"#),
            [Rule::Fill]
        );
        assert_eq!(
            rules("<View class={`bg-surface-2 hover:opacity-85 dark:bg-surface-1 ${rowHover}`} />"),
            []
        );
    }

    #[test]
    fn pressable_views_take_a_control_height() {
        assert_eq!(
            rules(r#"<View class="h-7 px-2" onPress={open} />"#),
            [Rule::Height]
        );
        assert_eq!(
            rules(r#"<View focusable class="size-6" tooltip="h-7" />"#),
            [Rule::Height]
        );
        assert_eq!(
            rules("<View class={`px-2 ${control[28].height}`} onPress={open} />"),
            []
        );
        assert_eq!(
            rules(r#"<View class="h-40" onPress={open}><View class="h-7" /></View>"#),
            []
        );
        assert_eq!(rules(r#"<View class="h-7 flex-row" />"#), []);
    }

    #[test]
    fn other_ways_to_write_a_size_are_seen() {
        assert_eq!(
            rules("<View style={{ height: 27, borderRadius: 9, top: 0, width: size() }} />"),
            [Rule::RawSize, Rule::Corner]
        );
        assert_eq!(
            rules(r#"<View focusable={false} class="h-7" onPress={open} />"#),
            [Rule::Height]
        );
        assert_eq!(
            rules(r#"const row = "h-7 px-2"; const a = <View class={row} onPress={open} />;"#),
            [Rule::Height]
        );
        assert_eq!(
            rules(r#"const row = "h-7 px-2"; const a = <View class={row} />;"#),
            []
        );
        assert_eq!(
            rules(r#"<View classList={{ "bg-surface-3": props.selected }} />"#),
            [Rule::Fill]
        );
        assert_eq!(
            rules(r#"<View classList={{ "bg-surface-3": failed(), [rowOn]: props.selected }} />"#),
            []
        );
    }

    #[test]
    fn text_that_is_no_class_is_left_alone() {
        assert_eq!(
            rules(r#"<View testID="rounded-panel" label={`rounded-${kind}`} />"#),
            []
        );
        assert_eq!(
            rules(r#"<Scroll contentClass="rounded-(--radius-row)" />"#),
            [Rule::Corner]
        );
    }
}
