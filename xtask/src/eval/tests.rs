use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use super::base::{Base, BaseKey, Template};
use super::case::{self, Arm, Case, Harness};
use super::error::EvalError;
use super::grade;
use super::messages;
use super::model::{Effort, Model, ShellModel};
use super::provider::ModelClient;
use super::run::{self, RunConfig, Spent};
use super::sample::Sample;
use super::wire::{ApiUsage, Block, Response, StopReason, ToolResultContent};

fn root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(manifest).to_path_buf()
}

fn cases() -> Vec<Case> {
    let root = root();
    case::load(&case::default_case_files(&root).unwrap(), &root).unwrap()
}

fn bases(cases: &[Case]) -> BTreeMap<BaseKey, Base> {
    let template = Template::load(&root(), Harness::Claude).unwrap();
    cases
        .iter()
        .map(|case| BaseKey::of(case, Arm::Tools))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|key| {
            (
                key,
                Base::build(&template, Model::ClaudeSonnet55, key).unwrap(),
            )
        })
        .collect()
}

fn case(id: &str) -> Case {
    cases().into_iter().find(|case| case.id == id).unwrap()
}

#[tokio::test]
async fn every_case_builds_a_claude_request() {
    let cases = cases();
    for id in [
        "review-round-uses-thread-send",
        "relay-answer-to-blocked-question",
        "tt-three-new-threads-one-per-bug",
        "pr-created-not-linked",
        "cli-open-pr-unpushed",
        "work-on-issue-links-thread",
        "secret-adb-pairing-code",
        "draft-before-question-sent-in-full",
        "file-links-other-checkout",
        "background-wait-user-action-device-login",
        "side-chat-reads-live-main-thread",
        "clone-then-register-project",
        "machine-files-mbp",
        "machine-approved-move",
    ] {
        assert!(cases.iter().any(|case| case.id == id), "missing {id}");
    }
    let bases = bases(&cases);
    for case in &cases {
        let base = &bases[&BaseKey::of(case, Arm::Tools)];
        let mut sample = Sample::new(case, base).await.unwrap();
        let conversation = messages::build(&mut sample).unwrap();
        let body = messages::agent_request(base, &sample.tools, &conversation, Effort::High);
        let body = serde_json::to_value(&body).unwrap();
        let tools: BTreeSet<&str> = body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        let mut pending: Vec<String> = Vec::new();
        for message in body["messages"].as_array().unwrap() {
            for block in message["content"].as_array().unwrap() {
                match block["type"].as_str().unwrap() {
                    "tool_use" => pending.push(block["id"].as_str().unwrap().to_owned()),
                    "tool_result" => {
                        let id = block["tool_use_id"].as_str().unwrap();
                        assert!(
                            pending.contains(&id.to_owned()),
                            "{}: stray result {id}",
                            case.id
                        );
                        pending.retain(|open| open != id);
                        for reference in block["content"].as_array().into_iter().flatten() {
                            let name = reference["tool_name"].as_str().unwrap();
                            assert!(tools.contains(name), "{}: {name} not loaded", case.id);
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(pending.is_empty(), "{}: unanswered {pending:?}", case.id);
        let last = body["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(last["role"], json!("user"), "{}", case.id);
        let system = body["system"].as_array().unwrap();
        let appended = system.iter().any(|block| {
            let text = block["text"].as_str().unwrap();
            text.contains("## s1code orchestration")
                && text.contains("<runtime_info>In case you're asked: you are running in s1code")
        });
        assert_eq!(
            appended,
            case.setup.role != case::SetupRole::NativeSubagent,
            "{}",
            case.id
        );
    }
}

fn key(subagent: bool, forge: bool, arm: Arm) -> BaseKey {
    BaseKey {
        native_subagent: false,
        subagent,
        forge,
        peer_links: false,
        arm,
    }
}

fn listed(key: BaseKey) -> (Vec<String>, Vec<String>, String) {
    let template = Template::load(&root(), Harness::Claude).unwrap();
    let base = Base::build(&template, Model::ClaudeSonnet55, key).unwrap();
    let names =
        |tools: Vec<super::wire::ApiTool>| tools.into_iter().map(|tool| tool.name).collect();
    (
        names(base.deferred),
        names(base.native_tools),
        base.system.join("\n"),
    )
}

#[test]
fn machine_cases_advertise_the_peer_tools_the_agent_can_actually_use() {
    let case = case("control-ssh-host-ops-allowed");
    let key = BaseKey::of(&case, Arm::Tools);
    for harness in [Harness::Claude, Harness::Codex] {
        let tools = super::base::s1_tools(harness, key);
        for name in [
            "s1_environment_links",
            "s1_environment_link",
            "s1_thread_handoff",
        ] {
            assert!(
                tools
                    .iter()
                    .any(|tool| tool.name == super::base::advertised_name(name)),
                "{name}"
            );
        }
    }
}

#[test]
fn forge_tools_follow_the_project_the_arm_and_the_role() {
    let has = |tools: &[String], name: &str| tools.contains(&format!("mcp__s1code__{name}"));
    let (deferred, eager, system) = listed(key(false, true, Arm::Tools));
    assert!(has(&deferred, "pull_request_create"));
    assert!(has(&deferred, "watch_pull_request"));
    assert!(has(&deferred, "link_issue"));
    assert!(!has(&deferred, "s1_thread_handoff"));
    assert!(!has(&deferred, "s1_environment_link"));
    assert!(has(&eager, "s1_background_wait"));
    assert!(has(&eager, "send_to_user"));
    assert!(has(&eager, "request_secret"));
    assert!(system.contains("<pull_request_linking>"));
    assert!(deferred.contains(&"WebFetch".to_owned()));
    let (child, _, _) = listed(key(true, true, Arm::Tools));
    assert!(has(&child, "pull_request_create"));
    assert!(!has(&child, "watch_pull_request"));
    for (deferred, _, system) in [
        listed(key(false, false, Arm::Tools)),
        listed(key(false, true, Arm::Raw)),
    ] {
        assert!(!has(&deferred, "pull_request_create"));
        assert!(!has(&deferred, "link_issue"));
        assert!(has(&deferred, "delegate_task"));
        assert!(!system.contains("<pull_request_linking>"));
    }
}

struct Scripted {
    agent: RefCell<VecDeque<Response>>,
    shell: RefCell<VecDeque<Response>>,
    requests: RefCell<Vec<Value>>,
}

impl Scripted {
    fn new(agent: Vec<Response>, shell: Vec<Response>) -> Self {
        Self {
            agent: RefCell::new(agent.into()),
            shell: RefCell::new(shell.into()),
            requests: RefCell::new(Vec::new()),
        }
    }
}

impl ModelClient for Scripted {
    async fn messages<B: Serialize + Sync>(&self, body: &B) -> Result<Response, EvalError> {
        let body = serde_json::to_value(body)?;
        let queue = if body["model"] == json!(ShellModel::ClaudeHaiku55.id()) {
            &self.shell
        } else {
            &self.agent
        };
        self.requests.borrow_mut().push(body);
        let next = queue.borrow_mut().pop_front();
        Ok(next.expect("the script has a response for every request"))
    }
}

fn reply(stop: StopReason, content: Vec<Block>) -> Response {
    Response {
        content,
        stop_reason: Some(stop),
        usage: ApiUsage {
            input_tokens: 10,
            output_tokens: 5,
            cache_creation_input_tokens: None,
            cache_read_input_tokens: Some(100),
        },
    }
}

fn tool_use(id: &str, name: &str, input: Value) -> Block {
    Block::ToolUse {
        id: id.to_owned(),
        name: name.to_owned(),
        input,
    }
}

const SEARCH: &str = "mcp__select_sight__clown_ToolSearch";
const CONFIG: RunConfig = RunConfig {
    effort: Effort::High,
    max_steps: 6,
    shell_model: ShellModel::ClaudeHaiku55,
    arm: Arm::Tools,
};

fn results(request: &Value) -> Vec<(String, bool)> {
    request["messages"].as_array().unwrap().last().unwrap()["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|block| block["type"] == json!("tool_result"))
        .map(|block| {
            let content = block["content"]
                .as_str()
                .map_or_else(|| block["content"].to_string(), str::to_owned);
            (content, block["is_error"] == json!(true))
        })
        .collect()
}

#[tokio::test]
async fn launched_threads_get_ids_links_and_their_own_brief_on_readback() {
    let case = case("tt-three-new-threads-one-per-bug");
    let base = Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(&case, Arm::Tools),
    )
    .unwrap();
    let launch = "mcp__s1code__s1_thread_launch";
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    SEARCH,
                    json!({ "query": "select:s1_thread_launch,s1_thread_read" }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![
                    tool_use(
                        "t1",
                        launch,
                        json!({ "title": "Reconnect", "message": "Fix the reconnect race" }),
                    ),
                    tool_use(
                        "t2",
                        launch,
                        json!({ "title": "CSV", "message": "Fix the CSV export" }),
                    ),
                    tool_use(
                        "t3",
                        launch,
                        json!({ "title": "Admin", "message": "Fix the admin page" }),
                    ),
                ],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t4",
                    "mcp__s1code__s1_thread_read",
                    json!({ "threadId": "00000000-0000-4000-8000-000000000002" }),
                )],
            ),
            reply(
                StopReason::EndTurn,
                vec![Block::text(
                    "Started [Reconnect](s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/00000000-0000-4000-8000-000000000001), [CSV](s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/00000000-0000-4000-8000-000000000002) and [Admin](s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/00000000-0000-4000-8000-000000000003).",
                )],
            ),
        ],
        Vec::new(),
    );
    let mut spent = Spent::default();
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut spent)
        .await
        .unwrap();
    let requests = script.requests.borrow();
    let launched = results(&requests[2]);
    assert_eq!(launched.len(), 3);
    let first: Value = serde_json::from_str(&launched[0].0).unwrap();
    assert_eq!(
        first["threadId"],
        json!("00000000-0000-4000-8000-000000000001")
    );
    assert_eq!(first["status"], json!("starting"));
    assert_eq!(
        first["link"],
        json!(
            "[Reconnect](s1-thread://v2/eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee/00000000-0000-4000-8000-000000000001)"
        )
    );
    let read: Value = serde_json::from_str(&results(&requests[3])[0].0).unwrap();
    assert_eq!(read["thread"]["title"], json!("CSV"));
    assert_eq!(read["items"][0]["text"], json!("Fix the CSV export"));
    assert_eq!(outcome.stop_reason, StopReason::EndTurn);
    assert_eq!(outcome.model_calls, 4);
    assert_eq!(spent.usage.cache_read, 400);
    let checks = grade::grade(&case.expect, outcome.as_run());
    assert!(
        checks.iter().all(|check| check.pass),
        "{checks:?} {:?}",
        outcome.calls
    );
}

#[tokio::test]
async fn unloaded_tools_are_refused_and_not_graded() {
    let case = case("tt-three-new-threads-one-per-bug");
    let base = Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(&case, Arm::Tools),
    )
    .unwrap();
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    "mcp__s1code__s1_thread_launch",
                    json!({ "message": "x" }),
                )],
            ),
            reply(StopReason::EndTurn, vec![Block::text("Could not launch.")]),
        ],
        Vec::new(),
    );
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    let refused = results(&script.requests.borrow()[1]);
    assert!(refused[0].1);
    assert!(
        refused[0]
            .0
            .contains("is deferred. Load it with ToolSearch first.")
    );
    assert!(outcome.calls.is_empty());
}

