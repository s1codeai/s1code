use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::{Hit, Lang};

struct Segment {
    code: usize,
    source: usize,
    len: usize,
}

struct Block {
    lang: Option<Lang>,
    code: String,
    segments: Vec<Segment>,
}

pub fn scan(source: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut block: Option<Block> = None;
    for (event, range) in Parser::new_ext(source, Options::empty()).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                block = Some(Block {
                    lang: fence_lang(&info),
                    code: String::new(),
                    segments: Vec::new(),
                });
            }
            Event::Text(text) => {
                if let Some(block) = block.as_mut() {
                    block.segments.push(Segment {
                        code: block.code.len(),
                        source: range.start,
                        len: range.len(),
                    });
                    block.code.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(Block {
                    lang: Some(lang),
                    code,
                    segments,
                }) = block.take()
                {
                    for hit in super::scan(lang, &code) {
                        hits.push(Hit {
                            offset: map_offset(&segments, hit.offset),
                            ..hit
                        });
                    }
                }
            }
            _ => {}
        }
    }
    hits
}

fn fence_lang(info: &str) -> Option<Lang> {
    let name = info
        .split(|c: char| c.is_whitespace() || c == ',' || c == '{')
        .next()?
        .to_ascii_lowercase();
    match name.as_str() {
        "md" | "markdown" => None,
        name => Lang::from_name(name),
    }
}

fn map_offset(segments: &[Segment], offset: usize) -> usize {
    let index = segments
        .partition_point(|segment| segment.code <= offset)
        .saturating_sub(1);
    segments.get(index).map_or(0, |segment| {
        segment.source + (offset - segment.code).min(segment.len)
    })
}

#[cfg(test)]
mod tests {
    use super::scan;
    use crate::comments::Lang;
    use crate::source::LineIndex;

    fn found(source: &str) -> Vec<(usize, usize, Lang)> {
        let index = LineIndex::new(source);
        scan(source)
            .into_iter()
            .map(|hit| {
                let (line, col) = index.position(hit.offset);
                (line, col, hit.lang)
            })
            .collect()
    }

    #[test]
    fn checks_fenced_blocks_by_language() {
        let source = concat!(
            "# Title\n",
            "\n",
            "```rust\n",
            "let a = \"// not\";\n",
            "let b = 1; // yes\n",
            "```\n",
            "\n",
            "```toml\n",
            "a = \"# not\" # yes\n",
            "```\n",
            "\n",
            "~~~sql\n",
            "SELECT '--'; -- yes\n",
            "~~~\n",
            "\n",
            "```sh\n",
            "echo \"#\" # yes\n",
            "```\n",
        );
        assert_eq!(
            found(source),
            [
                (5, 12, Lang::Rust),
                (9, 13, Lang::Toml),
                (13, 14, Lang::Sql),
                (17, 10, Lang::Shell),
            ]
        );
    }

    #[test]
    fn maps_positions_inside_lists_and_quotes() {
        let source = concat!(
            "- item\n",
            "  ```yaml\n",
            "  _version: 2\n",
            "  key: \"#\" # yes\n",
            "  ```\n",
            "\n",
            "> ```rust\n",
            "> fn a() {} /* yes */\n",
            "> ```\n",
        );
        assert_eq!(found(source), [(4, 12, Lang::Yaml), (8, 13, Lang::Rust)]);
    }

    #[test]
    fn skips_unchecked_languages() {
        let source = concat!(
            "```\n// plain\n```\n",
            "```text\n# text\n```\n",
            "```mermaid\n%% note\n```\n",
            "```json\n{\"a\": \"// x\"}\n```\n",
            "    // indented code\n",
            "Prose with // slashes and # hashes.\n",
        );
        assert!(found(source).is_empty());
    }
}
