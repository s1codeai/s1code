use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use s1_protocol::model::AgentKind;
use s1_protocol::settings::{Settings, SourceControlWritingStyle, SourceControlWritingStyleMode};
use tokio::io::AsyncReadExt;

use super::{Git, text_generation::TextGenerator};
use crate::agent::launcher::Launcher;
use crate::titles::limit_message;

const INSTRUCTION_LIMIT: usize = 20_000;
const REPOSITORY: &str =
    "Follow the repository's established commit message style when examples are available.";
const CONVENTIONAL: &str = "Use Conventional Commits when generating commit subjects. Prefer the narrowest accurate type and include a scope only when it is obvious from the diff. Start the description after the colon with a lowercase word, never a proper noun or acronym, because commitlint rejects a capitalized description.";

pub(super) fn generator(
    launcher: &Launcher,
    settings: &Settings,
    checkout_agent: Option<&str>,
) -> Option<TextGenerator> {
    let selections = [
        settings.source_control_writer_model_selection.as_ref(),
        settings.text_generation_model_selection.as_ref(),
    ];
    if selections.iter().any(Option::is_some) {
        let agents = launcher.agents();
        for selection in selections.into_iter().flatten() {
            let Some(agent) = agents.iter().find(|agent| {
                agent.agent_id == selection.agent_id
                    && agent.enabled
                    && agent.available
                    && agent.text_model.is_some()
            }) else {
                continue;
            };
            let model = agent
                .models
                .iter()
                .find(|model| model.model_id == selection.model_id);
            if model.is_none() && agent.text_model.as_ref() != Some(&selection.model_id) {
                continue;
            }
            let mut selection = selection.clone();
            selection.options = selection.options.normalized(model);
            if let Some(generator) = TextGenerator::for_selection(launcher, selection) {
                return Some(generator);
            }
        }
    }
    checkout_agent.and_then(|agent| TextGenerator::for_agent(launcher, agent))
}

impl Git {
    pub(super) async fn commit_instructions(
        &self,
        style: &SourceControlWritingStyle,
        writer: AgentKind,
    ) -> String {
        match style.mode {
            SourceControlWritingStyleMode::RepoConventions => {
                self.repository_conventions(writer).await
            }
            SourceControlWritingStyleMode::ConventionalCommits => CONVENTIONAL.to_owned(),
            SourceControlWritingStyleMode::Custom => style.custom_instructions.trim().to_owned(),
        }
    }

    async fn repository_conventions(&self, writer: AgentKind) -> String {
        let log = [
            "log",
            "-n",
            "20",
            "--no-merges",
            "--no-show-signature",
            "--pretty=format:%s",
        ];
        let history = self
            .command(&log)
            .max_output_bytes(INSTRUCTION_LIMIT)
            .allow_non_zero_exit()
            .run();
        let agent = repository_instructions(&self.root, "AGENTS.md");
        let claude = async {
            if writer == AgentKind::Claude {
                repository_instructions(&self.root, "CLAUDE.md").await
            } else {
                None
            }
        };
        let (history, agent, claude) = tokio::join!(history, agent, claude);
        let mut sections = vec![REPOSITORY.to_owned()];
        match history {
            Ok(output) if output.success() && !output.stdout.is_empty() => {
                let subjects = String::from_utf8_lossy(&output.stdout);
                sections.push(format!(
                    "Recent commit subjects from this repository:\n{}",
                    subjects.trim()
                ));
            }
            Ok(_) => {}
            Err(error) => tracing::debug!(%error, "cannot read recent commit subjects"),
        }
        if let Some(text) = &agent {
            sections.push(format!("Local AGENTS.md:\n{text}"));
        }
        if let Some(text) = claude.filter(|text| Some(text) != agent.as_ref()) {
            sections.push(format!("Local CLAUDE.md:\n{text}"));
        }
        sections.join("\n\n")
    }
}

async fn repository_instructions(root: &Path, file: &str) -> Option<String> {
    let root = tokio::fs::canonicalize(root).await.ok()?;
    let path = tokio::fs::canonicalize(root.join(file)).await.ok()?;
    if path == root || !path.starts_with(&root) {
        return None;
    }
    let metadata = tokio::fs::metadata(&path).await.ok()?;
    if !metadata.is_file() || metadata.len() > INSTRUCTION_LIMIT as u64 {
        return None;
    }
    let mut text = String::new();
    tokio::fs::File::open(path)
        .await
        .ok()?
        .take(INSTRUCTION_LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .await
        .ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty() && text.len() <= INSTRUCTION_LIMIT).then(|| trimmed.to_owned())
}

pub(super) fn prompt(instructions: &str, selected: &str, patch: &str) -> String {
    let additional = if instructions.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nAdditional instructions:\n{}",
            limit_message(instructions, INSTRUCTION_LIMIT)
        )
    };
    format!(
        "Write a concise Git commit message for the selected files. Use an imperative subject under 73 characters with no trailing period and add a short body only if needed.{additional}\n\nSelected files:\n{}\nDiff:\n{}",
        limit_message(selected, 8_000),
        limit_message(patch, 50_000),
    )
}

pub(super) fn format_message(message: &str, mode: SourceControlWritingStyleMode) -> String {
    static CAPITALIZED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[a-z]+(?:\([^)]*\))?!?: ([A-Z][a-z]*)(?:$|[^A-Za-z0-9])")
            .expect("valid Conventional Commit subject pattern")
    });
    let mut lines = message.lines();
    let subject = lines
        .next()
        .unwrap_or_default()
        .trim()
        .trim_end_matches('.')
        .trim_end();
    let mut subject: String = subject.chars().take(72).collect();
    if mode == SourceControlWritingStyleMode::ConventionalCommits
        && let Some(word) = CAPITALIZED
            .captures(&subject)
            .and_then(|capture| capture.get(1))
    {
        let lower = word.as_str().to_ascii_lowercase();
        subject.replace_range(word.range(), &lower);
    }
    let subject = subject.trim_end();
    let subject = if subject.is_empty() {
        "Update project files"
    } else {
        subject
    };
    let body = lines.collect::<Vec<_>>().join("\n");
    let body = body.trim();
    if body.is_empty() {
        subject.to_owned()
    } else {
        format!("{subject}\n\n{body}")
    }
}
