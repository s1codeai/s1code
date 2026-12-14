use serde_json::Value;

use super::base::{Base, normalize_tool_name};
use super::case::{Arm, Case};
use super::error::EvalError;
use super::grade::{self, Call, Run};
use super::messages::{self, TOOL_LOADED};
use super::model::{Effort, ShellModel};
use super::provider::ModelClient;
use super::sample::Sample;
use super::tools::{self, Simulator};
use super::wire::{Block, Message, Role, StopReason, ToolResultContent, ToolUse, Usage};

#[derive(Clone, Copy, Debug)]
pub struct RunConfig {
    pub effort: Effort,
    pub max_steps: usize,
    pub shell_model: ShellModel,
    pub arm: Arm,
}

#[derive(Clone, Debug, Default)]
pub struct Spent {
    pub usage: Usage,
    pub shell_usage: Usage,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub calls: Vec<Call>,
    pub text: String,
    pub stop_reason: StopReason,
    pub final_text: String,
    pub model_calls: usize,
    pub cwd: String,
    pub linked: Vec<String>,
    pub transcript: Vec<Message>,
    pub pasted: String,
    pub world_files: Vec<String>,
}

impl Outcome {
    pub fn as_run(&self) -> Run<'_> {
        Run {
            calls: &self.calls,
            text: &self.text,
            stop_reason: &self.stop_reason,
            final_text: &self.final_text,
            linked: &self.linked,
            cwd: &self.cwd,
            pasted: &self.pasted,
            world_files: &self.world_files,
        }
    }
}

fn recorded(step: usize, call: ToolUse<'_>) -> Call {
    let tool = normalize_tool_name(call.name);
    let mut input = call.input.clone();
    match (&mut input, tool.as_str()) {
        (Value::Object(object), "Bash") if !object.contains_key("command") => {
            if let Some(cmd) = object.get("cmd").cloned() {
                object.insert("command".into(), cmd);
            }
        }
        (Value::String(patch), "Edit") => {
            input = serde_json::json!({ "patch": patch.clone() });
        }
        (Value::Object(object), "Agent") if !call.name.ends_with("spawn_agent") => {
            object
                .entry("run_in_background")
                .or_insert(Value::Bool(true));
        }
        _ => {}
    }
    Call {
        step,
        tool,
        input,
        id: Some(call.id.to_owned()),
        failed: None,
        output: None,
    }
}

pub fn max_steps(case: &Case, config: &RunConfig) -> usize {
    case.max_steps.map_or(config.max_steps, |steps| steps.get())
}

pub async fn sample<C: ModelClient>(
    case: &Case,
    base: &Base,
    config: &RunConfig,
    client: &C,
    spent: &mut Spent,
) -> Result<Outcome, EvalError> {
    let mut sample = Sample::new(case, base).await?;
    let mut conversation = messages::build(&mut sample)?;
    let start = conversation.len();
    let simulator = Simulator {
        client,
        model: config.shell_model,
    };
    let mut calls: Vec<Call> = Vec::new();
    let mut said: Vec<String> = Vec::new();
    let mut stop_reason = StopReason::MaxSteps;
    let mut final_text = String::new();
    let mut model_calls = 0;
    let pasted = case.pasted();
    let world_files = case.world_files();
    let expect = case.expect_for(config.arm);
    let early = |calls: &[Call], said: &[String], stop_reason: &StopReason, linked: &[String]| {
        let text = said.join("\n\n");
        grade::failed_early(
            expect,
            Run {
                calls,
                text: &text,
                stop_reason,
                final_text: "",
                linked,
                cwd: &base.environment.cwd,
                pasted: &pasted,
                world_files: &world_files,
            },
        )
    };
    let result = async {
        for step in 0..max_steps(case, config) {
            model_calls += 1;
            let body = messages::agent_request(base, &sample.tools, &conversation, config.effort);
            let response = client.messages(&body).await?;
            spent.usage.add(&response.usage);
            let texts: Vec<String> = response
                .content
                .iter()
                .filter_map(Block::as_text)
                .map(str::to_owned)
                .collect();
            said.extend(texts.iter().cloned());
            let uses: Vec<Block> = response
                .content
                .iter()
                .filter(|block| block.as_tool_use().is_some())
                .cloned()
                .collect();
            conversation.push(Message {
                role: Role::Assistant,
                content: response.content,
            });
            calls.extend(
                uses.iter()
                    .filter_map(Block::as_tool_use)
                    .filter(|call| sample.has_tool(call.name))
                    .map(|call| recorded(step, call)),
            );
            if response.stop_reason != Some(StopReason::ToolUse) {
                stop_reason = response.stop_reason.unwrap_or(StopReason::Unknown);
                final_text = texts.join("\n\n");
                break;
            }
            if early(&calls, &said, &stop_reason, &sample.linked) {
                stop_reason = StopReason::FailedEarly;
                break;
            }
            let results = answer_tools(&mut sample, &simulator, &uses, &mut calls).await?;
            conversation.push(Message {
                role: Role::User,
                content: results,
            });
            if early(&calls, &said, &stop_reason, &sample.linked) {
                stop_reason = StopReason::FailedEarly;
                break;
            }
        }
        Ok::<(), EvalError>(())
    }
    .await;
    spent.shell_usage.merge(&sample.shell_usage);
    result?;
    Ok(Outcome {
        calls,
        text: said.join("\n\n"),
        stop_reason,
        final_text,
        model_calls,
        cwd: base.environment.cwd.clone(),
        linked: sample.linked.clone(),
        transcript: conversation.split_off(start),
        pasted,
        world_files,
    })
}

async fn answer_tools<C: ModelClient>(
    sample: &mut Sample<'_>,
    simulator: &Simulator<'_, C>,
    uses: &[Block],
    calls: &mut [Call],
) -> Result<Vec<Block>, EvalError> {
    let mut results = Vec::new();
    for call in uses.iter().filter_map(Block::as_tool_use) {
        let result = tools::answer(sample, simulator, call).await?;
        if let Block::ToolResult {
            content, is_error, ..
        } = &result
            && let Some(own) = calls
                .iter_mut()
                .find(|own| own.id.as_deref() == Some(call.id))
        {
            own.failed = Some(*is_error);
            own.output = Some(content.text());
        }
        results.push(result);
    }
    let loaded = results.iter().any(|result| {
        matches!(
            result,
            Block::ToolResult {
                content: ToolResultContent::References(_),
                ..
            }
        )
    });
    if loaded {
        results.push(Block::text(TOOL_LOADED));
    }
    Ok(results)
}
