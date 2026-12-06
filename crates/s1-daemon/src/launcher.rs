use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use s1_protocol::model::{
    AgentInfo, AgentKind, AgentStatus, ModelInfo, ProviderCatalog, Timestamp, UsageLimits, now_ms,
};
use s1_protocol::settings::{AgentSettings, Settings};
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, LaunchCommand, Provider,
    ProviderStatus, SessionConfig, StartError, expand_home,
};

use s1_protocol::shell::split_words;

use crate::settings::SettingsStore;

pub type Start = BoxFuture<Result<DriverHandle, StartError>>;

type Statuses = Arc<Mutex<HashMap<String, (ProviderStatus, Timestamp)>>>;
type Limits = Arc<Mutex<HashMap<String, UsageLimits>>>;

const CATALOG_TTL: Duration = Duration::from_secs(5 * 60);
const CATALOG_RETRY: Duration = Duration::from_secs(10);

type CatalogCell = Arc<tokio::sync::OnceCell<Option<ProviderCatalog>>>;

struct CatalogSlot {
    created: Instant,
    cell: CatalogCell,
}

impl CatalogSlot {
    fn fresh(&self) -> bool {
        match self.cell.get() {
            None => true,
            Some(Some(_)) => self.created.elapsed() < CATALOG_TTL,
            Some(None) => self.created.elapsed() < CATALOG_RETRY,
        }
    }
}

type Catalogs = Arc<Mutex<HashMap<(String, PathBuf), CatalogSlot>>>;

pub struct Launcher {
    registry: AgentRegistry,
    env: Env,
    instances: HashMap<String, Arc<dyn Provider>>,
    providers: HashMap<AgentKind, Arc<dyn Provider>>,
    statuses: Statuses,
    limits: Limits,
    catalogs: Catalogs,
    settings: Arc<SettingsStore>,
}

fn home_var(kind: AgentKind) -> Option<&'static str> {
    match kind {
        AgentKind::Claude => Some("CLAUDE_CONFIG_DIR"),
        AgentKind::Codex => Some("CODEX_HOME"),
        AgentKind::Agy | AgentKind::Fake => None,
    }
}

