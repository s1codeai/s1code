use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::cdp::{self, Browser};
use crate::engine::Engine;
use s1_protocol::browser::{
    BrowserIssue, BrowserSettings, BrowserSource, RuntimeAction, RuntimeStatus,
};
use s1_protocol::{ErrorCode, RpcError};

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
    release(std::env::consts::OS, std::env::consts::ARCH)
}

fn managed_binary(home: &Path) -> Option<PathBuf> {
    let release = managed()?;
    Some(
        release
            .parent(configured_home(home)?)
            .join(VERSION)
            .join(release.command()),
    )
}

fn select(
    settings: &BrowserSettings,
    home: &Path,
    candidates: &[PathBuf],
) -> Result<Option<PathBuf>, BrowserIssue> {
    let file = match settings.source {
        BrowserSource::Automatic => candidates
            .first()
            .cloned()
            .ok_or(BrowserIssue::NotInstalled)?,
        BrowserSource::Managed => managed_binary(home)
            .filter(|file| is_executable_file(file))
            .ok_or(BrowserIssue::NotInstalled)?,
        BrowserSource::Executable => {
            let path = PathBuf::from(&settings.executable);
            if !path.is_absolute() || !is_executable_file(&path) {
                return Err(BrowserIssue::InvalidPath);
            }
            path
        }
        BrowserSource::Disabled => return Err(BrowserIssue::Disabled),
        BrowserSource::Connected => return Ok(None),
    };
    Ok(Some(file))
}

pub(super) fn unavailable(reason: BrowserIssue) -> RpcError {
    RpcError::new(ErrorCode::BrowserUnavailable).with("reason", reason.as_str())
}

pub(super) async fn start(
    key: &super::ProfileKey,
    settings: &BrowserSettings,
    home: &Path,
) -> Result<Browser, RpcError> {
    let binary = select(settings, home, &cdp::candidates()).map_err(unavailable)?;
    let Some(binary) = binary else {
        return Browser::connect(&settings.endpoint)
            .await
            .map_err(|_| unavailable(BrowserIssue::ConnectionFailed));
    };
    let dir = key.dir(home)?;
    match Browser::launch(dir, &binary).await {
        Ok(browser) => Ok(browser),
        Err(error) => {
            tracing::warn!(%error, "agent browser startup failed");
            let missing = missing_libraries(&binary).await;
            let reason = if missing.is_empty() {
                BrowserIssue::LaunchFailed
            } else {
                BrowserIssue::MissingLibraries
            };
            Err(unavailable(reason))
        }
    }
}

pub(super) async fn camera(settings: &BrowserSettings, home: &Path) -> Result<Browser, RpcError> {
    let candidates = cdp::candidates();
    let binary = select(settings, home, &candidates)
        .map_err(unavailable)?
        .or_else(|| candidates.into_iter().next())
        .ok_or_else(|| unavailable(BrowserIssue::NotInstalled))?;
    let dir = cdp::ProfileDir::private().map_err(RpcError::internal)?;
    Browser::launch(dir, &binary).await
}

#[cfg(target_os = "linux")]
async fn missing_libraries(path: &Path) -> Vec<String> {
    let mut command = tokio::process::Command::new("/usr/bin/ldd");
    command.arg(path).kill_on_drop(true);
    match tokio::time::timeout(Duration::from_secs(4), command.output()).await {
        Ok(Ok(output)) => missing_names(&String::from_utf8_lossy(&output.stdout)),
        result => {
            tracing::debug!(?result, "browser library diagnostics unavailable");
            Vec::new()
        }
    }
}

#[cfg(not(target_os = "linux"))]
async fn missing_libraries(_path: &Path) -> Vec<String> {
    vec![]
}

#[cfg(any(target_os = "linux", test))]
fn missing_names(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_suffix(" => not found"))
        .filter(|name| {
            name.len() <= 100
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-+".contains(&c))
        })
        .take(32)
        .map(str::to_owned)
        .collect()
}

