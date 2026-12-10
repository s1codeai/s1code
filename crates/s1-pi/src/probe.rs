use std::io;
use std::time::Duration;

use s1_protocol::model::ModelInfo;
use s1_provider::process::{agent_command, kill_child};
use s1_provider::{LaunchCommand, ProviderAccount, ProviderStatus, cli_version, spawn_piped};

use crate::launch::{self, Purpose};
use crate::normalize::parse_models;
use crate::rpc::{Dialect, request};

const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
const TRUST_FLAGS: [&str; 4] = ["--approve", "-a", "--no-approve", "-na"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProjectTrust {
    Prompted,
    Declined,
}

pub async fn probe(command: LaunchCommand) -> ProviderStatus {
    let Some(version) = cli_version(&command).await else {
        return ProviderStatus::default();
    };
    let fetched = tokio::time::timeout(PROBE_TIMEOUT, async {
        let inventory = inventory(&command, &version, ProjectTrust::Prompted).await;
        if inventory.as_ref().is_err_and(closed_before_answering) && !decides_trust(&command) {
            return self::inventory(&command, &version, ProjectTrust::Declined).await;
        }
        inventory
    })
    .await;

    let mut status = ProviderStatus::installed(Some(version));
    if let Ok(Ok(models)) = fetched {
        status.authenticated = Some(!models.is_empty());
        status.models = models;
        status.account = ProviderAccount {
            kind: Some("pi".into()),
            ..ProviderAccount::default()
        };
    }
    status
}

fn closed_before_answering(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe
    )
}

fn decides_trust(command: &LaunchCommand) -> bool {
    command
        .args
        .iter()
        .any(|arg| TRUST_FLAGS.contains(&arg.as_str()))
}

async fn inventory(
    command: &LaunchCommand,
    version: &str,
    trust: ProjectTrust,
) -> io::Result<Vec<ModelInfo>> {
    let mut cmd = agent_command(&command.program, &command.env);
    let args = launch::args(&command.args, Purpose::Probe).map_err(io::Error::other)?;
    cmd.args(["--mode", "rpc", "--no-session"])
        .args(args)
        .args(["--offline", "--no-extensions"]);
    if Dialect::of(version) == Dialect::Current {
        cmd.arg("--no-mcp");
    }
    if trust == ProjectTrust::Declined {
        cmd.arg("--no-approve");
    }
    cmd.env_clear().envs(&command.env).env("PI_OFFLINE", "1");
    let (mut child, mut io) = spawn_piped(&mut cmd)?;
    let state = request(&mut io, "p-state", "get_state").await?;
    let models = request(&mut io, "p-models", "get_available_models").await?;
    drop(io);
    kill_child(&mut child).await;
    parse_models(&models, &state).ok_or_else(|| io::Error::other("Invalid pi model inventory"))
}
