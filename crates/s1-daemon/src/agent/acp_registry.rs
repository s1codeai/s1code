mod archive;
mod index;
mod install;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Client;
use s1_protocol::acp_registry::{
    AcpRegistryAgent, AcpRegistryAvailability, AcpRegistryCatalog, AcpRegistryDistribution,
    AcpRegistryFailure, AcpRegistryLaunch, AcpRegistryPrepareParams, AcpRegistryResult,
    AcpRegistryTarget,
};
use s1_provider::Env;
use s1_provider::canonicalize_async;

use crate::agent::path::{find_executable_in_env, is_executable_file};
use tokio::fs;
use tokio::io::AsyncReadExt;
use tokio::sync::Mutex;

use index::{Agent, Distribution, MAX_INDEX_BYTES, identifier};

const INDEX_URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
const FRESH_FOR: Duration = Duration::from_secs(300);
const RETRY_AFTER: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
enum RegistryError {
    #[error("ACP Registry index is invalid")]
    Catalog,
    #[error("ACP Registry download is invalid or too large")]
    Download,
    #[error("ACP Registry download checksum mismatch")]
    Checksum,
    #[error("invalid ACP Registry archive: {0}")]
    Archive(io::Error),
    #[error("could not install or locate a managed ACP executable")]
    Command,
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Timeout(#[from] tokio::time::error::Elapsed),
    #[error(transparent)]
    Task(#[from] tokio::task::JoinError),
}

fn failure(error: RegistryError, fallback: AcpRegistryFailure) -> AcpRegistryFailure {
    tracing::warn!(%error, "ACP Registry operation failed");
    match error {
        RegistryError::Checksum => AcpRegistryFailure::ChecksumMismatch,
        RegistryError::Archive(_) => AcpRegistryFailure::ArchiveInvalid,
        RegistryError::Catalog
        | RegistryError::Download
        | RegistryError::Command
        | RegistryError::Http(_)
        | RegistryError::Json(_)
        | RegistryError::Io(_)
        | RegistryError::Timeout(_)
        | RegistryError::Task(_) => fallback,
    }
}

pub(crate) async fn download_pinned_binary(
    url: String,
    checksum: &str,
    command: &str,
    destination: &Path,
) -> io::Result<PathBuf> {
    let asset = index::Binary {
        archive: url,
        cmd: command.into(),
        sha256: Some(checksum.into()),
        options: Default::default(),
    };
    archive::binary(&https_client(), &asset, destination)
        .await
        .map_err(io::Error::other)
}

fn https_client() -> Client {
    crate::http::https().build().expect("HTTPS client")
}

#[derive(Default)]
struct Cache {
    agents: Option<Arc<Vec<Agent>>>,
    next_fetch: Option<Instant>,
    stale: bool,
}

pub(crate) struct Registry {
    root: Option<PathBuf>,
    client: Client,
    cache: Mutex<Cache>,
    installs: Mutex<()>,
    #[cfg(any(test, feature = "fake-agent"))]
    fixture_executable: Option<PathBuf>,
}

impl Registry {
    pub(crate) fn new(home: Option<&Path>) -> Self {
        Self {
            root: home
                .and_then(|home| std::path::absolute(home).ok())
                .map(|home| home.join("acp-registry")),
            client: crate::http::https().build().expect("HTTPS client"),
            cache: Mutex::default(),
            installs: Mutex::default(),
            #[cfg(any(test, feature = "fake-agent"))]
            fixture_executable: None,
        }
    }

    #[cfg(any(test, feature = "fake-agent"))]
    pub(crate) fn with_fixture(mut self, executable: PathBuf) -> Self {
        self.fixture_executable = Some(executable);
        self
    }

    async fn index(&self) -> AcpRegistryResult<(Arc<Vec<Agent>>, bool)> {
        let root = self
            .root
            .as_ref()
            .ok_or(AcpRegistryFailure::RegistryUnavailable)?;
        #[cfg(any(test, feature = "fake-agent"))]
        if self.fixture_executable.is_some() {
            let agents = index::decode(include_bytes!(
                "../../tests/fixtures/acp-registry/registry.json"
            ))
            .map_err(|error| failure(error, AcpRegistryFailure::RegistryUnavailable))?;
            return Ok((Arc::new(agents), false));
        }

        let path = root.join("registry.json");
        let mut cache = self.cache.lock().await;
        if cache.next_fetch.is_none()
            && let Ok(bytes) = read(&path).await
            && let Ok(agents) = index::decode(&bytes)
        {
            cache.agents = Some(Arc::new(agents));
            if let Ok(modified) = fs::metadata(&path)
                .await
                .and_then(|metadata| metadata.modified())
                && let Ok(age) = modified.elapsed()
                && age < FRESH_FOR
            {
                cache.next_fetch = Some(Instant::now() + (FRESH_FOR - age));
            }
        }
        if cache.next_fetch.is_none_or(|next| Instant::now() >= next) {
            match self.fetch().await {
                Ok((bytes, agents)) => {
                    if let Err(error) = atomic_write(path, bytes).await {
                        tracing::warn!(%error, "could not cache ACP Registry index");
                    }
                    cache.agents = Some(Arc::new(agents));
                    cache.next_fetch = Some(Instant::now() + FRESH_FOR);
                    cache.stale = false;
                }
                Err(error) => {
                    failure(error, AcpRegistryFailure::RegistryUnavailable);
                    cache.next_fetch = Some(Instant::now() + RETRY_AFTER);
                    cache.stale = true;
                }
            }
        }
        let agents = cache
            .agents
            .clone()
            .ok_or(AcpRegistryFailure::RegistryUnavailable)?;
        Ok((agents, cache.stale))
    }

    async fn fetch(&self) -> Result<(Vec<u8>, Vec<Agent>), RegistryError> {
        let request = self.client.get(INDEX_URL).timeout(RETRY_AFTER);
        let mut response = crate::http::send(request).await?.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if (bytes.len() + chunk.len()) as u64 > MAX_INDEX_BYTES {
                return Err(RegistryError::Catalog);
            }
            bytes.extend_from_slice(&chunk);
        }
        let agents = index::decode(&bytes)?;
        Ok((bytes, agents))
    }

    fn install_root(&self, target: &AcpRegistryTarget) -> Option<PathBuf> {
        if !identifier(&target.agent_id) || !index::version(&target.version) {
            return None;
        }
        let distribution = match target.distribution {
            AcpRegistryDistribution::Binary => "binary",
            AcpRegistryDistribution::Npx => "npx",
            AcpRegistryDistribution::Uvx => "uvx",
        };
        Some(
            self.root
                .as_ref()?
                .join("installs")
                .join(&target.agent_id)
                .join(&target.version)
                .join(index::platform())
                .join(distribution),
        )
    }

    pub(crate) async fn prepared(&self, target: &AcpRegistryTarget) -> Option<AcpRegistryLaunch> {
        let root = self.install_root(target)?;
        let value: AcpRegistryLaunch =
            serde_json::from_slice(&read(&root.join("launch.json")).await.ok()?).ok()?;
        verify_executable(&root, Path::new(&value.executable)).await?;
        Some(value)
    }

    async fn runner(&self, name: &str, env: &Env) -> Option<PathBuf> {
        #[cfg(any(test, feature = "fake-agent"))]
        if let Some(executable) = &self.fixture_executable {
            return Some(executable.clone());
        }
        find_executable_in_env(name, env)
    }

    pub(crate) async fn list(&self, env: &Env) -> AcpRegistryResult<AcpRegistryCatalog> {
        let (index, stale) = self.index().await?;
        let npm = self.runner("npm", env).await.is_some();
        let uv = self.runner("uv", env).await.is_some();
        let platform = index::platform();
        let mut agents = Vec::new();
        for agent in index.iter() {
            let mut choice = None;
            for distribution in agent.distributions(&platform) {
                let target = target(agent, distribution);
                let availability = if self.prepared(&target).await.is_some() {
                    AcpRegistryAvailability::Installed
                } else if (distribution.kind() == AcpRegistryDistribution::Npx && !npm)
                    || (distribution.kind() == AcpRegistryDistribution::Uvx && !uv)
                {
                    AcpRegistryAvailability::RunnerUnavailable
                } else {
                    AcpRegistryAvailability::NeedsInstall
                };
                if choice.as_ref().is_none_or(|(_, previous)| {
                    *previous == AcpRegistryAvailability::RunnerUnavailable
                        && availability != AcpRegistryAvailability::RunnerUnavailable
                }) || availability == AcpRegistryAvailability::Installed
                {
                    choice = Some((target, availability));
                }
                if availability == AcpRegistryAvailability::Installed {
                    break;
                }
            }
            if let Some((target, availability)) = choice {
                agents.push(AcpRegistryAgent {
                    target,
                    name: agent.name.clone(),
                    description: agent.description.clone(),
                    authors: agent.authors.clone(),
                    about_url: agent.website.clone().or_else(|| agent.repository.clone()),
                    availability,
                });
            }
        }
        Ok(AcpRegistryCatalog { agents, stale })
    }

    pub(crate) async fn prepare(
        &self,
        params: AcpRegistryPrepareParams,
        env: &Env,
    ) -> AcpRegistryResult<()> {
        let root = self
            .install_root(&params.target)
            .ok_or(AcpRegistryFailure::CatalogChanged)?;
        let _guard = self.installs.lock().await;
        if self.prepared(&params.target).await.is_some() {
            return Ok(());
        }
        if !params.install {
            return Err(AcpRegistryFailure::ConfirmationRequired);
        }
        let (index, _) = self.index().await?;
        let agent = index
            .iter()
            .find(|agent| {
                agent.id == params.target.agent_id && agent.version == params.target.version
            })
            .ok_or(AcpRegistryFailure::CatalogChanged)?;
        let distribution = agent
            .distributions(&index::platform())
            .find(|entry| entry.kind() == params.target.distribution)
            .ok_or(AcpRegistryFailure::CatalogChanged)?;
        let manager = match distribution.runner() {
            Some(name) => Some(
                self.runner(name, env)
                    .await
                    .ok_or(AcpRegistryFailure::RunnerUnavailable)?,
            ),
            None => None,
        };
        if let Err(error) = fs::remove_dir_all(&root).await
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(failure(error.into(), AcpRegistryFailure::InstallFailed));
        }
        fs::create_dir_all(&root)
            .await
            .map_err(|error| failure(error.into(), AcpRegistryFailure::InstallFailed))?;
        let executable = self
            .install(agent, distribution, manager.as_deref(), &root, env)
            .await?;
        let options = distribution.options();
        let launch = AcpRegistryLaunch {
            executable: executable
                .to_str()
                .ok_or(AcpRegistryFailure::InstallFailed)?
                .to_owned(),
            args: options.args.clone(),
            env: options.env.clone(),
        };
        let data = serde_json::to_vec(&launch)
            .map_err(|error| failure(error.into(), AcpRegistryFailure::InstallFailed))?;
        atomic_write(root.join("launch.json"), data)
            .await
            .map_err(|error| failure(error, AcpRegistryFailure::InstallFailed))
    }

