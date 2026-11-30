use std::path::Path;

use s1_protocol::item::{ActionCode, DiffHunk, ItemBody};
use serde_json::Value;

pub const MAX_LINES: usize = 4000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Add,
    Delete,
    Update,
    Move,
}

impl ChangeKind {
    pub fn from_kind(kind: &Value) -> Self {
        match kind.get("type").and_then(Value::as_str) {
            Some("add") => Self::Add,
            Some("delete") => Self::Delete,
            _ if move_path(kind).is_some() => Self::Move,
            _ => Self::Update,
        }
    }

    pub fn action(self) -> ActionCode {
        match self {
            Self::Add => ActionCode::Create,
            Self::Delete => ActionCode::Delete,
            Self::Update => ActionCode::Edit,
            Self::Move => ActionCode::Move,
        }
    }
}

pub fn move_path(kind: &Value) -> Option<&str> {
    kind.get("move_path")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
}

pub fn kinds_action(kinds: &[ChangeKind]) -> ActionCode {
    if kinds.contains(&ChangeKind::Delete) {
        ActionCode::Delete
    } else if !kinds.is_empty() && kinds.iter().all(|k| *k == ChangeKind::Add) {
        ActionCode::Create
    } else if !kinds.is_empty() && kinds.iter().all(|k| *k == ChangeKind::Move) {
        ActionCode::Move
    } else {
        ActionCode::Edit
    }
}

pub fn relative(path: &str, cwd: &Path) -> String {
    match Path::new(path).strip_prefix(cwd) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
        _ => path.to_owned(),
    }
}

pub fn change_body(change: &Value, cwd: &Path) -> Option<ItemBody> {
    let path = change.get("path").and_then(Value::as_str)?;
    let kind_value = change.get("kind").cloned().unwrap_or(Value::Null);
    let kind = ChangeKind::from_kind(&kind_value);
    let diff = change.get("diff").and_then(Value::as_str).unwrap_or("");
    let parsed = match kind {
        ChangeKind::Add => contents(diff, true),
        ChangeKind::Delete => contents(diff, false),
        ChangeKind::Update | ChangeKind::Move => unified(diff),
    };
    Some(ItemBody::EditDiff {
        action: kind.action(),
        path: relative(path, cwd),
        new_path: move_path(&kind_value).map(|p| relative(p, cwd)),
        added: parsed.added,
        removed: parsed.removed,
        hunks: parsed.hunks,
    })
}

