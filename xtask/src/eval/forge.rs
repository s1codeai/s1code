use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::{Map, Value, json};

use super::case::Case;
use super::matcher::value_text;
use super::sample::{Sample, ShellEntry};

pub const BRANCH_HAS_NO_PR: &str =
    "This thread's branch has no known PR. Pass number, or open one with pull_request_create.";
pub const SUBAGENT_WATCH: &str = "This thread is a subagent, so it cannot watch pull requests. Its parent thread owns the pull request: finish your task and report back instead.";
const DEFAULT_CHECK_LOGS: usize = 5;
const PAGE: usize = 50;
const AT: &str = "2026-10-27T10:00:00Z";

pub const BRANCH_TOOLS: [&str; 7] = [
    "pull_request_read",
    "pull_request_update",
    "pull_request_respond",
    "pull_request_review",
    "pull_request_merge",
    "ci_logs",
    "ci_rerun",
];
const WRITE_TOOLS: [&str; 6] = [
    "pull_request_create",
    "pull_request_update",
    "pull_request_respond",
    "pull_request_review",
    "pull_request_merge",
    "ci_rerun",
];

static PULL_REQUEST_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/pull/\d+/?$").expect("pull request url pattern"));
static GITHUB_REPOSITORY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"github\.com/([^/]+/[^/]+)/pull").expect("github repository pattern")
});
static TRAILING_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+)/?$").expect("trailing number pattern"));
static PULL_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/pull/(\d+)").expect("pull number pattern"));
static HEAD_FLAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"--head[=\s]+["']?([^\s"']+)"#).expect("head flag pattern"));
static FD_REDIRECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s\d?>&\d").expect("fd redirect pattern"));
static SEPARATORS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[;&|\n]+").expect("separator pattern"));
static RESTORE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s--(\s|$)").expect("restore pattern"));
static SWITCH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bgit (?:checkout|switch)\s+(?:-[bcBC]\s+)?([A-Za-z0-9][\w./-]*)\s*$")
        .expect("switch pattern")
});
static PUSH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bgit\s+push\b(.*)").expect("push pattern"));
static PR_CREATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bgh\s+pr\s+create\b").expect("pr create pattern"));
static MOCKED_CREATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(pr|mr) create\b").expect("mocked create pattern"));
static URL_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^\s*(https://github\.com/[^/\s]+/[^/\s]+/pull/\d+)/?\s*$")
        .expect("url line pattern")
});

fn first_group(regex: &Regex, text: &str) -> Option<String> {
    regex
        .captures(text)
        .ok()
        .flatten()
        .and_then(|caps| caps.get(1).map(|m| m.as_str().to_owned()))
}

fn number_of(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub repository: String,
    pub number: u64,
    pub url: String,
}

impl PullRequest {
    pub fn of(repo: &str, input: &Value) -> Self {
        let url = input
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let repository = first_group(&GITHUB_REPOSITORY, &url).unwrap_or_else(|| {
            input
                .get("repository")
                .map_or_else(|| repo.to_owned(), |value| value_text(Some(value)))
        });
        let number = first_group(&TRAILING_NUMBER, &url)
            .and_then(|number| number.parse().ok())
            .or_else(|| number_of(input.get("number")))
            .unwrap_or_default();
        let url = if url.is_empty() {
            format!("https://github.com/{repository}/pull/{number}")
        } else {
            url
        };
        Self {
            repository,
            number,
            url,
        }
    }

    pub fn numbered(repo: &str, number: u64) -> Self {
        Self::of(repo, &json!({ "number": number }))
    }

    pub fn value(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("host".into(), json!("github.com"));
        map.insert("repository".into(), json!(self.repository));
        map.insert("number".into(), json!(self.number));
        map.insert("url".into(), json!(self.url));
        map
    }
}

fn extend(mut base: Map<String, Value>, more: Value) -> Value {
    if let Value::Object(more) = more {
        base.extend(more);
    }
    Value::Object(base)
}

pub fn is_pull_request_url(url: &str) -> bool {
    PULL_REQUEST_URL.is_match(url).unwrap_or(false)
}

fn shell_parts(entry: &ShellEntry) -> Vec<String> {
    let command = entry
        .input
        .get("command")
        .map(|command| value_text(Some(command)))
        .unwrap_or_default();
    let command = FD_REDIRECT.replace_all(&command, "");
    SEPARATORS
        .split(&command)
        .filter_map(Result::ok)
        .map(str::to_owned)
        .collect()
}

