use s1_provider::{
    LaunchCommand,
    setup::{AuthContext, code_login, command},
};
use std::path::Path;
use url::Url;

#[cfg(unix)]
pub const INSTALL: &str = "curl -fsSL https://antigravity.google/cli/install.sh | bash";
#[cfg(windows)]
pub const INSTALL: &str = "irm https://antigravity.google/cli/install.ps1 | iex";
pub const METHODS: &[&str] = &["oauth-personal"];

pub(crate) fn cli_release(version: &str) -> Option<semver::Version> {
    semver::Version::parse(version.trim_start_matches('v')).ok()
}

pub(crate) const LOGIN_VERSION: semver::Version = semver::Version::new(1, 5, 28);

pub fn login_args(version: Option<&str>) -> &'static [&'static str] {
    if version
        .and_then(cli_release)
        .is_some_and(|v| v < LOGIN_VERSION)
    {
        &["acp", "--login"]
    } else {
        &["login"]
    }
}

fn valid_link(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let param = |name: &str| {
        let mut values = url.query_pairs().filter(|(k, _)| k == name);
        let (_, value) = values.next()?;
        values.next().is_none().then(|| value.into_owned())
    };
    url.origin().ascii_serialization() == "https://accounts.google.com"
        && url.path() == "/o/oauth2/auth"
        && url.password().is_none()
        && url.username().is_empty()
        && url.fragment().is_none()
        && param("response_type").as_deref() == Some("code")
        && param("redirect_uri").as_deref() == Some("https://antigravity.google/oauth-callback")
        && param("state")
            .is_some_and(|s| !s.is_empty() && s.len() <= 512 && !s.contains(char::is_whitespace))
}

pub async fn authenticate(launch: &LaunchCommand, cwd: &Path, cx: &mut AuthContext) -> Option<()> {
    let profile = crate::AcpProfile::agy();
    let mut login = launch.clone();
    login.args.splice(..0, profile.subcommand.clone());
    let mut cmd = command(&login, cwd);
    cmd.arg("--login")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY");
    code_login(&mut cmd, cx, valid_link, true, None).await?;
    let status = crate::probe::probe_acp_handshake(
        &profile,
        launch.clone(),
        crate::ProbeHistory::AgentManaged,
        crate::VersionSource::Handshake,
        true,
    )
    .await;
    (status.authenticated == Some(true)).then_some(())
}
