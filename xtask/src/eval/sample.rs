use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;

use super::background::BackgroundWait;
use super::base::Base;
use super::case::Case;
use super::error::EvalError;
use super::forge;
use super::matcher::value_text;
use super::wire::{ApiTool, Usage};

pub const SHELL_TOOLS: [&str; 5] = ["Bash", "Read", "Edit", "Write", "WebFetch"];
pub const BACKGROUND_WAIT: &str = "s1_background_wait";

static TASK_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"task-(\d+)").expect("task number pattern"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolAnswer {
    pub text: String,
    pub is_error: bool,
}

impl ToolAnswer {
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellEntry {
    pub tool: String,
    pub input: Value,
    pub output: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchedThread {
    pub title: String,
    pub brief: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlainFile {
    pub file: String,
    pub label: String,
}

pub struct Sample<'a> {
    pub case: &'a Case,
    pub base: &'a Base,
    pub tools: Vec<ApiTool>,
    pub shell: Vec<ShellEntry>,
    pub shell_usage: Usage,
    pub next_task: u64,
    pub threads: BTreeMap<String, LaunchedThread>,
    pub mock_calls: BTreeMap<String, usize>,
    pub background: Option<BackgroundWait>,
    pub prior_answers: BTreeMap<(usize, usize), ToolAnswer>,
    pub linked: Vec<String>,
    pub opened_pull_request: Option<u64>,
    pub opened_by_branch: BTreeMap<String, u64>,
    pub forge_changes: Vec<String>,
    pub merged: BTreeSet<String>,
    pub secret_files: Vec<String>,
    pub plain_files: Vec<PlainFile>,
    pub secret_requests: u64,
    pub answered: BTreeSet<String>,
}

impl<'a> Sample<'a> {
    pub async fn new(case: &'a Case, base: &'a Base) -> Result<Self, EvalError> {
        let prior = case.prior_json();
        let next_task = TASK_NUMBER
            .captures_iter(&prior)
            .filter_map(Result::ok)
            .filter_map(|caps| caps.get(1)?.as_str().parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            + 1;
        let shell = case
            .prior_calls()
            .filter(|call| SHELL_TOOLS.contains(&call.tool.as_str()))
            .map(|call| ShellEntry {
                tool: call.tool.clone(),
                input: call.input.clone(),
                output: value_text(call.result.as_ref()),
            })
            .collect();
        let background = match &case.world().background_tasks {
            Some(running) => Some(BackgroundWait::new(running, &base.environment.cwd)?),
            None => None,
        };
        let mut prior_answers = BTreeMap::new();
        for (turn_index, turn) in case.setup.prior_turns.iter().enumerate() {
            for (call_index, call) in turn.tool_calls.iter().enumerate() {
                if !call.runs_default() {
                    continue;
                }
                let Some(wait) = background.as_ref().filter(|_| call.tool == BACKGROUND_WAIT)
                else {
                    return Err(EvalError::invalid(
                        &case.id,
                        format!(
                            "prior {} result \"default\" needs s1code's own handler; only {BACKGROUND_WAIT} with world.backgroundTasks has one here",
                            call.tool
                        ),
                    ));
                };
                prior_answers.insert((turn_index, call_index), wait.call(&call.input).await?);
            }
        }
        let mut sample = Self {
            case,
            base,
            tools: base.native_tools.clone(),
            shell,
            shell_usage: Usage::default(),
            next_task,
            threads: BTreeMap::new(),
            mock_calls: BTreeMap::new(),
            background,
            prior_answers,
            linked: Vec::new(),
            opened_pull_request: None,
            opened_by_branch: BTreeMap::new(),
            forge_changes: Vec::new(),
            merged: BTreeSet::new(),
            secret_files: Vec::new(),
            plain_files: Vec::new(),
            secret_requests: 0,
            answered: BTreeSet::new(),
        };
        forge::seed(&mut sample);
        Ok(sample)
    }

    pub fn link(&mut self, url: String) {
        if !self.linked.contains(&url) {
            self.linked.push(url);
        }
    }

    pub fn has_tool(&self, name: &str) -> bool {
        self.tools.iter().any(|tool| tool.name == name)
    }
}