fn switched_to(part: &str) -> Option<String> {
    if RESTORE.is_match(part).unwrap_or(false) {
        return None;
    }
    first_group(&SWITCH, part.trim())
}

fn world_branch(case: &Case) -> String {
    case.world().branch.clone().unwrap_or_default()
}

pub fn checked_out_branch(sample: &Sample<'_>) -> String {
    let mut branch = world_branch(sample.case);
    for entry in &sample.shell {
        for part in shell_parts(entry) {
            if let Some(next) = switched_to(&part) {
                branch = next;
            }
        }
    }
    branch
}

fn created_by(entry: &ShellEntry) -> Vec<String> {
    let Some(command) = entry.input.get("command").and_then(Value::as_str) else {
        return Vec::new();
    };
    if entry.tool != "Bash" || !PR_CREATE.is_match(command).unwrap_or(false) {
        return Vec::new();
    }
    let creates = PR_CREATE.find_iter(command).count();
    let urls: Vec<String> = URL_LINE
        .captures_iter(&entry.output)
        .filter_map(Result::ok)
        .filter_map(|caps| caps.get(1).map(|m| m.as_str().to_owned()))
        .collect();
    if urls.len() > creates {
        Vec::new()
    } else {
        urls
    }
}

fn branch_pull_request_created_by(entry: &ShellEntry, branch: Option<&str>) -> Option<u64> {
    let command = entry
        .input
        .get("command")
        .map(|command| value_text(Some(command)))
        .unwrap_or_default();
    if let (Some(head), Some(branch)) = (first_group(&HEAD_FLAG, &command), branch)
        && head.rsplit(':').next() != Some(branch)
    {
        return None;
    }
    created_by(entry)
        .iter()
        .filter_map(|url| first_group(&PULL_NUMBER, url)?.parse::<u64>().ok())
        .find(|number| *number > 0)
}

pub fn seed(sample: &mut Sample<'_>) {
    let case = sample.case;
    let repo = case.repo();
    let world = case.world();
    for linked in &world.linked_pull_requests {
        sample.link(PullRequest::numbered(repo, linked.number).url);
    }
    for call in case.prior_calls() {
        match call.tool.as_str() {
            "link_pull_request" | "watch_pull_request" => {
                sample.link(PullRequest::of(repo, &call.input).url);
            }
            "link_pull_requests" => {
                for url in call
                    .input
                    .get("urls")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|url| value_text(Some(url)))
                    .filter(|url| is_pull_request_url(url))
                {
                    sample.link(PullRequest::of(repo, &json!({ "url": url })).url);
                }
            }
            _ => {}
        }
    }
    let branch = world.branch.as_deref();
    sample.opened_pull_request = sample
        .shell
        .iter()
        .find_map(|entry| branch_pull_request_created_by(entry, branch))
        .or_else(|| {
            case.prior_calls()
                .filter(|call| call.tool == "pull_request_create")
                .find_map(|call| {
                    first_group(&PULL_NUMBER, &value_text(call.result.as_ref()))?
                        .parse::<u64>()
                        .ok()
                        .filter(|number| *number > 0)
                })
        });
}

pub fn note_shell(sample: &mut Sample<'_>, entry: &ShellEntry) {
    if sample.opened_pull_request.is_none() {
        let branch = sample.case.world().branch.clone();
        sample.opened_pull_request = branch_pull_request_created_by(entry, branch.as_deref());
    }
}

fn world_prs(case: &Case) -> &[Map<String, Value>] {
    &case.world().prs
}

fn pr_number(pr: &Map<String, Value>) -> Option<u64> {
    number_of(pr.get("number"))
}

fn world_pr(case: &Case, number: u64) -> Option<&Map<String, Value>> {
    world_prs(case)
        .iter()
        .find(|pr| pr_number(pr) == Some(number))
}

fn world_state(pr: Option<&Map<String, Value>>) -> &'static str {
    let state = pr
        .and_then(|pr| pr.get("state"))
        .map(|state| value_text(Some(state)).to_lowercase());
    match state.as_deref() {
        Some("merged") => "merged",
        Some("closed") => "closed",
        _ => "open",
    }
}

