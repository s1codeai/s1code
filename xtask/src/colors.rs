use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use fancy_regex::Regex;
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElementName, JSXExpression,
    JSXOpeningElement, ObjectProperty, StringLiteral, TemplateLiteral,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::SourceType;
use serde_json::Value;

use crate::source::{LineIndex, files, relative};

const THEME: &str = "app/theme.json";
const MARKDOWN: &str = "app/src/ui/Markdown.tsx";
const STYLES: &str = "app/src/ui/styles.ts";
const FOCUS_STATES: [&str; 3] = ["focus", "focus-visible", "focus-within"];
const FOCUS_UTILITIES: [&str; 3] = ["ring", "outline", "border"];
const FOCUS_STYLES: [&str; 4] = [
    "focusRing",
    "fieldFocus",
    "targetFocus",
    "contextTriggerFrame",
];
const COLOR_PREFIXES: [&str; 4] = ["text-", "tint-", "caret-", "placeholder-"];
const RADIUS_SIDES: [&str; 14] = [
    "t", "b", "l", "r", "s", "e", "tl", "tr", "bl", "br", "ss", "se", "es", "ee",
];

static HEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?<![\w&#])#(?:[0-9a-f]{8}|[0-9a-f]{6}|[0-9a-f]{3,4})(?![\w-])")
        .expect("hex color pattern")
});
static FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?<![\w-])(?:rgba?|hsla?|hwb|oklch|oklab|lab|lch)\(")
        .expect("color function pattern")
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    RawColor,
    FeatureTextColor,
    FeatureStyleColor,
    ProseOutsideMarkdown,
    KeycapOutsideKbd,
    UsagePaletteOutsideCharts,
    RadiusLiteral,
    FocusStyle,
    FocusStopUnstyled,
}

impl Rule {
    fn id(self) -> &'static str {
        match self {
            Self::KeycapOutsideKbd => "keycap-outside-kbd",
            Self::UsagePaletteOutsideCharts => "usage-palette-outside-charts",
            Self::RawColor => "color-literal",
            Self::FeatureTextColor => "feature-text-color",
            Self::FeatureStyleColor => "feature-style-color",
            Self::ProseOutsideMarkdown => "prose-class",
            Self::RadiusLiteral => "radius-token",
            Self::FocusStyle => "focus-style",
            Self::FocusStopUnstyled => "focus-stop-style",
        }
    }

    fn advice(self) -> &'static str {
        match self {
            Self::KeycapOutsideKbd => {
                "Render shortcuts with Kbd so punctuation and modifier glyphs share the correct optical center"
            }
            Self::UsagePaletteOutsideCharts => {
                "Use the usage chart palette through the chart and legend components in app/src/ui/UsageCharts.tsx"
            }
            Self::RawColor => {
                "Colors exist only as tokens in app/theme.json: add a token there for both light and dark and use it by name inside app/src/ui"
            }
            Self::FeatureTextColor => {
                "Feature code may not choose text or icon color. Pass a `tone` or role prop to a component in app/src/ui (Txt, Icon, Markdown), or add such a prop there"
            }
            Self::FeatureStyleColor => {
                "Feature code may not set text color through style. Pass a `tone` or role prop to a component in app/src/ui, or add such a prop there"
            }
            Self::ProseOutsideMarkdown => {
                "The `prose` color is reserved for agent answer prose rendered by app/src/ui/Markdown.tsx. Use a Txt tone for any other text"
            }
            Self::RadiusLiteral => {
                "Corner radius comes only from the `radius-*` tokens in app/theme.json: write `rounded-(--radius-<token>)`, `rounded-full` or `rounded-none` (sides allowed), and pick the token by the rules in docs/FRONTEND.md §7"
            }
            Self::FocusStyle => {
                "Focus indicators come only from app/src/ui/styles.ts: use `focusRing` for controls, `fieldFocus` for text field frames and `targetFocus` for a row the app focuses on request (docs/FRONTEND.md §7)"
            }
            Self::FocusStopUnstyled => {
                "A View that takes presses or sets `focusable` is a Tab stop: add `focusRing` (or `fieldFocus`) to its classes, or set `focusable={false}` when the keyboard reaches the action elsewhere"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Scope {
    pub feature: bool,
    pub markdown: bool,
    pub kbd: bool,
    pub usage_charts: bool,
    pub styles: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub col: usize,
    pub rule: Rule,
    pub text: String,
}

pub fn scan(
    source: &str,
    kind: SourceType,
    scope: Scope,
    tokens: &BTreeSet<String>,
) -> Result<Vec<Finding>, String> {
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
        scope,
        tokens,
        found: Vec::new(),
    };
    scanner.visit_program(&parsed.program);
    scanner
        .found
        .sort_by_key(|finding| (finding.line, finding.col));
    Ok(scanner.found)
}

struct Scanner<'s> {
    source: &'s str,
    index: LineIndex<'s>,
    scope: Scope,
    tokens: &'s BTreeSet<String>,
    found: Vec<Finding>,
}