fn clean(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

pub fn contents(text: &str, added: bool) -> Parsed {
    if text.is_empty() {
        return Parsed::default();
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    let count = lines.len() as u32;
    let prefix = if added { '+' } else { '-' };
    let hunk = DiffHunk {
        old_start: if added { 0 } else { 1 },
        old_lines: if added { 0 } else { count },
        new_start: if added { 1 } else { 0 },
        new_lines: if added { count } else { 0 },
        lines: lines
            .iter()
            .take(MAX_LINES)
            .map(|line| format!("{prefix}{}", clean(line)))
            .collect(),
    };
    Parsed {
        added: if added { count } else { 0 },
        removed: if added { 0 } else { count },
        hunks: vec![hunk],
    }
}

fn parse_range(spec: &str) -> Option<(u32, u32)> {
    let (start, len) = match spec.split_once(',') {
        Some((start, len)) => (start, len.parse().ok()?),
        None => (spec, 1),
    };
    Some((start.parse().ok()?, len))
}

fn parse_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = line.strip_prefix("@@ ")?;
    let mut parts = rest.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let (old_start, old_lines) = parse_range(old)?;
    let (new_start, new_lines) = parse_range(new)?;
    Some((old_start, old_lines, new_start, new_lines))
}

struct Open {
    hunk: DiffHunk,
    old_left: u32,
    new_left: u32,
}

pub fn unified(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    let mut open: Option<Open> = None;
    let mut emitted = 0usize;
    for raw in text.split('\n') {
        let line = clean(raw);
        if let Some((old_start, old_lines, new_start, new_lines)) = parse_header(line) {
            if let Some(done) = open.take() {
                parsed.hunks.push(done.hunk);
            }
            open = Some(Open {
                hunk: DiffHunk {
                    old_start,
                    old_lines,
                    new_start,
                    new_lines,
                    lines: Vec::new(),
                },
                old_left: old_lines,
                new_left: new_lines,
            });
            continue;
        }
        let Some(current) = open.as_mut() else {
            continue;
        };
        if current.old_left == 0 && current.new_left == 0 {
            if let Some(done) = open.take() {
                parsed.hunks.push(done.hunk);
            }
            continue;
        }
        let rendered = match line.chars().next() {
            Some('+') => {
                current.new_left = current.new_left.saturating_sub(1);
                parsed.added += 1;
                line.to_owned()
            }
            Some('-') => {
                current.old_left = current.old_left.saturating_sub(1);
                parsed.removed += 1;
                line.to_owned()
            }
            Some('\\') => continue,
            Some(' ') => {
                current.old_left = current.old_left.saturating_sub(1);
                current.new_left = current.new_left.saturating_sub(1);
                line.to_owned()
            }
            None => {
                current.old_left = current.old_left.saturating_sub(1);
                current.new_left = current.new_left.saturating_sub(1);
                " ".to_owned()
            }
            Some(_) => {
                current.old_left = current.old_left.saturating_sub(1);
                current.new_left = current.new_left.saturating_sub(1);
                format!(" {line}")
            }
        };
        if emitted < MAX_LINES {
            current.hunk.lines.push(rendered);
            emitted += 1;
        }
    }
    if let Some(done) = open.take() {
        parsed.hunks.push(done.hunk);
    }
    parsed.hunks.retain(|h| !h.lines.is_empty());
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn added_file_contents_become_one_hunk() {
        let parsed = contents("a\nb\n", true);
        assert_eq!(parsed.added, 2);
        assert_eq!(parsed.removed, 0);
        assert_eq!(
            parsed.hunks,
            vec![DiffHunk {
                old_start: 0,
                old_lines: 0,
                new_start: 1,
                new_lines: 2,
                lines: vec!["+a".into(), "+b".into()],
            }]
        );
        let deleted = contents("x", false);
        assert_eq!(deleted.removed, 1);
        assert_eq!(deleted.hunks[0].lines, vec!["-x".to_owned()]);
        assert_eq!(deleted.hunks[0].old_start, 1);
        assert_eq!(contents("", true), Parsed::default());
    }

    #[test]
    fn unified_diff_with_headers_and_two_hunks() {
        let text = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n@@ -10,2 +10,3 @@\n x\n+y\n z\n\\ No newline at end of file\n";
        let parsed = unified(text);
        assert_eq!(parsed.added, 2);
        assert_eq!(parsed.removed, 1);
        assert_eq!(parsed.hunks.len(), 2);
        assert_eq!(
            parsed.hunks[0].lines,
            vec![" a".to_owned(), "-b".into(), "+B".into(), " c".into()]
        );
        assert_eq!(
            (parsed.hunks[1].old_start, parsed.hunks[1].new_lines),
            (10, 3)
        );
    }

    #[test]
    fn hunk_only_diff_and_plus_lines_that_look_like_headers() {
        let parsed = unified("@@ -1 +1,2 @@\n-old\n+++new\n+tail\n");
        assert_eq!(parsed.added, 2);
        assert_eq!(parsed.removed, 1);
        assert_eq!(parsed.hunks[0].lines[1], "+++new");
    }

    #[test]
    fn change_bodies_follow_change_kind() {
        let cwd = PathBuf::from("/work/repo");
        let add = change_body(
            &json!({ "path": "/work/repo/new.txt", "kind": { "type": "add" }, "diff": "hello\n" }),
            &cwd,
        )
        .unwrap();
        assert_eq!(
            add,
            ItemBody::EditDiff {
                action: ActionCode::Create,
                path: "new.txt".into(),
                new_path: None,
                added: 1,
                removed: 0,
                hunks: contents("hello\n", true).hunks,
            }
        );
        let moved = change_body(
            &json!({
                "path": "/work/repo/a.rs",
                "kind": { "type": "update", "move_path": "/work/repo/b.rs" },
                "diff": "@@ -1 +1 @@\n-x\n+y\n"
            }),
            &cwd,
        )
        .unwrap();
        match moved {
            ItemBody::EditDiff {
                action,
                path,
                new_path,
                added,
                removed,
                ..
            } => {
                assert_eq!(action, ActionCode::Move);
                assert_eq!(path, "a.rs");
                assert_eq!(new_path.as_deref(), Some("b.rs"));
                assert_eq!((added, removed), (1, 1));
            }
            other => panic!("unexpected {other:?}"),
        }
        let edit = change_body(
            &json!({
                "path": "/elsewhere/c.rs",
                "kind": { "type": "update", "move_path": null },
                "diff": "@@ -1 +1 @@\n-x\n+y\n"
            }),
            &cwd,
        )
        .unwrap();
        assert!(matches!(
            edit,
            ItemBody::EditDiff { action: ActionCode::Edit, ref path, .. } if path == "/elsewhere/c.rs"
        ));
        let delete = change_body(
            &json!({ "path": "/work/repo/old", "kind": { "type": "delete" }, "diff": "a\nb" }),
            &cwd,
        )
        .unwrap();
        assert!(matches!(
            delete,
            ItemBody::EditDiff {
                action: ActionCode::Delete,
                removed: 2,
                ..
            }
        ));
    }

    #[test]
    fn action_for_several_kinds() {
        use ChangeKind::*;
        assert_eq!(kinds_action(&[Add, Add]), ActionCode::Create);
        assert_eq!(kinds_action(&[Add, Update]), ActionCode::Edit);
        assert_eq!(kinds_action(&[Update, Delete]), ActionCode::Delete);
        assert_eq!(kinds_action(&[Move]), ActionCode::Move);
        assert_eq!(kinds_action(&[]), ActionCode::Edit);
    }
}
