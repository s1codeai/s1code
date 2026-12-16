use std::path::Path;

use roxmltree::Node;

use super::{Package, Relation, Text, relation_id, with_xml};

const WORD: &str = "word/document.xml";
const SLIDES: &str = "ppt/presentation.xml";
const WORD_EXTRAS: [(&str, &str); 3] = [
    ("footnotes", "Footnotes"),
    ("endnotes", "Endnotes"),
    ("comments", "Comments"),
];

pub(super) fn word(path: &Path, text: &mut Text) -> Option<()> {
    let mut package = Package::open(path)?;
    let body = package.part(WORD)?;
    with_xml(&body, |root| flow(root, text))?;
    let relations = package.relations(WORD);
    for (kind, title) in WORD_EXTRAS {
        let mut extra = Text::default();
        append(&mut package, relations.values(), kind, &mut extra);
        if !extra.is_empty() {
            text.heading(title);
            text.push(extra.out.trim());
            text.push("\n");
        }
    }
    Some(())
}

pub(super) fn slides(path: &Path, text: &mut Text) -> Option<()> {
    let mut package = Package::open(path)?;
    let deck = package.part(SLIDES)?;
    let order: Vec<String> = with_xml(&deck, |root| {
        root.descendants()
            .filter(|node| node.tag_name().name() == "sldId")
            .filter_map(relation_id)
            .collect()
    })?;
    let relations = package.relations(SLIDES);
    let parts = order.iter().filter_map(|id| relations.get(id));
    for (index, slide) in parts.enumerate() {
        text.heading(&format!("Slide {}", index + 1));
        let Some(source) = package.part(&slide.part) else {
            continue;
        };
        with_xml(&source, |root| flow(root, text));
        let mut notes = Text::default();
        let linked = package.relations(&slide.part);
        append(&mut package, linked.values(), "notesSlide", &mut notes);
        if !notes.is_empty() {
            text.push("\nNotes:\n");
            text.push(notes.out.trim());
            text.push("\n");
        }
    }
    Some(())
}

fn append<'a>(
    package: &mut Package,
    relations: impl Iterator<Item = &'a Relation>,
    kind: &str,
    text: &mut Text,
) {
    for relation in relations.filter(|relation| relation.kind == kind) {
        if let Some(source) = package.part(&relation.part) {
            with_xml(&source, |root| flow(root, text));
        }
    }
}

fn flow(node: Node<'_, '_>, text: &mut Text) {
    for child in node.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "t" => text.push(child.text().unwrap_or_default()),
            "tab" => text.push("\t"),
            "br" | "cr" => text.push("\n"),
            "noBreakHyphen" => text.push("-"),
            "p" => {
                flow(child, text);
                text.line();
            }
            "tr" => {
                let cells: Vec<String> = child
                    .children()
                    .filter(|cell| matches!(cell.tag_name().name(), "tc" | "sdt"))
                    .map(|cell| {
                        let mut inner = Text::default();
                        flow(cell, &mut inner);
                        inner.cell()
                    })
                    .collect();
                text.row(&cells);
            }
            "del" | "moveFrom" | "Fallback" | "pPr" | "rPr" | "tblPr" | "sectPr" => {}
            _container => flow(child, text),
        }
    }
}
