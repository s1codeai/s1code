use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Serialize;

use super::base::{NEUTRAL_IDENTITY, all_s1_tools, codex_additional_context, system_append};
use super::case::{Harness, Kind, SetupRole};
use super::error::EvalError;
use super::grade::{Call, Check};
use super::model::{Model, ShellModel};
use super::secret::Diagnostics;
use super::wire::{Message, StopReason, Usage};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultRow {
    pub id: String,
    pub kind: Kind,
    pub pattern: String,
    pub role: SetupRole,
    pub model: &'static str,
    pub shell_model: &'static str,
    pub pass: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub usage: Usage,
    pub shell_usage: Usage,
    #[serde(flatten)]
    pub graded: Option<Graded>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Graded {
    pub checks: Vec<Check>,
    pub calls: Vec<Call>,
    pub text: String,
    pub stop_reason: StopReason,
    pub final_text: String,
    pub model_calls: usize,
    pub cwd: String,
    pub linked: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<Diagnostics>,
    pub transcript: Vec<Message>,
}

impl ResultRow {
    fn finished(&self) -> bool {
        self.error.is_none()
    }
}

fn pass_rate(rows: &[&ResultRow]) -> Option<f64> {
    let finished: Vec<_> = rows.iter().filter(|row| row.finished()).collect();
    if finished.is_empty() {
        return None;
    }
    let passed = finished.iter().filter(|row| row.pass).count();
    Some(passed as f64 / finished.len() as f64)
}

fn percent(rate: Option<f64>) -> String {
    match rate {
        Some(rate) => format!("{}%", (rate * 100.0).round()),
        None => "-".to_owned(),
    }
}

fn size(chars: usize) -> String {
    format!("{chars} chars (~{} tokens)", (chars as f64 / 4.0).round())
}

pub fn context_report(model: Model) -> String {
    let system = match model.harness() {
        Harness::Claude => system_append(Harness::Claude, true).chars().count(),
        Harness::Codex => codex_additional_context().to_string().chars().count(),
    };
    let tools = all_s1_tools();
    let descriptions: usize = tools
        .iter()
        .map(|tool| {
            tool.description
                .as_deref()
                .unwrap_or_default()
                .chars()
                .count()
        })
        .sum();
    let schemas = serde_json::to_string(&tools)
        .unwrap_or_default()
        .chars()
        .count();
    format!(
        "- s1code context: system text {}, tool descriptions {}, full tool schemas {} across {} tools.",
        size(system),
        size(descriptions),
        size(schemas),
        tools.len()
    )
}

fn table(title: &str, rows: &[ResultRow], key: impl Fn(&ResultRow) -> String) -> Vec<String> {
    let mut groups: BTreeMap<String, Vec<&ResultRow>> = BTreeMap::new();
    for row in rows {
        groups.entry(key(row)).or_default().push(row);
    }
    let mut lines = vec![
        format!("## {title}\n"),
        "| Group | Pass |".to_owned(),
        "| --- | --- |".to_owned(),
    ];
    for (group, members) in groups {
        let errored = members.iter().filter(|row| !row.finished()).count();
        let note = if errored > 0 {
            format!(", {errored} errored")
        } else {
            String::new()
        };
        lines.push(format!(
            "| {group} | {} of {}{note} |",
            percent(pass_rate(&members)),
            members.len() - errored
        ));
    }
    lines.push(String::new());
    lines
}

pub struct SummaryOptions<'a> {
    pub header: &'a str,
    pub model: Model,
    pub shell_model: ShellModel,
}

