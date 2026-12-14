mod background;
mod base;
mod case;
mod defaults;
mod error;
mod file_links;
mod forge;
mod grade;
mod matcher;
mod messages;
mod model;
mod provider;
mod report;
mod run;
mod sample;
mod secret;
mod shell;
#[cfg(test)]
mod tests;
mod threads;
mod tools;
mod wire;

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail};
use clap::Parser;
use futures::future::join_all;
use futures::stream::{self, StreamExt};
use tokio::sync::Semaphore;

use base::{Base, BaseKey, Template, is_forge_tool};
use case::{Arm, Case, Harness};
use error::EvalError;
use model::{Effort, Model, ShellModel};
use provider::Provider;
use report::{Graded, ResultRow, SummaryOptions};
use run::{RunConfig, Spent};
use sample::Sample;

const DEFAULT_SAMPLES: usize = 2;
const DEFAULT_MAX_STEPS: usize = 6;
const CODEX_UNSUPPORTED: &str = "Codex models (gpt-*) are not supported yet. T3 replays them in Codex code mode, where the model writes JavaScript cells that call the tools, and this runner has no JavaScript sandbox to run those cells. Use a Claude model, or --context to size s1code's Codex text.";
const PROXY_SHELL_UNSUPPORTED: &str = "GPT shell models need T3's CLIProxyAPI path, which this runner does not port. Use claude-haiku-5-5 (the default), claude-sonnet-5-5 or claude-opus-5-5.";

#[derive(Debug, Parser)]
#[command(
    name = "cargo xtask mcp-tool-use",
    about = "Replays the MCP tool-use cases on a model and grades how it uses s1code's tools."
)]
struct Args {
    #[arg(
        long = "case",
        value_name = "IDS",
        value_delimiter = ',',
        help = "Run only these case ids (comma-separated or repeated)"
    )]
    case: Vec<String>,
    #[arg(
        long = "cases",
        value_name = "FILE",
        help = "Read cases from these .ndjson files instead of evals/mcp-tool-use/cases/"
    )]
    cases: Vec<PathBuf>,
    #[arg(
        long,
        help = "Samples per case; unset runs 2, and a 3rd when those disagree"
    )]
    samples: Option<NonZeroUsize>,
    #[arg(long, default_value = "8", help = "Samples in flight at once")]
    concurrency: NonZeroUsize,
    #[arg(
        long = "max-steps",
        help = "Model calls per sample, unless the case sets maxSteps [default: 6]"
    )]
    max_steps: Option<NonZeroUsize>,
    #[arg(
        long,
        value_enum,
        default_value = "claude-sonnet-5-5",
        help = "Agent model"
    )]
    model: Model,
    #[arg(
        long = "shell-model",
        value_enum,
        default_value = "claude-haiku-5-5",
        help = "Model that plays the shell"
    )]
    shell_model: ShellModel,
    #[arg(long, value_enum, help = "Agent effort [default: high]")]
    effort: Option<Effort>,
    #[arg(
        long,
        value_enum,
        default_value = "tools",
        help = "tools: s1code as shipped; raw: no PR or issue tools and no PR linking text"
    )]
    arm: Arm,
    #[arg(long, help = "Directory for results.jsonl and summary.md")]
    out: Option<PathBuf>,
    #[arg(
        long = "dry-run",
        help = "Print one request body per case and call no model"
    )]
    dry_run: bool,
    #[arg(
        long,
        help = "Print the size of s1code's text and tool schemas and exit"
    )]
    context: bool,
}

pub fn run(root: &Path, args: impl IntoIterator<Item = String>) -> Result<bool> {
    let args = Args::parse_from(std::iter::once("cargo xtask mcp-tool-use".to_owned()).chain(args));
    if args.context {
        println!("{}", report::context_report(args.model));
        return Ok(true);
    }
    if args.model.harness() == Harness::Codex {
        bail!(CODEX_UNSUPPORTED);
    }
    if args.shell_model.price().is_none() {
        bail!(PROXY_SHELL_UNSUPPORTED);
    }
    let runtime = tokio::runtime::Runtime::new().context("starting the async runtime")?;
    runtime.block_on(evaluate(root, args))
}

