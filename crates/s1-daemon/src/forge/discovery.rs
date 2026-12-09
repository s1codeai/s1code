use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use s1_protocol::source_control::{
    SourceControlDiscoveryFields, SourceControlDiscoveryResult, SourceControlDiscoveryStatus,
    SourceControlProviderAccount, SourceControlProviderAuth, SourceControlProviderAuthStatus,
    SourceControlProviderDiscoveryItem, SourceControlProviderKind, VcsDiscoveryItem, VcsDriverKind,
};
use serde::Deserialize;

use super::credentials::environment_token;
use super::{Error, Forge, GitHubHost, RestRequest};
use crate::agent::path::find_executable;
use crate::git::process::{GitCommand, GitOutput};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PROBE_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy)]
enum Cli {
    Git,
    Gh,
}

impl Cli {
    fn executable(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Gh => "gh",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Git => "Git",
            Self::Gh => "GitHub",
        }
    }

    fn install_hint(self) -> &'static str {
        match self {
            Self::Git => {
                "Install Git from https://git-scm.com/downloads or with your package manager."
            }
            Self::Gh => {
                "Install the GitHub command-line tool (`gh`) via https://cli.github.com/ or your package manager (for example `brew install gh`)."
            }
        }
    }
}

pub(super) async fn discover(forge: &Forge) -> SourceControlDiscoveryResult {
    forge.credentials.refresh_path(&forge.env).await;
    let (git, gh) = tokio::join!(probe(forge, Cli::Git), probe(forge, Cli::Gh));
    let cli = cli_auth(forge, gh.status).await;
    let auth = match GitHubHost::parse("github.com") {
        Ok(host) => github_auth(forge, host, cli).await,
        Err(_) => cli,
    };
    SourceControlDiscoveryResult {
        version_control_systems: vec![VcsDiscoveryItem {
            kind: VcsDriverKind::Git,
            implemented: true,
            probe: git,
        }],
        source_control_providers: vec![SourceControlProviderDiscoveryItem {
            kind: SourceControlProviderKind::GitHub,
            probe: gh,
            auth,
            app_sign_in: forge.app_sign_in.enabled().then_some(true),
        }],
    }
}

async fn probe(forge: &Forge, cli: Cli) -> SourceControlDiscoveryFields {
    let path = forge.credentials.path();
    let exists = find_executable(cli.executable(), path.as_deref()).is_some();
    let mut probe = SourceControlDiscoveryFields {
        label: cli.label().to_owned(),
        executable: Some(cli.executable().to_owned()),
        status: SourceControlDiscoveryStatus::Missing,
        version: None,
        install_hint: cli.install_hint().to_owned(),
        detail: None,
    };
    if !exists {
        probe.detail = Some("cli-missing".to_owned());
        return probe;
    }
    let command = match cli {
        Cli::Git => GitCommand::new(Path::new(if cfg!(windows) { "." } else { "/" }))
            .env("PATH", path.unwrap_or_default()),
        Cli::Gh => forge.credentials.gh(&forge.env),
    };
    let result = command
        .arg("--version")
        .timeout(PROBE_TIMEOUT)
        .max_output_bytes(MAX_PROBE_BYTES)
        .allow_non_zero_exit()
        .run()
        .await;
    if let Ok(output) = result
        && output.success()
    {
        probe.status = SourceControlDiscoveryStatus::Available;
        probe.version = version(cli, &output);
    } else {
        probe.detail = Some("cli-unreachable".to_owned());
    }
    probe
}

fn version(cli: Cli, output: &GitOutput) -> Option<String> {
    let bytes = if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    };
    let line = std::str::from_utf8(bytes)
        .ok()?
        .lines()
        .find(|line| !line.trim().is_empty())?;
    let prefix = format!("{} version ", cli.executable());
    let number = line.strip_prefix(&prefix)?.split_whitespace().next()?;
    let valid = number.len() <= 40
        && number.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && number
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'));
    valid.then(|| number.to_owned())
}

#[derive(Deserialize)]
struct CliAuth {
    hosts: BTreeMap<String, Vec<CliAccount>>,
}

#[derive(Deserialize)]
struct CliAccount {
    state: String,
    active: bool,
    host: String,
    login: String,
}

fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 39
        && login
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

pub(super) fn viewer_login(body: &[u8]) -> Result<String, Error> {
    #[derive(Deserialize)]
    struct Viewer {
        login: String,
    }
    let viewer = serde_json::from_slice::<Viewer>(body).map_err(|_| Error::Invalid)?;
    Ok(viewer.login)
}

