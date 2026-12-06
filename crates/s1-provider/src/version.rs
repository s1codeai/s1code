use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::LaunchCommand;

const VERSION_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn cli_version(command: &LaunchCommand) -> Option<String> {
    let output = tokio::time::timeout(
        VERSION_TIMEOUT,
        Command::new(&command.program)
            .arg("--version")
            .env_clear()
            .envs(&command.env)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    first_line(&output.stdout).or_else(|| first_line(&output.stderr))
}

fn first_line(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn script(dir: &std::path::Path, name: &str, body: &str) -> LaunchCommand {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        LaunchCommand {
            program: path.to_string_lossy().into_owned(),
            args: Vec::new(),
            env: Default::default(),
        }
    }

    #[tokio::test]
    async fn reads_version_from_stdout() {
        let dir = tempfile::tempdir().unwrap();
        let command = script(dir.path(), "stdout", "echo '1.2.3'; echo 'noise' >&2");
        assert_eq!(cli_version(&command).await.as_deref(), Some("1.2.3"));
    }

    #[tokio::test]
    async fn falls_back_to_stderr_when_stdout_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let command = script(dir.path(), "stderr", "echo '0.73.1' >&2");
        assert_eq!(cli_version(&command).await.as_deref(), Some("0.73.1"));
    }

    #[tokio::test]
    async fn rejects_failed_or_silent_commands() {
        let dir = tempfile::tempdir().unwrap();
        let failed = script(dir.path(), "failed", "echo '1.0.0'; exit 1");
        assert_eq!(cli_version(&failed).await, None);
        let silent = script(dir.path(), "silent", "exit 0");
        assert_eq!(cli_version(&silent).await, None);
    }
}
