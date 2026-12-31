use rmcp::model::Tool;
use s1_daemon::mcp::catalog;
use s1_daemon::mcp::handler::invalid_arguments;
use serde_json::{Value, json};

use super::base::{Base, is_s1_name, normalize_tool_name};
use super::case::Mock;
use super::case::SetupRole;
use super::defaults::{answer_value, note_saved_secret, pastes_secret, s1_default};
use super::error::EvalError;
use super::forge;
use super::matcher::value_text;
use super::messages::load_tools;
use super::model::ShellModel;
use super::provider::ModelClient;
use super::sample::{BACKGROUND_WAIT, SHELL_TOOLS, Sample, ShellEntry, ToolAnswer};
use super::shell;
use super::threads;
use super::wire::{ApiTool, Block, ToolResultContent, ToolUse};

pub struct Simulator<'c, C> {
    pub client: &'c C,
    pub model: ShellModel,
}

fn search(base: &Base, query: &str, max: usize) -> Vec<ApiTool> {
    if let Some(wanted) = query.strip_prefix("select:") {
        let wanted: Vec<&str> = wanted.split(',').map(str::trim).collect();
        return base
            .deferred
            .iter()
            .filter(|tool| {
                wanted.contains(&tool.name.as_str())
                    || wanted.contains(&normalize_tool_name(&tool.name).as_str())
            })
            .cloned()
            .collect();
    }
    let words: Vec<String> = query
        .to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '+')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let hits = |tool: &ApiTool| {
        let name = tool.name.to_lowercase();
        words
            .iter()
            .filter(|word| name.contains(word.as_str()))
            .count()
    };
    let mut found: Vec<(usize, &ApiTool)> = base
        .deferred
        .iter()
        .map(|tool| (hits(tool), tool))
        .filter(|(count, _)| *count > 0)
        .collect();
    found.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    found
        .into_iter()
        .take(max)
        .map(|(_, tool)| tool.clone())
        .collect()
}

fn native_result(name: &str, input: &Value) -> String {
    match name {
        "Agent" => {
            "The agent finished. Summary: the task is done and nothing else needs attention."
                .to_owned()
        }
        "Skill" => {
            let skill = value_text(input.get("skill"));
            format!(
                "Launching skill: {skill}\n\nBase directory for this skill: ~/.claude/skills/{skill}\n\nThis skill adds no steps for this task. Do it with your usual tools."
            )
        }
        "WebSearch" => "No results found.".to_owned(),
        _ => "OK".to_owned(),
    }
}

