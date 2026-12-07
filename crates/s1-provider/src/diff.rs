use std::path::Path;

use s1_protocol::item::DiffHunk;
use similar::{ChangeTag, TextDiff};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffSummary {
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<DiffHunk>,
}

pub const CONTEXT: usize = 3;
pub const MAX_LINES: usize = 4000;

pub fn line_diff(old: &str, new: &str) -> DiffSummary {
    let diff = TextDiff::from_lines(old, new);
    let mut summary = DiffSummary::default();
    let mut emitted = 0usize;
    for group in diff.grouped_ops(CONTEXT) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            continue;
        };
        let old_range = first.old_range().start..last.old_range().end;
        let new_range = first.new_range().start..last.new_range().end;
        let mut lines = Vec::new();
        for op in &group {
            for change in diff.iter_changes(op) {
                let prefix = match change.tag() {
                    ChangeTag::Equal => ' ',
                    ChangeTag::Delete => {
                        summary.removed += 1;
                        '-'
                    }
                    ChangeTag::Insert => {
                        summary.added += 1;
                        '+'
                    }
                };
                if emitted < MAX_LINES {
                    let text = change.to_string_lossy();
                    let text = text.strip_suffix('\n').unwrap_or(&text);
                    let text = text.strip_suffix('\r').unwrap_or(text);
                    lines.push(format!("{prefix}{text}"));
                    emitted += 1;
                }
            }
        }
        if !lines.is_empty() {
            summary.hunks.push(DiffHunk {
                old_start: display_start(old_range.start, old_range.len()),
                old_lines: old_range.len() as u32,
                new_start: display_start(new_range.start, new_range.len()),
                new_lines: new_range.len() as u32,
                lines,
            });
        }
    }
    summary
}

fn display_start(start: usize, len: usize) -> u32 {
    if len == 0 {
        start as u32
    } else {
        start as u32 + 1
    }
}

pub fn relative(path: &str, cwd: &Path) -> String {
    match Path::new(path).strip_prefix(cwd) {
        Ok(inside) if !inside.as_os_str().is_empty() => inside.display().to_string(),
        _ => path.to_owned(),
    }
}

pub fn count_lines(text: &str) -> u32 {
    if text.is_empty() {
        0
    } else {
        text.lines().count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_hunks_for_a_small_edit() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let new = "a\nb\nc\nD\ne\nf\ng\nh\nI\n";
        let summary = line_diff(old, new);
        assert_eq!((summary.added, summary.removed), (2, 1));
        assert_eq!(summary.hunks.len(), 1);
        let hunk = &summary.hunks[0];
        assert_eq!(hunk.old_start, 1);
        assert!(hunk.lines.contains(&"-d".to_string()));
        assert!(hunk.lines.contains(&"+D".to_string()));
        assert!(hunk.lines.contains(&"+I".to_string()));
    }

    #[test]
    fn new_file_is_all_additions() {
        let summary = line_diff("", "x\ny\n");
        assert_eq!((summary.added, summary.removed), (2, 0));
        assert_eq!(summary.hunks[0].old_lines, 0);
        assert_eq!(summary.hunks[0].new_start, 1);
    }

    #[test]
    fn distant_changes_make_separate_hunks() {
        let old: String = (0..40).map(|i| format!("{i}\n")).collect();
        let new: String = (0..40)
            .map(|i| match i {
                2 => "two\n".to_string(),
                35 => "thirty-five\n".to_string(),
                _ => format!("{i}\n"),
            })
            .collect();
        let summary = line_diff(&old, &new);
        assert_eq!(summary.hunks.len(), 2);
    }

    #[test]
    fn identical_text_has_no_hunks() {
        assert_eq!(line_diff("same\n", "same\n"), DiffSummary::default());
        assert_eq!(count_lines(""), 0);
        assert_eq!(count_lines("a\nb"), 2);
    }
}
