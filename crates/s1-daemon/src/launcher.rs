use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use s1_protocol::model::{AgentInfo, ModelInfo, Timestamp, now_ms};
use s1_protocol::settings::{AgentSettings, Settings};
use s1_provider::{
    AgentKind, AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, Provider, ProviderStatus,
    SessionConfig, StartError,
};

use crate::settings::{SettingsStore, split_args};

pub type Start = BoxFuture<Result<DriverHandle, StartError>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Effective {
    pub program: String,
    pub args: Vec<String>,
    pub env: Env,
}

type Statuses = Arc<Mutex<HashMap<String, (ProviderStatus, Timestamp)>>>;

pub struct Launcher {
    registry: AgentRegistry,
    env: Env,
    providers: HashMap<AgentKind, Arc<dyn Provider>>,
    statuses: Statuses,
    settings: Arc<SettingsStore>,
}

fn home_var(kind: AgentKind) -> Option<&'static str> {
    match kind {
        AgentKind::Claude => Some("CLAUDE_CONFIG_DIR"),
        AgentKind::Codex => Some("CODEX_HOME"),
        AgentKind::Fake => None,
    }
}

fn expand(path: &str, env: &Env) -> String {
    match env.get("HOME").filter(|h| !h.is_empty()) {
        Some(home) if path == "~" => home.clone(),
        Some(home) if path.starts_with("~/") => {
            format!("{}/{}", home.trim_end_matches('/'), &path[2..])
        }
        _ => path.to_owned(),
    }
}

fn kind_name(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "claude",
        AgentKind::Codex => "codex",
        AgentKind::Fake => "fake",
    }
}

fn merge_models(
    catalog: &[ModelInfo],
    settings: &AgentSettings,
    efforts: &[String],
) -> Vec<ModelInfo> {
    let mut list: Vec<ModelInfo> = catalog
        .iter()
        .map(|m| ModelInfo {
            hidden: settings.hidden_models.contains(&m.model_id),
            custom: false,
            ..m.clone()
        })
        .collect();
    for id in &settings.custom_models {
        if list.iter().any(|m| &m.model_id == id) {
            continue;
        }
        list.push(ModelInfo {
            efforts: efforts.to_vec(),
            custom: true,
            hidden: settings.hidden_models.contains(id),
            ..ModelInfo::new(id, id)
        });
    }
    list
}

fn union_efforts(provider: Vec<String>, catalog: &[ModelInfo]) -> Vec<String> {
    if !provider.is_empty() {
        return provider;
    }
    let mut all: Vec<String> = Vec::new();
    for model in catalog {
        for effort in &model.efforts {
            if !all.contains(effort) {
                all.push(effort.clone());
            }
        }
    }
    all
}

impl Launcher {
    pub fn new(registry: AgentRegistry, env: Env) -> Self {
        Self {
            registry,
            env,
            providers: HashMap::new(),
            statuses: Arc::default(),
            settings: Arc::new(SettingsStore::in_memory(Settings::default())),
        }
    }

    pub fn with_provider(mut self, kind: AgentKind, provider: Arc<dyn Provider>) -> Self {
        self.providers.insert(kind, provider);
        self
    }

    pub fn with_settings(mut self, settings: Arc<SettingsStore>) -> Self {
        self.settings = settings;
        self
    }

    pub fn registry(&self) -> &AgentRegistry {
        &self.registry
    }

    pub fn env(&self) -> &Env {
        &self.env
    }

    pub fn settings(&self) -> &Arc<SettingsStore> {
        &self.settings
    }

    pub fn is_enabled(&self, agent_id: &str) -> bool {
        self.settings
            .get()
            .agent(agent_id)
            .is_none_or(|a| a.enabled)
    }

    pub fn effective(&self, spec: &AgentSpec, settings: &AgentSettings) -> Effective {
        let mut env = self.env.clone();
        for (key, value) in &spec.env {
            env.insert(key.clone(), value.clone());
        }
        if let (Some(var), Some(home)) = (home_var(spec.kind), settings.home()) {
            let home = expand(home, &env);
            env.insert(var.to_owned(), home);
        }
        for (key, value) in &settings.env {
            env.insert(key.clone(), value.clone());
        }
        let program = settings
            .binary()
            .map(|p| expand(p, &env))
            .unwrap_or_else(|| spec.command.clone());
        let args = settings.args().and_then(split_args).unwrap_or_default();
        Effective { program, args, env }
    }

