use crate::string_enum;

string_enum! {
    pub enum MessagePhase {
        Commentary => "commentary",
        Answer => "answer",
    }
}

const LONG: usize = 400;
const WIDE_FROM: char = '\u{2E80}';
const BLOCKS: [&str; 7] = ["- ", "* ", "+ ", "> ", "|", "```", "~~~"];

fn opens_block(line: &str) -> bool {
    let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let heading = line.trim_start_matches('#');
    BLOCKS.iter().any(|mark| line.starts_with(mark))
        || (numbered.len() < line.len()
            && (numbered.starts_with(". ") || numbered.starts_with(") ")))
        || (heading.len() < line.len() && heading.starts_with(' '))
}

pub fn substantial(text: &str) -> bool {
    let mut width = 0;
    let mut apart = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            apart = width > 0;
            continue;
        }
        width += line
            .chars()
            .map(|c| if c >= WIDE_FROM { 2 } else { 1 })
            .sum::<usize>();
        if apart || width >= LONG || opens_block(line) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_plain_paragraph_is_not_substantial_until_it_is_long() {
        for note in [
            "",
            "\n\n",
            "I check the tests first.",
            "I check the tests first.\nThen the build.\n",
            "\n\nI check the tests first.\n\n",
            "2.1 seconds before, 0.4 after.",
            "#12 is merged, -5% on the way.",
            "先看行距是在哪里算的，再看测试。",
        ] {
            assert!(!substantial(note), "{note:?}");
        }
        assert!(!substantial(&"a".repeat(LONG - 1)));
        assert!(substantial(&"a".repeat(LONG)));
        assert!(!substantial(&"长".repeat(LONG / 2 - 1)));
        assert!(substantial(&"长".repeat(LONG / 2)));
    }

    #[test]
    fn paragraphs_lists_tables_code_and_headings_are_substantial() {
        for answer in [
            "Two causes.\n\nThe first is the gap.",
            "Two causes:\n- the gap",
            "Two causes:\n  * the gap",
            "Steps:\n1. Measure\n2. Change",
            "Steps:\n1) Measure",
            "| Before | After |\n| --- | --- |",
            "Run this:\n```sh\ncargo test\n```",
            "## Result\nFaster.",
            "The log says:\n> out of memory",
        ] {
            assert!(substantial(answer), "{answer:?}");
        }
    }

    #[test]
    fn a_growing_message_never_loses_its_weight() {
        let text = "Two causes, both in the row.\n\n- the gap\n- the fold\n\n```\ncode\n```\ndone";
        let mut reached = false;
        for (end, _) in text.char_indices() {
            let now = substantial(&text[..end]);
            assert!(now || !reached, "{:?}", &text[..end]);
            reached |= now;
        }
        assert!(reached);
    }
}
