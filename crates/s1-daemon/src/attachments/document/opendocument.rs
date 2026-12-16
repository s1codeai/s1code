use std::path::Path;

use roxmltree::Node;

use super::{Package, Text, attribute, with_xml};

const MAX_REPEAT: usize = 1024;

pub(super) fn content(path: &Path, text: &mut Text) -> Option<()> {
    let source = Package::open(path)?.part("content.xml")?;
    let sheets = path.extension().is_some_and(|extension| extension == "ods");
    let mut slide = 0;
    with_xml(&source, |root| flow(root, sheets, &mut slide, text))
}

fn repeated(node: Node<'_, '_>, name: &str) -> usize {
    attribute(node, name)
        .and_then(|count| count.parse().ok())
        .unwrap_or(1)
        .clamp(1, MAX_REPEAT)
}

fn flow(node: Node<'_, '_>, sheets: bool, slide: &mut usize, text: &mut Text) {
    for child in node.children() {
        if child.is_text() {
            if matches!(node.tag_name().name(), "p" | "h" | "span" | "a") {
                text.push(child.text().unwrap_or_default());
            }
            continue;
        }
        match child.tag_name().name() {
            "tab" => text.push("\t"),
            "line-break" => text.push("\n"),
            "s" => text.push(&" ".repeat(repeated(child, "c"))),
            "p" | "h" => {
                flow(child, sheets, slide, text);
                text.line();
            }
            "page" => {
                *slide += 1;
                text.heading(&format!("Slide {slide}"));
                flow(child, sheets, slide, text);
            }
            "table" => {
                if let Some(name) = attribute(child, "name").filter(|_| sheets) {
                    text.heading(&format!("Sheet: {name}"));
                }
                flow(child, sheets, slide, text);
            }
            "table-row" => row(child, text),
            "tracked-changes" | "automatic-styles" | "forms" => {}
            _container => flow(child, sheets, slide, text),
        }
    }
}

fn row(node: Node<'_, '_>, text: &mut Text) {
    let mut cells = Vec::new();
    let named = |name: &str| matches!(name, "table-cell" | "covered-table-cell");
    for cell in node.children().filter(|cell| named(cell.tag_name().name())) {
        let mut inner = Text::default();
        flow(cell, false, &mut 0, &mut inner);
        let value = inner.cell();
        let room = MAX_REPEAT - cells.len();
        let count = repeated(cell, "number-columns-repeated").min(room);
        cells.extend(std::iter::repeat_n(value, count));
    }
    if cells.iter().any(|cell| !cell.is_empty()) {
        for _ in 0..repeated(node, "number-rows-repeated") {
            text.row(&cells);
        }
    }
}
