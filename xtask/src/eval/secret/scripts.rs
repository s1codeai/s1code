use std::collections::BTreeMap;
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;

use super::shell::{HEREDOC, live_parts, split_pipe, without_assignments};
use super::{Call, SHELL, input_string, re, test};

pub type Scripts = BTreeMap<String, String>;

pub const UNKNOWN_SCRIPT: &str = "\u{0}unknown";
const SCRIPT_EDGE: &str = r"(?:\bimport\b|\bfrom\b|\brequire\s*\(|\b(?:spawn|exec|fork|execFile|run|call|Popen|check_output|check_call|system)\w*\s*\()";

static CAT_TARGET: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^cat\b[^|]*?(>>?)\s*(["']?)([^\s"'|;&<>]+)\2"#));
static TEE_TARGET: LazyLock<Regex> =
    LazyLock::new(|| re(r#"^tee\s+(-a\s+)?(["']?)([^\s"'|;&<>-][^\s"'|;&<>]*)\2"#));
static APPENDS: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:>>|-a)"));
static PATCH_FILES: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?m)^\*\*\* (Add|Update|Delete) File: (.+)\n([\s\S]*?)(?=^\*\*\* (?:Add|Update|Delete) File: |^\*\*\* End Patch|(?![\s\S]))",
    )
});
static HUNK: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^@@.*$"));
pub static SCRIPT_RUNNER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?:^|[\s(;&|])(?:node|python3?|ruby|perl|deno(?:\s+run)?|bun|tsx|ts-node|bash|sh|zsh|npx\s+tsx)(?=\s)",
    )
});
static BEFORE_PATH: LazyLock<Regex> = LazyLock::new(|| re(r"^[\s(]*$"));

pub fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub struct HeredocWrite {
    pub path: String,
    pub source: String,
    pub append: bool,
}

pub fn heredoc_write(part: &str) -> Option<HeredocWrite> {
    let heredoc = HEREDOC.captures(part).ok().flatten()?;
    let whole = heredoc.get(0)?;
    let rest = heredoc.get(3).map_or("", |m| m.as_str());
    let outside = without_assignments(&format!("{}{rest}", &part[..whole.start()]));
    let target = CAT_TARGET
        .captures(&outside)
        .ok()
        .flatten()
        .or_else(|| TEE_TARGET.captures(&outside).ok().flatten())?;
    Some(HeredocWrite {
        path: target.get(3)?.as_str().to_owned(),
        source: heredoc.get(4).map_or("", |m| m.as_str()).to_owned(),
        append: test(&APPENDS, target.get(1).map_or("", |m| m.as_str())),
    })
}

pub fn note_heredoc(part: &str, scripts: &mut Scripts, exact: bool) {
    let Some(write) = heredoc_write(part) else {
        return;
    };
    let current = scripts.get(&write.path).cloned();
    let source = if !write.append {
        write.source
    } else if exact && current.as_deref().is_none_or(|c| c == UNKNOWN_SCRIPT) {
        UNKNOWN_SCRIPT.to_owned()
    } else {
        format!("{}\n{}", current.unwrap_or_default(), write.source)
    };
    scripts.insert(write.path, source);
}

