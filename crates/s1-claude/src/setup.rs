use s1_protocol::onboarding::CallbackMode;
use s1_provider::{
    LaunchCommand,
    setup::{AuthContext, code_login, command},
};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Stdio};
use url::Url;

pub const INSTALL: &str = "curl -fsSL https://claude.ai/install.sh | bash";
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
    let mut keep_open = None;
    let captured = if mode == CallbackMode::Server {
        use nix::{sys::stat::Mode, unistd::mkfifo};
        let fifo = cwd.join("url");
        mkfifo(&fifo, Mode::S_IRUSR | Mode::S_IWUSR).ok()?;
        let pipe = tokio::net::unix::pipe::OpenOptions::new()
            .open_receiver(&fifo)
            .ok()?;
        keep_open = Some(std::fs::OpenOptions::new().write(true).open(&fifo).ok()?);
        let helper = cwd.join("browser");
        fs::write(
            &helper,
            "#!/bin/sh\nprintf '%s\\n' \"$1\" > \"$S1_LOGIN_PIPE\"\n",
        )
        .ok()?;
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).ok()?;
        cmd.env("BROWSER", helper).env("S1_LOGIN_PIPE", fifo);
        Some(pipe)
    } else {
        None
    };
    code_login(&mut cmd, cx, valid_link, false, captured).await?;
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