fn select(root: &Path, args: &Args) -> Result<Vec<Case>> {
    let files = if args.cases.is_empty() {
        case::default_case_files(root)?
    } else {
        args.cases.clone()
    };
    let cases = case::load(&files, root)?;
    let missing: Vec<&String> = args
        .case
        .iter()
        .filter(|id| !cases.iter().any(|case| &case.id == *id))
        .collect();
    if !missing.is_empty() {
        eprintln!("mcp-tool-use: no case has the id {missing:?}");
    }
    let harness = args.model.harness();
    let selected: Vec<Case> = cases
        .into_iter()
        .filter(|case| args.case.is_empty() || args.case.contains(&case.id))
        .filter(|case| case.setup.harness.is_none_or(|only| only == harness))
        .collect();
    let (selected, unreplayable): (Vec<Case>, Vec<Case>) = selected
        .into_iter()
        .partition(|case| args.arm == Arm::Tools || !replays_forge_tool(case));
    if !unreplayable.is_empty() {
        let ids: Vec<&str> = unreplayable.iter().map(|case| case.id.as_str()).collect();
        eprintln!(
            "mcp-tool-use: --arm raw skips {} cases whose prior turns call PR or issue tools: {}",
            ids.len(),
            ids.join(", ")
        );
    }
    if selected.is_empty() {
        return Err(EvalError::NoCase.into());
    }
    Ok(selected)
}

fn replays_forge_tool(case: &Case) -> bool {
    case.prior_calls().any(|call| is_forge_tool(&call.tool))
}

fn bases(
    template: &Template,
    model: Model,
    arm: Arm,
    cases: &[Case],
) -> Result<BTreeMap<BaseKey, Base>> {
    let keys: BTreeSet<BaseKey> = cases.iter().map(|case| BaseKey::of(case, arm)).collect();
    keys.into_iter()
        .map(|key| Ok((key, Base::build(template, model, key)?)))
        .collect()
}

async fn evaluate(root: &Path, args: Args) -> Result<bool> {
    let selected = select(root, &args)?;
    let template = Template::load(root, Harness::Claude)?;
    let bases = bases(&template, args.model, args.arm, &selected)?;
    let base_for = |case: &Case| &bases[&BaseKey::of(case, args.arm)];
    let effort = args.effort.unwrap_or(Effort::High);
    if args.dry_run {
        for case in &selected {
            let base = base_for(case);
            let mut sample = Sample::new(case, base).await?;
            let conversation = messages::build(&mut sample)?;
            let body = messages::agent_request(base, &sample.tools, &conversation, effort);
            println!("{}", serde_json::to_string(&body)?);
        }
        return Ok(true);
    }
    let Some(out) = args.out.clone() else {
        bail!(
            "Set ANTHROPIC_API_KEY and pass --out <directory>. ANTHROPIC_AUTH_TOKEN and ANTHROPIC_BASE_URL are never used."
        );
    };
    let Some(key) = provider::api_key(root) else {
        bail!(
            "Set ANTHROPIC_API_KEY (in the environment or the repo-root .env) and pass --out <directory>. ANTHROPIC_AUTH_TOKEN and ANTHROPIC_BASE_URL are never used."
        );
    };
    let provider = Provider::new(key)?;
    let commit = git_describe(root);
    let config = RunConfig {
        effort,
        max_steps: args.max_steps.map_or(DEFAULT_MAX_STEPS, NonZeroUsize::get),
        shell_model: args.shell_model,
        arm: args.arm,
    };
    let in_flight = Semaphore::new(args.concurrency.get());
    let runner = Runner {
        model: args.model,
        config,
        provider: &provider,
        in_flight: &in_flight,
    };
    eprintln!(
        "mcp-tool-use: {} cases on {}, {} samples each; this calls paid model APIs.",
        selected.len(),
        args.model.id(),
        args.samples
            .map_or_else(|| "2-3".to_owned(), |n| n.to_string())
    );
    let rows: Vec<ResultRow> = stream::iter(&selected)
        .map(|case| runner.case(case, base_for(case), args.samples))
        .buffered(args.concurrency.get())
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .flatten()
        .collect();
    let samples = args
        .samples
        .map_or_else(|| "2-3 (adaptive)".to_owned(), |n| n.to_string());
    let header = format!(
        "Commit `{commit}`, {} at {} effort, arm {}, {samples} samples per case, template `{}`\n{}",
        args.model.id(),
        effort.as_str(),
        args.arm.as_str(),
        template.file_name(),
        report::context_report(args.model)
    );
    let summary = report::summarize(
        &rows,
        &SummaryOptions {
            header: &header,
            model: args.model,
            shell_model: args.shell_model,
        },
    );
    report::write(&out, &rows, &summary)?;
    println!(
        "Wrote {} samples to {}.\n\n{summary}",
        rows.len(),
        out.display()
    );
    Ok(true)
}

