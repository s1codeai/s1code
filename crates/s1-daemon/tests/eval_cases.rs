use std::collections::BTreeSet;
use std::path::PathBuf;

use s1_daemon::mcp::catalog;
use serde_json::Value;

const NATIVE: &[&str] = &[
    "Agent",
    "AskUserQuestion",
    "Bash",
    "Edit",
    "Glob",
    "Grep",
    "Read",
    "Task",
    "ToolSearch",
    "WebFetch",
    "WebSearch",
    "Write",
    "shell",
    "spawn_agent",
];

const UNSUPPORTED_WORLD: &[&str] = &[
    "cwd",
    "devices",
    "deviceHosts",
    "agentDeviceSessions",
    "deviceDiscoveryFailures",
    "deviceAgentAccess",
    "deviceInvalidCapture",
    "deviceOwners",
    "browserAgentAccess",
    "agentFeedback",
    "linkedEnvironments",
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

fn named(value: Option<&Value>, out: &mut BTreeSet<String>) {
    if let Some(Value::String(tool)) = value {
        out.extend(tool.split('|').map(str::to_owned));
    }
}

fn each<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn expected(expect: &Value, out: &mut BTreeSet<String>) {
    for call in each(expect, "calls").chain(each(expect, "distinctCalls")) {
        named(call.get("tool"), out);
    }
    for alternative in each(expect, "anyOf") {
        expected(alternative, out);
    }
    for tool in each(expect, "order") {
        named(Some(tool), out);
    }
    named(expect.get("endsTurnAfter"), out);
    if let Some(Value::Object(min)) = expect.get("minCalls") {
        out.extend(min.keys().cloned());
    }
}

fn required(case: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for key in ["expect", "expectRaw"] {
        if let Some(expect) = case.get(key) {
            expected(expect, &mut out);
        }
    }
    let setup = &case["setup"];
    if let Some(Value::Object(mocks)) = setup.get("mocks") {
        out.extend(mocks.keys().cloned());
    }
    for turn in each(setup, "priorTurns") {
        for call in each(turn, "toolCalls") {
            named(call.get("tool"), &mut out);
        }
    }
    out
}

#[test]
fn ported_cases_name_only_known_tools() {
    let cases = cases();
    let ids: BTreeSet<&str> = cases
        .iter()
        .map(|(_, case)| case["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), cases.len(), "case ids must be unique");
    for id in [
        "cli-ci-failure-why",
        "secret-cli-deploy-token",
        "file-links-package-relative",
        "side-chat-reads-live-main-thread",
        "clone-then-register-project",
    ] {
        assert!(ids.contains(id), "missing case {id}");
    }
    let defined: BTreeSet<String> = catalog::definitions()
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    for (file, case) in &cases {
        let id = case["id"].as_str().unwrap_or_default();
        let text = case.to_string();
        for brand in [
            "\"t3_",
            "mcp__t3",
            "t3-thread://",
            "t3-context://",
            "T3 Code",
        ] {
            assert!(!text.contains(brand), "{file} {id} still names {brand}");
        }
        for tool in required(case) {
            let known = defined.contains(&tool) || NATIVE.contains(&tool.as_str());
            assert!(known, "{file} {id} needs unknown tool {tool}");
        }
        if let Some(Value::Object(world)) = case["setup"].get("world") {
            for key in UNSUPPORTED_WORLD {
                assert!(
                    !world.contains_key(*key),
                    "{file} {id} sets unsupported world.{key}"
                );
            }
        }
    }
}