pub fn summarize(rows: &[ResultRow], options: &SummaryOptions<'_>) -> String {
    let mut agent = Usage::default();
    let mut shell = Usage::default();
    for row in rows {
        agent.merge(&row.usage);
        shell.merge(&row.shell_usage);
    }
    let agent_cost = agent.cost(options.model.price());
    let shell_cost = shell.cost(options.shell_model.price());
    let cost = agent_cost + shell_cost;
    let all: Vec<&ResultRow> = rows.iter().collect();
    let finished = rows.iter().filter(|row| row.finished()).count();
    let mut errored: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows.iter().filter(|row| !row.finished()) {
        *errored.entry(row.id.as_str()).or_default() += 1;
    }
    let per_sample = if rows.is_empty() {
        0.0
    } else {
        cost / rows.len() as f64
    };
    let mut lines = vec![
        "# MCP tool-use eval\n".to_owned(),
        format!("- {}", options.header),
        format!(
            "- Pass: {} of {finished} samples.",
            percent(pass_rate(&all))
        ),
    ];
    if !errored.is_empty() {
        let listed: Vec<String> = errored
            .iter()
            .map(|(id, count)| format!("{id} ×{count}"))
            .collect();
        lines.push(format!(
            "- Errored: {}. These samples did not finish, even after retries, so pass rates leave them out; tokens they spent are counted.",
            listed.join(", ")
        ));
    }
    lines.push(format!(
        "- Estimated cost ${cost:.2}, ${per_sample:.3} per sample."
    ));
    lines.push(format!(
        "- Agent tokens: {} (${agent_cost:.2}).",
        agent.describe()
    ));
    lines.push(format!(
        "- Shell simulator ({}) tokens: {} (API-price estimate ${shell_cost:.2}).",
        options.shell_model.id(),
        shell.describe()
    ));
    lines.push(format!(
        "- The captured Claude Code identity line is replaced with \"{NEUTRAL_IDENTITY}\""
    ));
    if rows.iter().any(|row| row.role == SetupRole::NativeSubagent) {
        lines.push("- native-subagent cases are approximate: the harness gives subagents their own system prompt, which this runner does not rebuild. s1code's append is left out, and s1code registers no SubagentStart hook, so nothing is added after the task.".to_owned());
    }
    lines.push(String::new());
    lines.extend(table("Cases", rows, |row| row.id.clone()));
    lines.extend(table("By kind", rows, |row| row.kind.as_str().to_owned()));
    lines.extend(table("By pattern", rows, |row| row.pattern.clone()));
    lines.join("\n")
}

pub fn write(out: &Path, rows: &[ResultRow], summary: &str) -> Result<(), EvalError> {
    let failed = |path: &Path| {
        let path = path.to_path_buf();
        move |source| EvalError::Write { path, source }
    };
    fs::create_dir_all(out).map_err(failed(out))?;
    let mut lines = String::new();
    for row in rows {
        lines.push_str(&serde_json::to_string(row)?);
        lines.push('\n');
    }
    let results = out.join("results.jsonl");
    fs::write(&results, lines).map_err(failed(&results))?;
    let summary_path = out.join("summary.md");
    fs::write(&summary_path, summary).map_err(failed(&summary_path))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, pass: bool, error: Option<&str>) -> ResultRow {
        ResultRow {
            id: id.to_owned(),
            kind: Kind::Bad,
            pattern: "p".to_owned(),
            role: SetupRole::Top,
            model: "claude-sonnet-5-5",
            shell_model: "claude-haiku-5-5",
            pass,
            error: error.map(str::to_owned),
            usage: Usage {
                input: 1_000_000,
                ..Usage::default()
            },
            shell_usage: Usage::default(),
            graded: None,
        }
    }

    #[test]
    fn summaries_leave_errors_out_of_pass_rates_but_count_their_tokens() {
        let rows = [
            row("a", true, None),
            row("a", false, None),
            row("b", false, Some("Model API 529")),
        ];
        let summary = summarize(
            &rows,
            &SummaryOptions {
                header: "h",
                model: Model::ClaudeSonnet55,
                shell_model: ShellModel::ClaudeHaiku55,
            },
        );
        assert!(summary.contains("- Pass: 50% of 2 samples."), "{summary}");
        assert!(summary.contains("- Errored: b ×1."), "{summary}");
        assert!(
            summary.contains("- Estimated cost $6.00, $2.000 per sample."),
            "{summary}"
        );
        assert!(summary.contains("| a | 50% of 2 |"), "{summary}");
        assert!(summary.contains("| b | - of 0, 1 errored |"), "{summary}");
    }
}
