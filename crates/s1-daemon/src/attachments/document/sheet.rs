use std::path::Path;

use roxmltree::Node;
use time::Date;

use super::{Package, Text, relation_id, with_xml};

const WORKBOOK: &str = "xl/workbook.xml";
const MAX_COLUMNS: usize = 1024;
const EPOCH_1900: i32 = 2_415_019;
const EPOCH_1904: i32 = 2_416_481;

struct Book {
    strings: Vec<String>,
    dates: Vec<bool>,
    epoch: i32,
}

pub(super) fn workbook(path: &Path, text: &mut Text) -> Option<()> {
    let mut package = Package::open(path)?;
    let source = package.part(WORKBOOK)?;
    let (sheets, epoch) = with_xml(&source, |root| {
        let named = |name: &'static str| {
            root.descendants()
                .filter(move |node| node.tag_name().name() == name)
        };
        let sheets: Vec<(String, String)> = named("sheet")
            .filter_map(|node| Some((node.attribute("name")?.to_owned(), relation_id(node)?)))
            .collect();
        let late = named("workbookPr").any(|node| is_true(node.attribute("date1904")));
        (sheets, if late { EPOCH_1904 } else { EPOCH_1900 })
    })?;
    let relations = package.relations(WORKBOOK);
    let part_of = |kind: &str| {
        let found = relations.values().find(|relation| relation.kind == kind);
        found.map(|relation| relation.part.clone())
    };
    let strings = part_of("sharedStrings").and_then(|part| package.part(&part));
    let styles = part_of("styles").and_then(|part| package.part(&part));
    let book = Book {
        strings: strings
            .and_then(|source| with_xml(&source, shared_strings))
            .unwrap_or_default(),
        dates: styles
            .and_then(|source| with_xml(&source, date_styles))
            .unwrap_or_default(),
        epoch,
    };
    for (name, id) in sheets {
        let Some(source) = relations
            .get(&id)
            .and_then(|relation| package.part(&relation.part))
        else {
            continue;
        };
        text.heading(&format!("Sheet: {name}"));
        with_xml(&source, |root| rows(root, &book, text));
    }
    Some(())
}

fn is_true(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

fn strings_in(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|inner| inner.tag_name().name() == "t")
        .filter(|inner| {
            !inner
                .ancestors()
                .any(|outer| outer.tag_name().name() == "rPh")
        })
        .filter_map(|inner| inner.text())
        .collect()
}

fn shared_strings(root: Node<'_, '_>) -> Vec<String> {
    root.children()
        .filter(|node| node.tag_name().name() == "si")
        .map(strings_in)
        .collect()
}

fn date_styles(root: Node<'_, '_>) -> Vec<bool> {
    let custom: Vec<(&str, bool)> = root
        .descendants()
        .filter(|node| node.tag_name().name() == "numFmt")
        .filter_map(|node| {
            let code = node.attribute("formatCode")?;
            Some((node.attribute("numFmtId")?, is_date_format(code)))
        })
        .collect();
    let is_date = |id: &str| {
        let known = custom.iter().find(|(known, _)| *known == id);
        known.map_or_else(
            || matches!(id.parse(), Ok(14..=22 | 27..=36 | 45..=47 | 50..=58)),
            |(_, date)| *date,
        )
    };
    root.children()
        .filter(|node| node.tag_name().name() == "cellXfs")
        .flat_map(|formats| formats.children().filter(Node::is_element))
        .map(|format| format.attribute("numFmtId").is_some_and(is_date))
        .collect()
}

pub(super) fn is_date_format(code: &str) -> bool {
    let mut chars = code.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                chars.by_ref().find(|ch| *ch == '"');
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let inner: String = chars.by_ref().take_while(|ch| *ch != ']').collect();
                if matches!(
                    inner.to_ascii_lowercase().as_str(),
                    "h" | "hh" | "m" | "mm" | "s" | "ss"
                ) {
                    return true;
                }
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => return true,
            _literal => {}
        }
    }
    false
}

fn rows(root: Node<'_, '_>, book: &Book, text: &mut Text) {
    for row in root
        .descendants()
        .filter(|node| node.tag_name().name() == "row")
    {
        let mut cells: Vec<String> = Vec::new();
        for cell in row.children().filter(|node| node.tag_name().name() == "c") {
            let column = cell
                .attribute("r")
                .and_then(column_of)
                .unwrap_or(cells.len());
            if column >= MAX_COLUMNS {
                text.cut = true;
                break;
            }
            if cells.len() <= column {
                cells.resize(column + 1, String::new());
            }
            cells[column] = value(cell, book).replace(['\t', '\n', '\r'], " ");
        }
        text.row(&cells);
    }
}

fn column_of(reference: &str) -> Option<usize> {
    let letters = reference.bytes().take_while(u8::is_ascii_alphabetic);
    let number = letters.take(4).fold(0usize, |total, letter| {
        total * 26 + (letter.to_ascii_uppercase() - b'A') as usize + 1
    });
    number.checked_sub(1)
}

fn value(cell: Node<'_, '_>, book: &Book) -> String {
    let raw = cell
        .children()
        .find(|node| node.tag_name().name() == "v")
        .and_then(|node| node.text())
        .unwrap_or_default();
    match cell.attribute("t") {
        Some("s") => raw
            .parse::<usize>()
            .ok()
            .and_then(|index| book.strings.get(index).cloned())
            .unwrap_or_default(),
        Some("inlineStr") => strings_in(cell),
        Some("b") => if raw == "1" { "TRUE" } else { "FALSE" }.to_owned(),
        Some("str" | "e" | "d") => raw.to_owned(),
        Some(_) | None => {
            let style = cell.attribute("s").and_then(|style| style.parse().ok());
            let is_date = style.is_some_and(|style: usize| book.dates.get(style) == Some(&true));
            is_date
                .then(|| date(raw, book.epoch))
                .flatten()
                .unwrap_or_else(|| raw.to_owned())
        }
    }
}

fn date(raw: &str, epoch: i32) -> Option<String> {
    let serial: f64 = raw.parse().ok().filter(|serial| *serial >= 0.0)?;
    let seconds = (serial * 86_400.0).round() as i64;
    let (days, rest) = (i32::try_from(seconds / 86_400).ok()?, seconds % 86_400);
    let clock = format!("{:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60);
    if days == 0 {
        return Some(clock);
    }
    let day = Date::from_julian_day(epoch.checked_add(days)?).ok()?;
    Some(if rest == 0 {
        day.to_string()
    } else {
        format!("{day} {clock}")
    })
}
