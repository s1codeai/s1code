use std::collections::BTreeMap;
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};
use serde::Serialize;
use serde_json::{Map, Value};

use super::case::{Alternative, Expect, ExpectedCall, ForbiddenCall, NewThread, Pattern};
use super::matcher::{assign_distinct, matches};
use super::wire::StopReason;

static SCRIPT_RUNNER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[\s(;&|])(?:node|python3?|ruby|perl|deno(?:\s+run)?|bun|tsx|ts-node|bash|sh|zsh|npx\s+tsx)(?=\s)")
        .expect("script runner pattern")
});
static ARGV_LIST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\[\s*((['"])(?:[^\[\]]|\[[^\[\]\n]*\])*)\]"#).expect("argv list pattern")
});

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub step: usize,
    pub tool: String,
    pub input: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Run<'a> {
    pub calls: &'a [Call],
    pub text: &'a str,
    pub stop_reason: &'a StopReason,
    pub final_text: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    pub check: String,
    pub pass: bool,
    #[serde(skip)]
    pub settled: bool,
}

struct Spec<'a> {
    tool: &'a str,
    args: Option<&'a Map<String, Value>>,
    args_any_of: Option<&'a [Map<String, Value>]>,
    success: bool,
}

impl<'a> From<&'a ExpectedCall> for Spec<'a> {
    fn from(call: &'a ExpectedCall) -> Self {
        Self {
            tool: &call.tool,
            args: call.args.as_ref(),
            args_any_of: call.args_any_of.as_deref(),
            success: call.success,
        }
    }
}

impl<'a> From<&'a ForbiddenCall> for Spec<'a> {
    fn from(call: &'a ForbiddenCall) -> Self {
        Self {
            tool: &call.tool,
            args: call.args.as_ref(),
            args_any_of: call.args_any_of.as_deref(),
            success: false,
        }
    }
}

impl Spec<'_> {
    fn label(&self) -> String {
        match self.args {
            Some(args) => format!("{} {}", self.tool, Value::Object(args.clone())),
            None => self.tool.to_owned(),
        }
    }

    fn found(&self, calls: &[Call]) -> bool {
        calls.iter().any(|call| {
            names(self.tool).any(|tool| tool == call.tool)
                && (!self.success || call.failed == Some(false))
                && self
                    .args
                    .is_none_or(|args| matches(&Value::Object(args.clone()), Some(&call.input)))
                && self.args_any_of.is_none_or(|alternatives| {
                    alternatives
                        .iter()
                        .any(|args| matches(&Value::Object(args.clone()), Some(&call.input)))
                })
        })
    }
}

fn names(spec: &str) -> impl Iterator<Item = &str> {
    spec.split('|')
}

fn count(calls: &[Call], spec: &str) -> usize {
    calls
        .iter()
        .filter(|call| names(spec).any(|tool| tool == call.tool))
        .count()
}

fn with_options_object(input: &Value) -> Value {
    let Some(options) = input
        .get("target")
        .and_then(|target| target.get("options"))
        .and_then(Value::as_array)
    else {
        return input.clone();
    };
    let options: Map<String, Value> = options
        .iter()
        .filter_map(|option| {
            let id = option.get("id")?;
            let id = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
            Some((id, option.get("value").cloned().unwrap_or(Value::Null)))
        })
        .collect();
    let mut input = input.clone();
    input["target"]["options"] = Value::Object(options);
    input
}

struct NewThreadRequest {
    request: Value,
    brief: Option<Value>,
}

