use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use s1_protocol::model::AgentInfo;
use s1_provider::{
    AgentKind, AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, Provider, ProviderStatus,
    SessionConfig, StartError,
};

pub type Start = BoxFuture<Result<DriverHandle, StartError>>;

pub struct Launcher {
    registry: AgentRegistry,
    env: Env,
    providers: HashMap<AgentKind, Arc<dyn Provider>>,
    statuses: Arc<Mutex<HashMap<String, ProviderStatus>>>,
}

impl Launcher {
    pub fn new(registry: AgentRegistry, env: Env) -> Self {
        Self {
            registry,
            env,
            providers: HashMap::new(),
            statuses: Arc::default(),
        }
    }

    pub fn with_provider(mut self, kind: AgentKind, provider: Arc<dyn Provider>) -> Self {
        self.providers.insert(kind, provider);
        self
    }

    pub fn registry(&self) -> &AgentRegistry {
        &self.registry
    }

    pub fn env(&self) -> &Env {
        &self.env
    }

    fn agent_env(&self, spec: &AgentSpec) -> Env {
        let mut env = self.env.clone();
        for (key, value) in &spec.env {
            env.insert(key.clone(), value.clone());
        }
        env
    }

    pub fn start(&self, agent_id: &str, mut config: SessionConfig) -> Option<Start> {
        let spec = self.registry.get(agent_id)?;
        let provider = self.providers.get(&spec.kind)?;
        config.env = self.agent_env(spec);
        config.program = spec.command.clone();
        Some(provider.start(config))
    }

    pub fn agents(&self) -> Vec<AgentInfo> {
        let statuses = self
            .statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.registry
            .specs()
            .iter()
            .map(|spec| {
                let (available, version, status) = match statuses.get(&spec.id) {
                    None => (false, None, "checking"),
                    Some(s) if !s.installed => (false, None, "not_installed"),
                    Some(s) if s.authenticated == Some(false) => {
                        (false, s.version.clone(), "unauthenticated")
                    }
                    Some(s) => (true, s.version.clone(), "ready"),
                };
                AgentInfo {
                    agent_id: spec.id.clone(),
                    name: spec.name.clone(),
                    available,
                    version,
                    models: Vec::new(),
                    status: Some(status.to_owned()),
                }
            })
            .collect()
    }

    pub fn refresh(&self) -> BoxFuture<bool> {
        let probes: Vec<(String, BoxFuture<ProviderStatus>)> = self
            .registry
            .specs()
            .iter()
            .filter_map(|spec| {
                let provider = self.providers.get(&spec.kind)?;
                Some((
                    spec.id.clone(),
                    provider.probe(self.agent_env(spec), spec.command.clone()),
                ))
            })
            .collect();
        let statuses = self.statuses.clone();
        Box::pin(async move {
            let mut handles = Vec::new();
            for (id, probe) in probes {
                handles.push((id, tokio::spawn(probe)));
            }
            let mut changed = false;
            for (id, handle) in handles {
                let Ok(status) = handle.await else {
                    continue;
                };
                tracing::info!(
                    agent = %id,
                    installed = status.installed,
                    version = status.version.as_deref().unwrap_or(""),
                    authenticated = ?status.authenticated,
                    "agent status"
                );
                let mut map = statuses.lock().unwrap_or_else(|e| e.into_inner());
                if map.get(&id) != Some(&status) {
                    changed = true;
                    map.insert(id, status);
                }
            }
            changed
        })
    }

    pub fn shutdown(&self) -> BoxFuture<()> {
        let providers: Vec<Arc<dyn Provider>> = self.providers.values().cloned().collect();
        Box::pin(async move {
            for provider in providers {
                provider.shutdown().await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticProvider(ProviderStatus);

    impl Provider for StaticProvider {
        fn start(&self, _config: SessionConfig) -> Start {
            Box::pin(async { Err(StartError::Failed("static".into())) })
        }

        fn probe(&self, env: Env, program: String) -> BoxFuture<ProviderStatus> {
            let mut status = self.0.clone();
            status.message = Some(format!("{program}:{}", env.contains_key("PATH")));
            Box::pin(async move { status })
        }
    }

    fn status(version: &str, authenticated: bool) -> Arc<dyn Provider> {
        Arc::new(StaticProvider(ProviderStatus {
            installed: true,
            version: Some(version.into()),
            authenticated: Some(authenticated),
            message: None,
        }))
    }

    #[tokio::test]
    async fn agents_report_checking_then_probe_results() {
        let env: Env = [("PATH".to_owned(), "/nowhere".to_owned())]
            .into_iter()
            .collect();
        let launcher = Launcher::new(AgentRegistry::builtin(), env)
            .with_provider(AgentKind::Claude, status("2.1.332", true))
            .with_provider(AgentKind::Codex, status("0.172.0", false));
        let before = launcher.agents();
        assert!(
            before
                .iter()
                .all(|a| a.status.as_deref() == Some("checking"))
        );
        assert!(launcher.refresh().await);
        let after = launcher.agents();
        let claude = after.iter().find(|a| a.agent_id == "claude").unwrap();
        assert!(claude.available);
        assert_eq!(claude.version.as_deref(), Some("2.1.332"));
        let codex = after.iter().find(|a| a.agent_id == "codex").unwrap();
        assert_eq!(codex.status.as_deref(), Some("unauthenticated"));
        assert!(!launcher.refresh().await);
    }
}
