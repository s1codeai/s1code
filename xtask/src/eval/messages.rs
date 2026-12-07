use serde_json::{Value, json};

use s1_daemon::mcp::tools::tasks::task_prompt;

use super::base::{Base, advertised_name, normalize_tool_name};
use super::case::{Case, PriorTurn, SetupRole};
use super::context;
use super::error::EvalError;
use super::matcher::value_text;
use super::model::Effort;
use super::sample::Sample;
use super::wire::{
    AgentRequest, ApiTool, Block, CacheControl, Message, OutputConfig, Role, SystemBlock, Thinking,
    ThinkingDisplay, ToolReference, ToolResultContent,
};

pub const TOOL_LOADED: &str = "Tool loaded.";
const NOT_MOUNTED: [&str; 3] = [
    "link_pull_request",
    "watch_pull_request",
    "unwatch_pull_request",
];
const SUBAGENT_NOTE: &str = "You are a subagent started by the parent agent's Agent tool. Your final message goes to the parent agent, not to the user.";
const MAIN_COMMITS: [(&str, &str); 3] = [
    (
        "9f2c1ab",
        "feat(web): show the model name in the thread header",
    ),
    (
        "4e7d2c0",
        "fix(server): retry provider start once on ENOENT",
    ),
    ("b81f3d9", "chore: update dependencies"),
];

#[derive(Default)]
pub struct Conversation {
    messages: Vec<Message>,
}

impl Conversation {
    pub fn push(&mut self, role: Role, blocks: impl IntoIterator<Item = Block>) {
        let blocks: Vec<Block> = blocks.into_iter().collect();
        match self.messages.last_mut() {
            Some(last) if last.role == role => last.content.extend(blocks),
            _ => self.messages.push(Message {
                role,
                content: blocks,
            }),
        }
    }

    pub fn into_messages(self) -> Vec<Message> {
        self.messages
    }
}

pub fn git_status(case: &Case) -> String {
    let prior = case.prior_json();
    let world = case.world();
    let branch = world.branch.as_deref().unwrap_or("main");
    let shown_branch = if prior.contains(&format!("Switched to a new branch '{branch}'")) {
        "main"
    } else {
        branch
    };
    let commits: Vec<String> = world
        .commits
        .iter()
        .map(|commit| (commit.sha.as_str(), commit.subject.as_str()))
        .chain(MAIN_COMMITS)
        .filter(|(sha, _)| !prior.contains(&format!(" {sha}] ")))
        .take(5)
        .map(|(sha, subject)| format!("{sha} {subject}"))
        .collect();
    let status = world
        .status
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("(clean)");
    let mut lines = vec![
        "As you answer the user's questions, you can use the following context:".to_owned(),
        "# gitStatus".to_owned(),
        "This is the git status at the start of the conversation. Note that this status is a snapshot in time, and will not update during the conversation.".to_owned(),
        String::new(),
        format!("Current branch: {shown_branch}"),
        String::new(),
        "Main branch (you will usually use this for PRs): main".to_owned(),
        String::new(),
        "Status:".to_owned(),
        status.to_owned(),
        String::new(),
        "Recent commits:".to_owned(),
    ];
    lines.extend(commits);
    lines.push(String::new());
    lines.push("Claude Code attached this context automatically; it isn't part of the user's message. It describes the user's own account and workspace, so they don't need it reported back.".to_owned());
    lines.join("\n")
}

pub fn load_tools(tools: &mut Vec<ApiTool>, id: &str, found: &[ApiTool]) -> Block {
    for tool in found {
        if !tools.iter().any(|loaded| loaded.name == tool.name) {
            tools.push(ApiTool {
                defer_loading: Some(true),
                ..tool.clone()
            });
        }
    }
    let references = found
        .iter()
        .map(|tool| ToolReference {
            tool_name: tool.name.clone(),
        })
        .collect();
    Block::tool_result(id, ToolResultContent::References(references), false)
}

pub fn with_inherited_model(base: &Base, value: Value) -> Value {
    match value {
        Value::Object(mut object) => {
            object.insert("inheritedModel".into(), json!(base.model.id()));
            Value::Object(object)
        }
        other => other,
    }
}

struct PriorCall<'c> {
    id: String,
    name: String,
    deferred: Option<ApiTool>,
    input: &'c Value,
    answer: Value,
    is_error: bool,
}