fn unauthenticated(
    status: SourceControlProviderAuthStatus,
    code: &str,
) -> SourceControlProviderAuth {
    SourceControlProviderAuth {
        status,
        account: None,
        host: None,
        detail: Some(code.to_owned()),
        accounts: None,
    }
}

async fn cli_auth(
    forge: &Forge,
    status: SourceControlDiscoveryStatus,
) -> SourceControlProviderAuth {
    use SourceControlProviderAuthStatus as Auth;
    if status == SourceControlDiscoveryStatus::Missing {
        return unauthenticated(Auth::Unauthenticated, "cli-missing");
    }
    let result = forge
        .credentials
        .gh(&forge.env)
        .args(["auth", "status", "--json", "hosts"])
        .env("GH_TOKEN", "")
        .env("GITHUB_TOKEN", "")
        .env("GH_ENTERPRISE_TOKEN", "")
        .env("GITHUB_ENTERPRISE_TOKEN", "")
        .timeout(PROBE_TIMEOUT)
        .max_output_bytes(MAX_PROBE_BYTES)
        .run()
        .await;
    let Ok(output) = result else {
        return unauthenticated(Auth::Unknown, "cli-auth-unknown");
    };
    let parsed = serde_json::from_slice::<CliAuth>(&output.stdout)
        .ok()
        .or_else(|| serde_json::from_slice::<CliAuth>(&output.stderr).ok());
    let Some(parsed) = parsed else {
        return unauthenticated(Auth::Unknown, "cli-auth-unknown");
    };
    let accounts: Vec<_> = parsed
        .hosts
        .into_values()
        .flatten()
        .filter_map(|account| {
            let host = GitHubHost::parse(&account.host).ok()?;
            if !valid_login(&account.login) {
                return None;
            }
            let authenticated = account.state == "success";
            Some(SourceControlProviderAccount {
                host: host.as_str().to_owned(),
                account: account.login,
                active: account.active,
                authenticated,
                error: (!authenticated).then(|| "cli-unauthenticated".to_owned()),
                environment_variable: None,
            })
        })
        .collect();
    let selected = accounts
        .iter()
        .filter(|account| account.authenticated)
        .min_by_key(|account| (account.host != "github.com", !account.active));
    let mut auth = match selected {
        Some(account) => SourceControlProviderAuth {
            status: Auth::Authenticated,
            account: Some(account.account.clone()),
            host: Some(account.host.clone()),
            detail: None,
            accounts: None,
        },
        None => unauthenticated(Auth::Unauthenticated, "cli-unauthenticated"),
    };
    auth.accounts = Some(accounts);
    auth
}

async fn github_auth(
    forge: &Forge,
    host: GitHubHost,
    cli: SourceControlProviderAuth,
) -> SourceControlProviderAuth {
    use SourceControlProviderAuthStatus as Auth;
    let viewer = match forge.app_credential(&host).await {
        Ok(Some(credential)) => forge.app_viewer(&host, &credential).await,
        Ok(None) => return environment_auth(forge, host, cli).await,
        Err(error) => Err(error),
    };
    let (status, account) = match viewer {
        Ok(login) if valid_login(&login) => (Auth::Authenticated, Some(login)),
        Err(Error::Authentication) => (Auth::Unauthenticated, None),
        Ok(_) | Err(_) => (Auth::Unknown, None),
    };
    SourceControlProviderAuth {
        status,
        account,
        host: Some(host.as_str().to_owned()),
        detail: Some("app-sign-in".to_owned()),
        accounts: cli.accounts,
    }
}

async fn environment_auth(
    forge: &Forge,
    host: GitHubHost,
    cli: SourceControlProviderAuth,
) -> SourceControlProviderAuth {
    use SourceControlProviderAuthStatus as Auth;
    let Some((variable, _)) = environment_token(&host, &forge.env) else {
        return cli;
    };
    let result = forge.rest(&host, RestRequest::get(&["user"])).await;
    let mut auth = match result {
        Ok(body) => match viewer_login(&body) {
            Ok(login) if valid_login(&login) => SourceControlProviderAuth {
                status: Auth::Authenticated,
                account: Some(login),
                host: None,
                detail: Some(variable.to_owned()),
                accounts: None,
            },
            _ => unauthenticated(Auth::Unknown, "environment-auth-unknown"),
        },
        Err(Error::Authentication) => {
            unauthenticated(Auth::Unauthenticated, "environment-unauthenticated")
        }
        Err(_) => unauthenticated(Auth::Unknown, "environment-auth-unknown"),
    };
    auth.host = Some(host.as_str().to_owned());
    auth.accounts = cli.accounts;
    auth
}
