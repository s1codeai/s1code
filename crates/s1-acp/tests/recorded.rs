use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use s1_acp::normalize::{NoContext, ToolCallTracker, normalize_items};
use s1_acp::schema::{SessionNotification, SessionUpdate, ToolCallUpdate};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use serde_json::Value;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../s1-fake-agent/fixtures/recorded")
}

fn replay(name: &str) -> Vec<(ItemStatus, ItemBody)> {
    let text = std::fs::read_to_string(fixtures_dir().join(name)).unwrap();
    let mut tracker = ToolCallTracker::default();
    let mut order: Vec<String> = Vec::new();
    let mut latest: BTreeMap<String, (ItemStatus, ItemBody)> = BTreeMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let frame: Value = serde_json::from_str(line).unwrap();
        if frame["dir"] != "a2c" {
            continue;
        }
        let msg = &frame["msg"];
        let at = frame["t_ms"].as_i64().unwrap_or(0);
        let tracked = match msg["method"].as_str() {
            Some("session/update") => {
                let note: SessionNotification =
                    serde_json::from_value(msg["params"].clone()).unwrap();
                match note.update {
                    SessionUpdate::ToolCall(call) => tracker.on_call(call, at),
                    SessionUpdate::ToolCallUpdate(update) => tracker.on_update(update, at),
                    _ => continue,
                }
            }
            Some("session/request_permission") => {
                let update: ToolCallUpdate =
                    serde_json::from_value(msg["params"]["toolCall"].clone()).unwrap();
                tracker.on_update(update, at)
            }
            _ => continue,
        };
        for (id, status, body) in normalize_items(tracked, &NoContext) {
            let key = id.to_string();
            if !latest.contains_key(&key) {
                order.push(key.clone());
            }
            latest.insert(key, (status, body));
        }
    }
    order
        .into_iter()
        .filter_map(|k| latest.remove(&k))
        .collect()
}

#[test]
fn every_recorded_fixture_normalizes() {
    let mut total = 0;
    for entry in std::fs::read_dir(fixtures_dir()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        for (_, body) in replay(&name) {
            total += 1;
            if let ItemBody::Generic { tool, .. } = &body {
                assert!(!tool.is_empty(), "{name}: generic item without a tool name");
            }
        }
    }
    assert!(total >= 40, "only {total} tool calls seen");
}

fn has(items: &[(ItemStatus, ItemBody)], pred: impl Fn(&ItemStatus, &ItemBody) -> bool) -> bool {
    items.iter().any(|(s, b)| pred(s, b))
}

#[test]
fn codex_execute_streams_terminal_output() {
    let items = replay("codex-execute.jsonl");
    assert!(has(&items, |s, b| matches!(b,
        ItemBody::ExecCommand { command, exit_code: Some(1), output, .. }
            if command == "npm test" && output.head.contains("mul"))
        && *s == ItemStatus::Failed));
}

#[test]
fn claude_execute_parses_exit_code_from_raw_output() {
    let items = replay("claude-execute.jsonl");
    assert!(has(&items, |_, b| matches!(b,
        ItemBody::ExecCommand { command, exit_code: Some(1), .. } if command.contains("npm test"))));
}

#[test]
fn claude_edit_and_create_use_patches() {
    let items = replay("claude-edit-create.jsonl");
    assert!(has(&items, |_, b| matches!(b,
        ItemBody::EditDiff { action: ActionCode::Edit, path, added, removed, .. }
            if path.ends_with("math.js") && *added >= 1 && *removed >= 1)));
    assert!(has(&items, |_, b| matches!(
        b,
        ItemBody::EditDiff {
            action: ActionCode::Create,
            ..
        }
    )));
}

#[test]
fn codex_patch_create_and_delete_are_distinguished() {
    let items = replay("codex-patch-create-delete.jsonl");
    assert!(has(&items, |_, b| matches!(
        b,
        ItemBody::EditDiff {
            action: ActionCode::Create,
            ..
        }
    )));
    assert!(has(&items, |_, b| matches!(
        b,
        ItemBody::EditDiff {
            action: ActionCode::Delete,
            ..
        }
    )));
}

#[test]
fn mcp_probe_is_a_generic_call_on_the_s1_server() {
    for name in ["claude-mcp.jsonl", "codex-mcp.jsonl"] {
        let items = replay(name);
        assert!(
            has(&items, |_, b| matches!(b,
                ItemBody::Generic { tool, target, .. }
                    if tool == "s1_probe" && target.as_deref() == Some("s1"))),
            "{name}"
        );
    }
}

#[test]
fn claude_read_tool_is_a_read() {
    let items = replay("claude-read-search.jsonl");
    assert!(has(&items, |_, b| matches!(
        b,
        ItemBody::ReadSearch {
            action: ActionCode::Read,
            ..
        }
    )));
}

#[test]
fn codex_compound_shell_stays_execute_without_wrapper() {
    let items = replay("codex-read-search.jsonl");
    assert!(has(&items, |_, b| matches!(b,
        ItemBody::ExecCommand { command, .. }
            if command.starts_with("cat src/math.js && rg"))));
}
