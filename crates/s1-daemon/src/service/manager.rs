use s1_protocol::platform::canonicalize;

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

use super::unit::{LAUNCHD_LABEL, SYSTEMD_UNIT, path_text};
use crate::process::{self, CommandOutput};

#[derive(serde::Deserialize)]
struct UnitPaths {
    data: Vec<PathBuf>,
}

async fn manager_unit_dir(busctl: &Path) -> Result<PathBuf> {
    let args = [
        "--user",
        "--allow-interactive-authorization=no",
        "--json=short",
        "get-property",
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        "UnitPath",
    ];
    let response = process::run(busctl, &args, Duration::from_secs(5))
        .await?
        .check()?;
    let paths: UnitPaths = serde_json::from_str(&response)?;
    paths
        .data
        .iter()
        .filter(|path| path.is_absolute() && path.ends_with("systemd/user.control"))
        .map(|path| path.with_file_name("user"))
        .find(|path| paths.data.contains(path))
        .context("systemd did not report a user configuration directory")
}

pub(super) async fn systemd_dir(
    home: &Path,
    xdg_config_home: Option<PathBuf>,
    busctl: &Path,
) -> PathBuf {
    match manager_unit_dir(busctl).await {
        Ok(dir) => dir,
        Err(error) => {
            tracing::debug!(%error, "using the XDG user unit directory");
            xdg_config_home
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".config"))
                .join("systemd/user")
        }
    }
}

pub(super) enum Manager {
    Systemd,
    Launchd { domain: String },
}

#[derive(Default)]
pub(super) struct State {
    pub(super) loaded: bool,
    pub(super) running: bool,
    enabled: bool,
    failed: bool,
    stale: bool,
    source: Option<PathBuf>,
}

const SYSTEMD_PROPERTIES: &str =
    "--property=LoadState,ActiveState,SubState,UnitFileState,NeedDaemonReload,FragmentPath";

fn field<'a>(text: &'a str, prefix: &str) -> Result<&'a str> {
    text.lines()
        .find_map(|line| line.strip_prefix(prefix))
        .with_context(|| format!("service manager omitted {prefix:?}"))
}

impl State {
    fn systemd(output: CommandOutput) -> Result<Self> {
        let missing = output.stdout.lines().any(|s| s == "LoadState=not-found");
        if matches!(output.code, 0 | 4) && missing {
            ensure!(
                field(&output.stdout, "ActiveState=")? == "inactive",
                "unit definition is missing while the service is still active"
            );
            return Ok(Self::default());
        }
        let text = output.check()?;
        let load = field(&text, "LoadState=")?;
        let active = field(&text, "ActiveState=")?;
        let sub = field(&text, "SubState=")?;
        let source = field(&text, "FragmentPath=")?;
        Ok(Self {
            loaded: load == "loaded",
            running: active == "active" && sub == "running",
            enabled: field(&text, "UnitFileState=")? == "enabled",
            failed: active == "failed",
            stale: field(&text, "NeedDaemonReload=")? == "yes",
            source: (!source.is_empty()).then(|| PathBuf::from(source)),
        })
    }

    fn launchd(output: CommandOutput) -> Result<Self> {
        if output.code == 113 && output.stderr.contains("Could not find service") {
            return Ok(Self::default());
        }
        let text = output.check()?;
        Ok(Self {
            loaded: true,
            running: field(&text, "\tstate = ")? == "running",
            source: Some(field(&text, "\tpath = ")?.into()),
            ..Self::default()
        })
    }
}

impl Manager {
    pub(super) fn filename(&self) -> String {
        match self {
            Self::Systemd => SYSTEMD_UNIT.into(),
            Self::Launchd { .. } => format!("{LAUNCHD_LABEL}.plist"),
        }
    }

    pub(super) fn program(&self) -> &'static str {
        match self {
            Self::Systemd => process::SYSTEMCTL,
            Self::Launchd { .. } => process::LAUNCHCTL,
        }
    }
}

pub(super) struct Controller {
    pub(super) loginctl: PathBuf,
    pub(super) kind: Manager,
    pub(super) program: PathBuf,
    pub(super) path: PathBuf,
}

impl Controller {
    async fn command(&self, args: &[&str], timeout: Duration) -> Result<CommandOutput> {
        let mut argv = match self.kind {
            Manager::Systemd => vec!["--user", "--no-ask-password", "--no-pager"],
            Manager::Launchd { .. } => Vec::new(),
        };
        argv.extend_from_slice(args);
        process::run(&self.program, &argv, timeout)
            .await
            .with_context(|| {
                format!(
                    "could not run {} {}",
                    self.program.display(),
                    args.join(" ")
                )
            })
    }

    async fn run(&self, args: &[&str]) -> Result<()> {
        self.command(args, Duration::from_secs(120))
            .await?
            .check()
            .with_context(|| format!("{} {}", self.program.display(), args.join(" ")))?;
        Ok(())
    }

