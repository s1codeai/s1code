use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use resvg::tiny_skia::{Path, PathSegment, Pixmap, Point, Transform};
use resvg::usvg::{Group, Node, Options, Tree};

pub const BOUNDS_SCALE: u32 = 64;
const COVER_SCALE: u32 = 8;
pub const BOUNDS_TOLERANCE: f32 = 0.02;
pub const STROKE: f32 = 1.25;
const CENTER_TOLERANCE: f32 = 0.25;
const PHASE_TOLERANCE: f32 = 0.01;
const MIN_DOT: f32 = 0.875;
const MAX_DOT: f32 = 1.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grid {
    Standard,
    Micro,
}

impl Grid {
    pub fn size(self) -> u32 {
        match self {
            Grid::Standard => 16,
            Grid::Micro => 12,
        }
    }

    pub fn header(self) -> String {
        let size = self.size();
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{size}\" height=\"{size}\" viewBox=\"0 0 {size} {size}\" fill=\"none\" stroke=\"black\" stroke-width=\"{STROKE}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">"
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Plain,
    On,
}

impl Variant {
    pub fn of(name: &str) -> Variant {
        if name.ends_with("-on") {
            Variant::On
        } else {
            Variant::Plain
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Root,
    Child,
    Attribute,
    Color,
    Solid,
    Dot,
    Bounds,
    Center,
    Phase,
    Parse,
}

impl Rule {
    pub fn id(self) -> &'static str {
        match self {
            Rule::Root => "icon-root",
            Rule::Child => "icon-element",
            Rule::Attribute => "icon-attribute",
            Rule::Color => "icon-color",
            Rule::Solid => "icon-solid",
            Rule::Dot => "icon-dot",
            Rule::Bounds => "icon-bounds",
            Rule::Center => "icon-center",
            Rule::Phase => "icon-phase",
            Rule::Parse => "icon-parse",
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Rule::Root => {
                "The root tag is fixed; copy it from docs/ICONS.md and keep every attribute exactly as written"
            }
            Rule::Child => {
                "Use only `path`, `rect` and `circle` directly under the root, with no groups, comments, text or nested elements"
            }
            Rule::Attribute => {
                "Allowed attributes are the geometry of the element plus `fill` and `stroke`; bake any transform, opacity or stroke change into the geometry"
            }
            Rule::Color => {
                "Icons are tinted at runtime, so `fill` and `stroke` may only be `black` or `none`"
            }
            Rule::Solid => {
                "Draw in outline; solids are only one group of identical dots, a single solid shape that is the whole icon, or the one filled region of a `-on` state, written as fill=\"black\" stroke=\"none\""
            }
            Rule::Dot => "Solid dots use a radius from 0.875 to 1.25",
            Rule::Bounds => {
                "Ink, stroke included, stays inside the 1 px safe margin; shrink or shift the drawing minimally"
            }
            Rule::Center => {
                "The ink box, stroke included, is centred on the grid within 0.25 on both axes; rebalance the drawing so neighbouring icons share their margins"
            }
            Rule::Phase => {
                "A horizontal or vertical stroke blurs on both edges at 2x when neither edge lands on a half pixel; move its centreline to end in .125, .375, .625 or .875"
            }
            Rule::Parse => "Fix the markup so it parses as SVG",
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Finding {
    pub rule: Rule,
    pub detail: String,
}

fn finding(rule: Rule, detail: impl Into<String>) -> Finding {
    Finding {
        rule,
        detail: detail.into(),
    }
}

fn allowed(tag: &str, name: &str) -> bool {
    let geometry: &[&str] = match tag {
        "path" => &["d"],
        "rect" => &["x", "y", "width", "height", "rx", "ry"],
        "circle" => &["cx", "cy", "r"],
        _ => &[],
    };
    name == "fill" || name == "stroke" || geometry.contains(&name)
}

#[derive(Debug, PartialEq)]
struct Solid {
    tag: String,
    shape: Vec<String>,
}

fn solid_shape(node: roxmltree::Node) -> Solid {
    let tag = node.tag_name().name().to_owned();
    let keys: &[&str] = match tag.as_str() {
        "circle" => &["r"],
        _ => &[],
    };
    let shape = keys
        .iter()
        .map(|key| node.attribute(*key).unwrap_or("").to_owned())
        .collect();
    Solid { tag, shape }
}

pub fn validate(source: &str, grid: Grid, variant: Variant) -> Vec<Finding> {
    let mut found = Vec::new();
    let trimmed = source.trim_end();
    if !trimmed.starts_with(&grid.header()) || !trimmed.ends_with("</svg>") {
        found.push(finding(
            Rule::Root,
            format!(
                "the file must start with `{}` and end with `</svg>`",
                grid.header()
            ),
        ));
    }
    let document = match roxmltree::Document::parse(source) {
        Ok(document) => document,
        Err(error) => {
            found.push(finding(Rule::Parse, error.to_string()));
            return found;
        }
    };
    let root = document.root_element();
    if root.tag_name().name() != "svg" {
        found.push(finding(Rule::Root, "the root element is not `svg`"));
        return found;
    }
    let mut solids = Vec::new();
    let mut elements = 0;
    for child in root.children() {
        if child.is_comment() {
            found.push(finding(Rule::Child, "comment"));
            continue;
        }
        if child.is_text() {
            if child.text().is_some_and(|text| !text.trim().is_empty()) {
                found.push(finding(Rule::Child, "text content"));
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }
        let tag = child.tag_name().name();
        if !matches!(tag, "path" | "rect" | "circle") {
            found.push(finding(Rule::Child, format!("`<{tag}>`")));
            continue;
        }
        elements += 1;
        if child.children().any(|inner| !inner.is_text()) {
            found.push(finding(
                Rule::Child,
                format!("`<{tag}>` has nested content"),
            ));
        }
        for attribute in child.attributes() {
            let name = attribute.name();
            if !allowed(tag, name) {
                found.push(finding(Rule::Attribute, format!("`{name}` on `<{tag}>`")));
            } else if matches!(name, "fill" | "stroke")
                && !matches!(attribute.value(), "black" | "none")
            {
                found.push(finding(
                    Rule::Color,
                    format!("{name}=\"{}\" on `<{tag}>`", attribute.value()),
                ));
            }
        }
        if child.attribute("fill") == Some("black") {
            if child.attribute("stroke") != Some("none") {
                found.push(finding(
                    Rule::Solid,
                    format!("solid `<{tag}>` without stroke=\"none\""),
                ));
            }
            if tag == "circle"
                && let Some(r) = child.attribute("r").and_then(|r| r.parse::<f32>().ok())
                && !(MIN_DOT..=MAX_DOT).contains(&r)
            {
                found.push(finding(Rule::Dot, format!("dot radius {r}")));
            }
            solids.push(solid_shape(child));
        }
    }
    if let Some(first) = solids.first() {
        let identical = solids.iter().all(|solid| solid == first);
        let marks = identical && first.tag == "circle";
        let whole = solids.len() == 1 && elements == 1;
        let state = solids.len() == 1 && variant == Variant::On;
        if !marks && !whole && !state {
            found.push(finding(
                Rule::Solid,
                format!(
                    "{} solid elements that are neither one group of identical dots, the whole icon, nor one on-state region",
                    solids.len()
                ),
            ));
        }
    }
    found
}

pub fn render(source: &str, size: u32, scale: u32) -> Result<Pixmap, String> {
    let tree = Tree::from_str(source, &Options::default()).map_err(|error| error.to_string())?;
    let side = size * scale;
    let mut pixmap = Pixmap::new(side, side).ok_or("empty canvas")?;
    let factor = scale as f32;
    resvg::render(
        &tree,
        Transform::from_scale(factor, factor),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

pub fn covers(over: &str, under: &str, grid: Grid) -> Result<bool, String> {
    let over = render(over, grid.size(), COVER_SCALE)?;
    let under = render(under, grid.size(), COVER_SCALE)?;
    let mut pixels = under.pixels().iter().zip(over.pixels());
    Ok(pixels.all(|(under, over)| under.alpha() < u8::MAX || over.alpha() > u8::MAX / 2))
}

pub fn uncut(source: &str, grid: Grid) -> Result<bool, String> {
    let tree = Tree::from_str(source, &Options::default()).map_err(|error| error.to_string())?;
    let ink = tree.root().abs_stroke_bounding_box();
    let side = grid.size() as f32;
    Ok(ink.left() >= 0.0 && ink.top() >= 0.0 && ink.right() <= side && ink.bottom() <= side)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

pub fn ink_bounds(source: &str, grid: Grid) -> Result<Option<Bounds>, String> {
    let pixmap = render(source, grid.size(), BOUNDS_SCALE)?;
    let side = pixmap.width() as usize;
    let mut extent: Option<(usize, usize, usize, usize)> = None;
    for (index, pixel) in pixmap.pixels().iter().enumerate() {
        if pixel.alpha() <= 2 {
            continue;
        }
        let (x, y) = (index % side, index / side);
        extent = Some(match extent {
            None => (x, y, x, y),
            Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
        });
    }
    let scale = BOUNDS_SCALE as f32;
    Ok(extent.map(|(l, t, r, b)| Bounds {
        left: l as f32 / scale,
        top: t as f32 / scale,
        right: (r + 1) as f32 / scale,
        bottom: (b + 1) as f32 / scale,
    }))
}

pub fn bounds_finding(bounds: Option<Bounds>, grid: Grid) -> Option<Finding> {
    let Some(bounds) = bounds else {
        return Some(finding(Rule::Bounds, "the icon draws nothing"));
    };
    let low = 1.0 - BOUNDS_TOLERANCE;
    let high = grid.size() as f32 - 1.0 + BOUNDS_TOLERANCE;
    let inside =
        bounds.left >= low && bounds.top >= low && bounds.right <= high && bounds.bottom <= high;
    (!inside).then(|| {
        finding(
            Rule::Bounds,
            format!(
                "ink spans x {:.2}..{:.2}, y {:.2}..{:.2}; the safe area is 1..{}",
                bounds.left,
                bounds.right,
                bounds.top,
                bounds.bottom,
                grid.size() - 1
            ),
        )
    })
}

pub fn center_finding(bounds: Option<Bounds>, grid: Grid) -> Option<Finding> {
    let bounds = bounds?;
    let middle = grid.size() as f32 / 2.0;
    let dx = (bounds.left + bounds.right) / 2.0 - middle;
    let dy = (bounds.top + bounds.bottom) / 2.0 - middle;
    let limit = CENTER_TOLERANCE + BOUNDS_TOLERANCE;
    (dx.abs() > limit || dy.abs() > limit).then(|| {
        finding(
            Rule::Center,
            format!("the ink box is off centre by x {dx:.2}, y {dy:.2}"),
        )
    })
}

pub fn phase_findings(source: &str) -> Result<Vec<Finding>, String> {
    let tree = Tree::from_str(source, &Options::default()).map_err(|error| error.to_string())?;
    let mut found = Vec::new();
    group_phase(tree.root(), &mut found);
    Ok(found)
}

fn group_phase(group: &Group, found: &mut Vec<Finding>) {
    for node in group.children() {
        match node {
            Node::Group(inner) => group_phase(inner, found),
            Node::Path(path) => {
                if path.stroke().is_some() {
                    path_phase(path.data(), found);
                }
            }
            Node::Image(_) | Node::Text(_) => {}
        }
    }
}

fn path_phase(data: &Path, found: &mut Vec<Finding>) {
    let mut start: Option<Point> = None;
    let mut current: Option<Point> = None;
    for segment in data.segments() {
        match segment {
            PathSegment::MoveTo(point) => {
                start = Some(point);
                current = Some(point);
            }
            PathSegment::LineTo(point) => {
                if let Some(from) = current {
                    line_phase(from, point, found);
                }
                current = Some(point);
            }
            PathSegment::QuadTo(_, point) | PathSegment::CubicTo(_, _, point) => {
                current = Some(point);
            }
            PathSegment::Close => {
                if let (Some(from), Some(to)) = (current, start) {
                    line_phase(from, to, found);
                }
                current = start;
            }
        }
    }
}

fn line_phase(from: Point, to: Point, found: &mut Vec<Finding>) {
    let along_x = (from.x - to.x).abs() > PHASE_TOLERANCE;
    let along_y = (from.y - to.y).abs() > PHASE_TOLERANCE;
    let detail = if along_y && !along_x && !crisp(from.x) {
        format!("vertical stroke centred on x {}", from.x)
    } else if along_x && !along_y && !crisp(from.y) {
        format!("horizontal stroke centred on y {}", from.y)
    } else {
        return;
    };
    if !found.iter().any(|item| item.detail == detail) {
        found.push(finding(Rule::Phase, detail));
    }
}

fn crisp(centre: f32) -> bool {
    [centre - STROKE / 2.0, centre + STROKE / 2.0]
        .iter()
        .any(|edge| (edge * 2.0 - (edge * 2.0).round()).abs() < PHASE_TOLERANCE)
}

pub fn fingerprint(source: &str, grid: Grid) -> Result<u64, String> {
    let pixmap = render(source, grid.size(), 4)?;
    let mut hasher = DefaultHasher::new();
    pixmap.data().hash(&mut hasher);
    Ok(hasher.finish())
}

pub fn inner(source: &str) -> &str {
    let start = source.find('>').map_or(0, |index| index + 1);
    let end = source.rfind("</svg>").unwrap_or(source.len());
    source.get(start..end).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(grid: Grid, body: &str) -> String {
        format!("{}{body}</svg>", grid.header())
    }

    fn rules(source: &str, grid: Grid) -> Vec<Rule> {
        validate(source, grid, Variant::Plain)
            .into_iter()
            .map(|found| found.rule)
            .collect()
    }

    #[test]
    fn accepts_outline_with_one_group_of_dots() {
        let source = icon(
            Grid::Standard,
            "<rect x=\"2.5\" y=\"5\" width=\"11\" height=\"8.5\" rx=\"3.5\"/><circle cx=\"6\" cy=\"9.25\" r=\"1.25\" fill=\"black\" stroke=\"none\"/><circle cx=\"10\" cy=\"9.25\" r=\"1.25\" fill=\"black\" stroke=\"none\"/><path d=\"M8 2.5V5\"/>",
        );
        assert!(validate(&source, Grid::Standard, Variant::Plain).is_empty());
    }

    #[test]
    fn root_must_match_its_grid() {
        let source = icon(Grid::Standard, "<path d=\"M3 6h6\"/>");
        assert_eq!(rules(&source, Grid::Micro), vec![Rule::Root]);
        let loose = source.replace("stroke-width=\"1.25\"", "stroke-width=\"1.5\"");
        assert_eq!(rules(&loose, Grid::Standard), vec![Rule::Root]);
    }

    #[test]
    fn rejects_groups_comments_and_transforms() {
        let source = icon(
            Grid::Standard,
            "<!-- x --><g><path d=\"M3 3h4\"/></g><path d=\"M3 8h4\" transform=\"rotate(4)\"/><path d=\"M3 12h4\" style=\"opacity:.5\"/>",
        );
        assert_eq!(
            rules(&source, Grid::Standard),
            vec![Rule::Child, Rule::Child, Rule::Attribute, Rule::Attribute]
        );
    }

    #[test]
    fn rejects_colors_other_than_black() {
        let source = icon(Grid::Standard, "<path d=\"M3 8h10\" stroke=\"red\"/>");
        assert_eq!(rules(&source, Grid::Standard), vec![Rule::Color]);
    }

    #[test]
    fn solids_are_identical_marks_or_the_whole_icon() {
        let stroked = icon(
            Grid::Standard,
            "<circle cx=\"8\" cy=\"8\" r=\"1.25\" fill=\"black\"/>",
        );
        assert_eq!(rules(&stroked, Grid::Standard), vec![Rule::Solid]);
        let mixed = icon(
            Grid::Standard,
            "<circle cx=\"4\" cy=\"8\" r=\"1.25\" fill=\"black\" stroke=\"none\"/><circle cx=\"10\" cy=\"8\" r=\"1\" fill=\"black\" stroke=\"none\"/>",
        );
        assert_eq!(rules(&mixed, Grid::Standard), vec![Rule::Solid]);
        let whole = icon(
            Grid::Standard,
            "<rect x=\"4.5\" y=\"4.5\" width=\"7\" height=\"7\" rx=\"2\" fill=\"black\" stroke=\"none\"/>",
        );
        assert!(validate(&whole, Grid::Standard, Variant::Plain).is_empty());
        let accent = icon(
            Grid::Standard,
            "<path d=\"M3 13h10\"/><rect x=\"4.5\" y=\"4.5\" width=\"7\" height=\"5\" rx=\"2\" fill=\"black\" stroke=\"none\"/>",
        );
        assert_eq!(rules(&accent, Grid::Standard), vec![Rule::Solid]);
        assert!(validate(&accent, Grid::Standard, Variant::On).is_empty());
        let squares = icon(
            Grid::Standard,
            "<rect x=\"2.5\" y=\"2.5\" width=\"3\" height=\"3\" rx=\"0.75\" fill=\"black\" stroke=\"none\"/><rect x=\"10.5\" y=\"10.5\" width=\"3\" height=\"3\" rx=\"0.75\" fill=\"black\" stroke=\"none\"/>",
        );
        assert_eq!(rules(&squares, Grid::Standard), vec![Rule::Solid]);
        let paths = icon(
            Grid::Standard,
            "<path d=\"M3 3h2v2z\" fill=\"black\" stroke=\"none\"/><path d=\"M9 9h2v2z\" fill=\"black\" stroke=\"none\"/>",
        );
        assert_eq!(rules(&paths, Grid::Standard), vec![Rule::Solid]);
    }

    #[test]
    fn dots_keep_their_radius_range() {
        let source = icon(
            Grid::Standard,
            "<circle cx=\"8\" cy=\"8\" r=\"0.75\" fill=\"black\" stroke=\"none\"/>",
        );
        assert_eq!(rules(&source, Grid::Standard), vec![Rule::Dot]);
    }

    #[test]
    fn bounds_include_the_stroke() {
        let inside = icon(Grid::Standard, "<path d=\"M1.625 8.125h12.75\"/>");
        let measured = ink_bounds(&inside, Grid::Standard).unwrap().unwrap();
        assert!(
            (measured.left - 1.0).abs() <= BOUNDS_TOLERANCE,
            "{measured:?}"
        );
        assert!(
            (measured.right - 15.0).abs() <= BOUNDS_TOLERANCE,
            "{measured:?}"
        );
        assert_eq!(bounds_finding(Some(measured), Grid::Standard), None);
        let outside = icon(Grid::Standard, "<path d=\"M1.25 8.125h13\"/>");
        let measured = ink_bounds(&outside, Grid::Standard).unwrap();
        assert_eq!(
            bounds_finding(measured, Grid::Standard).map(|found| found.rule),
            Some(Rule::Bounds)
        );
        let micro = icon(Grid::Micro, "<path d=\"M1.5 6h9.5\"/>");
        let measured = ink_bounds(&micro, Grid::Micro).unwrap();
        assert!(bounds_finding(measured, Grid::Micro).is_some());
    }

    #[test]
    fn ink_box_is_centred() {
        let centred = icon(Grid::Standard, "<path d=\"M3 8h10\"/>");
        let measured = ink_bounds(&centred, Grid::Standard).unwrap();
        assert_eq!(center_finding(measured, Grid::Standard), None);
        let nudged = icon(Grid::Standard, "<path d=\"M3.25 8.25h10\"/>");
        let measured = ink_bounds(&nudged, Grid::Standard).unwrap();
        assert_eq!(center_finding(measured, Grid::Standard), None);
        let shifted = icon(Grid::Standard, "<path d=\"M3 8.5h10\"/>");
        let measured = ink_bounds(&shifted, Grid::Standard).unwrap();
        assert_eq!(
            center_finding(measured, Grid::Standard).map(|found| found.rule),
            Some(Rule::Center)
        );
    }

    #[test]
    fn on_state_variant_follows_the_name() {
        assert_eq!(Variant::of("sidebar-on"), Variant::On);
        assert_eq!(Variant::of("sidebar"), Variant::Plain);
        assert_eq!(Variant::of("icon"), Variant::Plain);
    }

    #[test]
    fn strokes_keep_one_edge_on_a_device_pixel() {
        let phases = |body: &str| -> Vec<Rule> {
            phase_findings(&icon(Grid::Standard, body))
                .unwrap()
                .into_iter()
                .map(|found| found.rule)
                .collect()
        };
        assert!(phases("<path d=\"M3 8.125h10M8.375 3v10\"/>").is_empty());
        assert!(
            phases("<rect x=\"1.625\" y=\"2.625\" width=\"12.75\" height=\"10.75\" rx=\"1.375\"/>")
                .is_empty()
        );
        assert!(phases("<circle cx=\"8\" cy=\"8\" r=\"5\"/><path d=\"M3 3l10 10\"/>").is_empty());
        assert!(phases("<path d=\"M3 8h10\" fill=\"black\" stroke=\"none\"/>").is_empty());
        assert_eq!(phases("<path d=\"M3 8h10\"/>"), vec![Rule::Phase]);
        assert_eq!(phases("<path d=\"M8.5 3v10\"/>"), vec![Rule::Phase]);
        assert_eq!(
            phases("<rect x=\"2\" y=\"2.625\" width=\"12\" height=\"10.75\" rx=\"1.375\"/>"),
            vec![Rule::Phase, Rule::Phase]
        );
    }

    #[test]
    fn empty_icons_fail_bounds() {
        let source = icon(Grid::Standard, "");
        let measured = ink_bounds(&source, Grid::Standard).unwrap();
        assert!(bounds_finding(measured, Grid::Standard).is_some());
    }

    #[test]
    fn identical_drawings_share_a_fingerprint() {
        let a = icon(Grid::Standard, "<path d=\"M3 8h10\"/>");
        let b = icon(Grid::Standard, "<path d=\"M3 8H13\"/>");
        let c = icon(Grid::Standard, "<path d=\"M8 3v10\"/>");
        let print = |source: &str| fingerprint(source, Grid::Standard).unwrap();
        assert_eq!(print(&a), print(&b));
        assert_ne!(print(&a), print(&c));
    }
}