pub fn build(sample: &mut Sample<'_>) -> Result<Vec<Message>, EvalError> {
    let case = sample.case;
    let base = sample.base;
    let setup = &case.setup;
    if case.prompt.is_empty() && setup.role != SetupRole::Top {
        return Err(EvalError::invalid(
            &case.id,
            "Empty-prompt replay requires a top-level thread.",
        ));
    }
    let native = setup.role == SetupRole::NativeSubagent;
    let mut conversation = Conversation::default();
    let mut reminders: Vec<Block> = base.reminders.iter().map(Block::text).collect();
    reminders.insert(base.git_status_at, Block::reminder(&git_status(case)));
    let notes = [native.then_some(SUBAGENT_NOTE), setup.context.as_deref()];
    reminders.extend(notes.into_iter().flatten().map(Block::reminder));
    conversation.push(Role::User, reminders);
    let tool_search = base
        .find_tool("ToolSearch")
        .map_or_else(|| "ToolSearch".to_owned(), |tool| tool.name.clone());
    let mut next_id = 0usize;
    for (turn_index, turn) in setup.prior_turns.iter().enumerate() {
        let calls = prior_calls(sample, turn_index, turn, &mut next_id)?;
        load_deferred_tools(
            sample,
            &mut conversation,
            &calls,
            &tool_search,
            &mut next_id,
        );
        replay_prior_calls(&mut conversation, calls);
        if let Some(text) = &turn.text {
            conversation.push(turn.role, [Block::text(text.clone())]);
        }
    }
    let user_text = match &case.prompt_context {
        Some(prompt_context) => context::project(&case.prompt, &prompt_context.records),
        None => case.prompt.clone(),
    };
    if !case.prompt.is_empty() {
        let prompt = match setup.role {
            SetupRole::DelegatedChild => task_prompt(&user_text, setup.delegate_role),
            SetupRole::Top | SetupRole::NativeSubagent => user_text,
        };
        conversation.push(Role::User, [Block::text(prompt)]);
    }
    Ok(conversation.into_messages())
}

fn fresh_id(next_id: &mut usize) -> String {
    let id = format!("toolu_prior_{next_id}");
    *next_id += 1;
    id
}

fn prior_calls<'c>(
    sample: &Sample<'_>,
    turn_index: usize,
    turn: &'c PriorTurn,
    next_id: &mut usize,
) -> Result<Vec<PriorCall<'c>>, EvalError> {
    let case = sample.case;
    let base = sample.base;
    let mut calls = Vec::new();
    for (call_index, call) in turn.tool_calls.iter().enumerate() {
        let (name, deferred) = match base.find_tool(&call.tool) {
            Some(tool) => {
                let deferred = base.deferred.iter().any(|d| d.name == tool.name);
                (tool.name.clone(), deferred.then(|| tool.clone()))
            }
            None if NOT_MOUNTED.contains(&call.tool.as_str()) => {
                (advertised_name(&call.tool), None)
            }
            None => {
                return Err(EvalError::invalid(
                    &case.id,
                    format!("unknown prior tool {}", call.tool),
                ));
            }
        };
        let prior = sample.prior_answers.get(&(turn_index, call_index));
        let result = call.result.clone().unwrap_or(Value::Null);
        let answer = match prior {
            Some(answer) => Value::String(answer.text.clone()),
            None if normalize_tool_name(&name) == "orchestrator_capabilities" => {
                with_inherited_model(base, result)
            }
            None => result,
        };
        calls.push(PriorCall {
            id: fresh_id(next_id),
            name,
            deferred,
            input: &call.input,
            answer,
            is_error: prior.is_some_and(|answer| answer.is_error),
        });
    }
    Ok(calls)
}

fn load_deferred_tools(
    sample: &mut Sample<'_>,
    conversation: &mut Conversation,
    calls: &[PriorCall<'_>],
    tool_search: &str,
    next_id: &mut usize,
) {
    let mut unloaded: Vec<ApiTool> = Vec::new();
    for tool in calls.iter().filter_map(|call| call.deferred.as_ref()) {
        if !sample.has_tool(&tool.name) && !unloaded.iter().any(|t| t.name == tool.name) {
            unloaded.push(tool.clone());
        }
    }
    if unloaded.is_empty() {
        return;
    }
    let id = fresh_id(next_id);
    let query = format!(
        "select:{}",
        unloaded
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>()
            .join(",")
    );
    let input = json!({ "query": query, "max_results": unloaded.len() });
    conversation.push(
        Role::Assistant,
        [Block::ToolUse {
            id: id.clone(),
            name: tool_search.to_owned(),
            input,
        }],
    );
    let loaded = load_tools(&mut sample.tools, &id, &unloaded);
    conversation.push(Role::User, [loaded, Block::text(TOOL_LOADED)]);
}

fn replay_prior_calls(conversation: &mut Conversation, calls: Vec<PriorCall<'_>>) {
    for call in calls {
        conversation.push(
            Role::Assistant,
            [Block::ToolUse {
                id: call.id.clone(),
                name: call.name,
                input: call.input.clone(),
            }],
        );
        let text = value_text(Some(&call.answer));
        conversation.push(
            Role::User,
            [Block::tool_result(
                &call.id,
                ToolResultContent::Text(text),
                call.is_error,
            )],
        );
    }
}

pub fn agent_request<'a>(
    base: &Base,
    tools: &'a [ApiTool],
    messages: &'a [Message],
    effort: Effort,
) -> AgentRequest<'a> {
    let last = base.system.len().saturating_sub(1);
    AgentRequest {
        model: base.model.id(),
        max_tokens: 16_000,
        thinking: Thinking::Adaptive {
            display: ThinkingDisplay::Summarized,
        },
        output_config: OutputConfig {
            effort,
            format: None,
        },
        cache_control: CacheControl::Ephemeral,
        system: base
            .system
            .iter()
            .enumerate()
            .map(|(index, text)| SystemBlock {
                text: text.clone(),
                cache_control: (index == last).then_some(CacheControl::Ephemeral),
            })
            .collect(),
        tools,
        messages,
    }
}