    pub(super) async fn linger(&self) -> Result<Option<bool>> {
        if !matches!(self.kind, Manager::Systemd) {
            return Ok(None);
        }
        let id = nix::unistd::Uid::current().to_string();
        let text = process::run(
            &self.loginctl,
            &["show-user", &id, "--property=Linger", "--value"],
            Duration::from_secs(5),
        )
        .await?
        .check()?;
        match text.trim() {
            "yes" => Ok(Some(true)),
            "no" => Ok(Some(false)),
            _ => bail!("loginctl did not report Linger"),
        }
    }
    pub(super) async fn ensure_user_manager(&self) -> Result<()> {
        if !matches!(self.kind, Manager::Systemd) {
            return Ok(());
        }
        let id = nix::unistd::Uid::current().to_string();
        if self.linger().await.ok().flatten() != Some(true) {
            process::run(&self.loginctl,&["enable-linger","--no-ask-password",&id],Duration::from_secs(10)).await.and_then(CommandOutput::check)
                .with_context(||format!("enable lingering with `loginctl enable-linger {id}` to run the daemon after logout"))?;
            ensure!(
                self.linger().await? == Some(true),
                "logind has not enabled lingering for user {id}"
            );
        }
        self.command(&["show-environment"],Duration::from_secs(5)).await?.check().context("the systemd user manager is unavailable; start a user login session before installing")?;
        Ok(())
    }

    pub(super) async fn state(&self) -> Result<State> {
        let timeout = Duration::from_secs(5);
        let state = match &self.kind {
            Manager::Systemd => {
                let result = self
                    .command(
                        &["show", "--all", SYSTEMD_PROPERTIES, SYSTEMD_UNIT],
                        timeout,
                    )
                    .await?;
                State::systemd(result).context("could not query the systemd user manager")?
            }
            Manager::Launchd { domain } => {
                let result = self
                    .command(&["print", &format!("{domain}/{LAUNCHD_LABEL}")], timeout)
                    .await?;
                State::launchd(result).context("could not query the launchd GUI domain")?
            }
        };
        if let Some(source) = &state.source {
            ensure!(
                source == &self.path
                    || canonicalize(source)
                        .is_ok_and(|p| canonicalize(&self.path).as_ref().ok() == Some(&p)),
                "service manager uses another definition at {}",
                source.display()
            );
        }
        Ok(state)
    }

    pub(super) async fn before_replace(&self, state: &State) -> Result<()> {
        if state.loaded {
            match &self.kind {
                Manager::Systemd => self.run(&["stop", SYSTEMD_UNIT]).await?,
                Manager::Launchd { domain } => self.bootout(domain).await?,
            }
        }
        Ok(())
    }

    async fn bootout(&self, domain: &str) -> Result<()> {
        self.run(&["bootout", "--wait", &format!("{domain}/{LAUNCHD_LABEL}")])
            .await
    }

    pub(super) async fn activate(&self, state: &State, replaced: bool) -> Result<()> {
        match &self.kind {
            Manager::Systemd => {
                if replaced || state.stale || !state.loaded {
                    self.reload().await?;
                }
                if !state.enabled || replaced {
                    self.run(&["enable", SYSTEMD_UNIT]).await?;
                }
                if state.failed {
                    self.run(&["reset-failed", SYSTEMD_UNIT]).await?;
                }
                if replaced || state.stale || !state.running {
                    self.run(&["restart", SYSTEMD_UNIT]).await?;
                }
            }
            Manager::Launchd { domain } => {
                self.run(&["enable", &format!("{domain}/{LAUNCHD_LABEL}")])
                    .await?;
                if !replaced && state.loaded && !state.running {
                    self.bootout(domain).await?;
                }
                if replaced || !state.running {
                    self.run(&["bootstrap", domain, path_text(&self.path)?])
                        .await?;
                }
            }
        }
        Ok(())
    }

    pub(super) async fn deactivate(&self, state: &State) -> Result<()> {
        match &self.kind {
            Manager::Systemd if state.loaded => {
                self.run(&["disable", "--now", SYSTEMD_UNIT]).await?
            }
            Manager::Systemd => self.run(&["disable", SYSTEMD_UNIT]).await?,
            Manager::Launchd { domain } if state.loaded => self.bootout(domain).await?,
            Manager::Launchd { .. } => {}
        }
        Ok(())
    }

    pub(super) async fn reload(&self) -> Result<()> {
        match self.kind {
            Manager::Systemd => self.run(&["daemon-reload"]).await,
            Manager::Launchd { .. } => Ok(()),
        }
    }

    pub(super) async fn reconcile_missing_file(&self, state: State) -> Result<State> {
        if !state.loaded {
            return Ok(state);
        }
        if matches!(self.kind, Manager::Systemd) && !state.running {
            self.reload().await?;
            let refreshed = self.state().await?;
            if !refreshed.loaded {
                return Ok(refreshed);
            }
        }
        bail!(
            "service is loaded without its unit file at {}",
            self.path.display()
        )
    }
}