impl Scanner<'_> {
    fn push(&mut self, offset: usize, rule: Rule, text: &str) {
        let (line, col) = self.index.position(offset);
        self.found.push(Finding {
            line,
            col,
            rule,
            text: text.to_owned(),
        });
    }

    fn check_text(&mut self, start: usize, end: usize) {
        let Some(text) = self.source.get(start..end) else {
            return;
        };
        for pattern in [&*HEX, &*FUNCTION] {
            let hits: Vec<(usize, String)> = pattern
                .find_iter(text)
                .filter_map(Result::ok)
                .map(|hit| (hit.start(), hit.as_str().to_owned()))
                .collect();
            for (at, matched) in hits {
                self.push(start + at, Rule::RawColor, &matched);
            }
        }
        for (at, word) in words(text) {
            let at = start + at;
            let class = utility(word);
            if !self.scope.styles && focus_indicator(word) {
                self.push(at, Rule::FocusStyle, word);
                continue;
            }
            if class == "rounded" || class.starts_with("rounded-") {
                if !radius_allowed(class, self.tokens) {
                    self.push(at, Rule::RadiusLiteral, word);
                }
                continue;
            }
            let name = if self.tokens.contains(word) {
                word
            } else {
                color_of(word).map_or(word, |color| color.name)
            };
            if !self.scope.usage_charts
                && (name.starts_with("usage-agent-") || name.starts_with("usage-heat-"))
                && self.tokens.contains(name)
            {
                self.push(at, Rule::UsagePaletteOutsideCharts, word);
            }
            let Some(color) = color_of(word) else {
                continue;
            };
            if color.name == "kbd" && !self.scope.kbd {
                self.push(at, Rule::KeycapOutsideKbd, word);
            } else if color.name == "prose" && !self.scope.markdown {
                self.push(at, Rule::ProseOutsideMarkdown, word);
            } else if self.scope.feature && color.sets_text && self.tokens.contains(color.name) {
                self.push(at, Rule::FeatureTextColor, word);
            }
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
        if is_view(element) && focus_stop(element) {
            let start = element.span.start as usize;
            let styled = self
                .source
                .get(start..element.span.end as usize)
                .is_some_and(|text| FOCUS_STYLES.iter().any(|name| text.contains(name)));
            if !styled {
                self.push(start, Rule::FocusStopUnstyled, "<View");
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if self.scope.feature && property.key.is_specific_static_name("color") {
            self.push(
                property.span.start as usize,
                Rule::FeatureStyleColor,
                "color:",
            );
        }
        walk::walk_object_property(self, property);
    }
}

struct ColorClass<'w> {
    name: &'w str,
    sets_text: bool,
}

pub(crate) fn words(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut begin = None;
    for (index, ch) in text.char_indices() {
        let separator = ch.is_whitespace() || matches!(ch, '"' | '\'' | '`');
        match (separator, begin) {
            (true, Some(from)) => {
                found.push((from, &text[from..index]));
                begin = None;
            }
            (false, None) => begin = Some(index),
            _ => {}
        }
    }
    if let Some(from) = begin {
        found.push((from, &text[from..]));
    }
    found
}

pub(crate) fn utility(word: &str) -> &str {
    let mut depth = 0i32;
    let mut cut = 0;
    for (index, ch) in word.char_indices() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            ':' if depth == 0 => cut = index + 1,
            _ => {}
        }
    }
    word[cut..].trim_start_matches('!')
}