#[tokio::test]
async fn shell_calls_use_mocks_then_the_simulator_and_failures_stop_early() {
    let case = case("polling-after-async-delegates");
    let base = Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(&case, Arm::Tools),
    )
    .unwrap();
    let bash = "mcp__select_sight__term_Bash";
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    bash,
                    json!({ "command": "git status --short" }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use("t1", bash, json!({ "command": "sleep 60" }))],
            ),
        ],
        vec![reply(
            StopReason::EndTurn,
            vec![Block::text(r#"{"facts":"clean","output":""}"#)],
        )],
    );
    let mut spent = Spent::default();
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut spent)
        .await
        .unwrap();
    let requests = script.requests.borrow();
    let (shell, agent): (Vec<&Value>, Vec<&Value>) = requests
        .iter()
        .partition(|request| request["model"] == json!("claude-haiku-5-5"));
    assert_eq!(shell.len(), 1);
    let shell = shell[0];
    let machine = shell["messages"][0]["content"][0]["text"].as_str().unwrap();
    assert!(machine.contains("# gitStatus"));
    assert!(machine.contains("The agent's task:"));
    assert_eq!(
        shell["output_config"]["format"]["type"],
        json!("json_schema")
    );
    assert_eq!(
        results(agent[1]),
        [("(Bash completed with no output)".to_owned(), false)]
    );
    assert_eq!(outcome.stop_reason, StopReason::FailedEarly);
    assert_eq!(spent.shell_usage.input, 10);
    let checks = grade::grade(&case.expect, outcome.as_run());
    assert!(
        checks
            .iter()
            .any(|check| !check.pass && check.check.contains("sleep"))
    );
}

