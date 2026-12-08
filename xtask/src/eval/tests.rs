use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use super::base::{Base, BaseKey, Template};
use super::case::{self, Case, Harness};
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
        .map(BaseKey::of)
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
    assert_eq!(cases.len(), 84);
    let bases = bases(&cases);
    for case in &cases {
        let base = &bases[&BaseKey::of(case)];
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
            block["text"]
                .as_str()
                .unwrap()
                .contains("## s1code orchestration")
        });
        assert_eq!(
            appended,
            case.setup.role != case::SetupRole::NativeSubagent,
            "{}",
            case.id
        );
    }
}

#[test]
fn linked_environment_tools_are_listed_only_when_the_beta_is_on() {
    let template = Template::load(&root(), Harness::Claude).unwrap();
    let deferred = |links| {
        Base::build(
            &template,
            Model::ClaudeSonnet55,
            BaseKey {
                native_subagent: false,
                links,
                full_access: false,
            },
        )
        .unwrap()
        .deferred
        .into_iter()
        .map(|tool| tool.name)
        .collect::<Vec<_>>()
    };
    let on = deferred(true);
    let off = deferred(false);
    assert!(on.contains(&"mcp__s1code__s1_thread_handoff".to_owned()));
    assert!(!off.contains(&"mcp__s1code__s1_thread_handoff".to_owned()));
    assert!(!off.contains(&"mcp__s1code__s1_background_wait".to_owned()));
    assert!(off.contains(&"WebFetch".to_owned()));
    let base = Base::build(
        &template,
        Model::ClaudeSonnet55,
        BaseKey {
            native_subagent: false,
            links: false,
            full_access: false,
        },
    )
    .unwrap();
    assert!(base.native_tools.iter().any(|tool| {
        tool.name == "mcp__s1code__s1_background_wait" && tool.defer_loading == Some(false)
    }));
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
        BaseKey::of(&case),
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
    assert!(checks.iter().all(|check| check.pass), "{checks:?}");
}

#[tokio::test]
async fn unloaded_tools_are_refused_and_not_graded() {
    let case = case("tt-three-new-threads-one-per-bug");
    let base = Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(&case),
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
        BaseKey::of(&case),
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

#[tokio::test]
async fn mocks_answer_in_sequence_and_peer_failures_use_s1codes_envelope() {
    let case = case("linked-read-reply-lost-retries-once");
    let base = Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(&case),
    )
    .unwrap();
    let read = "mcp__s1code__s1_thread_read";
    let input = json!({ "threadId": "thread-deploy-api", "environmentId": "environment-vps" });
    let script = Scripted::new(
        vec![
            reply(
                StopReason::ToolUse,
                vec![tool_use(
                    "t0",
                    SEARCH,
                    json!({ "query": "select:s1_thread_read" }),
                )],
            ),
            reply(
                StopReason::ToolUse,
                vec![tool_use("t1", read, input.clone())],
            ),
            reply(StopReason::ToolUse, vec![tool_use("t2", read, input)]),
            reply(
                StopReason::EndTurn,
                vec![Block::text("Postgres is still failing.")],
            ),
        ],
        Vec::new(),
    );
    let outcome = run::sample(&case, &base, &CONFIG, &script, &mut Spent::default())
        .await
        .unwrap();
    let requests = script.requests.borrow();
    let (lost, failed) = &results(&requests[2])[0];
    assert!(failed, "{lost}");
    assert!(lost.contains("\"code\":\"orchestration_error\""), "{lost}");
    let (second, failed) = &results(&requests[3])[0];
    assert!(!failed, "{second}");
    let tools: Vec<&str> = outcome
        .calls
        .iter()
        .map(|call| call.tool.as_str())
        .collect();
    assert_eq!(tools, ["ToolSearch", "s1_thread_read", "s1_thread_read"]);
    assert_eq!(outcome.calls[1].failed, Some(true));
    assert_eq!(outcome.calls[2].failed, Some(false));
    let checks = grade::grade(&case.expect, outcome.as_run());
    assert!(checks.iter().all(|check| check.pass), "{checks:?}");
}

#[tokio::test]
async fn unknown_arguments_are_refused_like_the_daemon() {
    let case = case("tt-three-new-threads-one-per-bug");
    let base = Base::build(
        &Template::load(&root(), Harness::Claude).unwrap(),
        Model::ClaudeSonnet55,
        BaseKey::of(&case),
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
