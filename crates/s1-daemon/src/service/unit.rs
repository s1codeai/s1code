use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use s1_client_core::net::DaemonLaunch;

use super::Manager;

pub(super) const SYSTEMD_UNIT: &str = "s1-daemon.service";
pub(super) const LAUNCHD_LABEL: &str = "ai.s1code.daemon.service";

pub(super) struct Unit {
    pub(super) remote_bind: Option<std::net::SocketAddr>,
    pub(super) launch: DaemonLaunch,
    pub(super) socket: Option<PathBuf>,
    pub(super) user_home: PathBuf,
    pub(super) path_env: OsString,
}

pub(super) fn path_text(path: &Path) -> Result<&str> {
    let text = path.to_str().context("service paths must be UTF-8")?;
    ensure!(
        path.is_absolute(),
        "expected an absolute service path: {text:?}"
    );
    validate(text)?;
    Ok(text)
}

fn validate(value: &str) -> Result<()> {
    ensure!(
        !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}')),
        "service path contains an unsupported character"
    );
    Ok(())
}

fn systemd_quote(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('%', "%%")
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
    )
}

fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Unit {
    pub(super) fn home_env(&self, manager: &Manager) -> Result<String> {
        let home = path_text(&self.launch.home)?;
        Ok(match manager {
            Manager::Systemd => {
                format!("Environment={}", systemd_quote(&format!("S1_HOME={home}")))
            }
            Manager::Launchd { .. } => format!("<key>S1_HOME</key><string>{}</string>", xml(home)),
        })
    }

    pub(super) fn installed_bind(
        manager: &Manager,
        definition: &str,
    ) -> Result<Option<std::net::SocketAddr>> {
        let value = definition
            .lines()
            .map(str::trim)
            .find_map(|line| match manager {
                Manager::Systemd => line
                    .strip_prefix("Environment=\"S1_REMOTE_BIND=")
                    .and_then(|v| v.strip_suffix('"')),
                Manager::Launchd { .. } => line
                    .strip_prefix("<key>S1_REMOTE_BIND</key><string>")
                    .and_then(|v| v.strip_suffix("</string>")),
            });
        value
            .map(str::parse)
            .transpose()
            .context("invalid service remote bind")
    }

    pub(super) fn render(&self, manager: &Manager, previous: &str) -> Result<String> {
        let bind = self
            .remote_bind
            .or(Self::installed_bind(manager, previous)?);
        let home_env = self.home_env(manager)?;
        let launcher = super::update::launcher_path(&self.launch.home);
        let program = path_text(&launcher)?;
        let socket = self.socket.as_deref().map(path_text).transpose()?;
        let log = path_text(&self.launch.log)?;
        Ok(match manager {
            Manager::Systemd => {
                ensure!(
                    !program.contains(['"', '\'', '\\']),
                    "systemd cannot execute this path: {program:?}"
                );
                format!(
                    include_str!("s1-daemon.service.in"),
                    program = systemd_quote(&format!(":{program}")),
                    socket = socket
                        .map(|s| format!(" --socket {}", systemd_quote(s)))
                        .unwrap_or_default(),
                    log = log.replace('%', "%%"),
                    home_env = home_env,
                    bind = bind
                        .map(|a| format!("\nEnvironment=\"S1_REMOTE_BIND={a}\""))
                        .unwrap_or_default(),
                )
            }
            Manager::Launchd { .. } => {
                let path = self
                    .path_env
                    .to_str()
                    .context("service PATH must be UTF-8")?;
                validate(path)?;
                format!(
                    include_str!("s1-daemon.plist.in"),
                    program = xml(program),
                    user_home = xml(path_text(&self.user_home)?),
                    path = xml(path),
                    label = LAUNCHD_LABEL,
                    socket = socket
                        .map(|s| format!(
                            "\n    <string>--socket</string>\n    <string>{}</string>",
                            xml(s)
                        ))
                        .unwrap_or_default(),
                    log = xml(log),
                    home_env = home_env,
                    bind = bind
                        .map(|a| format!("\n    <key>S1_REMOTE_BIND</key><string>{a}</string>"))
                        .unwrap_or_default(),
                )
            }
        })
    }
}