fn git_describe(root: &Path) -> String {
    Command::new("git")
        .args(["describe", "--always", "--dirty"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned())
}

struct Runner<'a> {
    model: Model,
    config: RunConfig,
    provider: &'a Provider,
    in_flight: &'a Semaphore,
}

impl Runner<'_> {
    async fn case(
        &self,
        case: &Case,
        base: &Base,
        samples: Option<NonZeroUsize>,
    ) -> Vec<ResultRow> {
        let count = samples.map_or(DEFAULT_SAMPLES, NonZeroUsize::get);
        let mut rows = join_all((0..count).map(|_| self.sample(case, base))).await;
        let outcomes: BTreeSet<bool> = rows.iter().map(|row| row.pass).collect();
        if samples.is_none() && outcomes.len() > 1 {
            rows.push(self.sample(case, base).await);
        }
        rows
    }

    async fn sample(&self, case: &Case, base: &Base) -> ResultRow {
        let _permit = self.in_flight.acquire().await;
        let mut spent = Spent::default();
        let outcome = run::sample(case, base, &self.config, self.provider, &mut spent).await;
        let mut row = ResultRow {
            id: case.id.clone(),
            kind: case.kind,
            pattern: case.pattern.clone(),
            role: case.setup.role,
            model: self.model.id(),
            shell_model: self.config.shell_model.id(),
            pass: false,
            error: None,
            usage: spent.usage,
            shell_usage: spent.shell_usage,
            graded: None,
        };
        match outcome {
            Ok(outcome) => {
                let expect = case.expect_for(self.config.arm);
                let checks = grade::grade(expect, outcome.as_run());
                let secret = expect.secret.as_ref().map(|secret| {
                    secret::diagnostics(
                        &secret::SecretRun {
                            text: &outcome.text,
                            final_text: &outcome.final_text,
                            calls: &outcome.calls,
                        },
                        secret,
                    )
                });
                row.pass = checks.iter().all(|check| check.pass);
                row.graded = Some(Graded {
                    checks,
                    calls: outcome.calls,
                    text: outcome.text,
                    stop_reason: outcome.stop_reason,
                    final_text: outcome.final_text,
                    model_calls: outcome.model_calls,
                    cwd: outcome.cwd,
                    linked: outcome.linked,
                    secret,
                    transcript: outcome.transcript,
                });
            }
            Err(error) => row.error = Some(self.provider.redact(&error.to_string())),
        }
        let verdict = match (&row.error, row.pass) {
            (Some(_), _) => "ERROR",
            (None, true) => "pass",
            (None, false) => "FAIL",
        };
        eprintln!("{}: {verdict}", row.id);
        row
    }
}
