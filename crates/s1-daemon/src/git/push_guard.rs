use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use s1_protocol::RpcError;
use sha2::{Digest, Sha256};

use super::Git;
use super::actions::{GitActionFailure, failure};
use super::process::GitCommand;

const NAMES: [&str; 2] = ["pre-push", "reference-transaction"];
const HUSKY: &str = "#!/usr/bin/env sh\n. \"$(dirname \"$0\")/h\"";

#[derive(Clone, Copy)]
pub(crate) enum PushHooks<'a> {
    All,
    Approved(Option<&'a str>),
    Off,
}

#[derive(Default)]
struct Hooks {
    configured: Vec<Configured>,
    executable: Vec<(&'static str, PathBuf)>,
    reviewed: Vec<(PathBuf, Vec<u8>)>,
}

#[derive(Default)]
struct Configured {
    name: String,
    command: String,
    events: Vec<String>,
    disabled: bool,
}

impl Configured {
    fn push_events(&self) -> impl Iterator<Item = &'static str> + '_ {
        NAMES
            .into_iter()
            .filter(|name| !self.disabled && self.events.iter().any(|event| event == name))
    }
}

fn unavailable() -> RpcError {
    failure(GitActionFailure::PushHooksUnavailable)
}

impl Git {
    pub(super) async fn guard_push(
        &self,
        command: GitCommand,
        policy: PushHooks<'_>,
        destination: &[&str],
    ) -> Result<(GitCommand, Option<tempfile::TempDir>), RpcError> {
        let approved = match policy {
            PushHooks::All => return Ok((command, None)),
            PushHooks::Off => {
                let configured = self.configured_hooks().await?;
                return Ok((restrict(command, "/dev/null", &configured, false), None));
            }
            PushHooks::Approved(digest) => digest,
        };
        let hooks = self.inspect_push_hooks().await?;
        let digest = hooks.digest(&self.root, destination);
        if digest.is_some() && digest.as_deref() != approved {
            return Err(hooks.unapproved(digest));
        }
        if digest.is_none() {
            return Ok((
                restrict(command, "/dev/null", &hooks.configured, false),
                None,
            ));
        }
        let directory = hooks.approved_directory()?;
        let path = directory.path().to_str().ok_or_else(unavailable)?;
        let command = restrict(command, path, &hooks.configured, true);
        let current = self.inspect_push_hooks().await?;
        let current_digest = current.digest(&self.root, destination);
        if current_digest != digest {
            return Err(current.unapproved(current_digest));
        }
        Ok((command, Some(directory)))
    }

    async fn configured_hooks(&self) -> Result<Vec<Configured>, RpcError> {
        read_configured(self.command(&[]))
            .await
            .ok_or_else(unavailable)
    }

