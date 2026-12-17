use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::OnceCell;

use crate::agent::{acp_registry, path::is_executable_file};
use crate::engine::configured_home;

const VERSION: &str = "159.0.8154.107";
const BINARY: &str = "chrome-headless-shell";

struct Release {
    platform: &'static str,
    checksum: &'static str,
}

fn release(os: &str, arch: &str) -> Option<Release> {
    match (os, arch) {
        ("macos", "aarch64") => Some(Release {
            platform: "mac-arm64",
            checksum: "9a9c2cff56c9ffc05461394b616f8783e4fa78fafc8b25a719f73230589dcc89",
        }),
        ("macos", "x86_64") => Some(Release {
            platform: "mac-x64",
            checksum: "f5e2e42b5e6fcf59c18423fbfee617595a105833b563230ba89490f9029c72f4",
        }),
        ("linux", "x86_64") => Some(Release {
            platform: "linux64",
            checksum: "1d9dc38e80e56bf5e2924cb884b0a28323657c10def0a600649c95b48a245fad",
        }),
        ("linux", "aarch64") => Some(Release {
            platform: "linux-arm64",
            checksum: "d7ed30fd4414c0d0dbd05f2b250f741a3cf78905e1785ad7bfac1b1b59c689a7",
        }),
        ("windows", "x86_64" | "aarch64") => Some(Release {
            platform: "win64",
            checksum: "e0bdeaf6b4a999e5b88e5ca095a3a9f1d936d67def0af2175559b8b3144b0604",
        }),
        ("windows", "x86") => Some(Release {
            platform: "win32",
            checksum: "6f71610c696be6049b85397175de30ad5850a8f361d79db86a3b6366133913b9",
        }),
        _other => None,
    }
}

fn managed() -> Option<Release> {
    if std::env::var_os("S1_BROWSER_EXECUTABLE").is_some() {
        return None;
    }
    release(std::env::consts::OS, std::env::consts::ARCH)
}

pub(super) fn available() -> bool {
    managed().is_some() || super::cdp::executable().is_some()
}

#[derive(Default)]
pub(super) struct Runtime {
    installed: OnceCell<PathBuf>,
}

impl Runtime {
    pub(super) async fn prepare(&self, home: &Path) -> Result<PathBuf, RpcError> {
        if let Some(file) = super::cdp::executable() {
            return Ok(file);
        }
        let release = managed().ok_or(ErrorCode::BrowserUnavailable)?;
        let home = configured_home(home).ok_or(ErrorCode::BrowserUnavailable)?;
        self.installed
            .get_or_try_init(|| async {
                tokio::time::timeout(Duration::from_secs(180), release.install(home))
                    .await
                    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
            })
            .await
            .cloned()
            .map_err(|error| {
                tracing::warn!(%error, version=VERSION, "browser runtime installation failed");
                ErrorCode::BrowserInstallFailed.into()
            })
    }
}

impl Release {
    fn command(&self) -> &'static str {
        if matches!(self.platform, "win32" | "win64") {
            "chrome-headless-shell.exe"
        } else {
            BINARY
        }
    }

    fn parent(&self, home: &Path) -> PathBuf {
        home.join("tools").join(BINARY).join(self.platform)
    }

    async fn install(&self, home: &Path) -> io::Result<PathBuf> {
        let parent = self.parent(home);
        let version = parent.join(VERSION);
        let binary = version.join(self.command());
        if is_executable_file(&binary) {
            return Ok(binary);
        }
        std::fs::create_dir_all(&parent)?;
        let staging = tempfile::tempdir_in(&parent)?;
        let bundle = format!("{BINARY}-{}", self.platform);
        let url = format!(
            "https://storage.googleapis.com/chrome-for-testing-public/{VERSION}/{}/{bundle}.zip",
            self.platform
        );
        let command = acp_registry::download_pinned_binary(
            url,
            self.checksum,
            &format!("{bundle}/{}", self.command()),
            staging.path(),
        )
        .await?;
        let directory = command.parent().ok_or(io::ErrorKind::InvalidData)?;
        if let Err(err) = std::fs::rename(directory, &version)
            && !is_executable_file(&binary)
        {
            return Err(err);
        }
        Ok(binary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_releases_are_pinned_per_cpu_and_never_target_an_app_bundle() {
        let arm = release("macos", "aarch64").unwrap();
        let intel = release("macos", "x86_64").unwrap();
        assert_ne!(arm.checksum, intel.checksum);
        for item in [arm, intel] {
            assert!(
                item.checksum.len() == 64 && item.checksum.bytes().all(|b| b.is_ascii_hexdigit())
            );
            assert!(
                item.parent(Path::new("home"))
                    .ends_with(format!("chrome-headless-shell/{}", item.platform))
            );
        }
        assert!(release("macos", "arm").is_none());
    }

    #[test]
    fn remote_hosts_select_their_native_archive_and_command() {
        for (os, arch, platform, program) in [
            ("linux", "aarch64", "linux-arm64", BINARY),
            ("linux", "x86_64", "linux64", BINARY),
            ("windows", "x86_64", "win64", "chrome-headless-shell.exe"),
            ("windows", "aarch64", "win64", "chrome-headless-shell.exe"),
            ("windows", "x86", "win32", "chrome-headless-shell.exe"),
        ] {
            let selected = release(os, arch).unwrap();
            assert_eq!(selected.platform, platform);
            assert_eq!(selected.command(), program);
            assert_eq!(selected.checksum.len(), 64);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_installed_headless_runtime_does_not_require_another_download() {
        let home = tempfile::tempdir().unwrap();
        let release = release("macos", "aarch64").unwrap();
        let dir = release.parent(home.path()).join(VERSION);
        std::fs::create_dir_all(&dir).unwrap();
        let file = s1_provider::testing::install_script(&dir, BINARY, "exit 0\n");
        assert_eq!(release.install(home.path()).await.unwrap(), file);
    }
}