    async fn install(
        &self,
        agent: &Agent,
        distribution: Distribution<'_>,
        manager: Option<&Path>,
        root: &Path,
        env: &Env,
    ) -> AcpRegistryResult<PathBuf> {
        #[cfg(any(test, feature = "fake-agent"))]
        if let Some(source) = &self.fixture_executable {
            #[cfg(unix)]
            {
                let executable = root.join("fixture");
                fs::copy(source, &executable)
                    .await
                    .map_err(|error| failure(error.into(), AcpRegistryFailure::InstallFailed))?;
                return Ok(executable);
            }
            #[cfg(windows)]
            {
                let script = root.join("fixture.py");
                fs::copy(source, &script)
                    .await
                    .map_err(|error| failure(error.into(), AcpRegistryFailure::InstallFailed))?;
                let executable = root.join("fixture.cmd");
                let wrapper = "@echo off\r\nwhere python3 >nul 2>&1\r\nif %ERRORLEVEL%==0 (\r\n  python3 \"%~dp0fixture.py\" %*\r\n) else (\r\n  python \"%~dp0fixture.py\" %*\r\n)\r\n";
                fs::write(&executable, wrapper)
                    .await
                    .map_err(|error| failure(error.into(), AcpRegistryFailure::InstallFailed))?;
                return Ok(executable);
            }
        }
        match distribution {
            Distribution::Binary(binary) => archive::binary(&self.client, binary, root)
                .await
                .map_err(|error| {
                    let fallback =
                        if matches!(error, RegistryError::Http(_) | RegistryError::Download) {
                            AcpRegistryFailure::DownloadFailed
                        } else {
                            AcpRegistryFailure::InstallFailed
                        };
                    failure(error, fallback)
                }),
            Distribution::Npx(package) | Distribution::Uvx(package) => install::package(
                distribution,
                package,
                &agent.id,
                manager.ok_or(AcpRegistryFailure::RunnerUnavailable)?,
                root,
                env,
            )
            .await
            .map_err(|error| failure(error, AcpRegistryFailure::InstallFailed)),
        }
    }
}

