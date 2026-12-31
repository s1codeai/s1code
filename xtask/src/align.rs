use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use fancy_regex::Regex;
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement,
    ObjectPropertyKind, StringLiteral, TemplateLiteral,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::source::{LineIndex, files, relative};

const TEXT_HOMES: [&str; 3] = [
    "app/src/ui/Txt.tsx",
    "app/src/ui/Mention.tsx",
    "app/src/ui/Sentence.tsx",
];
const NUDGE_HOMES: [&str; 1] = ["app/src/ui/Kbd.tsx"];
const MARKS: [&str; 8] = [
    "Icon",
    "Glyph",
    "Spinner",
    "FileIcon",
    "AgentLogo",
    "Chevron",
    "StatusGlyph",
    "MeterGlyph",
];

static NUDGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^-?(?:translate-y|mt|mb|pt|pb|top|bottom)-(?:px|0\.5|\[[0-9.]+px\])$")
        .expect("vertical nudge pattern")
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    RawText,
    Nudge,
    LooseMark,
    PlatformScrollbar,
    StaticUtility,
}

impl Rule {
    fn id(self) -> &'static str {
        match self {
            Self::RawText => "raw-text",
            Self::Nudge => "vertical-nudge",
            Self::LooseMark => "loose-mark",
            Self::PlatformScrollbar => "platform-scrollbar",
            Self::StaticUtility => "static-utility",
        }
    }

    fn advice(self) -> &'static str {
        match self {
            Self::RawText => {
                "Render text with Txt: it puts the baseline at one height per size in every language, and `Text` does not"
            }
            Self::Nudge => {
                "Do not move one label or icon by hand: the offset only suits one language and font. Center the row with `items-center`, or wrap the icon in LineMark beside text that wraps"
            }
            Self::LooseMark => {
                "A row with an icon must say how the two line up: add `items-center`, or wrap the icon in LineMark with the size of the first line when the text can wrap"
            }
            Self::PlatformScrollbar => {
                "Give each Scroll and each List with its own viewport a bar: `scrollbar={scrollbarTheme}` or `pinnedScrollbar` from app/src/ui/scrollbar.ts, or `false`. The platform indicator is too strong. `Scrollbar.setTheme` only covers the editors inside NSH, which take no `scrollbar`, and a List or a Scroll must not lean on it"
            }
            Self::StaticUtility => {
                "Move this constant style to the indicated NSH class. Keep computed values in style"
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
struct Classes {
    words: Vec<String>,
}

impl Classes {
    fn add(&mut self, text: &str) {
        self.words
            .extend(text.split_whitespace().map(str::to_owned));
    }

    fn has(&self, name: &str) -> bool {
        self.words.iter().any(|word| word == name)
    }
}

impl<'a> Visit<'a> for Classes {
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        self.add(literal.value.as_str().unwrap_or_default());
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        for quasi in &template.quasis {
            self.add(quasi.value.raw.as_str());
        }
        walk::walk_template_literal(self, template);
    }
}

fn classes(element: &JSXElement<'_>) -> Classes {
    let mut found = Classes::default();
    for item in &element.opening_element.attributes {
        if let JSXAttributeItem::Attribute(attribute) = item
            && matches!(&attribute.name, JSXAttributeName::Identifier(name) if matches!(name.name.as_str(), "class" | "classList"))
        {
            found.visit_jsx_attribute(attribute);
        }
    }
    found
}

fn name_of(element: &JSXElement<'_>) -> String {
    element.opening_element.name.to_string()
}

fn names_scrollbar(element: &JSXElement<'_>, list: bool) -> bool {
    element.opening_element.attributes.iter().any(|item| match item {
        JSXAttributeItem::Attribute(attribute) => {
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                return false;
            };
            name.name == "scrollbar" && attribute.value.is_some()
                || list && name.name == "viewport" && matches!(
                    &attribute.value,
                    Some(JSXAttributeValue::StringLiteral(value)) if value.value.as_str() == Some("parent")
                )
        }
        JSXAttributeItem::SpreadAttribute(_) => true,
    })
}

fn is_multiline(element: &JSXElement<'_>) -> bool {
    element.opening_element.attributes.iter().any(|item| {
        matches!(item, JSXAttributeItem::Attribute(attribute)
            if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "multiline"))
    })
}

fn is_mark(element: &JSXElement<'_>) -> bool {
    MARKS.contains(&name_of(element).as_str())
}

fn holds_mark(element: &JSXElement<'_>) -> bool {
    element.children.iter().any(|child| match child {
        JSXChild::Element(inner) => is_mark(inner) || (name_of(inner) == "If" && holds_mark(inner)),
        JSXChild::Text(_)
        | JSXChild::Fragment(_)
        | JSXChild::ExpressionContainer(_)
        | JSXChild::Spread(_) => false,
    })
}

