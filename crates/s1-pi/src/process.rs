use s1_protocol::platform::canonicalize;

use std::io::BufRead;
use std::path::{Path, PathBuf};

use s1_provider::process::{agent_command, kill_child};
use s1_provider::{SessionConfig, StartError, spawn_piped, start_error};
use serde_json::Value;
use tokio::io::BufReader;
use tokio::process::{ChildStdin, ChildStdout};

use crate::launch::{self, Purpose, mode_token, write_bridge};
use crate::normalize::split_model_ref;
use crate::rpc::{Dialect, EXIT_GRACE, Peer, STARTUP_TIMEOUT, request};

pub(crate) type ProcessPeer = Peer<ChildStdin, BufReader<ChildStdout>>;

const MCP_VARIABLES: [&str; 5] = [
    "S1_PI_MCP_URL",
    "S1_PI_MCP_NAME",
    "S1_PI_MCP_AUTH",
    "S1_PI_MCP_DIRECT",
    "S1_PI_MCP_UNASKED",
];

fn matches_cwd(path: &Path, cwd: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = String::new();
    let session_cwd = std::io::BufReader::new(file)
        .read_line(&mut header)
        .ok()
        .and_then(|_| serde_json::from_str::<Value>(&header).ok());
    let Some(session_cwd) = session_cwd.as_ref().and_then(|value| value["cwd"].as_str()) else {
        return true;
    };
    let session_cwd = Path::new(session_cwd);
    session_cwd == cwd || canonicalize(cwd).is_ok_and(|real| real == session_cwd)
}

pub(crate) async fn open(
    config: &SessionConfig,
    dialect: Dialect,
) -> Result<(ProcessPeer, String, Option<String>), StartError> {
    let failure = match &config.resume {
        Some(resume) => match resume_session(config, &config.cwd.join(resume), dialect).await {
            Ok((peer, id)) => return Ok((peer, id, None)),
            Err(ResumeError::Unavailable(reason)) => Some(reason.to_owned()),
            Err(ResumeError::Start(error)) => return Err(error),
        },
        None => None,
    };
    let mut peer = spawn(config, None, dialect)?;
    let id = peer.ready(config).await?;
    Ok((peer, id, failure))
}

enum ResumeError {
    Unavailable(&'static str),
    Start(StartError),
}

impl From<StartError> for ResumeError {
    fn from(error: StartError) -> Self {
        Self::Start(error)
    }
}

async fn resume_session(
    config: &SessionConfig,
    path: &Path,
    dialect: Dialect,
) -> Result<(ProcessPeer, String), ResumeError> {
    if matches_cwd(path, &config.cwd) {
        let mut peer = spawn(config, Some(path), dialect)?;
        return match peer.ready(config).await {
            Ok(id) if opened(&config.cwd, path, &id) => Ok((peer, id)),
            Ok(_) | Err(StartError::Failed(_)) => {
                peer.stop().await;
                Err(ResumeError::Unavailable(
                    "pi could not open the requested session",
                ))
            }
            Err(error) => Err(error.into()),
        };
    }
    let Some(forked) = fork_into_cwd(config, path).await else {
        return Err(ResumeError::Unavailable(
            "pi session is unavailable in the current workspace",
        ));
    };
    let mut peer = spawn(config, Some(&forked), dialect)?;
    match peer.ready(config).await {
        Ok(id) => Ok((peer, id)),
        Err(StartError::Failed(_)) => {
            peer.stop().await;
            Err(ResumeError::Unavailable(
                "pi could not open the forked session",
            ))
        }
        Err(error) => Err(error.into()),
    }
}

fn opened(cwd: &Path, requested: &Path, id: &str) -> bool {
    cwd.join(id) == requested || canonicalize(requested).is_ok_and(|real| real == Path::new(id))
}

async fn fork_into_cwd(config: &SessionConfig, source: &Path) -> Option<PathBuf> {
    let args = launch::args(&config.args, Purpose::Session).ok()?;
    let mut command = agent_command(&config.program, &config.env);
    command
        .args(["--mode", "rpc"])
        .args(args)
        .args(["--no-extensions", "--no-tools", "--fork"])
        .arg(source)
        .env_clear()
        .envs(&config.env)
        .current_dir(&config.cwd);
    let (mut child, mut io) = spawn_piped(&mut command).ok()?;
    let state =
        tokio::time::timeout(STARTUP_TIMEOUT, request(&mut io, "fork-state", "get_state")).await;
    io.close_writer().await;
    let _ = tokio::time::timeout(EXIT_GRACE, child.wait()).await;
    kill_child(&mut child).await;
    let file = PathBuf::from(state.ok()?.ok()?["sessionFile"].as_str()?);
    (file != source && file.is_file()).then_some(file)
}

fn spawn(
    config: &SessionConfig,
    resume: Option<&Path>,
    dialect: Dialect,
) -> Result<ProcessPeer, StartError> {
    let bridge_dir = tempfile::tempdir()?;
    let bridge = write_bridge(bridge_dir.path())?;

    let mut env = config.env.clone();
    for name in MCP_VARIABLES {
        env.remove(name);
    }
    env.insert("S1_PI_MODE".into(), mode_token(config.mode).into());
    env.insert(
        "S1_PI_EXTENSION".into(),
        bridge.to_string_lossy().into_owned(),
    );
    if let Some(mcp) = &config.mcp {
        env.insert("S1_PI_MCP_URL".into(), mcp.url.clone());
        env.insert("S1_PI_MCP_NAME".into(), mcp.name.clone());
        env.insert("S1_PI_MCP_AUTH".into(), mcp.authorization.clone());
        env.insert(
            "S1_PI_MCP_DIRECT".into(),
            s1_provider::DEFERRED_DIRECT_TOOLS.join(","),
        );
        env.insert("S1_PI_MCP_UNASKED".into(), mcp.unasked_tools.join(","));
    }

    let args = launch::args(&config.args, Purpose::Session)
        .map_err(|error| StartError::Failed(error.into()))?;
    let mut command = agent_command(&config.program, &config.env);
    command
        .args(["--mode", "rpc"])
        .args(args)
        .arg("--extension")
        .arg(&bridge);
    if let Some(resume) = resume {
        command.arg("--session").arg(resume);
    }
    if let Some(model) = &config.model {
        if let Some((provider, id)) = split_model_ref(model) {
            command.args(["--provider", provider, "--model", id]);
        } else {
            command.arg("--model").arg(model);
        }
    }
    if let Some(effort) = &config.effort {
        command.arg("--thinking").arg(effort);
    }
    for instruction in &config.instructions {
        if !instruction.text.trim().is_empty() {
            command.arg("--append-system-prompt").arg(&instruction.text);
        }
    }
    command.env_clear().envs(&env).current_dir(&config.cwd);
    let (child, io) =
        spawn_piped(&mut command).map_err(|error| start_error(&config.program, error))?;
    Ok(Peer::over(io, dialect).owning(child, bridge_dir))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn session_header_recognizes_only_the_launch_workspace() {
        let project = tempfile::tempdir().unwrap();
        let other_project = tempfile::tempdir().unwrap();
        let session = project.path().join("session.jsonl");
        let cwd = canonicalize(project.path()).unwrap();
        let header = json!({"type": "session", "cwd": cwd});
        std::fs::write(&session, format!("{header}\n")).unwrap();
        assert!(matches_cwd(&session, project.path()));
        assert!(!matches_cwd(&session, other_project.path()));
        assert!(!matches_cwd(
            &session.with_extension("missing"),
            project.path()
        ));
    }
}
