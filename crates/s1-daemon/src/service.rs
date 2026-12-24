#[cfg(unix)]
mod manager;
#[cfg(unix)]
mod unit;
pub mod update;

#[cfg(all(test, unix))]
mod tests;

#[cfg(unix)]
use std::fs::{self, File};
#[cfg(unix)]
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::Result;
#[cfg(unix)]
use anyhow::{Context, ensure};
use clap::Subcommand;
#[cfg(unix)]
use nix::fcntl::{Flock, FlockArg};
#[cfg(unix)]
use s1_client_core::net::DaemonLaunch;

#[cfg(unix)]
use crate::atomic_file::{parent_directory, write_atomic};
#[cfg(unix)]
use manager::{Controller, Manager, State};
#[cfg(unix)]
use unit::Unit;

#[derive(Clone, Copy, Subcommand)]
pub enum ServiceCommand {
    #[command(about = "Install and start the daemon as a user service")]
    Install,
    #[command(about = "Stop and remove the user service")]
    Uninstall,
    #[command(about = "Show the installed unit and its service-manager state")]
    Status,
}

pub struct ServiceStatus {
    pub bind: Option<std::net::SocketAddr>,
    pub reachable: bool,
    pub linger: Option<bool>,
    pub path: PathBuf,
    pub installed: bool,
    pub loaded: bool,
    pub running: bool,
    pub runtime: update::RuntimeStatus,
}

#[cfg(unix)]
struct Service {
    manager: Controller,
    unit: Unit,
}

