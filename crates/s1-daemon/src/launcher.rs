use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use s1_protocol::model::{
    AgentInfo, AgentKind, AgentStatus, ModelInfo, ProviderAuth, ProviderAuthStatus,
    ProviderCatalog, ProviderHealth, ProviderState, ProviderStatusMessage, Timestamp, UsageLimits,
    now_ms,
};
use s1_protocol::settings::{AgentSettings, Settings};
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, LaunchCommand, Provider,
    ProviderStatus, SessionConfig, StartError, expand_home,
};

use s1_protocol::shell::split_words;

use crate::settings::SettingsStore;

pub type Start = BoxFuture<Result<DriverHandle, StartError>>;

type Limits = Arc<Mutex<HashMap<String, UsageLimits>>>;
type ProbeResult = (ProviderStatus, Timestamp, bool, ProbeLocation);

#[derive(Clone, Default)]
struct ProbeLocation {
    executable: Option<String>,
    config_dir: Option<String>,
}

impl ProbeLocation {
    async fn read(kind: AgentKind, command: &LaunchCommand) -> Self {
        let program = Path::new(&command.program);
        let candidates = if command.program.contains(std::path::MAIN_SEPARATOR) {
            vec![program.to_owned()]
        } else {
            command
                .env
                .get("PATH")
                .into_iter()
                .flat_map(std::env::split_paths)
                .map(|path| path.join(program))
                .collect()
        };
        let mut executable = None;
        for candidate in candidates {
            if tokio::fs::metadata(&candidate)
                .await
                .is_ok_and(|file| is_executable(&file))
            {
                executable = std::path::absolute(candidate)
                    .ok()
                    .map(|path| path.to_string_lossy().into_owned());
                break;
            }
        }
        let config_dir = match kind {
            AgentKind::Claude => Some(("CLAUDE_CONFIG_DIR", "~/.claude")),
            AgentKind::Codex => Some(("CODEX_HOME", "~/.codex")),
            AgentKind::Dsh => Some(("DSH_HOME", "~/.dsh")),
            AgentKind::Pi => Some(("PI_CODING_AGENT_DIR", "~/.pi/agent")),
            AgentKind::Opencode => Some(("XDG_DATA_HOME", "~/.local/share")),
            _ => None,
        }
        .map(|(variable, fallback)| {
            expand_home(
                command.env.get(variable).map_or(fallback, String::as_str),
                &command.env,
            )
        });
        Self {
            executable,
            config_dir,
        }
    }
}

#[cfg(unix)]
fn is_executable(file: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.is_file() && file.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(file: &std::fs::Metadata) -> bool {
    file.is_file()
}

#[derive(Default)]
struct StatusCache {
    results: HashMap<String, ProbeResult>,
    retained: HashMap<String, Vec<ModelInfo>>,
    pending: HashMap<String, u64>,
    generation: u64,
}

type ProviderFactory = fn() -> Arc<dyn Provider>;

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
    factories: HashMap<AgentKind, ProviderFactory>,
    managed: Mutex<HashMap<(String, AgentKind), Arc<dyn Provider>>>,
    statuses: Arc<Mutex<StatusCache>>,
    homes: Mutex<()>,
    limits: Limits,
    catalogs: Catalogs,
    settings: Arc<SettingsStore>,
}

