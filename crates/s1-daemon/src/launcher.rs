use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use s1_acp::AgentProcess;
use s1_acp::jsonrpc::{Incoming, RpcPeer, Tap};
use s1_acp::registry::{AgentKind, AgentRegistry, AgentSpec, which};
use s1_protocol::model::AgentInfo;
use s1_provider::{DriverHandle, Env, ProviderStatus, SessionConfig, StartError};
use tokio::sync::mpsc;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;
pub type NativeStart = BoxFuture<Result<DriverHandle, StartError>>;

pub struct Launched {
    pub peer: RpcPeer,
    pub incoming: mpsc::UnboundedReceiver<Incoming>,
    pub process: Option<AgentProcess>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("agent {0} is not registered")]
    Unknown(String),
    #[error("agent command {0} not found")]
    NotInstalled(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub trait NativeProvider: Send + Sync + 'static {
    fn start(&self, config: SessionConfig) -> NativeStart;
    fn probe(&self, env: Env, program: String) -> BoxFuture<ProviderStatus>;
    fn shutdown(&self) -> BoxFuture<()> {
        Box::pin(async {})
    }
}

pub trait AgentLauncher: Send + Sync + 'static {
    fn launch(&self, agent_id: &str, cwd: &Path, tap: Option<Tap>)
    -> Result<Launched, LaunchError>;
    fn registry(&self) -> &AgentRegistry;
    fn start_native(&self, _agent_id: &str, _config: SessionConfig) -> Option<NativeStart> {
        None
    }
    fn agents(&self) -> Vec<AgentInfo> {
        self.registry().infos(std::env::var_os("PATH").as_deref())
    }
    fn refresh(&self) -> BoxFuture<bool> {
        Box::pin(async { false })
    }
    fn shutdown(&self) -> BoxFuture<()> {
        Box::pin(async {})
    }
}

pub struct ProcessLauncher {
    registry: AgentRegistry,
    env: Env,
    path: Option<OsString>,
    natives: HashMap<AgentKind, Arc<dyn NativeProvider>>,
    statuses: Arc<Mutex<HashMap<String, ProviderStatus>>>,
}

impl ProcessLauncher {
    pub fn new(registry: AgentRegistry, env: Env) -> Self {
        let path = env.get("PATH").map(OsString::from);
        Self {
            registry,
            env,
            path,
            natives: HashMap::new(),
            statuses: Arc::default(),
        }
    }

    pub fn with_native(mut self, kind: AgentKind, provider: Arc<dyn NativeProvider>) -> Self {
        self.natives.insert(kind, provider);
        self
    }

    pub fn path(&self) -> Option<&OsStr> {
        self.path.as_deref()
    }

    pub fn env(&self) -> &Env {
        &self.env
    }

    fn spec(&self, agent_id: &str) -> Result<&AgentSpec, LaunchError> {
        self.registry
            .get(agent_id)
            .ok_or_else(|| LaunchError::Unknown(agent_id.to_owned()))
    }

    fn native_env(&self, spec: &AgentSpec) -> Env {
        let mut env = self.env.clone();
        for (key, value) in &spec.env {
            env.insert(key.clone(), value.clone());
        }
        env
    }

    fn info(&self, spec: &AgentSpec, statuses: &HashMap<String, ProviderStatus>) -> AgentInfo {
        let (available, version, status) = if spec.is_native() {
            match statuses.get(&spec.id) {
                None => (false, None, "checking"),
                Some(s) if !s.installed => (false, None, "not_installed"),
                Some(s) if s.authenticated == Some(false) => {
                    (false, s.version.clone(), "unauthenticated")
                }
                Some(s) => (true, s.version.clone(), "ready"),
            }
        } else if self.registry.resolve(spec, self.path()).is_some() {
            (true, None, "ready")
        } else {
            (false, None, "not_installed")
        };
        AgentInfo {
            agent_id: spec.id.clone(),
            name: spec.name.clone(),
            available,
            version,
            models: Vec::new(),
            status: Some(status.to_owned()),
        }
    }
}

impl AgentLauncher for ProcessLauncher {
    fn launch(
        &self,
        agent_id: &str,
        cwd: &Path,
        tap: Option<Tap>,
    ) -> Result<Launched, LaunchError> {
        let spec = self.spec(agent_id)?;
        let resolved = which(&spec.command, self.path())
            .ok_or_else(|| LaunchError::NotInstalled(spec.command.clone()))?;
        let mut command = spec.command(Some(&resolved));
        let mut env: Vec<(String, String)> = self
            .env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        env.append(&mut command.env);
        command.env = env;
        let (process, peer, incoming) = AgentProcess::spawn(&command, cwd, tap)?;
        Ok(Launched {
            peer,
            incoming,
            process: Some(process),
        })
    }

