mod references;
mod size;
mod text;

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::source::{files, relative};

pub struct Document {
    path: String,
    text: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Block {
    offset: usize,
    prose: String,
    length: usize,
}

fn blocks(source: &str) -> Vec<Block> {
    let mut found = Vec::new();
    let mut open: Option<Block> = None;
    let mut code = false;
    for (event, range) in Parser::new_ext(source, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Text(text) if !code => {
                let block = open.get_or_insert_with(|| Block {
                    offset: range.start,
                    ..Block::default()
                });
                block.length += text.chars().count();
                block.prose.push_str(&text);
            }
            Event::Code(text) => {
                let block = open.get_or_insert_with(|| Block {
                    offset: range.start,
                    ..Block::default()
                });
                block.length += text.chars().count();
                block.prose.push(' ');
            }
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::TableCell) => {
                if let Some(block) = &mut open {
                    block.length += 1;
                    block.prose.push(' ');
                }
            }
            Event::Start(Tag::List(_) | Tag::Item)
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::Item,
            ) => found.extend(open.take()),
            _ => {}
        }
    }
    found.extend(open);
    found
}

fn load(root: &Path) -> Result<Vec<Document>> {
    let mut documents = Vec::new();
    for path in files(root, &[root.join("app/.nsh")]) {
        if path.extension().is_none_or(|extension| extension != "md") {
            continue;
        }
        let shown = relative(root, &path);
        let text = fs::read_to_string(&path).with_context(|| format!("reading {shown}"))?;
        documents.push(Document { path: shown, text });
    }
    Ok(documents)
}

pub fn run(root: &Path) -> Result<bool> {
    let documents = load(root)?;
    let mut problems = references::check(root, &documents)?;
    for document in &documents {
        problems.extend(text::check(document));
        problems.extend(size::check(document));
    }
    problems.sort();
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!("check-docs: ok");
    } else {
        eprintln!("check-docs: {} problem(s)", problems.len());
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_one_paragraph_bullet_heading_or_row() {
        let source = "# Title\n\nFirst `code` line\nsecond line.\n\n- one\n  - nested\n- two\n\n| a | b |\n| - | - |\n| c | d |\n\n```sh\nignored\n```\n";
        let shown: Vec<(usize, String, usize)> = blocks(source)
            .into_iter()
            .map(|block| (block.offset, block.prose, block.length))
            .collect();
        assert_eq!(
            shown,
            [
                (2, "Title".into(), 5),
                (9, "First   line second line.".into(), 28),
                (43, "one".into(), 3),
                (51, "nested".into(), 6),
                (60, "two".into(), 3),
                (67, "a b ".into(), 4),
                (87, "c d ".into(), 4),
            ]
        );
    }
}