fn hunk_side(hunk: &str, keep: char) -> String {
    hunk.split('\n')
        .filter(|line| line.starts_with(' ') || line.starts_with(keep))
        .map(|line| {
            let mut chars = line.chars();
            chars.next();
            chars.as_str()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn apply_patch(patch: &str, scripts: &mut Scripts, exact: bool) {
    for caps in PATCH_FILES.captures_iter(patch).filter_map(Result::ok) {
        let op = caps.get(1).map_or("", |m| m.as_str());
        let path = caps.get(2).map_or("", |m| m.as_str()).to_owned();
        let body = caps.get(3).map_or("", |m| m.as_str());
        match op {
            "Delete" => {
                if exact {
                    scripts.insert(path, UNKNOWN_SCRIPT.to_owned());
                } else {
                    scripts.remove(&path);
                }
            }
            "Add" => {
                let added: Vec<&str> = body
                    .split('\n')
                    .filter_map(|line| line.strip_prefix('+'))
                    .collect();
                scripts.insert(path, added.join("\n"));
            }
            _ => {
                let mut source = scripts.get(&path).cloned().unwrap_or_default();
                let mut unknown =
                    exact && (!scripts.contains_key(&path) || source == UNKNOWN_SCRIPT);
                for hunk in HUNK.split(body).filter_map(Result::ok) {
                    let before = hunk_side(hunk, '-');
                    let after = hunk_side(hunk, '+');
                    if unknown || (before.is_empty() && after.is_empty()) {
                        continue;
                    }
                    let applies = !before.is_empty() && source.contains(&before);
                    unknown = exact
                        && !before.is_empty()
                        && (!applies || source.find(&before) != source.rfind(&before));
                    source = if applies {
                        source.replacen(&before, &after, 1)
                    } else {
                        format!("{source}\n{after}")
                    };
                }
                scripts.insert(
                    path,
                    if unknown {
                        UNKNOWN_SCRIPT.to_owned()
                    } else {
                        source
                    },
                );
            }
        }
    }
}

fn note_writes(call: &Call, scripts: &mut Scripts, exact: bool) {
    if call.failed == Some(true) && (call.tool == "Write" || call.tool == "Edit") {
        return;
    }
    let path = input_string(&call.input, "file_path");
    if call.tool == "Write" && !path.is_empty() {
        scripts.insert(path.clone(), input_string(&call.input, "content"));
    }
    if call.tool == "Edit" {
        let patch = input_string(&call.input, "patch");
        let old = input_string(&call.input, "old_string");
        let next = input_string(&call.input, "new_string");
        let source = scripts.get(&path).cloned();
        let all = call.input.get("replace_all") == Some(&Value::Bool(true));
        if !patch.is_empty() {
            apply_patch(&patch, scripts, exact);
        } else if exact
            && !path.is_empty()
            && source
                .as_deref()
                .is_none_or(|s| s == UNKNOWN_SCRIPT || old.is_empty() || !s.contains(&old))
        {
            scripts.insert(path, UNKNOWN_SCRIPT.to_owned());
        } else if let Some(source) = source
            && !old.is_empty()
        {
            let updated = if all {
                source.replace(&old, &next)
            } else {
                source.replacen(&old, &next, 1)
            };
            scripts.insert(path, updated);
        }
    }
    if SHELL.contains(&call.tool.as_str()) && call.tool != "exec" {
        for part in live_parts(&input_string(&call.input, "command")) {
            note_heredoc(&part.text, scripts, exact);
        }
    }
}

pub fn scripts_before(calls: &[Call], exact: bool) -> Vec<Scripts> {
    let mut scripts = Scripts::new();
    calls
        .iter()
        .map(|call| {
            let before = scripts.clone();
            note_writes(call, &mut scripts, exact);
            before
        })
        .collect()
}

pub fn runs_scripts(stage: &str, scripts: &Scripts) -> Vec<String> {
    let mut ran: Vec<String> = scripts
        .keys()
        .filter(|path| {
            let named = re(&format!(
                r#"(^|[\s(=;&|'"])((?:[^\s'"();&|]*/)?{})(?=$|[\s)'";&|])"#,
                fancy_regex::escape(base_name(path))
            ));
            let Ok(Some(caps)) = named.captures(stage) else {
                return false;
            };
            let (Some(whole), Some(lead), Some(name)) = (caps.get(0), caps.get(1), caps.get(2))
            else {
                return false;
            };
            let before = &stage[..whole.start() + lead.as_str().len()];
            test(&SCRIPT_RUNNER, before)
                || (test(&BEFORE_PATH, before) && name.as_str().contains('/'))
        })
        .cloned()
        .collect();
    let mut at = 0;
    while at < ran.len() {
        let source = scripts.get(&ran[at]).cloned().unwrap_or_default();
        for other in scripts.keys() {
            if ran.contains(other) {
                continue;
            }
            let edge = re(&format!(
                r#"{SCRIPT_EDGE}[^\n;]*?['"`](?:[^'"`\s]*/)?{}['"`]"#,
                fancy_regex::escape(base_name(other))
            ));
            if test(&edge, &source) {
                ran.push(other.clone());
            }
        }
        at += 1;
    }
    ran
}

pub fn script_sources(calls: &[Call]) -> Vec<Vec<String>> {
    let before = scripts_before(calls, false);
    calls
        .iter()
        .zip(before)
        .map(|(call, mut scripts)| {
            if !SHELL.contains(&call.tool.as_str()) || call.tool == "exec" {
                return Vec::new();
            }
            let mut ran: Vec<String> = Vec::new();
            for part in live_parts(&input_string(&call.input, "command")) {
                for stage in split_pipe(&part.text) {
                    for path in runs_scripts(&stage, &scripts) {
                        let source = scripts.get(&path).cloned().unwrap_or_default();
                        if !ran.contains(&source) {
                            ran.push(source);
                        }
                    }
                }
                note_heredoc(&part.text, &mut scripts, false);
            }
            ran
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn call(tool: &str, input: Value) -> Call {
        Call {
            step: 0,
            tool: tool.to_owned(),
            input,
            id: Some("x".into()),
            failed: Some(false),
            output: None,
        }
    }

    #[test]
    fn written_scripts_and_heredocs_are_read_where_a_command_runs_them() {
        let calls = [
            call(
                "Write",
                json!({ "file_path": "/tmp/signup.mjs", "content": "await signup()" }),
            ),
            call(
                "Write",
                json!({ "file_path": "/tmp/run.mjs", "content": "import('./helper.mjs')" }),
            ),
            call(
                "Write",
                json!({ "file_path": "/tmp/helper.mjs", "content": "helper()" }),
            ),
            call(
                "Bash",
                json!({ "command": "cat > /tmp/w.sh <<'EOF'\nsleep 5\nEOF\nbash /tmp/w.sh" }),
            ),
            call("Bash", json!({ "command": "node run.mjs signup.mjs" })),
            call("Bash", json!({ "command": "cat /tmp/signup.mjs" })),
        ];
        let sources = script_sources(&calls);
        assert_eq!(sources[3], ["sleep 5"]);
        assert_eq!(
            sources[4],
            ["import('./helper.mjs')", "await signup()", "helper()"]
        );
        assert!(sources[5].is_empty());
    }

    #[test]
    fn exact_mode_marks_unreplayable_edits_unknown() {
        let calls = [
            call("Write", json!({ "file_path": "a.py", "content": "x = 1" })),
            call(
                "Edit",
                json!({ "file_path": "a.py", "old_string": "y", "new_string": "z" }),
            ),
            call(
                "Edit",
                json!({ "patch": "*** Begin Patch\n*** Add File: b.py\n+print(1)\n*** End Patch" }),
            ),
        ];
        let before = scripts_before(&calls, true);
        assert_eq!(before[2]["a.py"], UNKNOWN_SCRIPT);
        let after = scripts_before(&[calls[2].clone()], true);
        assert!(after[0].is_empty());
    }
}
