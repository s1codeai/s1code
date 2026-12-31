use std::process::Stdio;
use std::time::Duration;

use crate::process::agent_command;

use crate::LaunchCommand;

const VERSION_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn cli_version(command: &LaunchCommand) -> Option<String> {
    let output = tokio::time::timeout(
        VERSION_TIMEOUT,
        agent_command(&command.program, &command.env)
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn script(name: &str) -> LaunchCommand {
        LaunchCommand {
            program: format!(
                "{}/tests/fixtures/version/{name}",
                env!("CARGO_MANIFEST_DIR")
            ),
            args: Vec::new(),
            env: Default::default(),
        }
    }

    #[tokio::test]
    async fn reads_version_from_stdout() {
        assert_eq!(
            cli_version(&script("stdout")).await.as_deref(),
            Some("1.2.3")
        );
    }

    #[tokio::test]
    async fn falls_back_to_stderr_when_stdout_is_empty() {
        assert_eq!(
            cli_version(&script("stderr")).await.as_deref(),
            Some("0.73.1")
        );
    }

    #[tokio::test]
    async fn rejects_failed_or_silent_commands() {
        assert_eq!(cli_version(&script("failed")).await, None);
        assert_eq!(cli_version(&script("silent")).await, None);
    }
}
