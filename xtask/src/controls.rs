use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    JSXAttribute, JSXAttributeItem, JSXAttributeName, JSXOpeningElement, StringLiteral,
    TemplateLiteral,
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

struct Scanner<'s> {
    source: &'s str,
    index: LineIndex<'s>,
    pressable: bool,
    found: Vec<Finding>,
}

impl Scanner<'_> {
    fn check_text(&mut self, start: usize, end: usize) {
        let Some(text) = self.source.get(start..end) else {
            return;
        };
        for (at, word) in words(text) {
            let Some(rule) = broken(word, self.pressable) else {
                continue;
            };
            let (line, col) = self.index.position(start + at);
            self.found.push(Finding {
                line,
                col,
                rule,
                text: word.to_owned(),
            });
        }
    }
}

impl<'a> Visit<'a> for Scanner<'_> {
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        let start = literal.span.start as usize + 1;
        let end = (literal.span.end as usize).saturating_sub(1).max(start);
        self.check_text(start, end);
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        for quasi in &template.quasis {
            self.check_text(quasi.span.start as usize, quasi.span.end as usize);
        }
        walk::walk_template_literal(self, template);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        let pressable = is_view(element) && focus_stop(element);
        for item in &element.attributes {
            if let JSXAttributeItem::Attribute(attribute) = item {
                self.pressable = pressable && sets_class(attribute);
                self.visit_jsx_attribute(attribute);
                self.pressable = false;
            } else {
                self.visit_jsx_attribute_item(item);
            }
        }
    }
}

fn sets_class(attribute: &JSXAttribute) -> bool {
    matches!(&attribute.name, JSXAttributeName::Identifier(name) if matches!(name.name.as_str(), "class" | "classList"))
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
    let mut scanner = Scanner {
        source,
        index: LineIndex::new(source),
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
}
