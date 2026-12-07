use std::collections::BTreeSet;
use std::path::PathBuf;

use s1_daemon::mcp::catalog;
use serde_json::Value;

const NOT_MOUNTED: &[&str] = &[
    "s1_environment_link",
    "s1_environment_links",
    "s1_environment_unlink",
    "s1_thread_handoff",
    "link_pull_request",
    "watch_pull_request",
];

const NATIVE: &[&str] = &[
    "Agent",
    "Task",
    "Bash",
    "Read",
    "Write",
    "Edit",
    "Grep",
    "Glob",
    "spawn_agent",
    "shell",
    "ToolSearch",
];

fn cases() -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../evals/mcp-tool-use/cases");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "ndjson") {
            for line in std::fs::read_to_string(&path)
                .unwrap()
                .lines()
                .filter(|line| !line.trim().is_empty())
            {
                let case: Value = serde_json::from_str(line).unwrap();
                out.push((
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    case,
                ));
            }
        }
    }
    out
}

fn tools(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(tool)) = map.get("tool") {
                out.extend(tool.split('|').map(str::to_owned));
            }
            map.values().for_each(|child| tools(child, out));
        }
        Value::Array(items) => items.iter().for_each(|child| tools(child, out)),
        _ => {}
    }
}

#[test]
fn ported_cases_name_only_known_tools() {
    let cases = cases();
    assert_eq!(cases.len(), 84);
    let defined: BTreeSet<String> = catalog::definitions()
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    for (file, case) in &cases {
        let id = case["id"].as_str().unwrap_or_default();
        assert!(
            !case.to_string().contains("\"t3_"),
            "{file} {id} still names a t3_ tool"
        );
        let mut named = BTreeSet::new();
        tools(case, &mut named);
        for tool in named {
            let known = defined.contains(&tool)
                || NOT_MOUNTED.contains(&tool.as_str())
                || NATIVE.contains(&tool.as_str())
                || tool.starts_with("mcp__");
            assert!(known, "{file} {id} names unknown tool {tool}");
        }
    }
}