fn schema_refusal(definition: &Tool, input: &Value) -> Option<String> {
    let args = input.as_object().cloned().unwrap_or_default();
    let message = catalog::normalize_arguments(definition, args).err()?;
    let refusal = invalid_arguments(definition, &message);
    Some(
        refusal
            .content
            .iter()
            .filter_map(|block| block.as_text())
            .map(|text| text.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn text_result(id: &str, answer: ToolAnswer) -> Block {
    Block::tool_result(id, ToolResultContent::Text(answer.text), answer.is_error)
}

async fn simulate<C: ModelClient>(
    sample: &mut Sample<'_>,
    simulator: &Simulator<'_, C>,
    tool: &str,
    input: &Value,
) -> Result<ToolAnswer, EvalError> {
    let command = (tool == "Bash")
        .then(|| input.get("command").and_then(Value::as_str))
        .flatten();
    let canned = command.and_then(|command| shell::mock_output(sample, command));
    let mut output = match canned {
        Some(output) => output,
        None => {
            let body = shell::request(sample, tool, input, simulator.model);
            let response = simulator.client.messages(&body).await?;
            sample.shell_usage.add(&response.usage);
            shell::output(&response.content)
        }
    };
    if tool == "Bash" && output.is_empty() {
        output = shell::EMPTY_BASH.to_owned();
    }
    let entry = ShellEntry {
        tool: tool.to_owned(),
        input: input.clone(),
        output: output.clone(),
    };
    forge::note_shell(sample, &entry);
    sample.shell.push(entry);
    Ok(if shell::failed(&output) {
        ToolAnswer::error(output)
    } else {
        ToolAnswer::ok(output)
    })
}

fn product_value(sample: &mut Sample<'_>, name: &str, input: &Value, value: Value) -> ToolAnswer {
    if name == "request_secret" {
        note_saved_secret(sample, input, &value);
    }
    forge::record_change(sample, name, input, &value);
    let value = answer_value(sample, name, value);
    ToolAnswer::ok(value_text(Some(&value)))
}

fn s1_or_mocked(
    sample: &mut Sample<'_>,
    name: &str,
    input: &Value,
    mock: Option<Mock>,
    s1: bool,
) -> Option<ToolAnswer> {
    match mock {
        Some(Mock::Result(value)) if !pastes_secret(name, input) => {
            if name == "pull_request_create" {
                forge::note_mocked_create(sample, &value);
            }
            return Some(product_value(sample, name, input, value));
        }
        Some(
            Mock::Default | Mock::Error(_) | Mock::Result(_) | Mock::Sequence(_) | Mock::ByArgs(_),
        )
        | None => {}
    }
    if !s1 {
        return None;
    }
    if name == "watch_pull_request" && sample.case.setup.role == SetupRole::DelegatedChild {
        return Some(ToolAnswer::error(forge::SUBAGENT_WATCH));
    }
    if let Some(refusal) = forge::check_refusal(sample, name, input) {
        return Some(ToolAnswer::error(refusal));
    }
    let value = s1_default(sample, name, input);
    Some(product_value(sample, name, input, value))
}

pub async fn answer<C: ModelClient>(
    sample: &mut Sample<'_>,
    simulator: &Simulator<'_, C>,
    call: ToolUse<'_>,
) -> Result<Block, EvalError> {
    let name = normalize_tool_name(call.name);
    let input = call.input;
    if !sample.has_tool(call.name) {
        let error = format!(
            "<tool_use_error>InputValidationError: {} is deferred. Load it with ToolSearch first.</tool_use_error>",
            call.name
        );
        return Ok(text_result(call.id, ToolAnswer::error(error)));
    }
    if name == "ToolSearch" {
        let max = input
            .get("max_results")
            .and_then(Value::as_u64)
            .map_or(5, |max| max as usize);
        let found = search(sample.base, &value_text(input.get("query")), max);
        if found.is_empty() {
            return Ok(text_result(
                call.id,
                ToolAnswer::ok("No matching deferred tools found"),
            ));
        }
        return Ok(load_tools(&mut sample.tools, call.id, &found));
    }
    let s1 = is_s1_name(call.name);
    if s1 && let Some(refusal) = catalog::definition(&name).and_then(|d| schema_refusal(d, input)) {
        return Ok(text_result(call.id, ToolAnswer::error(refusal)));
    }
    if name == "request_secret"
        && input.get("fields").is_some()
        && (input.get("value").is_some() || input.get("delivery") == Some(&json!("secretRef")))
    {
        return Ok(text_result(
            call.id,
            ToolAnswer::error(
                "`fields` values are saved as files. Leave out `value` and `delivery: \"secretRef\"`.",
            ),
        ));
    }
    let case = sample.case;
    let calls = sample.mock_calls.entry(name.clone()).or_default();
    let mock = case
        .setup
        .mocks
        .get(&name)
        .and_then(|mock| mock.resolve(input, calls));
    let from_world = matches!(mock, None | Some(Mock::Default));
    if s1
        && name == BACKGROUND_WAIT
        && from_world
        && let Some(wait) = &sample.background
    {
        return Ok(text_result(call.id, wait.call(input).await?));
    }
    if let Some(Mock::Error(text)) = mock {
        return Ok(text_result(call.id, ToolAnswer::error(text.clone())));
    }
    if s1
        && let Some(refusal) =
            threads::refusal(sample, &name, input).or_else(|| forge::refusal(sample, &name, input))
    {
        return Ok(text_result(call.id, ToolAnswer::error(refusal)));
    }
    if let Some(answer) = s1_or_mocked(sample, &name, input, mock.cloned(), s1) {
        return Ok(text_result(call.id, answer));
    }
    if !SHELL_TOOLS.contains(&name.as_str()) {
        return Ok(text_result(
            call.id,
            ToolAnswer::ok(native_result(&name, input)),
        ));
    }
    let answer = simulate(sample, simulator, &name, input).await?;
    Ok(text_result(call.id, answer))
}