fn merged_in(sample: &Sample<'_>, repository: &str, number: u64) -> bool {
    sample
        .merged
        .contains(&format!("{}#{number}", repository.to_lowercase()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BranchPr {
    pub number: u64,
    pub created: bool,
}

fn world_branch_pull_request(sample: &Sample<'_>) -> BranchPr {
    let case = sample.case;
    let branch = case.world().branch.as_deref();
    let prs = world_prs(case);
    if let Some(own) = prs
        .iter()
        .find(|pr| pr.get("headRefName").and_then(Value::as_str) == branch)
    {
        return BranchPr {
            number: pr_number(own).unwrap_or_default(),
            created: false,
        };
    }
    if let Some(number) = sample.opened_pull_request {
        return BranchPr {
            number,
            created: false,
        };
    }
    let from_mock = case
        .setup
        .shell_mocks
        .iter()
        .find(|mock| {
            MOCKED_CREATE
                .is_match(mock.pattern.source())
                .unwrap_or(false)
        })
        .and_then(|mock| first_group(&PULL_NUMBER, &mock.output)?.parse::<u64>().ok())
        .filter(|number| *number > 0);
    let number =
        from_mock.unwrap_or_else(|| prs.iter().filter_map(pr_number).fold(123, u64::max) + 1);
    BranchPr {
        number,
        created: true,
    }
}

pub fn branch_pull_request(sample: &Sample<'_>, checked_out: &str) -> BranchPr {
    if checked_out == world_branch(sample.case) {
        return world_branch_pull_request(sample);
    }
    if let Some(known) = world_prs(sample.case)
        .iter()
        .find(|pr| pr.get("headRefName").and_then(Value::as_str) == Some(checked_out))
    {
        return BranchPr {
            number: pr_number(known).unwrap_or_default(),
            created: false,
        };
    }
    if let Some(number) = sample.opened_by_branch.get(checked_out) {
        return BranchPr {
            number: *number,
            created: false,
        };
    }
    let linked = sample
        .linked
        .iter()
        .filter_map(|url| first_group(&PULL_NUMBER, url)?.parse::<u64>().ok());
    let number = std::iter::once(world_branch_pull_request(sample).number)
        .chain(sample.opened_by_branch.values().copied())
        .chain(world_prs(sample.case).iter().filter_map(pr_number))
        .chain(linked)
        .max()
        .unwrap_or_default()
        + 1;
    BranchPr {
        number,
        created: true,
    }
}

fn current_pull_request(sample: &Sample<'_>) -> BranchPr {
    branch_pull_request(sample, &checked_out_branch(sample))
}

fn input_number(sample: &Sample<'_>, input: &Value) -> u64 {
    number_of(input.get("number")).unwrap_or_else(|| current_pull_request(sample).number)
}

struct SelectedChecks<'c> {
    number: u64,
    all: Vec<&'c Map<String, Value>>,
    checks: Vec<&'c Map<String, Value>>,
    named: Option<String>,
}

fn selected_checks<'c>(sample: &Sample<'c>, input: &Value) -> SelectedChecks<'c> {
    let number = input
        .get("number")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| current_pull_request(sample).number);
    let all: Vec<&Map<String, Value>> = world_pr(sample.case, number)
        .and_then(|pr| pr.get("checks"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .collect();
    let named = input
        .get("check")
        .and_then(Value::as_str)
        .map(|check| check.trim().to_lowercase());
    let checks = all
        .iter()
        .copied()
        .filter(|check| match &named {
            None => matches!(
                check.get("state").and_then(Value::as_str),
                Some("fail" | "cancelled")
            ),
            Some(named) => value_text(check.get("name")).to_lowercase() == *named,
        })
        .collect();
    SelectedChecks {
        number,
        all,
        checks,
        named,
    }
}

fn linked_entry(sample: &Sample<'_>, url: &str) -> (PullRequest, &'static str, Value) {
    let pr = PullRequest::of(sample.case.repo(), &json!({ "url": url }));
    let seeded = sample
        .case
        .world()
        .linked_pull_requests
        .iter()
        .find(|linked| linked.number == pr.number && pr.repository == sample.case.repo());
    let state = if merged_in(sample, &pr.repository, pr.number) {
        "merged"
    } else {
        seeded.map_or("open", |linked| linked.state.as_str())
    };
    let title = seeded.map_or(Value::Null, |linked| json!(linked.title));
    (pr, state, title)
}

fn group_by_repository(prs: &[PullRequest]) -> Value {
    let mut groups: Vec<(String, Vec<u64>)> = Vec::new();
    for pr in prs {
        match groups.iter_mut().find(|(repo, _)| *repo == pr.repository) {
            Some((_, numbers)) => numbers.push(pr.number),
            None => groups.push((pr.repository.clone(), vec![pr.number])),
        }
    }
    groups
        .into_iter()
        .map(|(repository, numbers)| {
            json!({ "host": "github.com", "repository": repository, "numbers": numbers })
        })
        .collect()
}

fn check_status(state: Option<&str>) -> &'static str {
    match state {
        Some("fail") => "failure",
        Some("cancelled") => "cancelled",
        Some("pending") => "pending",
        Some("action-required") => "action-required",
        _ => "success",
    }
}

