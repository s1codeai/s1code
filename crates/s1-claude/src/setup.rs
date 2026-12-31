use s1_protocol::onboarding::CallbackMode;
use s1_provider::{
    Env, LaunchCommand, expand_home,
    setup::{API_KEY_METHOD, AuthContext, UrlCapture, code_login, command},
    shell_env::home_from_env,
};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{fs, path::Path, process::Stdio};
use tokio::process::Command;
use url::Url;

#[cfg(unix)]
pub const INSTALL: &str = "curl -fsSL https://claude.ai/install.sh | bash";
#[cfg(windows)]
pub const INSTALL: &str = "irm https://claude.ai/install.ps1 | iex";
pub const METHODS: &[&str] = &["claudeai", "console", "sso", API_KEY_METHOD];

pub const KEY_VARIABLE: &str = "ANTHROPIC_API_KEY";
const REMEMBERED_KEY_LENGTH: usize = 20;

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlobalConfig {
    oauth_account: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    custom_api_key_responses: KeyResponses,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct KeyResponses {
    approved: Vec<String>,
    rejected: Vec<String>,
}

impl GlobalConfig {
    fn uses(&self, key: &str) -> bool {
        let start = key
            .char_indices()
            .rev()
            .nth(REMEMBERED_KEY_LENGTH - 1)
            .map_or(0, |(at, _)| at);
        let remembered = &key[start..];
        let said = |list: &[String]| list.iter().any(|entry| entry == remembered);
        said(&self.custom_api_key_responses.approved)
            || (self.oauth_account.is_none() && !said(&self.custom_api_key_responses.rejected))
    }
}

pub fn follow_key_choice(env: &mut Env) {
    let Some(key) = env.get(KEY_VARIABLE).map(|key| key.trim()) else {
        return;
    };
    let folder = env
        .get("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.trim().is_empty())
        .map(|dir| expand_home(dir.trim(), env))
        .or_else(|| home_from_env(env).map(str::to_owned));
    let config = folder
        .and_then(|folder| fs::read(Path::new(&folder).join(".claude.json")).ok())
        .and_then(|text| serde_json::from_slice::<GlobalConfig>(&text).ok())
        .unwrap_or_default();
    if !config.uses(key) {
        env.remove(KEY_VARIABLE);
    }
}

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

#[cfg(test)]
mod key_choice_tests {
    use super::*;

    const KEY: &str = "sk-ant-test-0123456789abcdefghijklmnopqrstuvwxyz";

    fn kept(config: Option<&str>) -> bool {
        let home = tempfile::tempdir().unwrap();
        if let Some(config) = config {
            fs::write(home.path().join(".claude.json"), config).unwrap();
        }
        let mut env = Env::from([
            (KEY_VARIABLE.into(), KEY.into()),
            (
                "CLAUDE_CONFIG_DIR".into(),
                home.path().display().to_string(),
            ),
        ]);
        follow_key_choice(&mut env);
        env.contains_key(KEY_VARIABLE)
    }

    #[test]
    fn a_key_is_used_only_where_claude_code_itself_would_use_it() {
        assert!(kept(None));
        assert!(kept(Some("{}")));
        assert!(kept(Some("not json")));
        assert!(!kept(Some(r#"{"oauthAccount":{"emailAddress":"a@b.c"}}"#)));
        assert!(kept(Some(
            r#"{"oauthAccount":{},"customApiKeyResponses":{"approved":["ghijklmnopqrstuvwxyz"],"rejected":[]}}"#
        )));
        assert!(!kept(Some(
            r#"{"customApiKeyResponses":{"approved":[],"rejected":["ghijklmnopqrstuvwxyz"]}}"#
        )));
        assert!(kept(Some(
            r#"{"customApiKeyResponses":{"rejected":["anotherkeyanotherkey"]}}"#
        )));
    }
}