impl Engine {
    pub(crate) async fn browser_runtime(
        &self,
        action: RuntimeAction,
    ) -> Result<RuntimeStatus, RpcError> {
        let home = self.home();
        let tested = matches!(&action, RuntimeAction::Test { .. });
        match action {
            RuntimeAction::Status => (),
            RuntimeAction::Test { endpoint } => {
                if s1_protocol::browser::debug_endpoint(&endpoint).is_none() {
                    return Err(ErrorCode::InvalidParams.into());
                }
                let browser = Browser::connect(&endpoint)
                    .await
                    .map_err(|_| unavailable(BrowserIssue::ConnectionFailed))?;
                browser.shutdown().await;
            }
            RuntimeAction::Install => {
                let _install = self.browsers.runtime.lock().await;
                let release = managed().ok_or(ErrorCode::BrowserUnavailable)?;
                let home = configured_home(&home).ok_or(ErrorCode::BrowserUnavailable)?;
                tokio::time::timeout(Duration::from_secs(180), release.install(home))
                    .await.map_err(|_| ErrorCode::BrowserTimeout)?
                    .map_err(|error| {
                        tracing::warn!(%error, version=VERSION, "browser runtime installation failed");
                        ErrorCode::BrowserInstallFailed
                    })?;
            }
            RuntimeAction::Remove => {
                let _install = self.browsers.runtime.lock().await;
                let guard = self.browsers.processes.lock().await;
                let release = managed().ok_or(ErrorCode::BrowserUnavailable)?;
                let home = configured_home(&home).ok_or(ErrorCode::BrowserUnavailable)?;
                let folder = release.parent(home);
                if guard.keys().any(|key| {
                    key.source == BrowserSource::Managed
                        || Path::new(&key.value).starts_with(&folder)
                }) {
                    return Err(ErrorCode::BrowserProfileInUse.into());
                }
                for version in release
                    .installed_versions(home)
                    .map_err(RpcError::internal)?
                {
                    std::fs::remove_dir_all(folder.join(version)).map_err(RpcError::internal)?;
                }
            }
        }
        let settings = self.settings().browser;
        let candidates = cdp::candidates();
        let file = managed_binary(&home);
        let installed = file.as_ref().is_some_and(|p| is_executable_file(p));
        let previous_version = if !installed
            && settings.source == BrowserSource::Managed
            && let Some(release) = managed()
            && let Some(home) = configured_home(&home)
        {
            release
                .installed_versions(home)
                .map_err(RpcError::internal)?
                .pop()
        } else {
            None
        };
        let selected = select(&settings, &home, &candidates);
        let mut issue = selected.as_ref().err().copied();
        let mut missing = vec![];
        if let Ok(Some(path)) = selected
            && settings.source == BrowserSource::Managed
        {
            missing = missing_libraries(&path).await;
            if !missing.is_empty() {
                issue = Some(BrowserIssue::MissingLibraries);
            }
        }
        if tested {
            issue = None;
        }
        Ok(RuntimeStatus {
            source: settings.source,
            candidates: candidates
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            location: file.map(|p| p.to_string_lossy().into_owned()),
            installed,
            previous_version,
            version: VERSION.into(),
            issue,
            missing,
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

    fn installed_versions(&self, home: &Path) -> io::Result<Vec<String>> {
        let entries = match std::fs::read_dir(self.parent(home)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut versions = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Ok(version) = entry.file_name().into_string() else {
                continue;
            };
            if entry.file_type()?.is_dir()
                && version.split('.').count() == 4
                && version.split('.').all(|field| {
                    !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit())
                })
                && is_executable_file(&entry.path().join(self.command()))
            {
                versions.push(version);
            }
        }
        versions.sort_by_cached_key(|s| {
            s.split('.')
                .map(|n| (n.len(), n.to_owned()))
                .collect::<Vec<_>>()
        });
        Ok(versions)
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
    fn only_explicit_install_may_download_a_managed_browser() {
        let home = tempfile::tempdir().unwrap();
        let mut settings = BrowserSettings::default();
        assert_eq!(
            select(&settings, home.path(), &[]),
            Err(BrowserIssue::NotInstalled)
        );
        settings.source = BrowserSource::Managed;
        assert_eq!(
            select(&settings, home.path(), &[]),
            Err(BrowserIssue::NotInstalled)
        );
        assert!(!home.path().join("tools").exists());
        settings.source = BrowserSource::Disabled;
        assert_eq!(
            select(&settings, home.path(), &[]),
            Err(BrowserIssue::Disabled)
        );
        assert_eq!(
            missing_names("libnss3.so => not found\n x => /ok\n  libx.so => not found"),
            ["libnss3.so", "libx.so"]
        );
    }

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
    #[test]
    fn runtime_management_only_targets_complete_version_directories() {
        let home = tempfile::tempdir().unwrap();
        let release = release("macos", "aarch64").unwrap();
        let root = release.parent(home.path());
        for name in ["98.2.4758.1", "101.0.4951.2", "draft", "1.0", "0.1.2.3.4"] {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            s1_provider::testing::install_script(&dir, BINARY, "exit 0\n");
        }
        std::fs::create_dir(root.join("99.0.4844.0")).unwrap();
        std::os::unix::fs::symlink(root.join("draft"), root.join("102.1.5005.0")).unwrap();
        assert_eq!(
            release.installed_versions(home.path()).unwrap(),
            ["98.2.4758.1", "101.0.4951.2"]
        );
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