    fn registry(&self) -> &AgentRegistry {
        &self.registry
    }

    fn start_native(&self, agent_id: &str, mut config: SessionConfig) -> Option<NativeStart> {
        let spec = self.registry.get(agent_id)?;
        let provider = self.natives.get(&spec.kind)?;
        config.env = self.native_env(spec);
        config.program = spec.command.clone();
        Some(provider.start(config))
    }

    fn agents(&self) -> Vec<AgentInfo> {
        let statuses = self
            .statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.registry
            .specs()
            .iter()
            .map(|spec| self.info(spec, &statuses))
            .collect()
    }

    fn refresh(&self) -> BoxFuture<bool> {
        let probes: Vec<(String, BoxFuture<ProviderStatus>)> = self
            .registry
            .specs()
            .iter()
            .filter_map(|spec| {
                let provider = self.natives.get(&spec.kind)?;
                Some((
                    spec.id.clone(),
                    provider.probe(self.native_env(spec), spec.command.clone()),
                ))
            })
            .collect();
        let statuses = self.statuses.clone();
        Box::pin(async move {
            let ids: Vec<String> = probes.iter().map(|(id, _)| id.clone()).collect();
            let results = futures_join(probes.into_iter().map(|(_, f)| f).collect()).await;
            let mut changed = false;
            let mut map = statuses.lock().unwrap_or_else(|e| e.into_inner());
            for (id, status) in ids.into_iter().zip(results) {
                tracing::info!(
                    agent = %id,
                    installed = status.installed,
                    version = status.version.as_deref().unwrap_or(""),
                    authenticated = ?status.authenticated,
                    "agent status"
                );
                if map.get(&id) != Some(&status) {
                    changed = true;
                    map.insert(id, status);
                }
            }
            changed
        })
    }

    fn shutdown(&self) -> BoxFuture<()> {
        let providers: Vec<Arc<dyn NativeProvider>> = self.natives.values().cloned().collect();
        Box::pin(async move {
            for provider in providers {
                provider.shutdown().await;
            }
        })
    }
}

async fn futures_join<T: Send + 'static>(futures: Vec<BoxFuture<T>>) -> Vec<T> {
    let handles: Vec<tokio::task::JoinHandle<T>> = futures.into_iter().map(tokio::spawn).collect();
    let mut out = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(value) = handle.await {
            out.push(value);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticProvider(ProviderStatus);

    impl NativeProvider for StaticProvider {
        fn start(&self, _config: SessionConfig) -> NativeStart {
            Box::pin(async { Err(StartError::Failed("static".into())) })
        }

        fn probe(&self, env: Env, program: String) -> BoxFuture<ProviderStatus> {
            let mut status = self.0.clone();
            status.message = Some(format!("{program}:{}", env.contains_key("PATH")));
            Box::pin(async move { status })
        }
    }

    #[tokio::test]
    async fn native_agents_report_checking_then_probe_results() {
        let env: Env = [("PATH".to_owned(), "/nowhere".to_owned())]
            .into_iter()
            .collect();
        let launcher = ProcessLauncher::new(AgentRegistry::builtin(), env)
            .with_native(
                AgentKind::Claude,
                Arc::new(StaticProvider(ProviderStatus {
                    installed: true,
                    version: Some("2.1.332".into()),
                    authenticated: Some(true),
                    message: None,
                })),
            )
            .with_native(
                AgentKind::Codex,
                Arc::new(StaticProvider(ProviderStatus {
                    installed: true,
                    version: Some("0.172.0".into()),
                    authenticated: Some(false),
                    message: None,
                })),
            );
        let before = launcher.agents();
        let claude = before.iter().find(|a| a.agent_id == "claude").unwrap();
        assert_eq!(claude.status.as_deref(), Some("checking"));
        assert!(!claude.available);
        assert!(launcher.refresh().await);
        let after = launcher.agents();
        let claude = after.iter().find(|a| a.agent_id == "claude").unwrap();
        assert!(claude.available);
        assert_eq!(claude.version.as_deref(), Some("2.1.332"));
        let codex = after.iter().find(|a| a.agent_id == "codex").unwrap();
        assert_eq!(codex.status.as_deref(), Some("unauthenticated"));
        let gemini = after.iter().find(|a| a.agent_id == "gemini").unwrap();
        assert_eq!(gemini.status.as_deref(), Some("not_installed"));
        assert!(!launcher.refresh().await);
    }
}