fn only_child<'e, 'a>(element: &'e JSXElement<'a>) -> Option<&'e JSXElement<'a>> {
    let mut children = element
        .children
        .iter()
        .filter(|child| !matches!(child, JSXChild::Text(text) if text.value.trim().is_empty()));
    match (children.next(), children.next()) {
        (Some(JSXChild::Element(inner)), None) => Some(inner),
        _ => None,
    }
}

struct Scanner<'s> {
    index: LineIndex<'s>,
    path: &'s str,
    found: Vec<Finding>,
}

impl Scanner<'_> {
    fn static_utilities(&mut self, element: &JSXElement<'_>) {
        for attribute in &element.opening_element.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                continue;
            };
            if !attribute.is_identifier("style") {
                continue;
            }
            let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
                continue;
            };
            let Some(Expression::ObjectExpression(style)) = container
                .expression
                .as_expression()
                .map(Expression::get_inner_expression)
            else {
                continue;
            };
            for property in &style.properties {
                let ObjectPropertyKind::ObjectProperty(property) = property else {
                    continue;
                };
                let value = property.value.get_inner_expression();
                let literal = if let Expression::StringLiteral(string) = value {
                    string.value.as_str()
                } else if let Expression::TemplateLiteral(template) = value {
                    template.single_quasi().and_then(|value| value.as_str())
                } else {
                    None
                };
                let Some(value) = literal else { continue };
                if property.key.is_specific_static_name("pointerEvents")
                    && matches!(value, "auto" | "none" | "box-none")
                {
                    self.push(
                        element,
                        Rule::StaticUtility,
                        &format!("pointer-events-{value}"),
                    );
                }
                if property.key.is_specific_static_name("objectFit")
                    && matches!(value, "contain" | "cover" | "fill" | "none" | "scale-down")
                {
                    self.push(element, Rule::StaticUtility, &format!("object-{value}"));
                }
            }
        }
    }

    fn push(&mut self, element: &JSXElement<'_>, rule: Rule, text: &str) {
        let (line, col) = self
            .index
            .position(element.opening_element.span.start as usize);
        self.found.push(Finding {
            line,
            col,
            rule,
            text: text.to_owned(),
        });
    }
}

impl<'a> Visit<'a> for Scanner<'_> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.static_utilities(element);
        if name_of(element) == "Text" && !TEXT_HOMES.contains(&self.path) {
            self.push(element, Rule::RawText, "<Text>");
        }
        let classes = classes(element);
        if !NUDGE_HOMES.contains(&self.path)
            && only_child(element).is_some_and(|child| is_mark(child) || name_of(child) == "Txt")
            && let Some(word) = classes
                .words
                .iter()
                .find(|word| NUDGE.is_match(word).unwrap_or(false))
        {
            self.push(element, Rule::Nudge, word);
        }
        if classes.has("flex-row") && !classes.has("items-center") && holds_mark(element) {
            self.push(element, Rule::LooseMark, "flex-row");
        }
        let name = name_of(element);
        let scrolls = matches!(name.as_str(), "Scroll" | "List")
            || name == "BaseInput" && is_multiline(element);
        if scrolls && !names_scrollbar(element, name == "List") {
            self.push(element, Rule::PlatformScrollbar, &format!("<{name}>"));
        }
        walk::walk_jsx_element(self, element);
    }
}