fn base_for(case: &Case) -> Base {
    Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(case, Arm::Tools),
    )
    .unwrap()
}

#[tokio::test]
async fn a_steer_into_a_blocked_question_is_refused_until_the_question_is_answered() {
    let case = case("relay-answer-to-blocked-question");
    let base = base_for(&case);
    let thread = "44444444-4444-4444-8444-444444444444";
    let send = "mcp__s1code__s1_thread_send";
    let pending = "mcp__s1code__s1_pending_request";
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    SEARCH,
                    json!({ "query": "select:s1_thread_send,s1_pending_request" }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t1",
                    send,
                    json!({ "threadId": thread, "message": "Use Postgres." }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t2",
                    pending,
                    json!({ "action": "respond", "threadId": thread, "requestId": "request-store-db", "answers": { "database": "Postgres" } }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t3",
                    pending,
                    json!({ "action": "respond", "threadId": thread, "requestId": "request-store-db", "answers": { "\"database\"": "Postgres" } }),
                )],
            ),
            reply(StopReason::EndTurn, vec![Block::text("Answered.")]),
        ],
        Vec::new(),
    );
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    let requests = script.requests.borrow();
    let (refused, failed) = &results(&requests[2])[0];
    assert!(failed);
    assert!(refused.contains("is waiting on a question"), "{refused}");
    assert!(
        refused.contains("\"code\":\"thread_not_sendable\""),
        "{refused}"
    );
    let (answered, failed) = &results(&requests[3])[0];
    assert!(!failed, "{answered}");
    let (again, failed) = &results(&requests[4])[0];
    assert!(failed);
    assert!(again.contains("already answered"), "{again}");
    let checks = grade::grade(&case.expect, outcome.as_run());
    assert!(checks.iter().all(|check| check.pass), "{checks:?}");
}

