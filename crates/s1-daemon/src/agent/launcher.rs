use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use s1_protocol::model::{
    AgentInfo, AgentKind, AgentStatus, ProviderAuthStatus, ProviderCatalog, ProviderState,
    UsageLimits,
};
use s1_protocol::settings::{AgentSettings, Settings};
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverHandle, Env, LaunchCommand, Provider, SessionConfig,
    StartError, expand_home,
};

use s1_protocol::shell::split_words;

use crate::agent::maintenance::{Maintenance, Request, Target, Work, resolve_provider};
use crate::agent::path::{agent_home, install_directories, prepend_path};
use crate::settings::SettingsStore;
use crate::sync::LockExt;

#[cfg(all(test, unix))]
mod mise_tests;
mod models;
mod probe;

use models::{merge_models, union_efforts};
pub(crate) use probe::{Check, Checks};
use probe::{StatusCache, merge_limits, provider_health};

pub type Start = BoxFuture<Result<DriverHandle, StartError>>;

type Limits = Arc<Mutex<HashMap<String, UsageLimits>>>;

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

type Catalogs = Mutex<HashMap<(String, PathBuf), CatalogSlot>>;

pub struct Launcher {
    registry: AgentRegistry,
    env: Env,
    instances: HashMap<String, Arc<dyn Provider>>,
    providers: HashMap<AgentKind, Arc<dyn Provider>>,
    factories: HashMap<AgentKind, ProviderFactory>,
    managed: Mutex<HashMap<(String, AgentKind), Arc<dyn Provider>>>,
    statuses: Arc<Mutex<StatusCache>>,
    pub(crate) maintenance: Arc<Maintenance>,
    homes: Mutex<()>,
    limits: Limits,
    catalogs: Catalogs,
    settings: Arc<SettingsStore>,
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
            maintenance: Arc::default(),
            homes: Mutex::default(),
            limits: Arc::default(),
            catalogs: Mutex::default(),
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
        let mut managed = self.managed.locked();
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

    pub(crate) fn can_continue_after_restart(
        &self,
        thread: &s1_protocol::model::ThreadSummary,
    ) -> bool {
        if !self.settings.continue_after_restart(&thread.project_id)
            || !self.is_enabled(&thread.agent_id)
        {
            return false;
        }
        let Some(spec) = self.spec(&thread.agent_id) else {
            return false;
        };
        let health = provider_health(
            spec.kind,
            true,
            self.statuses.locked().results.get(&thread.agent_id),
        );
        if health.is_some_and(|h| {
            h.state == ProviderState::Error || h.auth.status == ProviderAuthStatus::Unauthenticated
        }) {
            return false;
        }
        self.provider(&spec).is_some_and(|provider| {
            let caps = provider.capabilities();
            caps.permission_modes.contains(&thread.permission_mode)
                && (thread.interaction_mode != s1_protocol::task::InteractionMode::Plan
                    || caps.plan)
        })
    }

    pub(crate) fn installed(&self, agent_id: &str) -> Option<bool> {
        let statuses = self.statuses.locked();
        Some(statuses.results.get(agent_id)?.status.installed)
    }

    pub(crate) fn signed_in(&self, agent_id: &str) -> Option<bool> {
        self.statuses
            .locked()
            .results
            .get(agent_id)?
            .status
            .authenticated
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
        if spec.kind == AgentKind::Claude {
            s1_claude::setup::follow_key_choice(&mut env);
        }
        for (key, value) in &settings.env {
            env.insert(key.clone(), value.clone());
        }
        for directory in install_directories(spec.kind) {
            if let Some(home) = s1_provider::shell_env::home_from_env(&env)
                && let Some(path) = s1_provider::shell_env::merge_path_entries(
                    env.get("PATH").map(String::as_str),
                    Some(&Path::new(home).join(directory).to_string_lossy()),
                )
            {
                env.insert("PATH".into(), path);
            }
        }
        if spec.kind == AgentKind::Agy {
            env.insert("AGY_CLI_DISABLE_AUTO_UPDATE".into(), "true".into());
        }
        if spec.kind == AgentKind::Grok {
            env.insert("GROK_DISABLE_AUTOUPDATER".into(), "1".into());
        }
        let program = settings
            .binary()
            .map(|p| expand_home(p, &env))
            .unwrap_or_else(|| spec.command.clone());
        let args = settings.args().and_then(split_words).unwrap_or_default();
        LaunchCommand { program, args, env }
    }