fn scan(source: &str, kind: SourceType, path: &str) -> Result<Vec<Finding>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        return Err("syntax error".to_owned());
    }
    let mut scanner = Scanner {
        index: LineIndex::new(source),
        path,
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
        match scan(&source, SourceType::tsx(), &shown) {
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

    fn rules(source: &str, path: &str) -> Vec<(Rule, String)> {
        scan(source, SourceType::tsx(), path)
            .unwrap()
            .into_iter()
            .map(|finding| (finding.rule, finding.text))
            .collect()
    }

    fn feature(source: &str) -> Vec<(Rule, String)> {
        rules(source, "app/src/features/a/Row.tsx")
    }

    #[test]
    fn static_image_fit_and_pointer_events_use_classes() {
        for (source, class) in [
            (
                r#"<Image style={{ ...size, objectFit: "contain" }} />"#,
                "object-contain",
            ),
            (
                r#"<Image style={{ "objectFit": 'cover' }} />"#,
                "object-cover",
            ),
            (
                r#"<View style={{ left: x, pointerEvents: 'none' }} />"#,
                "pointer-events-none",
            ),
            (
                r#"<View style={{ pointerEvents: `auto` }} />"#,
                "pointer-events-auto",
            ),
            (
                r#"<View style={{ pointerEvents: "box-none" }} />"#,
                "pointer-events-box-none",
            ),
            (
                r#"<Image style={({ objectFit: "fill" } as const)} />"#,
                "object-fill",
            ),
            (
                r#"<Image style={{ objectFit: ("scale-down" as const) }} />"#,
                "object-scale-down",
            ),
        ] {
            let found = feature(source);
            assert_eq!(found.len(), 1, "{source}");
            assert_eq!(found[0].1, class);
        }
        for source in [
            r#"<Image class="object-contain" style={{ width: size(), objectFit: props.fit }} />"#,
            r#"<View style={{ pointerEvents: hidden() ? "none" : "box-none" }} />"#,
            r#"<View style={{ pointerEvents: active() ? "auto" : "none" }} />"#,
            r#"<View data={{ pointerEvents: "auto" }} />"#,
            r#"<View style={{ [pointerEvents]: "none" }} />"#,
            r#"<View style={active() ? pending : resolved} />"#,
        ] {
            assert!(feature(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn scroll_views_name_the_app_bar_instead_of_the_platform_indicator() {
        for source in [
            "<Scroll class=\"flex-1\">{rows()}</Scroll>",
            "<List each={rows()} scrollbar>{(row) => <Row row={row} />}</List>",
            r#"<List viewport="own" each={rows()} />"#,
            r#"<List viewport={outer() ? "parent" : "own"} each={rows()} />"#,
            "<BaseInput multiline value={text()} />",
            "<BaseInput multiline={props.multiline} value={text()} />",
        ] {
            assert_eq!(feature(source).len(), 1, "{source}");
            assert_eq!(feature(source)[0].0, Rule::PlatformScrollbar);
        }
        for source in [
            "<Scroll scrollbar={scrollbarTheme}>{rows()}</Scroll>",
            "<List each={rows()} scrollbar={shown() ? scrollbarTheme : false}>{(row) => <Row row={row} />}</List>",
            r#"<List viewport="parent" each={rows()} />"#,
            "<Scroll {...props}>{rows()}</Scroll>",
            "<BaseInput multiline={props.multiline} scrollbar={scrollbarTheme} value={text()} />",
            "<BaseInput value={text()} />",
            "<TextField multiline value={text()} />",
        ] {
            assert!(feature(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn text_is_drawn_by_the_component_that_places_its_baseline() {
        let source = "<View><Text>{label()}</Text></View>";
        assert_eq!(feature(source), [(Rule::RawText, "<Text>".into())]);
        assert!(rules(source, "app/src/ui/Mention.tsx").is_empty());
        assert!(feature("<View><Txt>{label()}</Txt></View>").is_empty());
    }

    #[test]
    fn one_label_or_icon_is_not_moved_by_hand() {
        for (source, word) in [
            (
                r#"<View class="shrink-0 pt-px"><Icon name="pin" /></View>"#,
                "pt-px",
            ),
            (
                r#"<View classList={{ "-translate-y-px": low() }}><Txt>{label()}</Txt></View>"#,
                "-translate-y-px",
            ),
            (
                r#"<View class={`mt-[1.5px] ${look()}`}><Glyph kind="dot" /></View>"#,
                "mt-[1.5px]",
            ),
        ] {
            assert_eq!(feature(source), [(Rule::Nudge, word.into())]);
        }
        assert!(feature(r#"<View class="pt-0.5"><Txt>{a}</Txt><Txt>{b}</Txt></View>"#).is_empty());
        assert!(feature(r#"<View class="pt-2"><Txt>{a}</Txt></View>"#).is_empty());
        assert!(feature(r#"<View class="-mt-px">{props.children}</View>"#).is_empty());
    }

    #[test]
    fn a_row_with_an_icon_says_how_they_line_up() {
        for source in [
            r#"<View class="flex-row items-start gap-2"><Icon name="pin" /><Txt>{a}</Txt></View>"#,
            r#"<View class="flex-row gap-2"><If when={a}><Spinner /></If><Txt>{a}</Txt></View>"#,
        ] {
            assert_eq!(feature(source), [(Rule::LooseMark, "flex-row".into())]);
        }
        for source in [
            r#"<View class="flex-row items-center"><Icon name="pin" /><Txt>{a}</Txt></View>"#,
            r#"<View class="flex-row" classList={{ "items-center": one() }}><Icon name="pin" /></View>"#,
            r#"<View class="flex-row items-start"><LineMark><Icon name="pin" /></LineMark><Txt>{a}</Txt></View>"#,
        ] {
            assert!(feature(source).is_empty());
        }
    }
}
