use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{ArrayExpression, CallExpression, ChainElement, Expression};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};

use crate::source::{LineIndex, files, relative};

const LIVE: [&str; 4] = ["gitStatus", "issues", "pullRequests", "title"];

#[derive(Debug, PartialEq, Eq)]
struct Finding {
    line: usize,
    col: usize,
    part: String,
}

fn live(expression: &Expression<'_>) -> bool {
    let member = match expression.get_inner_expression() {
        Expression::StaticMemberExpression(member) => member,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(member) => member,
            _ => return false,
        },
        _ => return false,
    };
    LIVE.contains(&member.property.name.as_str())
}

struct Scanner<'s> {
    source: &'s str,
    index: LineIndex<'s>,
    keys: usize,
    found: Vec<Finding>,
}

impl<'a> Visit<'a> for Scanner<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let key = call.callee.is_specific_member_access("JSON", "stringify");
        self.keys += usize::from(key);
        walk::walk_call_expression(self, call);
        self.keys -= usize::from(key);
    }

    fn visit_array_expression(&mut self, array: &ArrayExpression<'a>) {
        let parts = array
            .elements
            .iter()
            .filter_map(|part| part.as_expression());
        for part in parts.filter(|part| self.keys > 0 && live(part)) {
            let span = part.span();
            let (line, col) = self.index.position(span.start as usize);
            self.found.push(Finding {
                line,
                col,
                part: self.source[span.start as usize..span.end as usize].to_owned(),
            });
        }
        walk::walk_array_expression(self, array);
    }
}

fn scan(source: &str) -> Result<Vec<Finding>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::tsx()).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        return Err("syntax error".to_owned());
    }
    let mut scanner = Scanner {
        source,
        index: LineIndex::new(source),
        keys: 0,
        found: Vec::new(),
    };
    scanner.visit_program(&parsed.program);
    Ok(scanner.found)
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for path in files(&root.join("app/src"), &[]) {
        let shown = relative(root, &path);
        if !(shown.ends_with(".ts") || shown.ends_with(".tsx")) || shown.contains(".test.") {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        match scan(&source) {
            Ok(found) => problems.extend(found.into_iter().map(|finding| {
                format!(
                    "{shown}:{}:{}: `{}` is part of a read key [wide-read-key]. It changes while an agent works, and each change reads everything again. Name the fields the answer depends on, and show titles from the store.",
                    finding.line, finding.col, finding.part
                )
            })),
            Err(message) => problems.push(format!("{shown}: parse error: {message}")),
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::scan;

    fn parts(source: &str) -> Vec<String> {
        scan(source)
            .unwrap()
            .into_iter()
            .map(|finding| finding.part)
            .collect()
    }

    #[test]
    fn a_key_with_a_whole_live_value_is_refused() {
        for (source, part) in [
            ("JSON.stringify([id, thread.gitStatus])", "thread.gitStatus"),
            (
                "JSON.stringify([id, thread?.gitStatus])",
                "thread?.gitStatus",
            ),
            (
                "JSON.stringify([id, peers.map((peer) => [peer.threadId, peer.title])])",
                "peer.title",
            ),
            (
                "JSON.stringify([[current().pullRequests]])",
                "current().pullRequests",
            ),
        ] {
            assert_eq!(parts(source), [part], "{source}");
        }
    }

    #[test]
    fn a_key_with_the_fields_it_needs_is_allowed() {
        for source in [
            "JSON.stringify([id, thread.gitStatus?.headSha])",
            "JSON.stringify([id, thread.issues.map((issue) => issue.url)])",
            "JSON.stringify([id, title])",
            "const shown = [thread.title, thread.gitStatus];",
        ] {
            assert!(parts(source).is_empty(), "{source}");
        }
    }
}