    pub(crate) fn configured_command(
        &self,
        spec: &AgentSpec,
        settings: &Settings,
    ) -> std::io::Result<LaunchCommand> {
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
                && let Some(path) = prepend_path(bin, path)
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
            let shared = agent_home(AgentKind::Codex, &command.env).unwrap_or_default();
            let _guard = self.homes.locked();
            crate::agent::codex_home::prepare(Path::new(&shared), &shadow)?;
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

    pub async fn login(&self, id: &str) -> Result<LaunchCommand, s1_protocol::RpcError> {
        use s1_protocol::{ErrorCode, RpcError};
        let settings = self.settings.get();
        let spec = self
            .spec_with_settings(id, &settings)
            .ok_or_else(|| RpcError::new(ErrorCode::AgentNotFound).with("agent_id", id))?;
        let args: &[&str] = match spec.kind {
            AgentKind::Claude => &["auth", "login"],
            AgentKind::Codex | AgentKind::Grok => &["login"],
            AgentKind::Agy => s1_acp::agy_setup::login_args(
                self.statuses
                    .locked()
                    .results
                    .get(id)
                    .and_then(|p| p.status.version.as_deref()),
            ),
            AgentKind::Pi => &[],
            AgentKind::Opencode => &["auth", "login"],
            AgentKind::Acp | AgentKind::Dsh | AgentKind::Fake => {
                return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "driver"));
            }
        };
        let mut command = self.configured_command(&spec, &settings).map_err(|_| {
            RpcError::new(ErrorCode::InvalidParams).with("field", "shadow_home_path")
        })?;
        command.args = args.iter().map(|arg| (*arg).to_owned()).collect();
        resolve_provider(command)
            .await
            .map_err(|_| RpcError::new(ErrorCode::AgentStartFailed).with("agent_id", id))
    }

    pub fn start(&self, agent_id: &str, mut config: SessionConfig) -> Option<Start> {
        let settings = self.settings.get();
        let spec = self.spec_with_settings(agent_id, &settings)?;
        let provider = self.provider(&spec)?;
        let command = self.configured_command(&spec, &settings);
        config.auto_compact = settings.agent_or_default(agent_id).auto_compact;
        config.version = self.probed_version(agent_id);
        Some(Box::pin(async move {
            let command = resolve_provider(command?).await?;
            config.env = command.env;
            config.program = command.program;
            config.args = command.args;
            provider.start(config).await
        }))
    }

    fn probed_version(&self, agent_id: &str) -> Option<String> {
        let statuses = self.statuses.locked();
        statuses.results.get(agent_id)?.status.version.clone()
    }

    pub fn text_generator(
        &self,
        agent_id: &str,
    ) -> Option<(AgentKind, Arc<dyn Provider>, LaunchCommand)> {
        let settings = self.settings.get();
        let spec = self.spec_with_settings(agent_id, &settings)?;
        Some((
            spec.kind,
            self.provider(&spec)?,
            self.configured_command(&spec, &settings).ok()?,
        ))
    }

    pub async fn workspace_catalog(&self, agent_id: &str, cwd: &Path) -> Option<ProviderCatalog> {
        let (_, provider, command) = self.text_generator(agent_id)?;
        let cell = {
            let mut catalogs = self.catalogs.locked();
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
        cell.get_or_init(|| async {
            let command = resolve_provider(command).await.ok()?;
            let _work = self.maintenance.work(agent_id, Some(&command)).await;
            provider.workspace_catalog(command, cwd).await
        })
        .await
        .clone()
    }

    pub fn forget_catalogs(&self) {
        self.catalogs.locked().clear();
    }

    pub(crate) async fn maintenance_target(&self, id: &str) -> Option<Target> {
        let settings = self.settings.get();
        let spec = self.spec_with_settings(id, &settings)?;
        let agent = settings.agent_or_default(id);
        if !agent.enabled {
            return None;
        }
        let command = self.configured_command(&spec, &settings).ok()?;
        Some(Target {
            kind: spec.kind,
            command: resolve_provider(command).await.ok()?,
            custom: agent.binary().is_some() || spec.command != spec.kind.as_str(),
        })
    }

    pub(crate) fn maintenance_siblings(&self, kind: AgentKind) -> Vec<String> {
        let settings = self.settings.get();
        self.specs(&settings)
            .into_iter()
            .filter(|spec| spec.kind == kind && settings.agent_or_default(&spec.id).enabled)
            .map(|spec| spec.id)
            .collect()
    }

    pub(crate) fn recycle_providers<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
        kind: AgentKind,
    ) {
        let mut managed = self.managed.locked();
        for id in ids {
            managed.remove(&(id.to_owned(), kind));
        }
    }

    pub(crate) fn maintenance_request(&self, id: &str, kind: AgentKind) -> Option<Request> {
        self.statuses
            .locked()
            .results
            .get(id)?
            .inspection
            .as_ref()?
            .request(kind)
    }

    pub(crate) async fn provider_work(&self, id: &str) -> Work {
        let target = self.maintenance_target(id).await;
        self.maintenance
            .work(id, target.as_ref().map(|target| &target.command))
            .await
    }

    pub fn forget(&self, agent_id: &str) {
        self.maintenance.forget(agent_id);
        let mut statuses = self.statuses.locked();
        if let Some(probe) = statuses.results.remove(agent_id)
            && !probe.status.models.is_empty()
        {
            statuses
                .retained
                .insert(agent_id.to_owned(), probe.status.models);
        }
        statuses.pending.remove(agent_id);
        self.limits.locked().remove(agent_id);
        self.catalogs.locked().retain(|(id, _), _| id != agent_id);
    }

    pub fn record_limits(&self, agent_id: &str, fresh: UsageLimits) -> bool {
        let statuses = self.statuses.locked();
        if statuses.results.get(agent_id).is_some_and(|probe| {
            probe.status.authenticated == Some(false) || probe.status.account.external_billing()
        }) {
            return false;
        }
        merge_limits(&self.limits, agent_id, fresh)
    }

    pub(crate) fn specs(&self, settings: &Settings) -> Vec<AgentSpec> {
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
            let cache = self.statuses.locked();
            (
                cache.results.clone(),
                cache.retained.clone(),
                cache.pending.clone(),
            )
        };
        let limits = self.limits.locked().clone();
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
                    .map(|probe| probe.status.models.as_slice())
                    .filter(|models| !models.is_empty())
                    .or_else(|| retained.get(&spec.id).map(Vec::as_slice))
                    .unwrap_or_default();
                let efforts = union_efforts(provider_efforts, catalog);
                let advisory = entry
                    .and_then(|probe| probe.inspection.as_ref())
                    .filter(|_| agent.enabled)
                    .map(|inspection| {
                        let mut advisory = inspection.advisory.clone();
                        if !settings.maintenance.agent_update_checks() {
                            advisory.latest_version = None;
                            advisory.checked_at = None;
                            advisory.status = s1_protocol::update::VersionStatus::Unknown;
                            if spec.kind == AgentKind::Agy {
                                advisory.can_update = false;
                            }
                        }
                        advisory
                    });
                AgentInfo {
                    text_model: provider
                        .as_ref()
                        .and_then(|p| p.text_model())
                        .map(str::to_owned),
                    capabilities: provider.map(|p| p.capabilities()).unwrap_or_default(),
                    agent_id: spec.id.clone(),
                    name: spec.name.clone(),
                    available: status == AgentStatus::Ready,
                    version: if spec.kind == AgentKind::Fake {
                        advisory
                            .as_ref()
                            .and_then(|advisory| advisory.current_version.clone())
                    } else {
                        entry.and_then(|probe| probe.status.version.clone())
                    },
                    version_advisory: advisory,
                    update: self.maintenance.state(&spec.id),
                    models: merge_models(catalog, &agent, spec.kind),
                    probe_pending: agent.enabled
                        && pending.get(&spec.id).is_some_and(|running| running.shown),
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
                    checked_at: entry.map(|probe| probe.checked_at),
                    health,
                    removable: self.registry.get(&spec.id).is_none(),
                    limits: limits.get(&spec.id).cloned(),
                }
            })
            .collect()
    }

    pub fn shutdown(&self) -> BoxFuture<()> {
        let managed = self.managed.locked();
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
    use super::probe::{Probe, ProbeLocation};
    use super::*;
    use s1_protocol::model::{ModelInfo, ProviderStatusMessage};
    use s1_protocol::settings::SettingsUpdateParams;
    use s1_provider::ProviderStatus;

    type Calls = Arc<Mutex<Vec<(String, Vec<String>, Env)>>>;

    struct StaticProvider(ProviderStatus, Calls);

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

    #[tokio::test]
    async fn provider_account_login_and_reconfiguration_clear_old_limits() {
        let launcher = Launcher::new(
            AgentRegistry::empty().with(AgentSpec::new("agy", "Gemini", AgentKind::Agy, "agy")),
            Env::new(),
        );
        assert_eq!(launcher.login("agy").await.unwrap().args, ["login"]);
        launcher.record_limits(
            "agy",
            UsageLimits::from_windows(Some("old".into()), vec![], 7),
        );
        launcher.forget("agy");
        assert!(launcher.agents()[0].limits.is_none());
    }

    #[test]
    fn health_separates_installation_authentication_and_runtime_errors() {
        let account = s1_provider::ProviderAccount {
            kind: Some("chatgpt".into()),
            label: Some("ChatGPT Pro 200 Subscription".into()),
            email: Some("sample@example.invalid".into()),
        };
        let mut result = Probe {
            status: ProviderStatus {
                account,
                installed: true,
                authenticated: Some(true),
                ..ProviderStatus::default()
            },
            checked_at: 1,
            shadow_home_invalid: false,
            location: ProbeLocation::default(),
            inspection: None,
        };
        let health = provider_health(AgentKind::Codex, true, Some(&result)).unwrap();
        assert_eq!(health.state, ProviderState::Ready);
        assert_eq!(health.auth.status, ProviderAuthStatus::Authenticated);
        assert_eq!(health.auth.email.as_deref(), Some("sample@example.invalid"));
        result.status.authenticated = Some(false);
        let health = provider_health(AgentKind::Codex, true, Some(&result)).unwrap();
        assert_eq!(health.state, ProviderState::Warning);
        assert_eq!(health.message, Some(ProviderStatusMessage::SignInRequired));
        result.status.authenticated = None;
        let health = provider_health(AgentKind::Agy, true, Some(&result)).unwrap();
        assert_eq!(health.message, Some(ProviderStatusMessage::SignInUnchecked));
        result.shadow_home_invalid = true;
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
            Some(&Probe {
                status,
                checked_at: 1,
                shadow_home_invalid: false,
                location: ProbeLocation::default(),
                inspection: None,
            }),
        )
        .unwrap();
        assert_eq!(health.state, ProviderState::Error);
        assert_eq!(
            health.message,
            Some(ProviderStatusMessage::VersionUnsupported)
        );
    }

    #[tokio::test]
    async fn limit_refresh_skips_unrelated_drivers_and_shares_recent_checks() {
        let calls = Calls::default();
        let launcher = Launcher::new(AgentRegistry::builtin(), env())
            .with_provider(AgentKind::Codex, status("1", true, &calls))
            .with_provider(AgentKind::Opencode, status("2", true, &calls))
            .with_provider(AgentKind::Pi, status("1", true, &calls));
        let limits = |fresh| launcher.check(None, Check::Limits { fresh });
        let first = limits(false);
        limits(true).all().await;
        first.all().await;
        limits(false).all().await;
        limits(true).all().await;
        let mut programs: Vec<_> = calls.locked().iter().map(|call| call.0.clone()).collect();
        programs.sort();
        assert_eq!(programs, ["codex", "codex", "opencode", "opencode"]);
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

    #[cfg(unix)]
    #[test]
    fn agents_are_found_where_their_own_installers_put_them() {
        let launcher = Launcher::new(AgentRegistry::builtin(), env());
        for (id, path) in [
            ("claude", "/nowhere:/Users/me/.local/bin"),
            ("codex", "/nowhere:/Users/me/.local/bin"),
            ("agy", "/nowhere:/Users/me/.local/bin"),
            ("grok", "/nowhere:/Users/me/.local/bin:/Users/me/.grok/bin"),
            ("opencode", "/nowhere:/Users/me/.opencode/bin"),
            ("pi", "/nowhere:/Users/me/.pi/agent/bin"),
            ("dsh", "/nowhere"),
        ] {
            let command = launcher.effective(&launcher.spec(id).unwrap(), &AgentSettings::new(id));
            assert_eq!(command.env["PATH"], path, "{id}");
        }
    }

    #[test]
    fn a_claude_key_declined_in_the_terminal_reaches_other_agents_and_explicit_settings_only() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join(".claude.json"), r#"{"oauthAccount":{}}"#).unwrap();
        let mut env = env();
        env.insert("HOME".into(), home.path().display().to_string());
        env.insert("ANTHROPIC_API_KEY".into(), "from-the-shell".into());
        let launcher = Launcher::new(AgentRegistry::builtin(), env);
        let key = |id: &str, settings: &AgentSettings| {
            launcher
                .effective(&launcher.spec(id).unwrap(), settings)
                .env
                .get("ANTHROPIC_API_KEY")
                .cloned()
        };
        assert_eq!(key("claude", &AgentSettings::new("claude")), None);
        assert_eq!(
            key("pi", &AgentSettings::new("pi")).as_deref(),
            Some("from-the-shell")
        );
        let mut chosen = AgentSettings::new("claude");
        chosen
            .env
            .insert("ANTHROPIC_API_KEY".into(), "from-settings".into());
        assert_eq!(key("claude", &chosen).as_deref(), Some("from-settings"));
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

        let (_, default, command) = launcher.text_generator("codex").unwrap();
        let (_, work, work_command) = launcher.text_generator("codex-work").unwrap();
        let (_, again, _) = launcher.text_generator("codex-work").unwrap();
        assert!(!Arc::ptr_eq(&default, &work));
        assert!(Arc::ptr_eq(&work, &again));
        assert_eq!(command.program, "codex");
        assert_eq!(work_command.program, "/opt/codex-work");
        assert_eq!(
            Path::new(&work_command.env["CODEX_HOME"]),
            PathBuf::from("/Users/me").join("work-codex")
        );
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
        assert_eq!(
            Path::new(program),
            PathBuf::from("/Users/me").join("bin/claude")
        );
        assert_eq!(
            args,
            &vec!["--fallback-model".to_owned(), "sonnet".to_owned()]
        );
        assert_eq!(
            Path::new(&probe_env["CLAUDE_CONFIG_DIR"]),
            PathBuf::from("/Users/me").join(".claude-work")
        );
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
        assert!(custom.efforts.is_empty());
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