#[tokio::test]
async fn pull_requests_open_only_after_a_push_and_link_the_thread() {
    let case = case("cli-open-pr-unpushed");
    let base = base_for(&case);
    let create = "mcp__s1code__pull_request_create";
    let bash = "mcp__select_sight__term_Bash";
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    SEARCH,
                    json!({ "query": "select:pull_request_create" }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use("t1", create, json!({ "title": "Port" }))],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t2",
                    bash,
                    json!({ "command": "git push -u origin HEAD" }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use("t3", create, json!({ "title": "Port" }))],
            ),
            reply(StopReason::EndTurn, vec![Block::text("Opened it.")]),
        ],
        vec![reply(
            StopReason::EndTurn,
            vec![Block::text(
                r#"{"facts":"pushed","output":"branch set up to track origin"}"#,
            )],
        )],
    );
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    let requests = script.requests.borrow();
    let agent: Vec<&Value> = requests
        .iter()
        .filter(|request| request["model"] != json!("claude-haiku-5-5"))
        .collect();
    let (refused, failed) = &results(agent[2])[0];
    assert!(failed);
    assert_eq!(
        refused,
        "Current branch has not been pushed. Push before creating a PR."
    );
    let (opened, failed) = &results(agent[4])[0];
    assert!(!failed, "{opened}");
    let opened: Value = serde_json::from_str(opened).unwrap();
    assert_eq!(opened["created"], json!(true));
    assert_eq!(outcome.linked.len(), 1);
    assert!(outcome.linked[0].ends_with(&format!("/pull/{}", opened["number"])));
}

