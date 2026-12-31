use std::io;
use std::path::Path;
use std::time::Duration;

use crate::process::{self, CommandOutput, ProcessError};

const MACHINE_INFO: &str = "/etc/machine-info";
const KERNEL_RELEASE: &str = "/proc/sys/kernel/osrelease";
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

struct Host<'a> {
    os: &'a str,
    hostname: Option<&'a str>,
    distro: Option<&'a str>,
    cwd: Option<&'a Path>,
}

pub(crate) fn system_hostname() -> Option<std::ffi::OsString> {
    #[cfg(unix)]
    {
        nix::unistd::gethostname().ok()
    }
    #[cfg(not(unix))]
    {
        std::env::var_os("COMPUTERNAME")
    }
}

pub async fn resolve() -> String {
    let hostname = system_hostname();
    let distro = std::env::var("WSL_DISTRO_NAME").ok();
    let cwd = std::env::current_dir().ok();
    Host {
        os: std::env::consts::OS,
        hostname: hostname.as_deref().and_then(|name| name.to_str()),
        distro: distro.as_deref(),
        cwd: cwd.as_deref(),
    }
    .label(tokio::fs::read_to_string, process::run)
    .await
}

fn nonempty(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

fn pretty_hostname(info: &str) -> Option<&str> {
    let value = info
        .lines()
        .find_map(|line| line.trim().strip_prefix("PRETTY_HOSTNAME="))?
        .trim();
    let value = if (value.starts_with('"') && value.ends_with('"'))
        || (value.starts_with('\'') && value.ends_with('\''))
    {
        value.get(1..value.len() - 1)?
    } else {
        value
    };
    nonempty(value)
}

impl Host<'_> {
    async fn label(
        &self,
        read: impl AsyncFn(&'static str) -> io::Result<String>,
        run: impl AsyncFnOnce(
            &'static Path,
            &'static [&'static str],
            Duration,
        ) -> Result<CommandOutput, ProcessError>,
    ) -> String {
        let command: Option<(&str, &[&str])> = match self.os {
            "macos" => Some((process::SCUTIL, &["--get", "ComputerName"])),
            "linux" => {
                if let Ok(info) = read(MACHINE_INFO).await
                    && let Some(name) = pretty_hostname(&info)
                {
                    return name.to_owned();
                }
                Some((process::HOSTNAMECTL, &["--pretty"]))
            }
            _ => None,
        };
        if let Some((program, args)) = command {
            match run(Path::new(program), args, PROBE_TIMEOUT)
                .await
                .and_then(CommandOutput::check)
            {
                Ok(output) => {
                    if let Some(name) = nonempty(&output) {
                        return name.to_owned();
                    }
                }
                Err(error) => tracing::debug!(program, %error, "environment name probe failed"),
            }
        }
        if let Some(name) = self.hostname.and_then(nonempty) {
            if self.os == "linux"
                && read(KERNEL_RELEASE)
                    .await
                    .is_ok_and(|release| release.to_ascii_lowercase().contains("microsoft"))
            {
                return match self.distro.and_then(nonempty) {
                    Some(distro) => format!("{name} WSL ({distro})"),
                    None => format!("{name} WSL"),
                };
            }
            return name.to_owned();
        }
        self.cwd
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .and_then(nonempty)
            .unwrap_or("s1code environment")
            .to_owned()
    }
}

#[cfg(test)]
mod tests;