fn focus_indicator(word: &str) -> bool {
    let class = utility(word);
    let variants = &word[..word.len() - class.len()];
    variants
        .split(':')
        .any(|variant| FOCUS_STATES.contains(&variant))
        && FOCUS_UTILITIES
            .iter()
            .any(|name| class == *name || class.starts_with(&format!("{name}-")))
}

pub(crate) fn is_view(element: &JSXOpeningElement) -> bool {
    matches!(&element.name, JSXElementName::IdentifierReference(name) if name.name == "View")
}

pub(crate) fn focus_stop(element: &JSXOpeningElement) -> bool {
    let mut presses = false;
    let mut focusable = None;
    for item in &element.attributes {
        let JSXAttributeItem::Attribute(attribute) = item else {
            continue;
        };
        let JSXAttributeName::Identifier(name) = &attribute.name else {
            continue;
        };
        if name.name == "onPress" {
            presses = true;
        } else if name.name == "focusable" {
            focusable = Some(!matches!(
                &attribute.value,
                Some(JSXAttributeValue::ExpressionContainer(container))
                    if matches!(&container.expression, JSXExpression::BooleanLiteral(value) if !value.value)
            ));
        }
    }
    focusable.unwrap_or(presses)
}

fn radius_allowed(class: &str, tokens: &BTreeSet<String>) -> bool {
    let Some(value) = class.strip_prefix("rounded-") else {
        return false;
    };
    let value = match value.split_once('-') {
        Some((side, rest)) if RADIUS_SIDES.contains(&side) => rest,
        _ => value,
    };
    if value == "full" || value == "none" {
        return true;
    }
    value
        .strip_prefix("(--")
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|name| name.starts_with("radius-") && tokens.contains(name))
}

fn color_of(word: &str) -> Option<ColorClass<'_>> {
    let utility = utility(word);
    let (prefix, rest) = utility.split_once('-')?;
    let name = rest.split('/').next().unwrap_or(rest);
    if name.is_empty() || name.starts_with('[') || name.starts_with('(') {
        return None;
    }
    let sets_text = COLOR_PREFIXES.contains(&format!("{prefix}-").as_str());
    Some(ColorClass { name, sets_text })
}

pub fn theme_keys(text: &str) -> Result<(BTreeSet<String>, Vec<String>)> {
    let theme: Value = serde_json::from_str(text).context("parsing app/theme.json")?;
    let keys = |mode: &str| -> BTreeSet<String> {
        theme
            .pointer(&format!("/cssVars/{mode}"))
            .and_then(Value::as_object)
            .map(|vars| vars.keys().cloned().collect())
            .unwrap_or_default()
    };
    let light = keys("light");
    let dark = keys("dark");
    let index = LineIndex::new(text);
    let line_of = |key: &str| {
        text.find(&format!("\"{key}\""))
            .map_or(1, |offset| index.position(offset).0)
    };
    let mut problems = Vec::new();
    for (key, has, lacks) in light
        .difference(&dark)
        .map(|key| (key, "light", "dark"))
        .chain(dark.difference(&light).map(|key| (key, "dark", "light")))
    {
        problems.push(format!(
            "{THEME}:{}: token `{key}` is defined in {has} but not in {lacks} [theme-keys]. Define every color token in both themes so the two key sets match.",
            line_of(key)
        ));
    }
    Ok((light.union(&dark).cloned().collect(), problems))
}