    pub fn start(&self, agent_id: &str, mut config: SessionConfig) -> Option<Start> {
        let spec = self.registry.get(agent_id)?;
        let provider = self.providers.get(&spec.kind)?;
        let settings = self.settings.get().agent_or_default(agent_id);
        let effective = self.effective(spec, &settings);
        config.env = effective.env;
        config.program = effective.program;
        config.args = effective.args;
        if config.service_tier.is_none() {
            config.service_tier = settings.service_tier.clone();
        }
        Some(provider.start(config))
    }

    pub fn text_generator(&self, agent_id: &str) -> Option<(Arc<dyn Provider>, Effective)> {
        let spec = self.registry.get(agent_id)?;
        let provider = self.providers.get(&spec.kind)?.clone();
        let settings = self.settings.get().agent_or_default(agent_id);
        Some((provider, self.effective(spec, &settings)))
    }

    pub fn forget(&self, agent_id: &str) {
        self.statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent_id);
    }

    pub fn agents(&self) -> Vec<AgentInfo> {
        let statuses = self
            .statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let settings = self.settings.get();
        self.registry
            .specs()
            .iter()
            .map(|spec| {
                let agent = settings.agent_or_default(&spec.id);
                let entry = statuses.get(&spec.id);
                let (available, version, status) = match entry {
                    _ if !agent.enabled => (
                        false,
                        entry.and_then(|(s, _)| s.version.clone()),
                        "disabled",
                    ),
                    None => (false, None, "checking"),
                    Some((s, _)) if !s.installed => (false, None, "not_installed"),
                    Some((s, _)) if s.authenticated == Some(false) => {
                        (false, s.version.clone(), "unauthenticated")
                    }
                    Some((s, _)) => (true, s.version.clone(), "ready"),
                };
                let provider_efforts = self
                    .providers
                    .get(&spec.kind)
                    .map(|p| p.efforts())
                    .unwrap_or_default();
                let catalog = entry.map(|(s, _)| s.models.as_slice()).unwrap_or_default();
                let efforts = union_efforts(provider_efforts, catalog);
                AgentInfo {
                    agent_id: spec.id.clone(),
                    name: spec.name.clone(),
                    available,
                    version,
                    models: merge_models(catalog, &agent, &efforts),
                    status: Some(status.to_owned()),
                    enabled: agent.enabled,
                    kind: Some(kind_name(spec.kind).to_owned()),
                    command: Some(self.effective(spec, &agent).program),
                    efforts,
                    checked_at: entry.map(|(_, at)| *at),
                }
            })
            .collect()
    }

    pub fn refresh(&self) -> BoxFuture<bool> {
        self.refresh_only(None)
    }

    pub fn refresh_only(&self, only: Option<Vec<String>>) -> BoxFuture<bool> {
        let settings = self.settings.get();
        let probes: Vec<(String, BoxFuture<ProviderStatus>)> = self
            .registry
            .specs()
            .iter()
            .filter(|spec| only.as_ref().is_none_or(|ids| ids.contains(&spec.id)))
            .filter_map(|spec| {
                let agent = settings.agent_or_default(&spec.id);
                if !agent.enabled {
                    return None;
                }
                let provider = self.providers.get(&spec.kind)?;
                let effective = self.effective(spec, &agent);
                Some((
                    spec.id.clone(),
                    provider.probe_args(effective.env, effective.program, effective.args),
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
                    models = status.models.len(),
                    "agent status"
                );
                let mut map = statuses.lock().unwrap_or_else(|e| e.into_inner());
                let at = now_ms();
                if map.get(&id).map(|(s, _)| s) != Some(&status) {
                    changed = true;
                }
                map.insert(id, (status, at));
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
    use s1_protocol::settings::SettingsUpdateParams;

    type Calls = Arc<Mutex<Vec<(String, Vec<String>, Env)>>>;

    struct StaticProvider(ProviderStatus, Calls);

    impl Provider for StaticProvider {
        fn start(&self, _config: SessionConfig) -> Start {
            Box::pin(async { Err(StartError::Failed("static".into())) })
        }

        fn probe(&self, env: Env, program: String) -> BoxFuture<ProviderStatus> {
            self.probe_args(env, program, Vec::new())
        }

        fn probe_args(
            &self,
            env: Env,
            program: String,
            args: Vec<String>,
        ) -> BoxFuture<ProviderStatus> {
            self.1.lock().unwrap().push((program, args, env));
            let status = self.0.clone();
            Box::pin(async move { status })
        }

        fn efforts(&self) -> Vec<String> {
            vec!["low".into(), "max".into()]
        }
    }

    fn status(version: &str, authenticated: bool, calls: &Calls) -> Arc<dyn Provider> {
        Arc::new(StaticProvider(
            ProviderStatus {
                installed: true,
                version: Some(version.into()),
                authenticated: Some(authenticated),
                message: None,
                models: vec![
                    ModelInfo::new("opus", "Opus"),
                    ModelInfo::new("haiku", "Haiku"),
                ],
            },
            calls.clone(),
        ))
    }

    fn env() -> Env {
        [
            ("PATH".to_owned(), "/nowhere".to_owned()),
            ("HOME".to_owned(), "/Users/me".to_owned()),
        ]
        .into_iter()
        .collect()
    }

    #[tokio::test]
    async fn agents_report_checking_then_probe_results() {
        let calls = Calls::default();
        let launcher = Launcher::new(AgentRegistry::builtin(), env())
            .with_provider(AgentKind::Claude, status("2.1.332", true, &calls))
            .with_provider(AgentKind::Codex, status("0.172.0", false, &calls));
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
        assert_eq!(claude.models.len(), 2);
        assert_eq!(claude.efforts, vec!["low", "max"]);
        assert_eq!(claude.command.as_deref(), Some("claude"));
        assert!(claude.checked_at.is_some());
        let codex = after.iter().find(|a| a.agent_id == "codex").unwrap();
        assert_eq!(codex.status.as_deref(), Some("unauthenticated"));
        assert!(!launcher.refresh().await);
    }

    #[tokio::test]
    async fn settings_shape_probe_and_catalog() {
        let calls = Calls::default();
        let store = Arc::new(SettingsStore::in_memory(Settings::default()));
        let launcher = Launcher::new(AgentRegistry::builtin(), env())
            .with_provider(AgentKind::Claude, status("2.1.332", true, &calls))
            .with_provider(AgentKind::Codex, status("0.172.0", true, &calls))
            .with_settings(store.clone());
        let mut claude = AgentSettings::new("claude");
        claude.binary_path = Some("~/bin/claude".into());
        claude.home_dir = Some("~/.claude-work".into());
        claude.launch_args = Some("--fallback-model 'sonnet'".into());
        claude.env.insert("FOO".into(), "bar".into());
        claude.custom_models = vec!["claude-opus-5-5".into()];
        claude.hidden_models = vec!["haiku".into()];
        let mut codex = AgentSettings::new("codex");
        codex.enabled = false;
        store
            .update(
                SettingsUpdateParams {
                    agents: vec![claude, codex],
                    ..SettingsUpdateParams::default()
                },
                |_| true,
            )
            .unwrap();
        launcher.refresh().await;
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        let (program, args, probe_env) = &recorded[0];
        assert_eq!(program, "/Users/me/bin/claude");
        assert_eq!(
            args,
            &vec!["--fallback-model".to_owned(), "sonnet".to_owned()]
        );
        assert_eq!(probe_env["CLAUDE_CONFIG_DIR"], "/Users/me/.claude-work");
        assert_eq!(probe_env["FOO"], "bar");
        let agents = launcher.agents();
        let claude = agents.iter().find(|a| a.agent_id == "claude").unwrap();
        let haiku = claude
            .models
            .iter()
            .find(|m| m.model_id == "haiku")
            .unwrap();
        assert!(haiku.hidden);
        let custom = claude.models.last().unwrap();
        assert!(custom.custom);
        assert_eq!(custom.model_id, "claude-opus-5-5");
        assert_eq!(custom.efforts, vec!["low", "max"]);
        let codex = agents.iter().find(|a| a.agent_id == "codex").unwrap();
        assert_eq!(codex.status.as_deref(), Some("disabled"));
        assert!(!codex.enabled);
        assert!(!launcher.is_enabled("codex"));
        launcher.forget("claude");
        let claude = launcher
            .agents()
            .into_iter()
            .find(|a| a.agent_id == "claude")
            .unwrap();
        assert_eq!(claude.status.as_deref(), Some("checking"));
    }
}