fn target(agent: &Agent, distribution: Distribution<'_>) -> AcpRegistryTarget {
    AcpRegistryTarget {
        agent_id: agent.id.clone(),
        version: agent.version.clone(),
        distribution: distribution.kind(),
    }
}

async fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .await?
        .take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)
        .await?;
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

async fn atomic_write(path: PathBuf, bytes: Vec<u8>) -> Result<(), RegistryError> {
    tokio::task::spawn_blocking(move || {
        let parent = path.parent().ok_or(RegistryError::Catalog)?;
        std::fs::create_dir_all(parent)?;
        crate::atomic_file::write_atomic(&path, |file| file.write_all(&bytes))
            .map_err(io::Error::from)?;
        Ok(())
    })
    .await?
}

async fn verify_executable(root: &Path, path: &Path) -> Option<()> {
    if !is_executable_file(path) {
        return None;
    }
    let resolved = canonicalize_async(path).await.ok()?;
    resolved
        .starts_with(canonicalize_async(root).await.ok()?)
        .then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDING: &[u8] = include_bytes!("../../tests/fixtures/acp-registry/registry.json");

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acp-registry/agent.py")
    }

    #[tokio::test]
    async fn catalog_lists_recorded_agents_from_the_disk_cache_without_installing() {
        let home = tempfile::tempdir().unwrap();
        let registry = Registry::new(Some(home.path()));
        atomic_write(
            registry.root.as_ref().unwrap().join("registry.json"),
            RECORDING.to_vec(),
        )
        .await
        .unwrap();
        let catalog = registry.list(&Env::default()).await.unwrap();
        assert!(!catalog.stale);
        assert!(catalog.agents.len() > 30);
        let cline = catalog
            .agents
            .iter()
            .find(|agent| agent.target.agent_id == "cline")
            .unwrap();
        assert_eq!(cline.target.distribution, AcpRegistryDistribution::Npx);
        assert_eq!(
            cline.availability,
            AcpRegistryAvailability::RunnerUnavailable
        );
        assert!(!registry.root.as_ref().unwrap().join("installs").exists());
    }

    #[tokio::test]
    async fn install_requires_confirmation_and_receipt_survives_restart() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::default();
        let registry = Registry::new(Some(home.path())).with_fixture(fixture());
        let catalog = registry.list(&env).await.unwrap();
        let cline = catalog
            .agents
            .iter()
            .find(|agent| agent.target.agent_id == "cline")
            .unwrap();
        let target = cline.target.clone();
        assert_eq!(cline.availability, AcpRegistryAvailability::NeedsInstall);
        let add = AcpRegistryPrepareParams {
            target: target.clone(),
            install: false,
        };
        assert_eq!(
            registry.prepare(add.clone(), &env).await,
            Err(AcpRegistryFailure::ConfirmationRequired)
        );
        assert!(registry.prepared(&target).await.is_none());
        let install = AcpRegistryPrepareParams {
            target: target.clone(),
            install: true,
        };
        let (first, second) = tokio::join!(
            registry.prepare(install.clone(), &env),
            registry.prepare(install, &env)
        );
        first.unwrap();
        second.unwrap();
        let restarted = Registry::new(Some(home.path())).with_fixture(fixture());
        assert_eq!(restarted.prepare(add, &env).await, Ok(()));
        assert_eq!(restarted.prepared(&target).await.unwrap().args, ["--acp"]);
        assert_eq!(
            restarted
                .list(&env)
                .await
                .unwrap()
                .agents
                .into_iter()
                .find(|agent| agent.target == target)
                .unwrap()
                .availability,
            AcpRegistryAvailability::Installed
        );
    }

    #[tokio::test]
    async fn restored_registry_settings_probe_through_generic_acp() {
        use s1_protocol::acp_registry::AcpRegistryInstance;
        use s1_protocol::model::{AgentKind, ProviderAuthStatus};
        use s1_protocol::settings::{ProviderInstance, Settings};
        use s1_provider::AgentRegistry;

        use crate::agent::launcher::Launcher;
        use crate::settings::SettingsStore;

        let home = tempfile::tempdir().unwrap();
        let env: Env = [("PATH".into(), std::env::var("PATH").unwrap())].into();
        let registry = Registry::new(Some(home.path())).with_fixture(fixture());
        let target = registry
            .list(&env)
            .await
            .unwrap()
            .agents
            .into_iter()
            .find(|agent| agent.target.agent_id == "cline")
            .unwrap()
            .target;
        registry
            .prepare(
                AcpRegistryPrepareParams {
                    target: target.clone(),
                    install: true,
                },
                &env,
            )
            .await
            .unwrap();
        let launch = registry.prepared(&target).await.unwrap();
        let mut instance = ProviderInstance::new(AgentKind::Acp);
        instance.display_name = Some("Registry fixture".into());
        instance.acp_registry = Some(AcpRegistryInstance {
            target,
            auth_method_id: Some("fixture-oauth".into()),
            launch: Some(launch.clone()),
        });
        let settings = Settings {
            provider_instances: [("acp_fixture".into(), instance)].into(),
            ..Settings::default()
        };
        let path = home.path().join("settings.json");
        atomic_write(path.clone(), serde_json::to_vec(&settings).unwrap())
            .await
            .unwrap();
        let launcher = Launcher::new(AgentRegistry::default(), env)
            .with_settings(Arc::new(SettingsStore::load(&path)))
            .with_provider(AgentKind::Acp, Arc::new(s1_acp::AcpProvider::generic()));
        launcher.refresh().await;
        let agent = launcher.agents().pop().unwrap();
        assert_eq!(agent.command.as_deref(), Some(launch.executable.as_str()));
        assert_eq!(agent.version.as_deref(), Some("1.0.0"));
        assert_eq!(agent.models[0].name, "Fixture Model");
        assert_eq!(
            agent.health.unwrap().auth.status,
            ProviderAuthStatus::Unknown
        );
    }

    #[tokio::test]
    async fn failed_install_has_no_receipt_and_can_retry() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::default();
        let registry = Registry::new(Some(home.path())).with_fixture(home.path().join("missing"));
        let entry = registry
            .list(&env)
            .await
            .unwrap()
            .agents
            .into_iter()
            .find(|agent| agent.target.agent_id == "fast-agent")
            .unwrap();
        let params = AcpRegistryPrepareParams {
            target: entry.target.clone(),
            install: true,
        };
        assert_eq!(entry.target.distribution, AcpRegistryDistribution::Uvx);
        assert_eq!(
            registry.prepare(params.clone(), &env).await,
            Err(AcpRegistryFailure::InstallFailed)
        );
        assert!(registry.prepared(&entry.target).await.is_none());
        let registry = registry.with_fixture(fixture());
        registry.prepare(params, &env).await.unwrap();
        assert!(registry.prepared(&entry.target).await.is_some());
    }
}