fn provider_health(
    kind: AgentKind,
    enabled: bool,
    result: Option<&ProbeResult>,
) -> Option<ProviderHealth> {
    use ProviderState::*;
    use ProviderStatusMessage::*;
    let installed = result.is_some_and(|(s, _, _, _)| s.installed);
    let auth = result
        .map(|(status, _, _, _)| ProviderAuth {
            status: match status.authenticated {
                Some(true) => ProviderAuthStatus::Authenticated,
                Some(false) => ProviderAuthStatus::Unauthenticated,
                None => ProviderAuthStatus::Unknown,
            },
            kind: status.account.kind.clone(),
            label: status.account.label.clone(),
            email: status.account.email.clone(),
        })
        .unwrap_or_default();
    let (state, message) = if !enabled {
        (Disabled, None)
    } else if result?.2 {
        (Error, Some(ShadowHomeInvalid))
    } else if !installed {
        (Error, Some(CliMissing))
    } else if result.is_some_and(|(s, _, _, _)| s.version_unsupported) {
        (Error, Some(VersionUnsupported))
    } else if auth.status == ProviderAuthStatus::Unauthenticated {
        (Warning, Some(SignInRequired))
    } else if kind == AgentKind::Agy && auth.status == ProviderAuthStatus::Unknown {
        (Warning, Some(SignInUnchecked))
    } else if auth.status == ProviderAuthStatus::Unknown
        && result.is_some_and(|(s, _, _, _)| s.models.is_empty())
    {
        (Warning, Some(CheckIncomplete))
    } else {
        (Ready, None)
    };
    Some(ProviderHealth {
        state,
        installed,
        executable: result.and_then(|(_, _, _, location)| location.executable.clone()),
        config_dir: result.and_then(|(_, _, _, location)| location.config_dir.clone()),
        auth,
        message,
    })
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
    kind: AgentKind,
) -> Vec<ModelInfo> {
    let mut list: Vec<ModelInfo> = catalog
        .iter()
        .map(|m| ModelInfo {
            hidden: settings.hidden_models.contains(&m.model_id),
            more: settings.more_models.contains(&m.model_id)
                && !settings.hidden_models.contains(&m.model_id),
            legacy: m.legacy || crate::model_age::legacy(kind, &m.model_id),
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
            more: settings.more_models.contains(id) && !settings.hidden_models.contains(id),
            ..ModelInfo::new(id, settings.custom_model_names.get(id).unwrap_or(id))
        });
    }
    list.sort_by_key(|model| {
        let group = if model.hidden {
            3
        } else if model.more {
            2
        } else if settings.favorite_models.contains(&model.model_id) {
            0
        } else {
            1
        };
        let index = settings
            .model_order
            .iter()
            .position(|id| id == &model.model_id)
            .unwrap_or(usize::MAX);
        (group, index)
    });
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
            factories: HashMap::new(),
            managed: Mutex::default(),
            statuses: Arc::default(),
            homes: Mutex::default(),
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

    pub fn with_factory(mut self, kind: AgentKind, factory: ProviderFactory) -> Self {
        self.factories.insert(kind, factory);
        self
    }

    fn provider(&self, spec: &AgentSpec) -> Option<Arc<dyn Provider>> {
        if let Some(provider) = self
            .instances
            .get(&spec.id)
            .or_else(|| self.providers.get(&spec.kind))
        {
            return Some(provider.clone());
        }
        let factory = self.factories.get(&spec.kind)?;
        let mut managed = self.managed.lock().unwrap_or_else(|e| e.into_inner());
        Some(
            managed
                .entry((spec.id.clone(), spec.kind))
                .or_insert_with(factory)
                .clone(),
        )
    }

    fn spec_with_settings(&self, id: &str, settings: &Settings) -> Option<AgentSpec> {
        if let Some(instance) = settings.provider_instances.get(id) {
            let name = instance
                .display_name
                .as_deref()
                .unwrap_or_else(|| instance.driver.display_name());
            return Some(AgentSpec::new(
                id,
                name,
                instance.driver,
                instance.driver.as_str(),
            ));
        }
        self.registry.get(id).cloned()
    }

    pub fn spec(&self, id: &str) -> Option<AgentSpec> {
        self.spec_with_settings(id, &self.settings.get())
    }

    pub fn capabilities(&self, id: &str) -> Option<s1_protocol::model::Capabilities> {
        self.provider(&self.spec(id)?).map(|p| p.capabilities())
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
        self.settings.get().agent_or_default(agent_id).enabled
    }

    pub fn effective(&self, spec: &AgentSpec, settings: &AgentSettings) -> LaunchCommand {
        let mut env = self.env.clone();
        for (key, value) in &spec.env {
            env.insert(key.clone(), value.clone());
        }
        if let (Some(var), Some(home)) = (spec.kind.home_variable(), settings.home()) {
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

    fn command(&self, spec: &AgentSpec, settings: &Settings) -> std::io::Result<LaunchCommand> {
        let agent = settings.agent_or_default(&spec.id);
        let mut command = self.effective(spec, &agent);
        if let Some(registry) = settings
            .provider_instances
            .get(&spec.id)
            .and_then(|instance| instance.acp_registry.as_ref())
        {
            let launch = registry
                .launch
                .as_ref()
                .ok_or(std::io::ErrorKind::NotFound)?;
            if agent.binary().is_none() {
                command.program.clone_from(&launch.executable);
            }
            if agent.args().is_none() {
                command.args.clone_from(&launch.args);
            }
            command.env.extend(launch.env.clone());
            command.env.extend(agent.env);
            if let Some(bin) = Path::new(&launch.executable).parent()
                && let Some(path) = command.env.get("PATH")
                && let Ok(path) = std::env::join_paths(
                    std::iter::once(bin.to_owned()).chain(std::env::split_paths(path)),
                )
            {
                command
                    .env
                    .insert("PATH".into(), path.to_string_lossy().into_owned());
            }
        }
        if let Some(shadow) = settings
            .provider_instances
            .get(&spec.id)
            .and_then(|instance| instance.config.shadow_home_path.as_deref())
        {
            let shadow = std::path::absolute(expand_home(shadow, &command.env))?;
            let shared = command
                .env
                .get("CODEX_HOME")
                .map(|path| expand_home(path, &command.env))
                .unwrap_or_else(|| expand_home("~/.codex", &command.env));
            let _guard = self.homes.lock().unwrap_or_else(|e| e.into_inner());
            crate::codex_home::prepare(Path::new(&shared), &shadow)?;
            let marketplace = shadow.join(".tmp/bundled-marketplaces/openai-bundled");
            let source = serde_json::Value::String(marketplace.to_string_lossy().into_owned());
            command.args.splice(
                0..0,
                [
                    "-c".into(),
                    format!("marketplaces.openai-bundled.source={source}"),
                ],
            );
            command
                .env
                .insert("CODEX_HOME".into(), shadow.to_string_lossy().into_owned());
        }
        Ok(command)
    }

    pub fn login(&self, id: &str) -> Result<LaunchCommand, s1_protocol::RpcError> {
        use s1_protocol::{ErrorCode, RpcError};
        let settings = self.settings.get();
        let spec = self
            .spec_with_settings(id, &settings)
            .ok_or_else(|| RpcError::new(ErrorCode::AgentNotFound).with("agent_id", id))?;
        let args: &[&str] = match spec.kind {
            AgentKind::Claude => &["auth", "login"],
            AgentKind::Codex => &["login"],
            AgentKind::Agy => &[],
            AgentKind::Pi => &[],
            AgentKind::Opencode => &["auth", "login"],
            AgentKind::Acp | AgentKind::Dsh | AgentKind::Fake => {
                return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "driver"));
            }
        };
        let mut command = self.command(&spec, &settings).map_err(|_| {
            RpcError::new(ErrorCode::InvalidParams).with("field", "shadow_home_path")
        })?;
        command.args = args.iter().map(|arg| (*arg).to_owned()).collect();
        Ok(command)
    }

    pub fn start(&self, agent_id: &str, mut config: SessionConfig) -> Option<Start> {
        let settings = self.settings.get();
        let spec = self.spec_with_settings(agent_id, &settings)?;
        let provider = self.provider(&spec)?;
        let effective = match self.command(&spec, &settings) {
            Ok(command) => command,
            Err(error) => {
                return Some(Box::pin(async move {
                    Err(StartError::Failed(error.to_string()))
                }));
            }
        };
        config.env = effective.env;
        config.program = effective.program;
        config.args = effective.args;
        if config.service_tier.is_none() {
            config.service_tier = settings.agent_or_default(agent_id).service_tier;
        }
        config.auto_compact = settings.agent_or_default(agent_id).auto_compact;
        Some(provider.start(config))
    }

    pub fn text_generator(&self, agent_id: &str) -> Option<(Arc<dyn Provider>, LaunchCommand)> {
        let settings = self.settings.get();
        let spec = self.spec_with_settings(agent_id, &settings)?;
        Some((self.provider(&spec)?, self.command(&spec, &settings).ok()?))
    }

    pub async fn workspace_catalog(&self, agent_id: &str, cwd: &Path) -> Option<ProviderCatalog> {
        let (provider, command) = self.text_generator(agent_id)?;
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
        let mut statuses = self.statuses.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((status, _, _, _)) = statuses.results.remove(agent_id)
            && !status.models.is_empty()
        {
            statuses.retained.insert(agent_id.to_owned(), status.models);
        }
        statuses.pending.remove(agent_id);
        self.catalogs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(id, _), _| id != agent_id);
    }

    pub fn record_limits(&self, agent_id: &str, fresh: UsageLimits) -> bool {
        merge_limits(&self.limits, agent_id, fresh)
    }

    fn specs(&self, settings: &Settings) -> Vec<AgentSpec> {
        self.registry
            .specs()
            .iter()
            .map(|spec| spec.id.as_str())
            .chain(
                settings
                    .provider_instances
                    .keys()
                    .filter(|id| self.registry.get(id).is_none())
                    .map(String::as_str),
            )
            .filter_map(|id| self.spec_with_settings(id, settings))
            .collect()
    }

    pub fn agents(&self) -> Vec<AgentInfo> {
        let settings = self.settings.get();
        let (statuses, retained, pending) = {
            let cache = self.statuses.lock().unwrap_or_else(|e| e.into_inner());
            (
                cache.results.clone(),
                cache.retained.clone(),
                cache.pending.clone(),
            )
        };
        let limits = self
            .limits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.specs(&settings)
            .into_iter()
            .map(|spec| {
                let agent = settings.agent_or_default(&spec.id);
                let entry = statuses.get(&spec.id);
                let health = provider_health(spec.kind, agent.enabled, entry);
                let status = match health.as_ref() {
                    None => AgentStatus::Checking,
                    Some(h) if h.state == ProviderState::Disabled => AgentStatus::Disabled,
                    Some(h) if h.state == ProviderState::Error => AgentStatus::NotInstalled,
                    Some(h) if h.auth.status == ProviderAuthStatus::Unauthenticated => {
                        AgentStatus::Unauthenticated
                    }
                    Some(_) => AgentStatus::Ready,
                };
                let provider = self.provider(&spec);
                let provider_efforts = provider.as_ref().map(|p| p.efforts()).unwrap_or_default();
                let catalog = entry
                    .map(|(s, _, _, _)| s.models.as_slice())
                    .filter(|models| !models.is_empty())
                    .or_else(|| retained.get(&spec.id).map(Vec::as_slice))
                    .unwrap_or_default();
                let efforts = union_efforts(provider_efforts, catalog);
                AgentInfo {
                    capabilities: provider.map(|p| p.capabilities()).unwrap_or_default(),
                    agent_id: spec.id.clone(),
                    name: spec.name.clone(),
                    available: status == AgentStatus::Ready,
                    version: entry.and_then(|(s, _, _, _)| s.version.clone()),
                    models: merge_models(catalog, &agent, &efforts, spec.kind),
                    probe_pending: agent.enabled && pending.contains_key(&spec.id),
                    status,
                    enabled: agent.enabled,
                    kind: spec.kind,
                    command: Some(
                        settings
                            .provider_instances
                            .get(&spec.id)
                            .and_then(|instance| instance.acp_registry.as_ref()?.launch.as_ref())
                            .filter(|_| agent.binary().is_none())
                            .map(|launch| launch.executable.clone())
                            .unwrap_or_else(|| self.effective(&spec, &agent).program),
                    ),
                    efforts,
                    checked_at: entry.map(|(_, at, _, _)| *at),
                    health,
                    removable: self.registry.get(&spec.id).is_none(),
                    limits: limits.get(&spec.id).cloned(),
                }
            })
            .collect()
    }

    pub fn refresh(&self) -> BoxFuture<bool> {
        self.refresh_only(None)
    }

    pub fn refresh_only(&self, only: Option<Vec<String>>) -> BoxFuture<bool> {
        let mut cache = self.statuses.lock().unwrap_or_else(|e| e.into_inner());
        let settings = self.settings.get();
        cache.generation += 1;
        let generation = cache.generation;
        let probes: Vec<_> = self
            .specs(&settings)
            .into_iter()
            .filter(|spec| only.as_ref().is_none_or(|ids| ids.contains(&spec.id)))
            .filter(|spec| settings.agent_or_default(&spec.id).enabled)
            .filter_map(|spec| {
                let provider = self.provider(&spec)?;
                let command = self.command(&spec, &settings);
                let shadow_home = settings
                    .provider_instances
                    .get(&spec.id)
                    .is_some_and(|instance| instance.config.shadow_home_path.is_some());
                cache.pending.insert(spec.id.clone(), generation);
                let kind = spec.kind;
                Some((spec.id, async move {
                    match command {
                        Ok(command) => {
                            let location = ProbeLocation::read(kind, &command).await;
                            (provider.probe(command).await, false, location)
                        }
                        Err(error) => {
                            tracing::warn!(%error, "cannot prepare provider command");
                            (
                                ProviderStatus::default(),
                                shadow_home,
                                ProbeLocation::default(),
                            )
                        }
                    }
                }))
            })
            .collect();
        drop(cache);
        let statuses = self.statuses.clone();
        let limits = self.limits.clone();
        Box::pin(async move {
            let handles: Vec<_> = probes
                .into_iter()
                .map(|(id, probe)| (id, tokio::spawn(probe)))
                .collect();
            let mut changed = false;
            for (id, handle) in handles {
                let result = handle.await;
                let mut cache = statuses.lock().unwrap_or_else(|e| e.into_inner());
                if cache.pending.get(&id) != Some(&generation) {
                    continue;
                }
                cache.pending.remove(&id);
                let Ok((mut status, shadow_error, location)) = result else {
                    continue;
                };
                if let Some(fresh) = status.limits.take() {
                    changed |= merge_limits(&limits, &id, fresh);
                }
                if cache
                    .results
                    .get(&id)
                    .is_none_or(|(old, _, error, _)| old != &status || *error != shadow_error)
                {
                    changed = true;
                }
                cache
                    .results
                    .insert(id, (status, now_ms(), shadow_error, location));
            }
            changed
        })
    }

    pub fn shutdown(&self) -> BoxFuture<()> {
        let managed = self.managed.lock().unwrap_or_else(|e| e.into_inner());
        let providers: Vec<Arc<dyn Provider>> = self
            .providers
            .values()
            .chain(self.instances.values())
            .chain(managed.values())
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
                Profile::Acp => {
                    assert_eq!(declaration, s1_acp::AcpProvider::generic().capabilities())
                }
                Profile::Agy => {
                    assert_eq!(declaration, s1_acp::AcpProvider::agy().capabilities())
                }
                Profile::Dsh => {
                    assert_eq!(declaration, s1_acp::AcpProvider::dsh().capabilities())
                }
                Profile::Pi => {
                    assert_eq!(declaration, s1_pi::PiProvider::new().capabilities())
                }
                Profile::Opencode => {
                    assert_eq!(
                        declaration,
                        s1_opencode::OpencodeProvider::new().capabilities()
                    )
                }
                Profile::Full => {}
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
                version_unsupported: false,
                account: Default::default(),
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

    #[test]
    fn health_separates_installation_authentication_and_runtime_errors() {
        let account = s1_provider::ProviderAccount {
            kind: Some("chatgpt".into()),
            label: Some("ChatGPT Pro 200 Subscription".into()),
            email: Some("sample@example.invalid".into()),
        };
        let mut result = (
            ProviderStatus {
                account,
                installed: true,
                authenticated: Some(true),
                ..ProviderStatus::default()
            },
            1,
            false,
            ProbeLocation::default(),
        );
        let health = provider_health(AgentKind::Codex, true, Some(&result)).unwrap();
        assert_eq!(health.state, ProviderState::Ready);
        assert_eq!(health.auth.status, ProviderAuthStatus::Authenticated);
        assert_eq!(health.auth.email.as_deref(), Some("sample@example.invalid"));
        result.0.authenticated = Some(false);
        let health = provider_health(AgentKind::Codex, true, Some(&result)).unwrap();
        assert_eq!(health.state, ProviderState::Warning);
        assert_eq!(health.message, Some(ProviderStatusMessage::SignInRequired));
        result.0.authenticated = None;
        let health = provider_health(AgentKind::Agy, true, Some(&result)).unwrap();
        assert_eq!(health.message, Some(ProviderStatusMessage::SignInUnchecked));
        result.2 = true;
        let health = provider_health(AgentKind::Codex, true, Some(&result)).unwrap();
        assert_eq!(health.state, ProviderState::Error);
        assert_eq!(
            health.message,
            Some(ProviderStatusMessage::ShadowHomeInvalid)
        );
        assert_eq!(
            provider_health(AgentKind::Codex, false, None)
                .unwrap()
                .state,
            ProviderState::Disabled
        );
    }

    #[test]
    fn unsupported_versions_are_errors_that_ask_for_an_upgrade() {
        let status = ProviderStatus {
            installed: true,
            version: Some("1.19.6".into()),
            version_unsupported: true,
            ..ProviderStatus::default()
        };
        let health = provider_health(
            AgentKind::Opencode,
            true,
            Some(&(status, 1, false, ProbeLocation::default())),
        )
        .unwrap();
        assert_eq!(health.state, ProviderState::Error);
        assert_eq!(
            health.message,
            Some(ProviderStatusMessage::VersionUnsupported)
        );
    }

    #[tokio::test]
    async fn forgetting_a_status_keeps_its_last_models_for_the_picker() {
        let launcher = Launcher::new(AgentRegistry::builtin(), env())
            .with_provider(AgentKind::Codex, status("1", true, &Calls::default()));
        assert!(launcher.refresh_only(Some(vec!["codex".into()])).await);
        launcher.forget("codex");
        let codex = launcher
            .agents()
            .into_iter()
            .find(|a| a.agent_id == "codex")
            .unwrap();
        assert_eq!(codex.status, AgentStatus::Checking);
        assert_eq!(
            codex
                .models
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>(),
            ["Opus", "Haiku"]
        );
    }

    #[tokio::test]
    async fn forgotten_probe_cannot_publish_after_config_changes() {
        let launcher = Launcher::new(AgentRegistry::builtin(), env())
            .with_provider(AgentKind::Codex, status("1", true, &Calls::default()));
        let pending = launcher.refresh_only(Some(vec!["codex".into()]));
        launcher.forget("codex");
        assert!(!pending.await);
        assert_eq!(
            launcher
                .agents()
                .iter()
                .find(|a| a.agent_id == "codex")
                .unwrap()
                .status,
            AgentStatus::Checking
        );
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
        let pending = launcher.refresh();
        let rechecking = launcher
            .agents()
            .into_iter()
            .find(|a| a.agent_id == "claude")
            .unwrap();
        assert!(rechecking.probe_pending);
        assert!(rechecking.available);
        assert!(!pending.await);
        let settled = launcher
            .agents()
            .into_iter()
            .find(|a| a.agent_id == "claude")
            .unwrap();
        assert!(!settled.probe_pending);
    }

    #[test]
    fn codex_instances_keep_distinct_client_process_owners() {
        use s1_protocol::settings::ProviderInstance;

        let mut settings = Settings::default();
        let mut work = ProviderInstance::new(AgentKind::Codex);
        work.config.home_path = Some("~/work-codex".into());
        work.config.binary_path = Some("/opt/codex-work".into());
        settings
            .provider_instances
            .insert("codex-work".into(), work);
        let launcher = Launcher::new(AgentRegistry::builtin(), env())
            .with_settings(Arc::new(SettingsStore::in_memory(settings)))
            .with_factory(
                AgentKind::Codex,
                || Arc::new(s1_codex::CodexProvider::new()),
            );

        let (default, command) = launcher.text_generator("codex").unwrap();
        let (work, work_command) = launcher.text_generator("codex-work").unwrap();
        let (again, _) = launcher.text_generator("codex-work").unwrap();
        assert!(!Arc::ptr_eq(&default, &work));
        assert!(Arc::ptr_eq(&work, &again));
        assert_eq!(command.program, "codex");
        assert_eq!(work_command.program, "/opt/codex-work");
        assert_eq!(work_command.env["CODEX_HOME"], "/Users/me/work-codex");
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
        let custom = claude.models.iter().find(|model| model.custom).unwrap();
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