    async fn inspect_push_hooks(&self) -> Result<Hooks, RpcError> {
        let path = self
            .line(&["rev-parse", "--git-path", "hooks"])
            .await
            .filter(|path| !path.is_empty())
            .ok_or_else(unavailable)?;
        let directory = self.root.join(path);
        let mut hooks = Hooks {
            configured: self.configured_hooks().await?,
            ..Hooks::default()
        };
        for name in NAMES {
            let file = directory.join(name);
            let Some(contents) = read_hook(&file, true).await? else {
                continue;
            };
            let shim = String::from_utf8_lossy(&contents)
                .replace("\r\n", "\n")
                .trim()
                == HUSKY;
            hooks.executable.push((name, file.clone()));
            hooks.reviewed.push((file, contents));
            if shim && let Some(parent) = directory.parent() {
                for dependency in [directory.join("h"), parent.join(name)] {
                    if let Some(contents) = read_hook(&dependency, false).await? {
                        hooks.reviewed.push((dependency, contents));
                    }
                }
            }
        }
        Ok(hooks)
    }
}

const CONFIGURED_HOOKS: [&str; 4] = [
    "config",
    "--null",
    "--get-regexp",
    r"^hook\..+\.(command|event|enabled)$",
];

async fn read_configured(command: GitCommand) -> Option<Vec<Configured>> {
    let result = command
        .args(CONFIGURED_HOOKS)
        .all_config_files()
        .allow_non_zero_exit()
        .hooks_limited()
        .run()
        .await
        .ok()?;
    if result.code == 1 && result.stdout.is_empty() {
        return Some(Vec::new());
    }
    if !result.success() || result.stdout_truncated {
        return None;
    }
    parse_config(std::str::from_utf8(&result.stdout).ok()?).ok()
}

pub(super) async fn without_repository_hooks(
    command: GitCommand,
) -> Result<GitCommand, super::process::GitProcessError> {
    let configured = read_configured(command.sibling())
        .await
        .ok_or(super::process::GitProcessError::HooksUnreadable)?;
    Ok(restrict(
        command.hooks_limited(),
        "/dev/null",
        &configured,
        false,
    ))
}

fn restrict(
    command: GitCommand,
    path: &str,
    configured: &[Configured],
    keep_push: bool,
) -> GitCommand {
    configured
        .iter()
        .filter(|hook| !keep_push || hook.push_events().next().is_none())
        .fold(
            command.override_config("core.hooksPath", path),
            |command, hook| {
                command.override_config(&format!("hook.{}.enabled", hook.name), "false")
            },
        )
}

fn parse_config(raw: &str) -> Result<Vec<Configured>, RpcError> {
    let mut hooks: Vec<Configured> = Vec::new();
    for record in raw.split('\0').filter(|record| !record.is_empty()) {
        let (key, value) = record
            .split_once('\n')
            .map_or((record, None), |(k, v)| (k, Some(v)));
        let (name, field) = key
            .strip_prefix("hook.")
            .and_then(|key| key.rsplit_once('.'))
            .ok_or_else(unavailable)?;
        let index = hooks
            .iter()
            .position(|hook| hook.name == name)
            .unwrap_or_else(|| {
                hooks.push(Configured {
                    name: name.to_owned(),
                    ..Configured::default()
                });
                hooks.len() - 1
            });
        let hook = &mut hooks[index];
        if field == "command" {
            hook.command = value.unwrap_or_default().to_owned();
        } else if field == "enabled" {
            hook.disabled = matches!(
                value.unwrap_or("true").to_ascii_lowercase().as_str(),
                "false" | "no" | "off" | "0" | ""
            );
        } else if value == Some("") {
            hook.events.clear();
        } else {
            hook.events.push(value.unwrap_or(NAMES[0]).to_owned());
        }
    }
    hooks.retain(|hook| !hook.command.is_empty() || !hook.events.is_empty());
    Ok(hooks)
}

fn has_execute_permission(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        true
    }
}

async fn read_hook(path: &Path, executable: bool) -> Result<Option<Vec<u8>>, RpcError> {
    let metadata = match tokio::fs::metadata(path).await {
        Ok(metadata) => metadata,
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(None);
        }
        Err(_) => return Err(unavailable()),
    };
    if !metadata.is_file() || executable && !has_execute_permission(&metadata) {
        return Ok(None);
    }
    tokio::fs::read(path)
        .await
        .map(Some)
        .map_err(|_| unavailable())
}

impl Hooks {
    fn digest(&self, root: &Path, destination: &[&str]) -> Option<String> {
        let commands = self
            .configured
            .iter()
            .filter(|hook| hook.push_events().next().is_some());
        if self.reviewed.is_empty() && commands.clone().next().is_none() {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(root.as_os_str().as_encoded_bytes());
        for part in destination {
            hash.update([0]);
            hash.update(part.as_bytes());
        }
        hash.update([0]);
        for (file, contents) in &self.reviewed {
            hash.update(file.as_os_str().as_encoded_bytes());
            hash.update([0]);
            hash.update(format!("{:x}\n", Sha256::digest(contents)));
        }
        for hook in commands {
            hash.update(format!(
                "hook\0{}\0{}\0{}\n",
                hook.name,
                hook.command,
                hook.push_events().collect::<Vec<_>>().join(",")
            ));
        }
        Some(format!("{:x}", hash.finalize()))
    }

    fn unapproved(&self, digest: Option<String>) -> RpcError {
        let files: Vec<_> = self
            .reviewed
            .iter()
            .map(|(path, _)| path.to_string_lossy())
            .collect();
        let commands: Vec<_> = self
            .configured
            .iter()
            .filter(|hook| hook.push_events().next().is_some())
            .map(|hook| serde_json::json!({ "name": hook.name, "command": hook.command }))
            .collect();
        failure(GitActionFailure::PushHooksUnapproved)
            .with("digest", serde_json::json!(digest))
            .with("files", serde_json::json!(files))
            .with("commands", serde_json::json!(commands))
    }

    fn approved_directory(&self) -> Result<tempfile::TempDir, RpcError> {
        let directory = tempfile::tempdir().map_err(|_| unavailable())?;
        for (name, target) in &self.executable {
            let target = target
                .to_str()
                .ok_or_else(unavailable)?
                .replace('\'', "'\\''");
            let file = directory.path().join(name);
            std::fs::write(&file, format!("#!/bin/sh\nexec '{target}' \"$@\"\n"))
                .map_err(|_| unavailable())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700))
                    .map_err(|_| unavailable())?;
            }
        }
        Ok(directory)
    }
}