#[cfg(unix)]
impl Service {
    async fn current(home: &Path, socket: Option<&Path>) -> Result<Self> {
        let user_home = std::env::home_dir()
            .filter(|p| p.is_absolute())
            .context("HOME must be an absolute path")?;
        let (kind, dir) = if cfg!(target_os = "macos") {
            (
                Manager::Launchd {
                    domain: format!("gui/{}", nix::unistd::Uid::current()),
                },
                user_home.join("Library/LaunchAgents"),
            )
        } else if cfg!(target_os = "linux") {
            (
                Manager::Systemd,
                manager::systemd_dir(
                    &user_home,
                    std::env::var_os("XDG_CONFIG_HOME").map(Into::into),
                    Path::new(crate::process::BUSCTL),
                )
                .await,
            )
        } else {
            anyhow::bail!("user services require macOS or Linux")
        };
        let program = kind.program().into();
        let path = dir.join(kind.filename());
        let unit = Unit {
            remote_bind: std::env::var("S1_REMOTE_BIND")
                .ok()
                .map(|s| s.parse())
                .transpose()
                .context("invalid S1_REMOTE_BIND")?,
            launch: DaemonLaunch::new(std::env::current_exe()?, std::path::absolute(home)?),
            socket: socket.map(std::path::absolute).transpose()?,
            user_home,
            path_env: std::env::var_os("PATH")
                .unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into()),
        };
        Ok(Self {
            manager: Controller {
                loginctl: crate::process::LOGINCTL.into(),
                kind,
                program,
                path,
            },
            unit,
        })
    }

    fn installed_definition(&self) -> Result<Option<String>> {
        let path = &self.manager.path;
        match fs::symlink_metadata(path) {
            Ok(metadata) => ensure!(
                metadata.is_file(),
                "expected a regular file at {}",
                path.display()
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let contents = fs::read_to_string(path)?;
        let marker = self.unit.home_env(&self.manager.kind)?;
        ensure!(
            contents.lines().any(|s| s.trim() == marker),
            "{} belongs to another data home or was created externally",
            path.display()
        );
        Ok(Some(contents))
    }

    async fn status(&self) -> Result<ServiceStatus> {
        let definition = self.installed_definition()?;
        let installed = definition.is_some();
        let mut bind = definition
            .as_deref()
            .map(|d| -> Result<_> {
                let explicit = Unit::installed_bind(&self.manager.kind, d)?;
                Ok(
                    crate::remote::network_access::Preference::at(&self.unit.launch.home, explicit)
                        .bind()?,
                )
            })
            .transpose()?;
        if let Some(addr) = &mut bind
            && addr.port() == 0
        {
            match fs::read_to_string(self.unit.launch.home.join("remote-port")) {
                Ok(raw) => {
                    addr.set_port(raw.trim().parse().context("invalid running remote port")?)
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        let state = self.manager.state().await?;
        let reachable = if let Some(addr) = bind.filter(|a| a.port() != 0 && state.running) {
            let contact = if addr.ip().is_unspecified() {
                crate::remote::local_target(addr)
            } else {
                addr
            };
            tokio::time::timeout(
                std::time::Duration::from_secs(1),
                tokio::net::TcpStream::connect(contact),
            )
            .await
            .is_ok_and(|s| s.is_ok())
        } else {
            false
        };
        Ok(ServiceStatus {
            bind,
            reachable,
            linger: self.manager.linger().await.ok().flatten(),
            path: self.manager.path.clone(),
            installed,
            loaded: state.loaded,
            running: state.running,
            runtime: update::runtime_status(&self.unit.launch.home)?,
        })
    }

    async fn install(&self, state: &State, definition: Option<&str>) -> Result<()> {
        let contents = self
            .unit
            .render(&self.manager.kind, definition.unwrap_or_default())?;
        update::install_launcher(&self.unit.launch.home, &self.unit.launch.program)?;
        let replace = Some(contents.as_str()) != definition;
        fs::create_dir_all(parent_directory(&self.unit.launch.log))?;
        if replace {
            self.manager.before_replace(state).await?;
            write_atomic(&self.manager.path, |file| {
                file.write_all(contents.as_bytes())
            })?;
        }
        self.manager.activate(state, replace).await
    }

    async fn apply(&self, command: ServiceCommand) -> Result<ServiceStatus> {
        if matches!(command, ServiceCommand::Status) {
            return self.status().await;
        }
        let dir = parent_directory(&self.manager.path);
        if matches!(command, ServiceCommand::Install) {
            fs::create_dir_all(dir)?;
        }
        let lock = match File::open(dir) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let status = self.status().await?;
                ensure!(
                    !status.loaded,
                    "service is loaded without its unit directory at {}",
                    dir.display()
                );
                return Ok(status);
            }
            Err(error) => return Err(error.into()),
        };
        let _lock = Flock::lock(lock, FlockArg::LockExclusiveNonblock)
            .map_err(|(_, error)| error)
            .context("could not lock the user service directory")?;
        let definition = self.installed_definition()?;
        if matches!(command, ServiceCommand::Install) {
            self.manager.ensure_user_manager().await?;
        }
        let state = self.manager.state().await?;
        let state = if definition.is_none() {
            self.manager.reconcile_missing_file(state).await?
        } else {
            state
        };
        match command {
            ServiceCommand::Install => self.install(&state, definition.as_deref()).await?,
            ServiceCommand::Uninstall if definition.is_some() => {
                self.manager.deactivate(&state).await?;
                fs::remove_file(&self.manager.path)?;
                self.manager.reload().await?;
            }
            ServiceCommand::Uninstall | ServiceCommand::Status => {}
        }
        self.status().await
    }
}

#[cfg(unix)]
pub fn launch_detached(home: &Path, socket: Option<&Path>) -> Result<io::Error> {
    use std::os::unix::process::CommandExt;
    let home = std::path::absolute(home)?;
    update::install_launcher(&home, &std::env::current_exe()?)?;
    let mut launcher = std::process::Command::new(update::launcher_path(&home));
    launcher.arg("--home").arg(&home);
    if let Some(socket) = socket {
        launcher.arg("--socket").arg(socket);
    }
    Ok(launcher.arg("service-launcher").exec())
}
#[cfg(not(unix))]
pub fn launch_detached(_home: &Path, _socket: Option<&Path>) -> Result<std::io::Error> {
    anyhow::bail!("the service launcher requires macOS or Linux")
}

pub async fn run(
    command: ServiceCommand,
    home: &Path,
    socket: Option<&Path>,
) -> Result<ServiceStatus> {
    #[cfg(unix)]
    {
        Service::current(home, socket).await?.apply(command).await
    }
    #[cfg(not(unix))]
    {
        let _ = (command, home, socket);
        anyhow::bail!("user services require macOS or Linux")
    }
}
