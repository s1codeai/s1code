use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use s1_protocol::model::{
    ProviderCatalog, ProviderSkill, SkillScope, SlashCommand, SlashCommandInput,
};
use s1_provider::LaunchCommand;
use s1_provider::json::{owned_text_of, str_of, text_of};
use s1_provider::process::agent_command;
use serde_json::Value;

use super::probe::Visit;
use crate::profile::AcpProfile;

const INSPECT_TIMEOUT: Duration = Duration::from_secs(4);
const TERMINAL_COMMANDS: [&str; 2] = ["always-approve", "context"];

pub(crate) async fn read(
    profile: &AcpProfile,
    command: &LaunchCommand,
    cwd: &Path,
) -> Option<ProviderCatalog> {
    let greet = async {
        let visit = Visit::open(profile, command, cwd).await?;
        let hello = visit.hello.clone();
        visit.close().await;
        Some(hello)
    };
    let (hello, report) = tokio::join!(greet, inspect(command, cwd));
    if hello.is_none() && report.is_none() {
        return None;
    }
    Some(ProviderCatalog {
        slash_commands: commands(&hello.unwrap_or_default()["_meta"]["availableCommands"]),
        skills: skills(&report.unwrap_or_default()["skills"]),
    })
}

async fn inspect(command: &LaunchCommand, cwd: &Path) -> Option<Value> {
    let output = agent_command(&command.program, &command.env)
        .args(["inspect", "--json"])
        .env_clear()
        .envs(&command.env)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(INSPECT_TIMEOUT, output)
        .await
        .ok()?
        .ok()?;
    output
        .status
        .success()
        .then(|| serde_json::from_slice(&output.stdout).ok())?
}

fn commands(listed: &Value) -> Vec<SlashCommand> {
    listed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = text_of(entry, "name").filter(|name| !TERMINAL_COMMANDS.contains(name))?;
            Some(SlashCommand {
                name: name.to_owned(),
                description: owned_text_of(entry, "description"),
                input: owned_text_of(&entry["input"], "hint")
                    .map(|hint| SlashCommandInput { hint }),
            })
        })
        .collect()
}

fn skills(listed: &Value) -> Vec<ProviderSkill> {
    let mut skills: Vec<_> = listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["userInvocable"] != false)
        .filter_map(|entry| {
            let name = text_of(entry, "name")?;
            Some(ProviderSkill {
                name: name.to_owned(),
                description: owned_text_of(entry, "description"),
                scope: scope(str_of(&entry["source"], "type").unwrap_or_default()),
                invoke: format!("/{name}"),
            })
        })
        .collect();
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills.dedup_by(|a, b| a.name == b.name);
    skills
}

fn scope(source: &str) -> Option<SkillScope> {
    match source {
        "user" => Some(SkillScope::User),
        "project" => Some(SkillScope::Project),
        "plugin" => Some(SkillScope::Plugin),
        "bundled" => Some(SkillScope::System),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn recorded_commands_leave_out_the_ones_that_only_work_in_the_terminal() {
        let recorded: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/grok-hello.json")).unwrap();
        let commands = commands(&recorded["2"]["initialize"]["_meta"]["availableCommands"]);
        let names: Vec<_> = commands.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["compact", "session-info", "feedback"]);
        assert_eq!(commands[2].input.as_ref().unwrap().hint, "feedback text");
    }

    #[test]
    fn inspected_skills_run_by_their_slash_name() {
        let skills = skills(&json!([
            {"name": "ship", "description": "Ship it", "source": {"type": "user", "path": "/a"}, "userInvocable": true},
            {"name": "docs", "description": "", "source": {"type": "bundled", "path": "/b"}},
            {"name": "hidden", "source": {"type": "user", "path": "/c"}, "userInvocable": false}
        ]));
        assert_eq!(
            skills,
            [
                ProviderSkill {
                    name: "docs".into(),
                    description: None,
                    scope: Some(SkillScope::System),
                    invoke: "/docs".into(),
                },
                ProviderSkill {
                    name: "ship".into(),
                    description: Some("Ship it".into()),
                    scope: Some(SkillScope::User),
                    invoke: "/ship".into(),
                },
            ]
        );
    }
}
