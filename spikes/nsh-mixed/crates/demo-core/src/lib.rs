pub const LIVE_ROW_ID: i32 = 1_000_000;
pub const INITIAL_ROWS: i32 = 500;
pub const OLDER_PAGE: i32 = 50;
pub const OLDEST_ROW_ID: i32 = -1_000;

const WORDS: &[&str] = &[
    "the", "agent", "reads", "workspace", "files", "before", "editing", "and", "keeps", "each",
    "change", "small", "so", "review", "stays", "easy", "while", "tests", "run", "in", "a",
    "headless", "terminal", "session", "that", "reports", "every", "step", "back", "to", "client",
    "which", "folds", "events", "into", "items", "for", "view", "layer", "without", "blocking",
    "input", "or", "scrolling", "when", "stream", "arrives", "quickly", "over", "local", "socket",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    User,
    Agent,
    Step,
}

impl RowKind {
    pub fn code(self) -> &'static str {
        match self {
            RowKind::User => "user",
            RowKind::Agent => "agent",
            RowKind::Step => "step",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: i32,
    pub kind: RowKind,
    pub text: String,
}

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Lcg(seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn range(&mut self, low: u64, high: u64) -> u64 {
        low + self.next() % (high - low + 1)
    }
}

fn sentence(rng: &mut Lcg) -> String {
    let count = rng.range(6, 18) as usize;
    let words: Vec<&str> = (0..count)
        .map(|_| WORDS[rng.range(0, WORDS.len() as u64 - 1) as usize])
        .collect();
    let first = words[0];
    let mut capitalized = first[..1].to_uppercase();
    capitalized.push_str(&first[1..]);
    let rest = words[1..].join(" ");
    format!("{capitalized} {rest}.")
}

pub fn row(id: i32) -> Row {
    let mut rng = Lcg::new(id as i64 as u64 ^ 0x9e37_79b9);
    let kind = match id.rem_euclid(5) {
        0 => RowKind::User,
        1 | 3 => RowKind::Step,
        _ => RowKind::Agent,
    };
    let sentences = match kind {
        RowKind::User => rng.range(1, 3),
        RowKind::Step => 1,
        RowKind::Agent => rng.range(1, 9),
    };
    let text = (0..sentences)
        .map(|_| sentence(&mut rng))
        .collect::<Vec<_>>()
        .join(" ");
    Row { id, kind, text }
}

pub fn initial_ids() -> Vec<i32> {
    (0..INITIAL_ROWS).collect()
}

pub fn older_ids(oldest: i32, count: i32) -> Vec<i32> {
    let start = (oldest - count).max(OLDEST_ROW_ID);
    (start..oldest).collect()
}

pub fn reply_markdown() -> String {
    let mut out = String::new();
    out.push_str("## Streaming reply\n\n");
    out.push_str("This reply arrives in small batches. Each batch appends a few characters, so **bold text**, `inline code` and [links](https://example.com) must render without stray markers.\n\n");
    for section in 0..6 {
        out.push_str(&format!("### Section {}\n\n", section + 1));
        let mut rng = Lcg::new(section as u64 + 7);
        for _ in 0..2 {
            let paragraph: Vec<String> = (0..4).map(|_| sentence(&mut rng)).collect();
            out.push_str(&paragraph.join(" "));
            out.push_str("\n\n");
        }
        out.push_str("- First item with `code`\n- Second item with **emphasis**\n- Third item that is long enough to wrap onto a second line in a narrow column\n\n");
        if section % 2 == 0 {
            out.push_str("```rust\n");
            out.push_str(&format!("fn section_{section}(items: &[u32]) -> u32 {{\n"));
            out.push_str("    let mut total = 0;\n");
            out.push_str("    for item in items {\n");
            out.push_str("        total += item * 2;\n");
            out.push_str("    }\n");
            out.push_str("    total\n");
            out.push_str("}\n");
            out.push_str("```\n\n");
        } else {
            out.push_str("| File | Added | Removed |\n| :--- | ---: | ---: |\n");
            out.push_str(&format!("| src/section_{section}.rs | {} | {} |\n", section * 3 + 1, section));
            out.push_str("| src/lib.rs | 4 | 2 |\n\n");
        }
    }
    out.push_str("Done.\n");
    out
}

pub struct Chunker {
    text: String,
    position: usize,
    rng: Lcg,
}

impl Chunker {
    pub fn new(text: String, seed: u64) -> Self {
        Chunker { text, position: 0, rng: Lcg::new(seed) }
    }

    pub fn remaining(&self) -> usize {
        self.text.len() - self.position
    }
}

impl Iterator for Chunker {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        if self.position >= self.text.len() {
            return None;
        }
        let want = self.rng.range(2, 12) as usize;
        let mut end = (self.position + want).min(self.text.len());
        while !self.text.is_char_boundary(end) {
            end += 1;
        }
        let chunk = self.text[self.position..end].to_string();
        self.position = end;
        Some(chunk)
    }
}

pub fn diff_pair(lines: usize) -> (String, String) {
    let mut old = String::new();
    let mut new = String::new();
    for index in 0..lines {
        let base = format!("    let value_{index} = compute({index}, \"item {index}\");\n");
        old.push_str(&base);
        match index % 40 {
            7 => new.push_str(&format!("    let value_{index} = compute_checked({index}, \"item {index}\")?;\n")),
            19 => {}
            23 => {
                new.push_str(&base);
                new.push_str(&format!("    log::debug!(\"value_{index} = {{value_{index}:?}}\");\n"));
            }
            _ => new.push_str(&base),
        }
    }
    (format!("fn generated() {{\n{old}}}\n"), format!("fn generated() -> Result<(), Error> {{\n{new}    Ok(())\n}}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_deterministic() {
        assert_eq!(row(42), row(42));
        assert_ne!(row(42).text, row(43).text);
    }

    #[test]
    fn chunker_rebuilds_the_text() {
        let text = reply_markdown();
        let joined: String = Chunker::new(text.clone(), 1).collect();
        assert_eq!(joined, text);
    }

    #[test]
    fn diff_has_requested_size() {
        let (old, new) = diff_pair(2000);
        assert_eq!(old.lines().count(), 2002);
        assert!(new.lines().count() > 1990);
    }

    #[test]
    fn older_ids_stop_at_the_oldest() {
        assert_eq!(older_ids(0, 50).len(), 50);
        assert_eq!(older_ids(OLDEST_ROW_ID + 10, 50).len(), 10);
        assert!(older_ids(OLDEST_ROW_ID, 50).is_empty());
    }
}
