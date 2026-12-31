use super::{Document, blocks};
use crate::source::LineIndex;

const DOCUMENT_BYTES: usize = 6_000;
const LARGER: &[(&str, usize)] = &[
    ("AGENTS.md", 7_500),
    ("README.md", 7_500),
    ("docs/ARCHITECTURE.md", 22_000),
    ("docs/DEVELOPMENT.md", 10_000),
    ("docs/FRONTEND.md", 12_000),
];
const BLOCK_CHARACTERS: usize = 400;

fn budget(path: &str) -> usize {
    LARGER
        .iter()
        .find(|(document, _)| *document == path)
        .map_or(DOCUMENT_BYTES, |(_, bytes)| *bytes)
}

pub fn check(document: &Document) -> Vec<String> {
    let Document { path, text } = document;
    let index = LineIndex::new(text);
    let mut problems: Vec<String> = blocks(text)
        .iter()
        .filter(|block| block.length > BLOCK_CHARACTERS)
        .map(|block| {
            format!(
                "{path}:{}: {} characters in one block, the limit is {BLOCK_CHARACTERS}. Keep one idea per bullet and cut the rest.",
                index.position(block.offset).0,
                block.length,
            )
        })
        .collect();
    let budget = budget(path);
    if text.len() > budget {
        problems.push(format!(
            "{path}: {} bytes, the budget is {budget}. Long documents go unread. Cut what code or lint already says before you raise it in xtask/src/docs/size.rs.",
            text.len(),
        ));
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, text: String) -> Vec<String> {
        check(&Document {
            path: path.into(),
            text,
        })
    }

    #[test]
    fn a_document_over_its_budget_is_reported_once() {
        let text = "A short line.\n\n".repeat(500);
        assert!(found("docs/ARCHITECTURE.md", text.clone()).is_empty());
        assert!(found("docs/NEW.md", text)[0].starts_with("docs/NEW.md: 7500 bytes"));
    }

    #[test]
    fn a_wall_of_text_is_reported_with_its_line() {
        let long = "word ".repeat(90);
        let problems = found("docs/NEW.md", format!("# Title\n\n- short\n- {long}\n"));
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("docs/NEW.md:4: 449 characters"));
        let code = format!("```text\n{long}\n```\n");
        assert!(found("docs/NEW.md", code).is_empty());
    }
}
