use s1_protocol::onboarding::CallbackMode;
use s1_provider::{
    LaunchCommand,
    setup::{AuthContext, UrlCapture, code_login, command},
};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{fs, path::Path, process::Stdio};
use tokio::process::Command;
use url::Url;

#[cfg(unix)]
pub const INSTALL: &str = "curl -fsSL https://claude.ai/install.sh | bash";
#[cfg(windows)]
pub const INSTALL: &str =
    r#"powershell.exe -NoProfile -Command "irm https://claude.ai/install.ps1 | iex""#;
pub const METHODS: &[&str] = &["claudeai", "console", "sso"];

fn valid_link(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|host| {
                ["claude.ai", "claude.com", "anthropic.com"]
                    .iter()
                    .any(|h| host == *h || host.ends_with(&format!(".{h}")))
            })
    })
}

pub async fn authenticate(
    launch: &LaunchCommand,
    method: &str,
    mode: CallbackMode,
    cwd: &Path,
    cx: &mut AuthContext,
) -> Option<()> {
    let mut cmd = command(launch, cwd);
    cmd.args(["auth", "login", &format!("--{method}")])
        .env("BROWSER", "true");
    #[cfg(unix)]
    let (captured, keep_open) = capture_url(&mut cmd, mode, cwd)?;
    #[cfg(windows)]
    let captured = capture_url(&mut cmd, mode, cwd).ok()?;
    code_login(&mut cmd, cx, valid_link, false, captured).await?;
    #[cfg(unix)]
    drop(keep_open);
    let out = command(launch, cwd)
        .args(["auth", "status", "--json"])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    let status: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    (out.status.success() && status["loggedIn"] == true).then_some(())
}

#[cfg(unix)]
fn capture_url(
    cmd: &mut Command,
    mode: CallbackMode,
    cwd: &Path,
) -> Option<(Option<UrlCapture>, Option<fs::File>)> {
    if mode == CallbackMode::Server {
        use nix::{sys::stat::Mode, unistd::mkfifo};
        let fifo = cwd.join("url");
        mkfifo(&fifo, Mode::S_IRUSR | Mode::S_IWUSR).ok()?;
        let pipe = tokio::net::unix::pipe::OpenOptions::new()
            .open_receiver(&fifo)
            .ok()?;
        let keep_open = std::fs::OpenOptions::new().write(true).open(&fifo).ok()?;
        let helper = cwd.join("browser");
        fs::write(
            &helper,
            "#!/bin/sh\nprintf '%s\\n' \"$1\" > \"$S1_LOGIN_PIPE\"\n",
        )
        .ok()?;
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).ok()?;
        cmd.env("BROWSER", helper).env("S1_LOGIN_PIPE", fifo);
        Some((Some(pipe), Some(keep_open)))
    } else {
        Some((None, None))
    }
}

#[cfg(windows)]
fn capture_url(
    cmd: &mut Command,
    mode: CallbackMode,
    cwd: &Path,
) -> std::io::Result<Option<UrlCapture>> {
    if mode == CallbackMode::Client {
        return Ok(None);
    }
    let helper = cwd.join("browser.cmd");
    fs::write(
        &helper,
        concat!(
            "@echo off\r\n",
            "setlocal DisableDelayedExpansion\r\n",
            "set \"S1_LOGIN_URL=%~1\"\r\n",
            "setlocal EnableDelayedExpansion\r\n",
            "> \"!S1_LOGIN_PIPE!.tmp\" echo(!S1_LOGIN_URL!\r\n",
            "move /y \"!S1_LOGIN_PIPE!.tmp\" \"!S1_LOGIN_PIPE!\" >nul\r\n",
        ),
    )?;
    let file = cwd.join("url");
    cmd.env("BROWSER", helper).env("S1_LOGIN_PIPE", &file);
    Ok(Some(UrlCapture(file)))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use s1_provider::process::agent_command;

    #[tokio::test]
    async fn browser_helper_preserves_encoded_query_parameters() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("with spaces");
        fs::create_dir(&cwd).unwrap();
        let mut parent = Command::new("unused");
        let capture = capture_url(&mut parent, CallbackMode::Server, &cwd)
            .unwrap()
            .unwrap();
        let url = "https://claude.ai/oauth?state=encoded%2Bvalue%3D&client=cli!";
        let status = agent_command(
            cwd.join("browser.cmd").to_str().unwrap(),
            &s1_provider::shell_env::inherited(),
        )
        .arg(url)
        .envs(
            parent
                .as_std()
                .get_envs()
                .filter_map(|(key, value)| Some((key, value?))),
        )
        .status()
        .await
        .unwrap();
        assert!(status.success());
        assert_eq!(fs::read_to_string(capture.0).unwrap().trim(), url);
    }
}