fn merge_limits(limits: &Limits, agent_id: &str, fresh: UsageLimits) -> bool {
    let mut map = limits.lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.entry(agent_id.to_owned()).or_default();
    let before = entry.clone();
    entry.merge(fresh);
    let windows_changed = entry.windows != before.windows || entry.plan != before.plan;
    windows_changed || before.updated_at == 0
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
            instances: HashMap::new(),
            providers: HashMap::new(),
            statuses: Arc::default(),
            limits: Arc::default(),
            catalogs: Arc::default(),
            settings: Arc::new(SettingsStore::in_memory(Settings::default())),
        }
    }

    pub fn with_provider(mut self, kind: AgentKind, provider: Arc<dyn Provider>) -> Self {
        self.providers.insert(kind, provider);
        self
    }

    pub fn with_instance(mut self, spec: AgentSpec, provider: Arc<dyn Provider>) -> Self {
        self.instances.insert(spec.id.clone(), provider);
        self.registry.upsert(spec);
        self
    }

    fn provider(&self, spec: &AgentSpec) -> Option<&Arc<dyn Provider>> {
        self.instances
            .get(&spec.id)
            .or_else(|| self.providers.get(&spec.kind))
    }

    pub fn capabilities(&self, id: &str) -> Option<s1_protocol::model::Capabilities> {
        self.provider(self.registry.get(id)?)
            .map(|p| p.capabilities())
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

    pub fn effective(&self, spec: &AgentSpec, settings: &AgentSettings) -> LaunchCommand {
        let mut env = self.env.clone();
        for (key, value) in &spec.env {
            env.insert(key.clone(), value.clone());
        }
        if let (Some(var), Some(home)) = (home_var(spec.kind), settings.home()) {
            let home = expand_home(home, &env);
            env.insert(var.to_owned(), home);
        }
        for (key, value) in &settings.env {
            env.insert(key.clone(), value.clone());
        }
        let program = settings
            .binary()
            .map(|p| expand_home(p, &env))
            .unwrap_or_else(|| spec.command.clone());
        let args = settings.args().and_then(split_words).unwrap_or_default();
        LaunchCommand { program, args, env }
    }

    pub fn start(&self, agent_id: &str, mut config: SessionConfig) -> Option<Start> {
        let spec = self.registry.get(agent_id)?;
        let provider = self.provider(spec)?;
        let settings = self.settings.get().agent_or_default(agent_id);
        let effective = self.effective(spec, &settings);
        config.env = effective.env;
        config.program = effective.program;
        config.args = effective.args;
        if config.service_tier.is_none() {
            config.service_tier = settings.service_tier.clone();
        }
        config.auto_compact = settings.auto_compact;
        Some(provider.start(config))
    }

    pub fn text_generator(&self, agent_id: &str) -> Option<(Arc<dyn Provider>, LaunchCommand)> {
        let spec = self.registry.get(agent_id)?;
        let provider = self.provider(spec)?.clone();
        let settings = self.settings.get().agent_or_default(agent_id);
        Some((provider, self.effective(spec, &settings)))
    }

    pub async fn workspace_catalog(&self, agent_id: &str, cwd: &Path) -> Option<ProviderCatalog> {
        let spec = self.registry.get(agent_id)?;
        let provider = self.provider(spec)?.clone();
        let settings = self.settings.get().agent_or_default(agent_id);
        let command = self.effective(spec, &settings);
        let cell = {
            let mut catalogs = self.catalogs.lock().unwrap_or_else(|e| e.into_inner());
            let key = (agent_id.to_owned(), cwd.to_path_buf());
            match catalogs.get(&key) {
                Some(slot) if slot.fresh() => slot.cell.clone(),
                _ => {
                    let cell = CatalogCell::default();
                    catalogs.insert(
                        key,
                        CatalogSlot {
                            created: Instant::now(),
                            cell: cell.clone(),
                        },
                    );
                    cell
                }
            }
        };
        let cwd = cwd.to_path_buf();
        cell.get_or_init(|| provider.workspace_catalog(command, cwd))
            .await
            .clone()
    }

    pub fn forget_catalogs(&self) {
        self.catalogs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn forget(&self, agent_id: &str) {
        self.statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent_id);
    }

    pub fn record_limits(&self, agent_id: &str, fresh: UsageLimits) -> bool {
        merge_limits(&self.limits, agent_id, fresh)
    }

    pub fn agents(&self) -> Vec<AgentInfo> {
        let statuses = self
            .statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let settings = self.settings.get();
        let limits = self
            .limits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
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
                        AgentStatus::Disabled,
                    ),
                    None => (false, None, AgentStatus::Checking),
                    Some((s, _)) if !s.installed => (false, None, AgentStatus::NotInstalled),
                    Some((s, _)) if s.authenticated == Some(false) => {
                        (false, s.version.clone(), AgentStatus::Unauthenticated)
                    }
                    Some((s, _)) => (true, s.version.clone(), AgentStatus::Ready),
                };
                let provider = self.provider(spec);
                let provider_efforts = provider.map(|p| p.efforts()).unwrap_or_default();
                let catalog = entry.map(|(s, _)| s.models.as_slice()).unwrap_or_default();
                let efforts = union_efforts(provider_efforts, catalog);
                AgentInfo {
                    capabilities: provider.map(|p| p.capabilities()).unwrap_or_default(),
                    agent_id: spec.id.clone(),
                    name: spec.name.clone(),
                    available,
                    version,
                    models: merge_models(catalog, &agent, &efforts),
                    status,
                    enabled: agent.enabled,
                    kind: spec.kind,
                    command: Some(self.effective(spec, &agent).program),
                    efforts,
                    checked_at: entry.map(|(_, at)| *at),
                    limits: limits.get(&spec.id).cloned(),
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
                let provider = self.provider(spec)?;
                Some((
                    spec.id.clone(),
                    provider.probe(self.effective(spec, &agent)),
                ))
            })
            .collect();
        let statuses = self.statuses.clone();
        let limits = self.limits.clone();
        Box::pin(async move {
            let mut handles = Vec::new();
            for (id, probe) in probes {
                handles.push((id, tokio::spawn(probe)));
            }
            let mut changed = false;
            for (id, handle) in handles {
                let Ok(mut status) = handle.await else {
                    continue;
                };
                if let Some(fresh) = status.limits.take() {
                    changed |= merge_limits(&limits, &id, fresh);
                }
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
        let providers: Vec<Arc<dyn Provider>> = self
            .providers
            .values()
            .chain(self.instances.values())
            .cloned()
            .collect();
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

    #[test]
    fn fake_profiles_match_the_registered_drivers() {
        use s1_provider::fake::{FakeProvider, Profile};
        for profile in Profile::ALL {
            let declaration = FakeProvider::default().with_profile(profile).capabilities();
            match profile {
                Profile::Claude => {
                    assert_eq!(declaration, s1_claude::ClaudeProvider::new().capabilities())
                }
                Profile::Codex => {
                    assert_eq!(declaration, s1_codex::CodexProvider::new().capabilities())
                }
                _ => {}
            }
        }
    }

    impl Provider for StaticProvider {
        fn capabilities(&self) -> s1_protocol::model::Capabilities {
            s1_protocol::model::Capabilities::native()
        }

        fn start(&self, _config: SessionConfig) -> Start {
            Box::pin(async { Err(StartError::Failed("static".into())) })
        }

        fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
            self.1
                .lock()
                .unwrap()
                .push((command.program, command.args, command.env));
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
                models: vec![
                    ModelInfo::new("opus", "Opus"),
                    ModelInfo::new("haiku", "Haiku"),
                ],
                limits: None,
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
        assert!(before.iter().all(|a| a.status == AgentStatus::Checking));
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
        assert_eq!(codex.status, AgentStatus::Unauthenticated);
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
        assert_eq!(codex.status, AgentStatus::Disabled);
        assert!(!codex.enabled);
        assert!(!launcher.is_enabled("codex"));
        launcher.forget("claude");
        let claude = launcher
            .agents()
            .into_iter()
            .find(|a| a.agent_id == "claude")
            .unwrap();
        assert_eq!(claude.status, AgentStatus::Checking);
    }
}
