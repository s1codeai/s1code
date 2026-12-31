use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;

use super::{Hit, Lang, Problem};

const DIRECTIVES: [&str; 2] = ["@ts-expect-error", "@jsxImportSource"];

pub fn scan(source: &str, kind: SourceType) -> Vec<Hit> {
    let lang = Lang::Script(kind);
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    let mut hits: Vec<Hit> = parsed
        .program
        .comments
        .iter()
        .filter(|comment| {
            let span = comment.content_span();
            let content = source.get(span.start as usize..span.end as usize);
            !content.is_some_and(is_directive)
        })
        .map(|comment| Hit::comment(comment.span.start as usize, lang))
        .collect();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        let first = parsed.diagnostics.errors().next();
        let offset = first
            .and_then(|diagnostic| diagnostic.labels.first())
            .map_or(0, |label| label.offset() as usize);
        let message = first.map_or_else(
            || "unrecoverable syntax error".to_owned(),
            |diagnostic| diagnostic.message.to_string(),
        );
        hits.push(Hit {
            offset,
            lang,
            problem: Problem::Unparsable(message),
        });
    }
    hits
}

fn is_directive(content: &str) -> bool {
    let content = content.trim_start_matches(|c: char| c.is_whitespace() || c == '*');
    DIRECTIVES
        .iter()
        .any(|directive| content.starts_with(directive))
}

#[cfg(test)]
mod tests {
    use oxc_span::SourceType;

    use super::scan;
    use crate::comments::Problem;

    fn offsets(source: &str, kind: SourceType) -> Vec<usize> {
        scan(source, kind)
            .into_iter()
            .map(|hit| {
                assert_eq!(hit.problem, Problem::Comment, "{source}");
                hit.offset
            })
            .collect()
    }

    #[test]
    fn finds_line_and_block_comments() {
        let source = "const a = 1; // tail\n/* block */\nconst b = /** doc */ 2;\n";
        assert_eq!(offsets(source, SourceType::ts()), [13, 21, 43]);
    }

    #[test]
    fn ignores_markers_in_strings_templates_and_regex() {
        let source = concat!(
            "const a = \"// not\";\n",
            "const b = '/* not */';\n",
            "const c = `-- // ${\"/*\"} # */`;\n",
            "const d = /\\/\\/ x/g;\n",
            "const e = a / 2 / 3;\n",
            "const url = \"https://example.com\";\n",
        );
        assert!(offsets(source, SourceType::ts()).is_empty());
    }

    #[test]
    fn ignores_markers_in_jsx_text_and_attributes() {
        let source = "export const A = () => <a href=\"//x\" title='/* t */'>http://b</a>;\n";
        assert!(offsets(source, SourceType::tsx()).is_empty());
    }

    #[test]
    fn allows_only_whitelisted_directives() {
        let source = concat!(
            "/** @jsxImportSource nsh */\n",
            "// @ts-expect-error missing types\n",
            "import x from \"y\";\n",
            "// @ts-ignore\n",
            "// eslint-disable-next-line\n",
        );
        assert_eq!(offsets(source, SourceType::tsx()), [81, 95]);
    }

    #[test]
    fn reports_unparsable_sources() {
        let hits = scan("const = ;", SourceType::mjs());
        assert!(matches!(hits.as_slice(), [hit] if matches!(hit.problem, Problem::Unparsable(_))));
    }
}