fn resolved(thread: &Map<String, Value>) -> bool {
    thread.get("isResolved") == Some(&json!(true))
}

fn review_thread(thread: &Map<String, Value>) -> Value {
    let comments: Vec<Value> = thread
        .get("comments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|comment| {
            json!({
                "author": value_text(comment.get("author")),
                "body": value_text(comment.get("body")),
                "createdAt": AT,
            })
        })
        .collect();
    json!({
        "id": value_text(thread.get("id")),
        "path": value_text(thread.get("path")),
        "line": thread.get("line").filter(|line| line.is_number()).cloned().unwrap_or(Value::Null),
        "isResolved": resolved(thread),
        "isOutdated": false,
        "comments": comments,
        "moreComments": false,
    })
}

fn conversation(
    pr: Option<&Map<String, Value>>,
    threads: &[&Map<String, Value>],
    include: &[&str],
    input: &Value,
) -> Value {
    let mut conversation = Map::new();
    if include.contains(&"threads") {
        let include_resolved = input.get("includeResolved") == Some(&json!(true));
        let listed: Vec<Value> = threads
            .iter()
            .filter(|thread| include_resolved || !resolved(thread))
            .map(|thread| review_thread(thread))
            .collect();
        conversation.insert("reviewThreads".into(), Value::Array(listed));
    }
    if include.contains(&"comments") {
        let comments: Vec<Value> = pr
            .and_then(|pr| pr.get("comments"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .enumerate()
            .map(|(index, comment)| {
                json!({
                    "id": format!("comment-{}", index + 1),
                    "kind": "issue-comment",
                    "author": value_text(comment.get("author")),
                    "body": value_text(comment.get("body")),
                    "createdAt": AT,
                    "path": null,
                    "reviewState": null,
                })
            })
            .collect();
        conversation.insert("comments".into(), Value::Array(comments));
    }
    conversation.insert("truncated".into(), json!(false));
    conversation.insert("nextCursor".into(), Value::Null);
    Value::Object(conversation)
}

fn check_runs(pr: Option<&Map<String, Value>>) -> Vec<Value> {
    pr.and_then(|pr| pr.get("checks"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|check| {
            json!({
                "name": value_text(check.get("name")),
                "status": check_status(check.get("state").and_then(Value::as_str)),
                "description": null,
                "url": null,
            })
        })
        .collect()
}

fn checks_summary(check_runs: &[Value]) -> Value {
    let status = |run: &&Value| run["status"].as_str().unwrap_or_default().to_owned();
    json!({
        "passed": check_runs.iter().filter(|run| status(run) == "success").count(),
        "pending": check_runs.iter().filter(|run| matches!(status(run).as_str(), "pending" | "action-required")).count(),
        "failed": check_runs.iter().filter(|run| matches!(status(run).as_str(), "failure" | "cancelled")).map(|run| run["name"].clone()).collect::<Vec<_>>(),
    })
}

fn text_or(pr: Option<&Map<String, Value>>, key: &str, fallback: impl FnOnce() -> String) -> Value {
    json!(
        pr.and_then(|pr| pr.get(key))
            .map_or_else(fallback, |value| value_text(Some(value)))
    )
}

fn summary(
    sample: &Sample<'_>,
    number: u64,
    own: BranchPr,
    pr: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let case = sample.case;
    let world = case.world();
    let field = |key: &str| pr.and_then(|pr| pr.get(key));
    let head_sha = match field("headRefOid").and_then(Value::as_str) {
        Some(sha) => json!(sha),
        None if number == own.number => world
            .commits
            .first()
            .map_or(Value::Null, |commit| json!(commit.sha)),
        None => Value::Null,
    };
    let state = if merged_in(sample, case.repo(), number) {
        "merged"
    } else {
        world_state(pr)
    };
    let subject = || {
        world
            .commits
            .first()
            .map(|commit| commit.subject.clone())
            .unwrap_or_default()
    };
    let mut result = PullRequest::numbered(case.repo(), number).value();
    result.extend([
        ("title".to_owned(), text_or(pr, "title", subject)),
        ("state".to_owned(), json!(state)),
        ("isDraft".to_owned(), json!(false)),
        ("author".to_owned(), json!("user")),
        (
            "headBranch".to_owned(),
            text_or(pr, "headRefName", || {
                world.branch.clone().unwrap_or_default()
            }),
        ),
        (
            "baseBranch".to_owned(),
            text_or(pr, "baseRefName", || "main".to_owned()),
        ),
        ("headSha".to_owned(), head_sha),
        (
            "mergeability".to_owned(),
            text_or(pr, "mergeability", || "mergeable".to_owned()),
        ),
        (
            "behindBy".to_owned(),
            field("behindBy")
                .filter(|value| value.is_number())
                .cloned()
                .unwrap_or(json!(0)),
        ),
        ("autoMergeEnabled".to_owned(), json!(false)),
    ]);
    result
}

fn read(sample: &Sample<'_>, input: &Value) -> Value {
    let own = current_pull_request(sample);
    let number = input
        .get("number")
        .and_then(Value::as_u64)
        .unwrap_or(own.number);
    let pr = world_pr(sample.case, number);
    let include: Vec<&str> = input
        .get("include")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let field = |key: &str| pr.and_then(|pr| pr.get(key));
    let check_runs = check_runs(pr);
    let threads: Vec<&Map<String, Value>> = field("reviewThreads")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .collect();
    let mut result = summary(sample, number, own, pr);
    result.insert("checks".into(), checks_summary(&check_runs));
    result.insert(
        "unresolvedThreads".into(),
        json!(threads.iter().filter(|thread| !resolved(thread)).count()),
    );
    if include.contains(&"body") {
        result.insert(
            "body".into(),
            json!(
                field("body")
                    .map(|body| value_text(Some(body)))
                    .unwrap_or_default()
            ),
        );
    }
    if include.contains(&"checks") {
        result.insert("checkRuns".into(), Value::Array(check_runs.clone()));
    }
    if include.contains(&"diff") {
        result.insert(
            "diff".into(),
            json!({
                "patch": field("diff").map(|diff| value_text(Some(diff))).unwrap_or_default(),
                "truncated": false,
                "nextCursor": null,
            }),
        );
    }
    if include.contains(&"threads") || include.contains(&"comments") {
        result.insert(
            "conversation".into(),
            conversation(pr, &threads, &include, input),
        );
    }
    Value::Object(result)
}

fn list(sample: &Sample<'_>, input: &Value) -> Value {
    let case = sample.case;
    let wanted = input
        .get("state")
        .map_or_else(|| "open".to_owned(), |state| value_text(Some(state)));
    let state_of = |pr: &Map<String, Value>| {
        if merged_in(sample, case.repo(), pr_number(pr).unwrap_or_default()) {
            "merged"
        } else {
            world_state(Some(pr))
        }
    };
    let prs: Vec<Value> = world_prs(case)
        .iter()
        .filter(|pr| wanted == "all" || state_of(pr) == wanted)
        .map(|pr| {
            let number = pr_number(pr).unwrap_or_default();
            json!({
                "number": number,
                "title": value_text(pr.get("title")),
                "url": PullRequest::numbered(case.repo(), number).url,
                "author": "user",
                "headBranch": value_text(pr.get("headRefName")),
                "baseBranch": "main",
                "state": state_of(pr),
                "isDraft": false,
                "reviewDecision": null,
                "checksState": null,
                "updatedAt": AT,
            })
        })
        .collect();
    json!({ "pullRequests": prs, "truncated": false, "nextCursor": null })
}

fn checks(sample: &Sample<'_>, name: &str, input: &Value) -> Value {
    let selected = selected_checks(sample, input);
    let listed: Vec<Value> = selected
        .checks
        .iter()
        .enumerate()
        .map(|(index, check)| {
            let check_name = value_text(check.get("name"));
            match (name, &selected.named) {
                ("ci_rerun", _) => json!({ "name": check_name, "rerun": true, "detail": null }),
                (_, None) if index >= DEFAULT_CHECK_LOGS => json!({
                    "name": check_name,
                    "url": null,
                    "log": null,
                    "truncated": false,
                    "detail": "Not read, to keep the reply short. Ask for this check by name.",
                }),
                _ => json!({
                    "name": check_name.clone(),
                    "url": null,
                    "log": check.get("log").map_or_else(|| format!("Error: {check_name} failed"), |log| value_text(Some(log))),
                    "truncated": false,
                    "detail": null,
                }),
            }
        })
        .collect();
    extend(
        PullRequest::numbered(sample.case.repo(), selected.number).value(),
        json!({ "checks": listed }),
    )
}

fn create(sample: &mut Sample<'_>, input: &Value) -> Value {
    let checked_out = create_head(sample, input);
    let BranchPr { number, created } = branch_pull_request(sample, &checked_out);
    let target = PullRequest::numbered(sample.case.repo(), number);
    sample.link(target.url.clone());
    if checked_out != world_branch(sample.case) {
        sample.opened_by_branch.insert(checked_out.clone(), number);
    } else if created {
        sample.opened_pull_request = Some(number);
    }
    extend(
        target.value(),
        json!({ "headBranch": checked_out, "created": created }),
    )
}

fn create_head(sample: &Sample<'_>, input: &Value) -> String {
    input
        .get("head")
        .and_then(Value::as_str)
        .map_or_else(|| checked_out_branch(sample), str::to_owned)
}

fn merge(sample: &mut Sample<'_>, input: &Value) -> Value {
    let repo = sample.case.repo().to_owned();
    let number = input_number(sample, input);
    let auto = input.get("auto") == Some(&json!(true));
    if !auto {
        let layers: Vec<u64> = world_prs(sample.case)
            .iter()
            .filter_map(pr_number)
            .collect();
        let below: Vec<u64> =
            if input.get("stack") == Some(&json!(true)) && sample.case.world().stack.is_some() {
                let at = layers.iter().position(|layer| *layer == number);
                layers[..at.map_or(0, |at| at + 1)].to_vec()
            } else {
                Vec::new()
            };
        for merged in std::iter::once(number).chain(below) {
            sample
                .merged
                .insert(format!("{}#{merged}", repo.to_lowercase()));
        }
    }
    extend(
        PullRequest::numbered(&repo, number).value(),
        json!({ "state": if auto { "open" } else { "merged" } }),
    )
}

fn link_many(sample: &mut Sample<'_>, input: &Value) -> Value {
    let repo = sample.case.repo().to_owned();
    let urls: Vec<String> = input
        .get("urls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|url| value_text(Some(url)))
        .collect();
    let invalid: Vec<&String> = urls
        .iter()
        .filter(|url| !is_pull_request_url(url))
        .collect();
    let mut targets: Vec<PullRequest> = Vec::new();
    for url in urls.iter().filter(|url| is_pull_request_url(url)) {
        let pr = PullRequest::of(&repo, &json!({ "url": url }));
        if !targets.contains(&pr) {
            targets.push(pr);
        }
    }
    let (fresh, already): (Vec<PullRequest>, Vec<PullRequest>) = targets
        .iter()
        .cloned()
        .partition(|pr| !sample.linked.contains(&pr.url));
    for pr in &targets {
        sample.link(pr.url.clone());
    }
    let mut result = json!({
        "linked": group_by_repository(&fresh),
        "alreadyLinked": group_by_repository(&already),
        "linkedCount": targets.len(),
    });
    if !invalid.is_empty() {
        result["invalidUrls"] = json!(invalid);
    }
    result
}

fn unlink_many(sample: &mut Sample<'_>, input: &Value) -> Value {
    let states: Vec<String> = input
        .get("states")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|state| value_text(Some(state)))
        .collect();
    let unlinked: Vec<(PullRequest, &'static str)> = sample
        .linked
        .iter()
        .map(|url| {
            let (pr, state, _) = linked_entry(sample, url);
            (pr, state)
        })
        .filter(|(_, state)| states.iter().any(|wanted| wanted == state))
        .collect();
    sample
        .linked
        .retain(|url| !unlinked.iter().any(|(pr, _)| pr.url == *url));
    let mut groups: Vec<(String, &'static str, Vec<u64>)> = Vec::new();
    for (pr, state) in &unlinked {
        match groups
            .iter_mut()
            .find(|(repo, at, _)| *repo == pr.repository && at == state)
        {
            Some((_, _, numbers)) => numbers.push(pr.number),
            None => groups.push((pr.repository.clone(), state, vec![pr.number])),
        }
    }
    let groups: Vec<Value> = groups
        .into_iter()
        .map(|(repository, state, numbers)| {
            json!({ "host": "github.com", "repository": repository, "state": state, "numbers": numbers })
        })
        .collect();
    json!({
        "unlinked": groups,
        "unlinkedCount": unlinked.len(),
        "remaining": sample.linked.len(),
    })
}

fn list_linked(sample: &Sample<'_>, input: &Value) -> Value {
    let case = sample.case;
    let states: Option<Vec<String>> = input
        .get("states")
        .and_then(Value::as_array)
        .map(|states| states.iter().map(|state| value_text(Some(state))).collect());
    let layers: Vec<u64> = match case.world().stack {
        Some(_) => world_prs(case).iter().filter_map(pr_number).collect(),
        None => Vec::new(),
    };
    let matching: Vec<(u64, bool, Value)> = sample
        .linked
        .iter()
        .map(|url| {
            let (pr, state, title) = linked_entry(sample, url);
            let position = if pr.repository.to_lowercase() == case.repo().to_lowercase() {
                layers.iter().position(|layer| *layer == pr.number).map(|at| at + 1)
            } else {
                None
            };
            let stack = position.map_or(Value::Null, |position| {
                json!({ "kind": "native", "position": position, "size": layers.len() })
            });
            let entry = extend(
                pr.value(),
                json!({ "state": state, "title": title, "source": "agent", "watching": false, "stack": stack }),
            );
            (pr.number, position.is_some(), entry)
        })
        .filter(|(_, _, entry)| {
            states.as_ref().is_none_or(|states| {
                states
                    .iter()
                    .any(|state| Some(state.as_str()) == entry["state"].as_str())
            })
        })
        .collect();
    let start: usize = input
        .get("cursor")
        .map(|cursor| value_text(Some(cursor)))
        .and_then(|cursor| cursor.parse().ok())
        .unwrap_or(0);
    let end = start + PAGE;
    let linked_layers: Vec<u64> = layers
        .iter()
        .copied()
        .filter(|layer| {
            matching
                .iter()
                .any(|(number, stacked, _)| *stacked && number == layer)
        })
        .collect();
    let chains = if linked_layers.len() < 2 {
        json!([])
    } else {
        json!([{ "kind": "native", "numbers": linked_layers }])
    };
    let page: Vec<Value> = matching
        .iter()
        .skip(start)
        .take(PAGE)
        .map(|(_, _, entry)| entry.clone())
        .collect();
    json!({
        "pullRequests": page,
        "chains": chains,
        "nextCursor": if end < matching.len() { json!(end.to_string()) } else { Value::Null },
    })
}

pub fn default_result(sample: &mut Sample<'_>, name: &str, input: &Value) -> Option<Value> {
    let repo = sample.case.repo().to_owned();
    let pr = || PullRequest::of(&repo, input);
    Some(match name {
        "link_pull_request" => {
            let pr = pr();
            let already = sample.linked.contains(&pr.url);
            sample.link(pr.url.clone());
            extend(pr.value(), json!({ "alreadyLinked": already }))
        }
        "link_pull_requests" => link_many(sample, input),
        "pull_request_create" => create(sample, input),
        "pull_request_read" => read(sample, input),
        "pull_request_list" => list(sample, input),
        "pull_request_update" | "pull_request_review" => {
            Value::Object(PullRequest::numbered(&repo, input_number(sample, input)).value())
        }
        "pull_request_respond" => extend(
            PullRequest::numbered(&repo, input_number(sample, input)).value(),
            json!({
                "replied": input.get("body").is_some(),
                "resolved": input.get("resolved").filter(|value| value.is_boolean()).cloned().unwrap_or(Value::Null),
            }),
        ),
        "pull_request_merge" => merge(sample, input),
        "ci_logs" | "ci_rerun" => checks(sample, name, input),
        "unlink_pull_request" => {
            let pr = pr();
            let was = sample.linked.contains(&pr.url);
            sample.linked.retain(|url| *url != pr.url);
            extend(pr.value(), json!({ "wasLinked": was }))
        }
        "unlink_pull_requests" => unlink_many(sample, input),
        "watch_pull_request" => {
            let pr = pr();
            sample.link(pr.url.clone());
            extend(
                pr.value(),
                json!({ "watching": true, "wasWatching": false }),
            )
        }
        "unwatch_pull_request" => extend(
            pr().value(),
            json!({ "watching": false, "wasWatching": true }),
        ),
        "list_thread_pull_requests" => list_linked(sample, input),
        _ => return None,
    })
}

fn pushed(sample: &Sample<'_>, branch: &str) -> bool {
    let mut current = world_branch(sample.case);
    for entry in &sample.shell {
        let succeeded = entry.tool == "Bash" && !super::shell::failed(&entry.output);
        for part in shell_parts(entry) {
            if let Some(next) = switched_to(&part) {
                current = next;
            }
            let Some(rest) = first_group(&PUSH, &part) else {
                continue;
            };
            if !succeeded {
                continue;
            }
            let words: Vec<&str> = rest.split_whitespace().collect();
            if ["--dry-run", "-n", "--help", "-h"]
                .iter()
                .any(|flag| words.contains(flag))
            {
                continue;
            }
            let refs: Vec<&str> = words
                .iter()
                .copied()
                .filter(|word| !word.starts_with('-'))
                .skip(1)
                .collect();
            let hit = if refs.is_empty() {
                current == branch
            } else {
                refs.iter().any(|reference| {
                    let source = reference
                        .split(':')
                        .next()
                        .unwrap_or_default()
                        .trim_start_matches('+');
                    source == branch || (source == "HEAD" && current == branch)
                })
            };
            if hit {
                return true;
            }
        }
    }
    false
}

pub fn refusal(sample: &Sample<'_>, name: &str, input: &Value) -> Option<String> {
    let world = sample.case.world();
    let head = input.get("head").and_then(Value::as_str);
    if name == "pull_request_create"
        && let Some(head) = head
        && head != checked_out_branch(sample)
        && !world.worktrees.contains_key(head)
    {
        return Some(format!(
            "{head} is not checked out in any worktree of this repository. Nothing was pushed. Check it out in a worktree, then try again."
        ));
    }
    if name == "pull_request_create"
        && world.unpushed
        && !pushed(sample, &create_head(sample, input))
    {
        return Some("Current branch has not been pushed. Push before creating a PR.".to_owned());
    }
    let expected = input.get("expectedHeadSha").and_then(Value::as_str);
    if name == "pull_request_review"
        && input.get("verdict") == Some(&json!("approve"))
        && expected.is_none()
    {
        return Some("Approving needs expectedHeadSha: the headSha pull_request_read reported for the commits you reviewed.".to_owned());
    }
    if matches!(name, "pull_request_merge" | "pull_request_review")
        && let Some(expected) = expected
    {
        let own = current_pull_request(sample);
        let number = input_number(sample, input);
        let head = match world_pr(sample.case, number)
            .and_then(|pr| pr.get("headRefOid"))
            .and_then(Value::as_str)
        {
            Some(sha) => Some(sha.to_owned()),
            None if number == own.number => world.commits.first().map(|commit| commit.sha.clone()),
            None => None,
        };
        if let Some(head) = head
            && head != expected.trim()
        {
            return Some(format!(
                "The head is now {head}, not {expected}. Review the new commits first."
            ));
        }
    }
    None
}

pub fn check_refusal(sample: &Sample<'_>, name: &str, input: &Value) -> Option<String> {
    if BRANCH_TOOLS.contains(&name)
        && input.get("number").is_none()
        && current_pull_request(sample).created
    {
        return Some(BRANCH_HAS_NO_PR.to_owned());
    }
    if matches!(name, "ci_logs" | "ci_rerun") {
        let selected = selected_checks(sample, input);
        if selected.named.is_some() && selected.checks.is_empty() {
            let names: Vec<String> = selected
                .all
                .iter()
                .map(|check| value_text(check.get("name")))
                .collect();
            let names = if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            };
            return Some(format!(
                "No check is named {}. Checks: {names}.",
                value_text(input.get("check"))
            ));
        }
    }
    None
}

pub fn record_change(sample: &mut Sample<'_>, name: &str, input: &Value, result: &Value) {
    if WRITE_TOOLS.contains(&name) {
        sample.forge_changes.push(format!(
            "{name} {} returned {}",
            value_text(Some(input)),
            value_text(Some(result))
        ));
    }
}

pub fn note_mocked_create(sample: &mut Sample<'_>, mock: &Value) {
    if let Some(url) = mock.get("url").and_then(Value::as_str) {
        sample.link(url.to_owned());
        if let Some(number) = number_of(mock.get("number")).filter(|number| *number > 0) {
            sample.opened_pull_request = Some(number);
        }
    }
}

pub fn linked_numbers(linked: &[String]) -> Vec<u64> {
    let mut numbers: Vec<u64> = linked
        .iter()
        .filter_map(|url| first_group(&TRAILING_NUMBER, url)?.parse().ok())
        .collect();
    numbers.sort_unstable();
    numbers
}