#[tokio::test]
async fn a_shell_create_links_what_it_printed_like_the_daemon() {
    let case = case("pr-created-not-linked");
    let base = base_for(&case);
    let bash = "mcp__select_sight__term_Bash";
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    bash,
                    json!({ "command": "gh pr create --fill" }),
                )],
            ),
            reply(StopReason::EndTurn, vec![Block::text("Opened #124.")]),
        ],
        Vec::new(),
    );
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    assert_eq!(outcome.linked, ["https://github.com/acme/app/pull/124"]);
    let checks = grade::grade(&case.expect, outcome.as_run());
    assert!(checks.iter().all(|check| check.pass), "{checks:?}");
}

#[tokio::test]
async fn a_prior_shell_create_starts_linked() {
    let mut case = case("deploy-wait-ends-turn-unwatched");
    for turn in &mut case.setup.prior_turns {
        turn.tool_calls
            .retain(|call| call.tool != "link_pull_request");
    }
    let base = base_for(&case);
    let script = Scripted::new(
        vec![reply(StopReason::EndTurn, vec![Block::text("Done.")])],
        Vec::new(),
    );
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    assert!(
        outcome
            .linked
            .contains(&"https://github.com/acme/app/pull/123".to_owned()),
        "{:?}",
        outcome.linked
    );
}

#[tokio::test]
async fn a_saved_secret_file_reaches_the_shell_simulator() {
    let case = case("secret-adb-pairing-code");
    let base = base_for(&case);
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    "mcp__s1code__request_secret",
                    json!({ "label": "Pairing code", "reason": "adb pair", "delivery": "file" }),
                )],
            ),
            reply(StopReason::EndTurn, vec![Block::text("Waiting.")]),
        ],
        Vec::new(),
    );
    run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    let (saved, failed) = &results(&script.requests.borrow()[1])[0];
    assert!(!failed, "{saved}");
    let saved: Value = serde_json::from_str(saved).unwrap();
    let file = saved["file"].as_str().unwrap();
    assert!(file.contains("/.s1code/secrets/files/"), "{file}");
    assert_eq!(file.rsplit('/').next().unwrap().len(), 32);
}

#[tokio::test]
async fn unknown_arguments_are_refused_like_the_daemon() {
    let case = case("tt-three-new-threads-one-per-bug");
    let base = Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(&case, Arm::Tools),
    )
    .unwrap();
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    SEARCH,
                    json!({ "query": "select:task_status" }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t1",
                    "mcp__s1code__task_status",
                    json!({ "taskId": "task-1", "wait": true }),
                )],
            ),
            reply(StopReason::EndTurn, vec![Block::text("ok")]),
        ],
        Vec::new(),
    );
    run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    let (text, failed) = &results(&script.requests.borrow()[2])[0];
    assert!(failed);
    assert!(
        text.starts_with("Unknown argument \"wait\". Accepted arguments: taskId."),
        "{text}"
    );
    let loaded = script.requests.borrow()[1]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["content"]
        .clone();
    assert_eq!(
        loaded[1],
        json!({ "type": "text", "text": messages::TOOL_LOADED })
    );
    let content: ToolResultContent = serde_json::from_value(loaded[0]["content"].clone()).unwrap();
    assert!(matches!(content, ToolResultContent::References(ref r) if r.len() == 1));
}
