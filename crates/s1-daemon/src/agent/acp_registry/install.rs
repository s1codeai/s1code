use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use s1_provider::Env;
use serde::Deserialize;
use tokio::fs;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use super::RegistryError;
use super::index::{Distribution, Package, identifier};

pub(super) async fn executable(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path).await else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

pub(super) async fn find_runner(name: &str, env: &Env) -> Option<PathBuf> {
    for directory in std::env::split_paths(env.get("PATH")?) {
        if !directory.is_absolute() {
            continue;
        }
        let path = directory.join(name);
        if executable(&path).await {
            return Some(path);
        }
    }
    None
}

const INSTALL_TIMEOUT: Duration = Duration::from_secs(20 * 60);

#[derive(Deserialize)]
#[serde(untagged)]
enum NpmBin {
    Single(String),
    Named(BTreeMap<String, String>),
}

#[derive(Deserialize)]
struct NpmManifest {
    name: String,
    version: String,
    bin: NpmBin,
}

fn package_parts<'a>(kind: Distribution<'_>, entry: &'a Package) -> Option<(&'a str, &'a str)> {
    let (name, version) = match kind {
        Distribution::Uvx(_) => entry
            .package
            .rsplit_once("==")
            .or_else(|| entry.package.rsplit_once('@')),
        Distribution::Binary(_) | Distribution::Npx(_) => entry.package.rsplit_once('@'),
    }?;
    Some((name, version.trim_start_matches('v')))
}

async fn npm_commands(
    root: &Path,
    name: &str,
    version: &str,
) -> Result<Vec<String>, RegistryError> {
    let manifest = root
        .join("lib/node_modules")
        .join(name)
        .join("package.json");
    #[cfg(windows)]
    let manifest = root.join("node_modules").join(name).join("package.json");
    let mut bytes = Vec::new();
    fs::File::open(manifest)
        .await?
        .take(1024 * 1024)
        .read_to_end(&mut bytes)
        .await?;
    let manifest: NpmManifest = serde_json::from_slice(&bytes)?;
    if manifest.name != name || manifest.version != version {
        return Err(RegistryError::Command);
    }
    match manifest.bin {
        NpmBin::Single(path) if super::index::relative_path(&path) => {
            Ok(vec![name.rsplit('/').next().unwrap_or(name).to_owned()])
        }
        NpmBin::Named(names) => Ok(names.into_keys().filter(|name| identifier(name)).collect()),
        NpmBin::Single(_) => Err(RegistryError::Command),
    }
}

async fn run_manager(mut command: Command) -> Result<(), RegistryError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let status = tokio::time::timeout(INSTALL_TIMEOUT, command.status()).await??;
    if !status.success() {
        return Err(RegistryError::Command);
    }
    Ok(())
}

pub(super) async fn package(
    distribution: Distribution<'_>,
    package: &Package,
    agent_id: &str,
    manager: &Path,
    root: &Path,
    env: &Env,
) -> Result<PathBuf, RegistryError> {
    let bin = root.join("bin");
    let mut command = Command::new(manager);
    command.env_clear().envs(env).current_dir(root);
    if let (Some(manager_bin), Some(path)) = (manager.parent(), env.get("PATH")) {
        let paths = std::iter::once(manager_bin.to_owned()).chain(std::env::split_paths(path));
        if let Ok(path) = std::env::join_paths(paths) {
            command.env("PATH", path);
        }
    }
    let (name, version) = package_parts(distribution, package).ok_or(RegistryError::Catalog)?;
    let unscoped = name.rsplit('/').next().unwrap_or(name);
    let names = match distribution {
        Distribution::Npx(_) => {
            command
                .args(["install", "--global", "--prefix"])
                .arg(root)
                .arg(&package.package);
            for key in env
                .keys()
                .filter(|key| key.eq_ignore_ascii_case("npm_config_prefix"))
            {
                command.env_remove(key);
            }
            command.env("npm_config_prefix", root);
            run_manager(command).await?;
            npm_commands(root, name, version).await?
        }
        Distribution::Uvx(_) => {
            command.args(["tool", "install", &package.package]);
            command
                .env("UV_TOOL_DIR", root.join("tools"))
                .env("UV_TOOL_BIN_DIR", &bin);
            run_manager(command).await?;
            let mut entries = fs::read_dir(&bin).await?;
            let mut names = Vec::new();
            while let Some(entry) = entries.next_entry().await? {
                if let Ok(name) = entry.file_name().into_string()
                    && identifier(&name)
                {
                    names.push(name);
                }
            }
            names
        }
        Distribution::Binary(_) => return Err(RegistryError::Command),
    };
    let name = [agent_id, unscoped, unscoped.trim_end_matches("-acp")]
        .into_iter()
        .find(|candidate| names.iter().any(|name| name == candidate))
        .or_else(|| (names.len() == 1).then(|| names[0].as_str()))
        .ok_or(RegistryError::Command)?;
    #[cfg(windows)]
    let bin = if matches!(distribution, Distribution::Npx(_)) {
        root.to_owned()
    } else {
        bin
    };
    let path = bin.join(name);
    super::verify_executable(root, &path)
        .await
        .ok_or(RegistryError::Command)?;
    Ok(path)
}