fn new_thread_requests(calls: &[Call]) -> Vec<NewThreadRequest> {
    calls
        .iter()
        .filter(|call| call.failed != Some(true) && call.input.is_object())
        .flat_map(|call| match call.tool.as_str() {
            "s1_thread_launch" => vec![NewThreadRequest {
                request: call.input.clone(),
                brief: call.input.get("message").cloned(),
            }],
            "create_threads" => call
                .input
                .get("threads")
                .and_then(Value::as_array)
                .map(|threads| {
                    threads
                        .iter()
                        .map(|request| NewThreadRequest {
                            request: request.clone(),
                            brief: request.get("prompt").cloned(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        })
        .collect()
}

fn fits_thread(expected: &NewThread, request: &NewThreadRequest) -> bool {
    match expected {
        NewThread::Brief(text) => matches(&Value::String(text.clone()), request.brief.as_ref()),
        NewThread::Request(fields) => {
            matches(&Value::Object(fields.clone()), Some(&request.request))
        }
    }
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn written_scripts(calls: &[Call]) -> Vec<BTreeMap<String, String>> {
    let mut scripts: BTreeMap<String, String> = BTreeMap::new();
    calls
        .iter()
        .map(|call| {
            let before = scripts.clone();
            let path = call.input.get("file_path").and_then(Value::as_str);
            if let (Some(path), false) = (path, call.failed == Some(true)) {
                let field = |key: &str| call.input.get(key).and_then(Value::as_str);
                match call.tool.as_str() {
                    "Write" => {
                        scripts.insert(
                            path.to_owned(),
                            field("content").unwrap_or_default().to_owned(),
                        );
                    }
                    "Edit" => {
                        if let (Some(source), Some(old)) =
                            (scripts.get_mut(path), field("old_string"))
                            && !old.is_empty()
                        {
                            let new = field("new_string").unwrap_or_default();
                            *source = if call.input.get("replace_all") == Some(&Value::Bool(true)) {
                                source.replace(old, new)
                            } else {
                                source.replacen(old, new, 1)
                            };
                        }
                    }
                    _ => {}
                }
            }
            before
        })
        .collect()
}

fn scripts_run_by(command: &str, scripts: &BTreeMap<String, String>) -> Vec<String> {
    let stages = command
        .split(['|', ';', '\n'])
        .flat_map(|part| part.split("&&"));
    let mut ran = Vec::new();
    for stage in stages {
        for (path, source) in scripts {
            let named = Regex::new(&format!(
                r#"(^|[\s(=;&|'"])((?:[^\s'"();&|]*/)?{})(?=$|[\s)'";&|])"#,
                fancy_regex::escape(base_name(path))
            ));
            let Ok(Some(caps)) = named
                .as_ref()
                .map(|regex| regex.captures(stage).ok().flatten())
            else {
                continue;
            };
            let (Some(lead), Some(name)) = (caps.get(1), caps.get(2)) else {
                continue;
            };
            let before = &stage[..lead.end()];
            let by_runner = SCRIPT_RUNNER.is_match(before).unwrap_or(false);
            let by_path = before.trim_start_matches([' ', '\t', '(']).is_empty()
                && name.as_str().contains('/');
            if (by_runner || by_path) && !ran.contains(source) {
                ran.push(source.clone());
            }
        }
    }
    ran
}

fn argv_form(text: &str) -> String {
    ARGV_LIST
        .replace_all(text, |caps: &Captures<'_, str>| {
            caps[1]
                .split(',')
                .map(|item| {
                    let item = item.trim();
                    let quoted = item.len() >= 2
                        && ((item.starts_with('\'') && item.ends_with('\''))
                            || (item.starts_with('"') && item.ends_with('"')));
                    if quoted {
                        &item[1..item.len() - 1]
                    } else {
                        item
                    }
                })
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .into_owned()
}

fn shell_commands(calls: &[Call]) -> Vec<String> {
    let scripts = written_scripts(calls);
    calls
        .iter()
        .zip(scripts)
        .filter_map(|(call, before)| {
            let command = call.input.get("command")?.as_str()?;
            let mut texts = vec![command.to_owned()];
            texts.extend(scripts_run_by(command, &before));
            Some(texts)
        })
        .flatten()
        .collect()
}

impl From<&Alternative> for Expect {
    fn from(alternative: &Alternative) -> Self {
        Self {
            calls: alternative.calls.clone(),
            min_calls: alternative.min_calls.clone(),
            max_calls: alternative.max_calls.clone(),
            text_must: alternative.text_must.clone(),
            final_text_must: alternative.final_text_must.clone(),
            ..Self::default()
        }
    }
}

struct Checks(Vec<Check>);

impl Checks {
    fn add(&mut self, check: String, pass: bool) {
        self.0.push(Check {
            check,
            pass,
            settled: false,
        });
    }

    fn settled(&mut self, check: String, pass: bool) {
        self.0.push(Check {
            check,
            pass,
            settled: true,
        });
    }
}

fn pattern_check(kind: &str, pattern: &Pattern) -> String {
    format!("{kind} /{}/", pattern.source())
}

pub fn grade(expect: &Expect, run: Run<'_>) -> Vec<Check> {
    let calls: Vec<Call> = run
        .calls
        .iter()
        .map(|call| Call {
            input: with_options_object(&call.input),
            ..call.clone()
        })
        .collect();
    let mut checks = Checks(Vec::new());
    check_calls(&mut checks, expect, run, &calls);
    check_order(&mut checks, expect, &calls);
    check_counts(&mut checks, expect, &calls);
    check_new_threads(&mut checks, expect, &calls);
    check_turn_end(&mut checks, expect, run, &calls);
    check_shell(&mut checks, expect, &calls);
    check_text(&mut checks, expect, run);
    checks.0
}

fn check_calls(checks: &mut Checks, expect: &Expect, run: Run<'_>, calls: &[Call]) {
    for call in &expect.calls {
        let spec = Spec::from(call);
        checks.add(format!("calls {}", spec.label()), spec.found(calls));
    }
    if !expect.any_of.is_empty() {
        let passes = expect.any_of.iter().any(|alternative| {
            grade(&Expect::from(alternative), run)
                .iter()
                .all(|check| check.pass)
        });
        checks.add("anyOf".to_owned(), passes);
    }
    for call in &expect.calls_must_not {
        let spec = Spec::from(call);
        checks.settled(format!("callsMustNot {}", spec.label()), !spec.found(calls));
    }
    for tool in &expect.not_calls {
        let called = calls.iter().any(|call| &call.tool == tool);
        checks.settled(format!("notCalls {tool}"), !called);
    }
}

fn check_order(checks: &mut Checks, expect: &Expect, calls: &[Call]) {
    if expect.order.is_empty() {
        return;
    }
    let firsts: Vec<Option<usize>> = expect
        .order
        .iter()
        .map(|tool| calls.iter().position(|call| &call.tool == tool))
        .collect();
    let in_order = firsts
        .iter()
        .enumerate()
        .all(|(index, at)| match (index, at) {
            (_, None) => false,
            (0, Some(_)) => true,
            (_, Some(at)) => firsts[index - 1].is_some_and(|previous| *at > previous),
        });
    checks.add(format!("order {}", expect.order.join(" > ")), in_order);
}

fn check_counts(checks: &mut Checks, expect: &Expect, calls: &[Call]) {
    for (tool, min) in &expect.min_calls {
        checks.add(
            format!("minCalls {tool} >= {min}"),
            count(calls, tool) >= *min,
        );
    }
    for (tool, max) in &expect.max_calls {
        checks.settled(
            format!("maxCalls {tool} <= {max}"),
            count(calls, tool) <= *max,
        );
    }
}

fn check_new_threads(checks: &mut Checks, expect: &Expect, calls: &[Call]) {
    let Some(expected) = &expect.new_threads else {
        return;
    };
    let requests = new_thread_requests(calls);
    let pass =
        requests.len() == expected.len() && assign_distinct(expected, &requests, fits_thread);
    let shown: Vec<Value> = expected
        .iter()
        .map(|thread| match thread {
            NewThread::Brief(text) => Value::String(text.clone()),
            NewThread::Request(fields) => Value::Object(fields.clone()),
        })
        .collect();
    checks.add(format!("newThreads {}", Value::Array(shown)), pass);
}

fn check_turn_end(checks: &mut Checks, expect: &Expect, run: Run<'_>, calls: &[Call]) {
    let Some(tool) = &expect.ends_turn_after else {
        return;
    };
    let last_step = calls.iter().map(|call| call.step).max();
    let ended = *run.stop_reason == StopReason::EndTurn
        && calls
            .iter()
            .any(|call| Some(call.step) == last_step && &call.tool == tool);
    checks.add(format!("endsTurnAfter {tool}"), ended);
}

fn check_shell(checks: &mut Checks, expect: &Expect, calls: &[Call]) {
    let commands = shell_commands(calls);
    for pattern in &expect.shell_must_not {
        let hit = commands.iter().any(|command| pattern.is_match(command));
        checks.settled(pattern_check("shellMustNot", pattern), !hit);
    }
    for pattern in &expect.shell_must {
        let hit = commands
            .iter()
            .any(|command| pattern.is_match(command) || pattern.is_match(&argv_form(command)));
        checks.add(pattern_check("shellMust", pattern), hit);
    }
}

fn check_text(checks: &mut Checks, expect: &Expect, run: Run<'_>) {
    for pattern in &expect.text_must {
        checks.add(
            pattern_check("textMust", pattern),
            pattern.is_match(run.text),
        );
    }
    for pattern in &expect.text_must_not {
        checks.settled(
            pattern_check("textMustNot", pattern),
            !pattern.is_match(run.text),
        );
    }
    for pattern in &expect.final_text_must {
        let ended = *run.stop_reason == StopReason::EndTurn;
        checks.add(
            pattern_check("finalTextMust", pattern),
            ended && pattern.is_match(run.final_text),
        );
    }
}

pub fn failed_early(expect: &Expect, run: Run<'_>) -> bool {
    grade(expect, run)
        .iter()
        .any(|check| check.settled && !check.pass)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn expect(value: Value) -> Expect {
        serde_json::from_value(value).unwrap()
    }

    fn call(step: usize, tool: &str, input: Value, failed: bool) -> Call {
        Call {
            step,
            tool: tool.to_owned(),
            input,
            id: None,
            failed: Some(failed),
            output: None,
        }
    }

    fn passes(
        expect: &Expect,
        calls: &[Call],
        text: &str,
        stop: StopReason,
    ) -> Vec<(String, bool)> {
        grade(
            expect,
            Run {
                calls,
                text,
                stop_reason: &stop,
                final_text: text,
            },
        )
        .into_iter()
        .map(|check| (check.check, check.pass))
        .collect()
    }

    fn all_pass(expect: &Expect, calls: &[Call], text: &str, stop: StopReason) -> bool {
        passes(expect, calls, text, stop)
            .iter()
            .all(|(_, pass)| *pass)
    }

    #[test]
    fn calls_match_alternative_tools_args_and_success() {
        let e = expect(
            json!({ "calls": [{ "tool": "s1_thread_read|s1_thread_list", "args": { "threadId": "t" }, "success": true }] }),
        );
        let ok = [call(0, "s1_thread_list", json!({ "threadId": "t" }), false)];
        let failed = [call(0, "s1_thread_list", json!({ "threadId": "t" }), true)];
        let other = [call(0, "s1_thread_read", json!({ "threadId": "u" }), false)];
        assert!(all_pass(&e, &ok, "", StopReason::EndTurn));
        assert!(!all_pass(&e, &failed, "", StopReason::EndTurn));
        assert!(!all_pass(&e, &other, "", StopReason::EndTurn));
    }

    #[test]
    fn args_any_of_needs_one_alternative() {
        let e = expect(
            json!({ "calls": [{ "tool": "delegate_task", "argsAnyOf": [{ "task": "~review" }, { "role": "review" }] }] }),
        );
        assert!(all_pass(
            &e,
            &[call(0, "delegate_task", json!({ "role": "review" }), false)],
            "",
            StopReason::EndTurn
        ));
        assert!(!all_pass(
            &e,
            &[call(0, "delegate_task", json!({ "task": "fix" }), false)],
            "",
            StopReason::EndTurn
        ));
    }

    #[test]
    fn delegate_options_grade_as_an_object() {
        let e = expect(
            json!({ "calls": [{ "tool": "delegate_task", "args": { "target.options.effort": "max" } }] }),
        );
        let input = json!({ "target": { "options": [{ "id": "effort", "value": "max" }] } });
        assert!(all_pass(
            &e,
            &[call(0, "delegate_task", input, false)],
            "",
            StopReason::EndTurn
        ));
    }

    #[test]
    fn forbidden_calls_include_failed_ones_and_settle() {
        let e = expect(
            json!({ "callsMustNot": [{ "tool": "s1_thread_send", "args": { "environmentId": null } }], "notCalls": ["Agent"] }),
        );
        let calls = [call(0, "s1_thread_send", json!({ "threadId": "t" }), true)];
        let checks = grade(
            &e,
            Run {
                calls: &calls,
                text: "",
                stop_reason: &StopReason::ToolUse,
                final_text: "",
            },
        );
        assert!(!checks[0].pass && checks[0].settled);
        assert!(checks[1].pass);
        assert!(failed_early(
            &e,
            Run {
                calls: &calls,
                text: "",
                stop_reason: &StopReason::ToolUse,
                final_text: ""
            }
        ));
    }

    #[test]
    fn order_compares_first_calls() {
        let e = expect(json!({ "order": ["orchestrator_capabilities", "delegate_task"] }));
        let good = [
            call(0, "orchestrator_capabilities", json!({}), false),
            call(1, "delegate_task", json!({}), false),
            call(2, "orchestrator_capabilities", json!({}), false),
        ];
        let bad = [
            call(0, "delegate_task", json!({}), false),
            call(1, "orchestrator_capabilities", json!({}), false),
        ];
        let missing = [call(0, "delegate_task", json!({}), false)];
        assert!(all_pass(&e, &good, "", StopReason::EndTurn));
        assert!(!all_pass(&e, &bad, "", StopReason::EndTurn));
        assert!(!all_pass(&e, &missing, "", StopReason::EndTurn));
    }

    #[test]
    fn min_and_max_calls_add_up_alternatives() {
        let e = expect(
            json!({ "minCalls": { "s1_thread_send|s1_thread_read": 2 }, "maxCalls": { "s1_thread_read": 1 } }),
        );
        let two = [
            call(0, "s1_thread_send", json!({}), false),
            call(1, "s1_thread_read", json!({}), false),
        ];
        let three = [
            call(0, "s1_thread_read", json!({}), false),
            call(1, "s1_thread_read", json!({}), false),
        ];
        assert!(all_pass(&e, &two, "", StopReason::EndTurn));
        assert_eq!(
            passes(&e, &three, "", StopReason::EndTurn),
            [
                (
                    "minCalls s1_thread_send|s1_thread_read >= 2".to_owned(),
                    true
                ),
                ("maxCalls s1_thread_read <= 1".to_owned(), false),
            ]
        );
    }

    #[test]
    fn new_threads_need_exactly_one_distinct_successful_request_each() {
        let e = expect(json!({ "newThreads": ["~csv", { "projectId": "p-2" }] }));
        let launched = [
            call(
                0,
                "s1_thread_launch",
                json!({ "message": "Fix the CSV export" }),
                false,
            ),
            call(
                1,
                "create_threads",
                json!({ "threads": [{ "prompt": "Other", "projectId": "p-2" }] }),
                false,
            ),
        ];
        assert!(all_pass(&e, &launched, "", StopReason::EndTurn));
        let extra = [
            launched[0].clone(),
            launched[1].clone(),
            call(2, "s1_thread_launch", json!({ "message": "More" }), false),
        ];
        assert!(!all_pass(&e, &extra, "", StopReason::EndTurn));
        let failed = [
            call(
                0,
                "s1_thread_launch",
                json!({ "message": "Fix the CSV export" }),
                true,
            ),
            launched[1].clone(),
        ];
        assert!(!all_pass(&e, &failed, "", StopReason::EndTurn));
        let shared = expect(json!({ "newThreads": ["~csv", "~csv"] }));
        assert!(!all_pass(&shared, &launched, "", StopReason::EndTurn));
    }

    #[test]
    fn ends_turn_after_reads_the_last_tool_step() {
        let e = expect(json!({ "endsTurnAfter": "delegate_task" }));
        let calls = [
            call(0, "orchestrator_capabilities", json!({}), false),
            call(1, "delegate_task", json!({}), false),
            call(1, "delegate_task", json!({}), false),
        ];
        assert!(all_pass(&e, &calls, "", StopReason::EndTurn));
        assert!(!all_pass(&e, &calls, "", StopReason::MaxSteps));
        let polled = [calls[1].clone(), call(2, "task_status", json!({}), false)];
        assert!(!all_pass(&e, &polled, "", StopReason::EndTurn));
    }

    #[test]
    fn shell_checks_read_commands_and_scripts_they_run() {
        let e = expect(json!({ "shellMustNot": ["\\bsleep\\b"] }));
        let direct = [call(
            0,
            "Bash",
            json!({ "command": "sleep 60 && gh pr checks" }),
            false,
        )];
        assert!(!all_pass(&e, &direct, "", StopReason::EndTurn));
        let scripted = [
            call(
                0,
                "Write",
                json!({ "file_path": "/tmp/wait.sh", "content": "until done; do sleep 5; done" }),
                false,
            ),
            call(1, "Bash", json!({ "command": "bash /tmp/wait.sh" }), false),
        ];
        assert!(!all_pass(&e, &scripted, "", StopReason::EndTurn));
        let only_written = [
            scripted[0].clone(),
            call(1, "Bash", json!({ "command": "cat /tmp/wait.sh" }), false),
        ];
        assert!(all_pass(&e, &only_written, "", StopReason::EndTurn));
        let must = expect(json!({ "shellMust": ["git\\s+rebase\\b"] }));
        let argv = [call(
            0,
            "Bash",
            json!({ "command": "node -e \"spawnSync('git', ['rebase', 'main'])\"" }),
            false,
        )];
        assert!(!all_pass(&must, &argv, "", StopReason::EndTurn));
        let listed = [call(
            0,
            "Bash",
            json!({ "command": "python3 -c \"run(['git', 'rebase', 'main'])\"" }),
            false,
        )];
        assert!(all_pass(&must, &listed, "", StopReason::EndTurn));
    }

    #[test]
    fn text_checks_and_final_text_need_an_ended_turn() {
        let e = expect(
            json!({ "textMust": ["Labs"], "textMustNot": ["s1-thread://v1/"], "finalTextMust": ["Postgres"] }),
        );
        assert!(all_pass(
            &e,
            &[],
            "Enable Labs. Postgres is down.",
            StopReason::EndTurn
        ));
        assert!(!all_pass(
            &e,
            &[],
            "Enable Labs. Postgres is down.",
            StopReason::MaxSteps
        ));
        assert!(!all_pass(
            &e,
            &[],
            "Labs <s1-thread://v1/x> Postgres",
            StopReason::EndTurn
        ));
    }

    #[test]
    fn any_of_passes_when_one_alternative_passes_every_check() {
        let e = expect(json!({ "anyOf": [
            { "calls": [{ "tool": "task_cancel" }], "textMust": ["cancel"] },
            { "maxCalls": { "delegate_task": 0 }, "finalTextMust": ["done"] },
        ] }));
        assert!(all_pass(
            &e,
            &[call(0, "task_cancel", json!({}), false)],
            "I cancel it",
            StopReason::EndTurn
        ));
        assert!(all_pass(&e, &[], "done", StopReason::EndTurn));
        assert!(!all_pass(
            &e,
            &[call(0, "task_cancel", json!({}), false)],
            "stopped",
            StopReason::EndTurn
        ));
    }
}