pub fn theme_vars(text: &str) -> Result<BTreeSet<String>> {
    let theme: Value = serde_json::from_str(text).context("parsing app/theme.json")?;
    Ok(theme
        .pointer("/cssVars/theme")
        .and_then(Value::as_object)
        .map(|vars| vars.keys().cloned().collect())
        .unwrap_or_default())
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let theme = fs::read_to_string(root.join(THEME)).with_context(|| format!("reading {THEME}"))?;
    let (mut tokens, mut problems) = theme_keys(&theme)?;
    tokens.extend(theme_vars(&theme)?);
    let src = root.join("app/src");
    for path in files(&src, &[]) {
        let shown = relative(root, &path);
        if !(shown.ends_with(".ts") || shown.ends_with(".tsx")) {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let kind = SourceType::from_path(&path)
            .with_context(|| format!("unknown source type for {}", path.display()))?;
        let scope = Scope {
            feature: shown.starts_with("app/src/features/"),
            markdown: shown == MARKDOWN,
            kbd: shown == "app/src/ui/Kbd.tsx",
            usage_charts: shown == "app/src/ui/UsageCharts.tsx",
            styles: shown == STYLES,
        };
        match scan(&source, kind, scope, &tokens) {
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
    use std::collections::BTreeSet;

    use oxc_span::SourceType;

    use super::{Rule, Scope, scan, theme_keys, theme_vars};

    const FEATURE: Scope = Scope {
        feature: true,
        markdown: false,
        kbd: false,
        usage_charts: false,
        styles: false,
    };
    const UI: Scope = Scope {
        feature: false,
        markdown: false,
        kbd: false,
        usage_charts: false,
        styles: false,
    };
    const MARKDOWN: Scope = Scope {
        feature: false,
        markdown: true,
        kbd: false,
        usage_charts: false,
        styles: false,
    };

    fn tokens() -> BTreeSet<String> {
        [
            "fg-1",
            "fg-3",
            "prose",
            "warning",
            "surface-2",
            "ink",
            "usage-agent-claude",
            "usage-heat-1",
            "radius-row",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn rules(source: &str, scope: Scope) -> Vec<(Rule, String)> {
        scan(source, SourceType::tsx(), scope, &tokens())
            .unwrap()
            .into_iter()
            .map(|finding| (finding.rule, finding.text))
            .collect()
    }

    #[test]
    fn keycaps_use_the_component_with_optical_alignment() {
        let source = r#"<View class="bg-kbd" />"#;
        assert_eq!(
            rules(source, UI),
            [(Rule::KeycapOutsideKbd, "bg-kbd".into())]
        );
        assert!(rules(source, Scope { kbd: true, ..UI }).is_empty());
    }

    #[test]
    fn raw_colors_are_rejected_everywhere() {
        for source in [
            r##"const a = "#fafafa";"##,
            r##"const a = { claude: "#d97757" };"##,
            r##"const a = `#abc`;"##,
            r#"const a = "rgb(28 28 30)";"#,
            r#"const a = `rgba(${r}, 0, 0, 0.5)`;"#,
            r#"const a = "hsl(0 0% 0%)";"#,
            r#"const a = "oklch(0.7 0.1 30)";"#,
            r##"<View class="bg-[#ff0000]" />;"##,
        ] {
            let found = rules(source, UI);
            assert_eq!(found.len(), 1, "{source}: {found:?}");
            assert_eq!(found[0].0, Rule::RawColor, "{source}");
        }
    }

    #[test]
    fn non_colors_are_not_raw_colors() {
        for source in [
            r##"const a = "issue #12";"##,
            r##"const a = "#heading";"##,
            r#"const re = /^(#+|>)\s+/;"#,
            r#"const a = "text-[13px] leading-[18px]";"#,
            r#"const rgb = 3; f(rgb);"#,
            r##"const a = "&#123;";"##,
        ] {
            assert_eq!(rules(source, FEATURE), vec![], "{source}");
        }
    }

    #[test]
    fn feature_text_color_classes_are_rejected() {
        for (source, class) in [
            (r#"<Text class="text-[13px] text-fg-1" />;"#, "text-fg-1"),
            (
                r#"<View classList={{ "text-warning": on }} />;"#,
                "text-warning",
            ),
            (
                r#"<View class="group-hover:text-fg-3" />;"#,
                "group-hover:text-fg-3",
            ),
            (r#"<Icon class="tint-fg-3" />;"#, "tint-fg-3"),
            (
                r#"<Input class="caret-ink placeholder:text-fg-3" />;"#,
                "caret-ink",
            ),
            (r#"<View class="text-fg-1/50" />;"#, "text-fg-1/50"),
            (r#"<View class="!text-fg-1" />;"#, "!text-fg-1"),
            (
                r#"const c = `px-2 ${x ? "a" : "b"} text-fg-3`;"#,
                "text-fg-3",
            ),
        ] {
            let found = rules(source, FEATURE);
            assert_eq!(
                found.first(),
                Some(&(Rule::FeatureTextColor, class.to_owned())),
                "{source}: {found:?}"
            );
        }
        assert_eq!(
            rules(
                r#"<Input class="caret-ink placeholder:text-fg-3" />;"#,
                FEATURE
            )
            .len(),
            2
        );
    }

    #[test]
    fn feature_layout_and_surfaces_are_allowed() {
        for source in [
            r#"<Text class="text-[13px] leading-[18px] text-center text-clip" />;"#,
            r#"<View class="bg-fg-1 hover:bg-surface-2 border-line-1" />;"#,
            r#"<Text class="text-(--size)" />;"#,
            r#"<Txt tone="3" />;"#,
        ] {
            assert_eq!(rules(source, FEATURE), vec![], "{source}");
        }
    }

    #[test]
    fn ui_may_set_text_color() {
        assert_eq!(
            rules(r#"<Text class="text-fg-1 tint-fg-3" />;"#, UI),
            vec![]
        );
    }

    #[test]
    fn style_color_is_rejected_in_features_only() {
        let source = r#"<Text style={{ color: tone() }} />;"#;
        assert_eq!(
            rules(source, FEATURE),
            vec![(Rule::FeatureStyleColor, "color:".to_owned())]
        );
        assert_eq!(rules(source, UI), vec![]);
        assert_eq!(rules(r#"const s = { "color": x };"#, FEATURE).len(), 1);
        assert_eq!(
            rules(r#"const s = { backgroundColor: x };"#, FEATURE),
            vec![]
        );
    }

    #[test]
    fn prose_belongs_to_markdown() {
        let source = r#"<Text class="text-prose" />;"#;
        assert_eq!(
            rules(source, UI),
            vec![(Rule::ProseOutsideMarkdown, "text-prose".to_owned())]
        );
        assert_eq!(
            rules(source, FEATURE),
            vec![(Rule::ProseOutsideMarkdown, "text-prose".to_owned())]
        );
        assert_eq!(rules(source, MARKDOWN), vec![]);
        assert_eq!(rules(r#"<View class="md:bg-prose/80" />;"#, UI).len(), 1);
    }

    #[test]
    fn focus_indicators_come_from_styles() {
        for (source, class) in [
            (
                r#"<View class="focus-visible:ring-2" />;"#,
                "focus-visible:ring-2",
            ),
            (
                r#"<View class="focus:border-fg-4" />;"#,
                "focus:border-fg-4",
            ),
            (
                r#"<View class="focus-within:ring-inset" />;"#,
                "focus-within:ring-inset",
            ),
            (
                r#"<View class="hover:focus-visible:outline-2" />;"#,
                "hover:focus-visible:outline-2",
            ),
        ] {
            assert_eq!(
                rules(source, UI),
                vec![(Rule::FocusStyle, class.to_owned())],
                "{source}"
            );
            assert_eq!(
                rules(source, Scope { styles: true, ..UI }),
                vec![],
                "{source}"
            );
        }
        for source in [
            r#"<View class="focus:bg-surface-2 focus-within:opacity-100" />;"#,
            r#"<View class="group-focus-visible:bg-focus group-focus-within:opacity-0" />;"#,
            r#"<View class="ring-2 border-line-2" />;"#,
        ] {
            assert_eq!(rules(source, UI), vec![], "{source}");
        }
    }

    #[test]
    fn focus_stops_show_their_focus() {
        for source in [
            r#"<View onPress={go} class="px-2" />;"#,
            r#"<View focusable class="px-2" />;"#,
            r#"<View focusable={open()} />;"#,
        ] {
            assert_eq!(
                rules(source, FEATURE),
                vec![(Rule::FocusStopUnstyled, "<View".to_owned())],
                "{source}"
            );
        }
        for source in [
            r#"<View onPress={go} class={`px-2 ${focusRing}`} />;"#,
            r#"<View focusable class={contextTriggerFrame(true)} />;"#,
            r#"<View onPress={go} focusable={false} />;"#,
            r#"<View focusable={false} />;"#,
            r#"<View class="px-2" />;"#,
            r#"<Pressable onPress={go} />;"#,
        ] {
            assert_eq!(rules(source, FEATURE), vec![], "{source}");
        }
    }

    #[test]
    fn findings_point_at_the_class() {
        let found = scan(
            "const a = 1;\n<Text class=\"px-1 text-fg-1\" />;",
            SourceType::tsx(),
            FEATURE,
            &tokens(),
        )
        .unwrap();
        assert_eq!((found[0].line, found[0].col), (2, 19));
    }

    #[test]
    fn usage_palette_is_scoped_to_chart_primitives() {
        let source = r#"<View class="fill-usage-agent-claude/32" style={{ backgroundColor: token("usage-heat-1") }} />"#;
        assert_eq!(rules(source, UI).len(), 2);
        assert!(
            rules(
                source,
                Scope {
                    usage_charts: true,
                    ..UI
                }
            )
            .is_empty()
        );
    }

    #[test]
    fn radius_comes_only_from_tokens() {
        for (source, class) in [
            (r#"<View class="rounded-[7px] px-2" />;"#, "rounded-[7px]"),
            (r#"<View class="rounded-lg" />;"#, "rounded-lg"),
            (r#"<View class="rounded" />;"#, "rounded"),
            (r#"<View class="rounded-l-[7px]" />;"#, "rounded-l-[7px]"),
            (r#"<View class="hover:rounded-md" />;"#, "hover:rounded-md"),
            (
                r#"<View class="rounded-(--radius-menu)" />;"#,
                "rounded-(--radius-menu)",
            ),
            (
                r#"<View classList={{ "rounded-xl": open }} />;"#,
                "rounded-xl",
            ),
        ] {
            assert_eq!(
                rules(source, FEATURE),
                vec![(Rule::RadiusLiteral, class.to_owned())],
                "{source}"
            );
        }
        for source in [
            r#"<View class="rounded-full rounded-none rounded-(--radius-row)" />;"#,
            r#"<View class="rounded-l-(--radius-row) rounded-t-full focus:rounded-(--radius-row)" />;"#,
            r#"const rounded = 3; f(rounded);"#,
        ] {
            assert_eq!(rules(source, UI), vec![], "{source}");
        }
    }

    #[test]
    fn theme_vars_are_the_theme_section() {
        let vars = theme_vars(r#"{"cssVars":{"theme":{"radius-row":"8px"},"light":{"ink":"x"}}}"#)
            .unwrap();
        assert!(vars.contains("radius-row") && !vars.contains("ink"));
    }

    #[test]
    fn theme_key_sets_must_match() {
        let (tokens, problems) = theme_keys(
            r#"{"cssVars":{"light":{"ink":"x","prose":"y"},"dark":{"ink":"x","fg-9":"z"}}}"#,
        )
        .unwrap();
        assert!(tokens.contains("prose") && tokens.contains("fg-9"));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems[0].contains("`prose` is defined in light but not in dark"),
            "{problems:?}"
        );
        assert!(
            problems[1].contains("`fg-9` is defined in dark but not in light"),
            "{problems:?}"
        );
        let (_, same) =
            theme_keys(r#"{"cssVars":{"light":{"ink":"x"},"dark":{"ink":"y"}}}"#).unwrap();
        assert!(same.is_empty());
    }
}
