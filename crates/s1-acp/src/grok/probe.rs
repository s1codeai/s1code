use std::path::Path;
use std::time::Duration;

use s1_protocol::model::ModelInfo;
use s1_provider::json::owned_text_of;
use s1_provider::process::{AgentChild, agent_command, kill_child};
use s1_provider::{LaunchCommand, ProviderAccount, ProviderStatus, cli_version, spawn_piped};
use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::process::{ChildStdin, ChildStdout};

use super::account;
use super::extension::{API_KEY, CACHED_TOKEN, auth_method, initialize_meta};
use crate::peer::{Framing, Peer};
use crate::profile::AcpProfile;
use crate::protocol::{initialize, parse_session_meta};

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const EFFORT_ORDER: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
const EFFORT_SUFFIX: &str = " Effort";

pub(crate) async fn check(profile: &AcpProfile, command: LaunchCommand) -> ProviderStatus {
    let Ok(work) = tempfile::tempdir() else {
        return ProviderStatus::default();
    };
    if let Some(mut visit) = Visit::open(profile, &command, work.path()).await {
        let mut status = status(&visit.hello);
        if auth_method(&visit.hello) == Some(CACHED_TOKEN) {
            account::describe(&mut visit.peer, &mut status).await;
        }
        visit.close().await;
        return status;
    }
    match cli_version(&command).await {
        Some(line) => ProviderStatus::installed(release(&line)),
        None => ProviderStatus::default(),
    }
}

pub(super) struct Visit {
    child: AgentChild,
    peer: Peer<ChildStdin, BufReader<ChildStdout>>,
    pub(super) hello: Value,
}

impl Visit {
    pub(super) async fn open(
        profile: &AcpProfile,
        command: &LaunchCommand,
        cwd: &Path,
    ) -> Option<Self> {
        let mut agent = agent_command(&command.program, &command.env);
        agent
            .args(&profile.subcommand)
            .args(&command.args)
            .env_clear()
            .envs(&command.env)
            .current_dir(cwd);
        let (child, io) = spawn_piped(&mut agent).ok()?;
        let mut visit = Self {
            child,
            peer: Peer::new(io, None, Framing::Lenient),
            hello: Value::Null,
        };
        let mut greeting = initialize("s1code-provider-test", env!("CARGO_PKG_VERSION"));
        greeting["_meta"] = initialize_meta();
        let answer = visit.peer.exchange("initialize", greeting);
        let Ok(Ok(Ok(hello))) = tokio::time::timeout(PROBE_TIMEOUT, answer).await else {
            visit.close().await;
            return None;
        };
        visit.hello = hello;
        Some(visit)
    }

    pub(super) async fn close(mut self) {
        kill_child(&mut self.child).await;
    }
}

fn release(line: &str) -> Option<String> {
    line.split_ascii_whitespace()
        .find(|word| semver::Version::parse(word).is_ok())
        .map(str::to_owned)
}

fn status(hello: &Value) -> ProviderStatus {
    let method = auth_method(hello);
    let account = match method {
        Some(API_KEY) => ProviderAccount {
            kind: Some("apiKey".into()),
            ..ProviderAccount::default()
        },
        _ => ProviderAccount::default(),
    };
    ProviderStatus {
        account,
        authenticated: hello["authMethods"].is_array().then_some(method.is_some()),
        models: models(hello),
        ..ProviderStatus::installed(owned_text_of(&hello["_meta"], "agentVersion"))
    }
}

fn models(hello: &Value) -> Vec<ModelInfo> {
    let mut models = parse_session_meta(&json!({
        "models": hello["_meta"]["modelState"],
        "configOptions": [{"id": "reasoning_effort", "category": "thought_level"}],
    }))
    .models;
    for model in &mut models {
        model.efforts.sort_by_key(|effort| {
            EFFORT_ORDER
                .iter()
                .position(|known| known == effort)
                .unwrap_or(EFFORT_ORDER.len())
        });
        for name in model.effort_names.values_mut() {
            if let Some(short) = name.strip_suffix(EFFORT_SUFFIX) {
                *name = short.to_owned();
            }
        }
    }
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded(version: &str) -> Value {
        let recorded: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/grok-hello.json")).unwrap();
        recorded[version]["initialize"].clone()
    }

    #[test]
    fn one_greeting_reports_the_version_the_account_and_the_models() {
        for (generation, version) in [("1", "1.0.116"), ("2", "2.0.25")] {
            let status = status(&recorded(generation));
            assert_eq!(status.version.as_deref(), Some(version));
            assert_eq!(status.authenticated, Some(true));
            assert_eq!(status.account.kind.as_deref(), Some("apiKey"));
            assert!(status.account.external_billing());
            let ids: Vec<_> = status.models.iter().map(|m| m.model_id.as_str()).collect();
            assert_eq!(ids, ["grok-4.6", "grok-4.5"]);
            let model = &status.models[0];
            assert!(model.is_default);
            assert_eq!(model.efforts, ["low", "medium", "high", "xhigh"]);
            assert_eq!(model.default_effort.as_deref(), Some("high"));
            assert_eq!(model.effort_names["xhigh"], "Extra High");
        }
    }

    #[test]
    fn only_a_key_or_a_stored_sign_in_counts_as_signed_in() {
        let mut hello = recorded("2");
        hello["authMethods"] = json!([{"id": "grok.com"}]);
        assert_eq!(status(&hello).authenticated, Some(false));
        hello["authMethods"] = json!([{"id": "cached_token"}, {"id": "grok.com"}]);
        let signed_in = status(&hello);
        assert_eq!(signed_in.authenticated, Some(true));
        assert_eq!(signed_in.account, ProviderAccount::default());
        hello["authMethods"] = Value::Null;
        assert_eq!(status(&hello).authenticated, None);
    }

    #[test]
    fn version_output_is_reduced_to_its_release() {
        for (line, expected) in [
            (
                "grok 2.0.25 (d45bc0d81417, public 1.0.116) [unified]",
                "2.0.25",
            ),
            ("grok 1.0.116 (d45bc0d81417)", "1.0.116"),
        ] {
            assert_eq!(release(line).as_deref(), Some(expected));
        }
    }
}
