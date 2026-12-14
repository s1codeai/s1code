use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use s1_protocol::ids::ProjectId;
use s1_protocol::model::AgentKind;
use s1_protocol::model_selection::{ModelOptions, ModelSelection};
use s1_protocol::settings::{
    AgentModelPatch, AgentSettings, ChatDefaultsUpdate, GitSettings, ProjectChatDefaults,
    ProjectSettingsOverride, ProviderInstance, ProviderInstanceMutation, RepositoryDefaultsUpdate,
    Settings, SettingsUpdateParams, SourceControlWritingStylePatch, UsagePrice,
    valid_provider_instance_id,
};
use s1_protocol::shell::split_words;
use s1_protocol::worktree::WorktreeCleanupRules;
use s1_protocol::{ErrorCode, RpcError};
use s1_provider::AgentRegistry;

use crate::sync::RwLockExt;

const MAX_LAUNCH_ARGS: usize = 64;
const MAX_ENV: usize = 128;
const MAX_MODELS: usize = 256;
const MAX_HEALTH_MINUTES: u32 = 24 * 60;

pub struct SettingsStore {
    path: Option<PathBuf>,
    read_only: bool,
    load_failed: bool,
    current: RwLock<Settings>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub settings: Settings,
    pub relaunch: Vec<String>,
    pub maintenance: bool,
    pub cleanup: bool,
}

impl SettingsStore {
    pub fn in_memory(settings: Settings) -> Self {
        Self {
            path: None,
            read_only: false,
            load_failed: false,
            current: RwLock::new(settings),
        }
    }

    pub fn load(path: &Path) -> Self {
        let mut load_failed = false;
        let (mut settings, read_only) = match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(settings) => (settings, false),
                Err(err) => {
                    tracing::warn!(path = %path.display(), "settings file is invalid, using defaults: {err}");
                    load_failed = true;
                    let backup = path.with_extension("json.invalid");
                    let kept = match std::fs::copy(path, &backup) {
                        Ok(_) => true,
                        Err(err) => {
                            tracing::error!(path = %backup.display(), "cannot back up invalid settings, refusing to overwrite them: {err}");
                            false
                        }
                    };
                    (Settings::default(), !kept)
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Settings::default(), false),
            Err(err) => {
                tracing::error!(path = %path.display(), "cannot read settings, using defaults without saving: {err}");
                load_failed = true;
                (Settings::default(), true)
            }
        };
        let mut migrated = false;
        for agent in &mut settings.agents {
            let Some(tier) = agent.legacy_service_tier.take() else {
                continue;
            };
            migrated = true;
            if tier.trim().is_empty() {
                continue;
            }
            let model = agent.default_model.clone().unwrap_or_default();
            settings
                .model_memory
                .options_by_model_by_agent
                .entry(agent.agent_id.clone())
                .or_default()
                .entry(model)
                .or_insert_with(|| ModelOptions {
                    effort: agent.default_effort.clone(),
                    service_tier: Some(tier),
                });
        }
        let store = Self {
            path: Some(path.to_owned()),
            read_only,
            load_failed,
            current: RwLock::new(settings),
        };
        if migrated && let Err(error) = store.persist(&store.get()) {
            tracing::warn!(?error, "could not persist model memory migration");
        }
        store
    }

    pub fn migrate_providers(
        &self,
        legacy: &AgentRegistry,
        defaults: &AgentRegistry,
    ) -> Result<(), RpcError> {
        let mut current = self.current.write_locked();
        if current.providers_migrated {
            return Ok(());
        }
        let mut next = current.clone();
        for spec in legacy.specs() {
            let default = defaults.get(&spec.id);
            if next.provider_instances.contains_key(&spec.id) {
                continue;
            }
            let mut agent = next.agent_or_default(&spec.id);
            let mut instance = ProviderInstance::new(spec.kind);
            instance.take_legacy_runtime(&mut agent);
            if default.is_none_or(|base| base.name != spec.name) {
                instance.display_name = Some(spec.name.clone());
            }
            if instance.config.binary_path.is_none()
                && default.is_none_or(|base| base.command != spec.command)
            {
                instance.config.binary_path = Some(spec.command.clone());
            }
            let mut environment = spec.env.clone();
            if instance.config.home_path.is_some()
                && let Some(var) = spec.kind.home_variable()
            {
                environment.remove(var);
            }
            environment.append(&mut instance.environment);
            instance.environment = environment;
            if default.is_none_or(|base| base != spec)
                || instance != ProviderInstance::new(spec.kind)
            {
                next.provider_instances.insert(spec.id.clone(), instance);
            }
            next.upsert(agent);
        }
        next.providers_migrated = true;
        if next.provider_instances != current.provider_instances || next.agents != current.agents {
            self.persist(&next)?;
        }
        *current = next;
        Ok(())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub(crate) fn continue_after_restart(&self, project: &ProjectId) -> bool {
        !self.load_failed
            && self
                .current
                .read_locked()
                .project_continue_after_restart(project)
    }

    pub fn get(&self) -> Settings {
        self.current.read_locked().clone()
    }

    pub fn update(
        &self,
        params: SettingsUpdateParams,
        known_agent: impl Fn(&str) -> bool,
    ) -> Result<Change, RpcError> {
        if let Some(maintenance) = &params.maintenance
            && maintenance
                .health_check_minutes
                .is_some_and(|m| m > MAX_HEALTH_MINUTES)
        {
            return Err(invalid("health_check_minutes"));
        }
        let mut guard = self.current.write_locked();
        let before = guard.clone();
        let mut next = before.clone();
        apply(&mut next, params, &known_agent)?;
        if next != before {
            self.persist(&next)?;
            *guard = next.clone();
        }
        Ok(diff(&before, next, &known_agent))
    }

    fn persist(&self, settings: &Settings) -> Result<(), RpcError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if self.read_only {
            return Err(RpcError::internal(
                "settings file could not be read or backed up",
            ));
        }
        std::fs::create_dir_all(crate::atomic_file::parent_directory(path))
            .map_err(RpcError::internal)?;
        crate::atomic_file::write_atomic(path, |file| {
            serde_json::to_writer_pretty(&mut *file, settings)?;
            file.write_all(b"\n")
        })
        .map_err(RpcError::internal)
    }
}

fn apply(
    next: &mut Settings,
    params: SettingsUpdateParams,
    known_agent: &impl Fn(&str) -> bool,
) -> Result<(), RpcError> {
    if let Some(name) = params.environment_name {
        let name = s1_protocol::settings::environment_name(&name)
            .ok_or_else(|| invalid("environment_name"))?;
        next.environment_name = name.to_owned();
    }
    apply_price_overrides(next, params.usage_price_overrides)?;
    if let Some(mutation) = params.provider_instance_mutation {
        mutate_provider(next, mutation, known_agent)?;
    }
    if let Some(defaults) = params.defaults {
        if let Some(id) = &defaults.agent_id {
            require_agent(next, known_agent, id)?;
        }
        next.defaults = defaults;
    }
    if let Some(update) = params.chat_defaults {
        apply_chat_defaults(next, update, known_agent)?;
    }
    apply_agents(next, params.agents, known_agent)?;
    if let Some(patch) = params.agent_model_patch {
        apply_model_patch(next, patch, known_agent)?;
    }
    if let Some(update) = params.remember_model {
        let selection = update.selection;
        validate_model_selection(next, known_agent, &selection)?;
        next.model_memory.remember(selection, update.options_only);
    }
    if let Some(enabled) = params.review_guides_enabled {
        next.review_guides_enabled = enabled;
    }
    apply_writing_settings(
        next,
        params.source_control_writing_style,
        params.source_control_writer_model_selection,
        params.text_generation_model_selection,
        known_agent,
    )?;
    if let Some(path) = params.add_project_base_directory {
        if has_control(&path) {
            return Err(invalid("add_project_base_directory"));
        }
        next.add_project_base_directory = path.trim().to_owned();
    }
    if let Some(ghq) = params.ghq_clone_layout {
        next.ghq_clone_layout = ghq;
    }
    if let Some(maintenance) = params.maintenance {
        next.maintenance = maintenance;
    }
    if let Some(interval) = params.automatic_git_fetch_interval {
        next.git.automatic_git_fetch_interval = interval;
    }
    if let Some(diff) = params.diff {
        next.diff.apply(diff);
    }
    if let Some(enabled) = params.default_auto_pull {
        next.git.default_auto_pull = enabled;
    }
    if let Some(update) = params.project_auto_pull {
        update_project_override(&mut next.git, update.project_id, |entry| {
            entry.default_auto_pull = update.enabled;
        });
    }
    if let Some(update) = params.repository_defaults {
        apply_repository_defaults(&mut next.git, update);
    }
    if let Some(update) = params.branch_naming {
        apply_branch_naming(&mut next.git, update)?;
    }
    if let Some(directory) = params.worktrees_directory {
        apply_worktrees_directory(next, directory)?;
    }
    if let Some(launch) = params.worktree_launch {
        next.worktree_launch = launch;
    }
    if let Some(submodules) = params.worktree_submodules {
        next.worktree_submodules = submodules;
    }
    if let Some(cleanup) = params.worktree_cleanup {
        validate_cleanup(&cleanup)?;
        next.worktree_cleanup = cleanup;
    }
    Ok(())
}

fn apply_chat_defaults(
    settings: &mut Settings,
    update: ChatDefaultsUpdate,
    known_agent: &impl Fn(&str) -> bool,
) -> Result<(), RpcError> {
    let (permission, follow_up, restart, launch) = if let Some(project_id) = &update.project_id {
        if update.agent_id.is_some() {
            return Err(invalid("agent_id"));
        }
        let defaults = settings
            .project_chat_defaults
            .entry(project_id.clone())
            .or_default();
        (
            &mut defaults.permission_mode,
            &mut defaults.follow_up,
            &mut defaults.continue_after_restart,
            &mut defaults.worktree_launch,
        )
    } else {
        if let Some(agent_id) = update.agent_id {
            if let Some(id) = &agent_id {
                require_agent(settings, known_agent, id)?;
            }
            settings.defaults.agent_id = agent_id;
        }
        (
            &mut settings.defaults.permission_mode,
            &mut settings.defaults.follow_up,
            &mut settings.defaults.continue_after_restart,
            &mut settings.worktree_launch,
        )
    };
    if let Some(mode) = update.permission_mode {
        *permission = mode;
    }
    if let Some(mode) = update.follow_up {
        *follow_up = mode;
    }
    if let Some(enabled) = update.continue_after_restart {
        *restart = enabled;
    }
    if let Some(mode) = update.mode {
        launch.mode = mode;
    }
    if let Some(start_from_origin) = update.start_from_origin {
        launch.start_from_origin = start_from_origin;
    }
    if let Some(project_id) = &update.project_id
        && settings.project_chat_defaults.get(project_id) == Some(&ProjectChatDefaults::default())
    {
        settings.project_chat_defaults.remove(project_id);
    }
    Ok(())
}

fn update_project_override(
    settings: &mut GitSettings,
    project_id: ProjectId,
    update: impl FnOnce(&mut ProjectSettingsOverride),
) {
    let entry = settings
        .project_settings_overrides
        .entry(project_id.clone())
        .or_default();
    update(entry);
    if *entry == ProjectSettingsOverride::default() {
        settings.project_settings_overrides.remove(&project_id);
    }
}

fn apply_repository_defaults(settings: &mut GitSettings, update: RepositoryDefaultsUpdate) {
    if let Some(project_id) = update.project_id {
        update_project_override(settings, project_id, |entry| {
            if let Some(method) = update.default_merge_method {
                entry.default_merge_method = method;
            }
            if let Some(remove) = update.remove_agent_credits_on_merge {
                entry.remove_agent_credits_on_merge = remove;
            }
        });
    } else {
        if let Some(method) = update.default_merge_method {
            settings.default_merge_method = method.unwrap_or_default();
        }
        if let Some(remove) = update.remove_agent_credits_on_merge {
            settings.remove_agent_credits_on_merge = remove.unwrap_or_default();
        }
    }
}

fn apply_branch_naming(
    settings: &mut s1_protocol::settings::GitSettings,
    update: s1_protocol::settings::BranchNamingUpdate,
) -> Result<(), RpcError> {
    let prefix = update
        .prefix
        .map(|value| value.map(|text| text.trim().to_owned()));
    let instructions = update
        .instructions
        .map(|value| value.map(|text| text.trim().to_owned()));
    if prefix
        .as_ref()
        .and_then(Option::as_ref)
        .is_some_and(|text| text.chars().any(char::is_control))
    {
        return Err(invalid("branch_name_prefix"));
    }
    if instructions
        .as_ref()
        .and_then(Option::as_ref)
        .is_some_and(|text| text.contains('\0'))
    {
        return Err(invalid("branch_name_instructions"));
    }
    if let Some(project_id) = update.project_id {
        update_project_override(settings, project_id, |entry| {
            if let Some(mode) = update.mode {
                entry.branch_naming_mode = mode;
            }
            if let Some(prefix) = prefix {
                entry.branch_name_prefix = prefix;
            }
            if let Some(instructions) = instructions {
                entry.branch_name_instructions = instructions;
            }
        });
    } else {
        if let Some(mode) = update.mode {
            settings.branch_naming_mode = mode.unwrap_or_default();
        }
        if let Some(prefix) = prefix {
            settings.branch_name_prefix = prefix
                .unwrap_or_else(|| s1_protocol::settings::DEFAULT_BRANCH_NAME_PREFIX.to_owned());
        }
        if let Some(instructions) = instructions {
            settings.branch_name_instructions = instructions.unwrap_or_default();
        }
    }
    Ok(())
}

fn apply_writing_settings(
    next: &mut Settings,
    style: Option<SourceControlWritingStylePatch>,
    writer: Option<Option<ModelSelection>>,
    general: Option<Option<ModelSelection>>,
    known_agent: &impl Fn(&str) -> bool,
) -> Result<(), RpcError> {
    for selection in writer.iter().chain(general.iter()).flatten() {
        if selection.model_id.trim().is_empty() {
            return Err(invalid("model_id"));
        }
        validate_model_selection(next, known_agent, selection)?;
    }
    if let Some(writer) = writer {
        next.source_control_writer_model_selection = writer;
    }
    if let Some(general) = general {
        next.text_generation_model_selection = general;
    }
    if let Some(style) = style {
        let current = &mut next.source_control_writing_style;
        if let Some(mode) = style.mode {
            current.mode = mode;
        }
        if let Some(instructions) = style.custom_instructions {
            current.custom_instructions = instructions.trim().to_owned();
        }
        if let Some(follow) = style.follow_change_request_templates {
            current.follow_change_request_templates = follow;
        }
    }
    Ok(())
}

fn validate_model_selection(
    settings: &Settings,
    known_agent: &impl Fn(&str) -> bool,
    selection: &ModelSelection,
) -> Result<(), RpcError> {
    require_agent(settings, known_agent, &selection.agent_id)?;
    if selection.model_id.len() > 512 || selection.model_id.chars().any(char::is_control) {
        return Err(invalid("model_id"));
    }
    Ok(())
}

fn require_agent(
    next: &Settings,
    known_agent: &impl Fn(&str) -> bool,
    id: &str,
) -> Result<(), RpcError> {
    if next.provider_instances.contains_key(id) || known_agent(id) {
        return Ok(());
    }
    Err(RpcError::new(ErrorCode::AgentNotFound).with("agent_id", id.to_owned()))
}

fn apply_price_overrides(
    next: &mut Settings,
    overrides: BTreeMap<String, Option<UsagePrice>>,
) -> Result<(), RpcError> {
    for (model, price) in overrides {
        let model = model.trim();
        if model.is_empty() || model.len() > 512 || model.chars().any(char::is_control) {
            return Err(invalid("usage_price_overrides"));
        }
        if let Some(price) = price {
            next.usage_price_overrides.insert(model.to_owned(), price);
        } else {
            next.usage_price_overrides.remove(model);
        }
    }
    Ok(())
}

fn apply_agents(
    next: &mut Settings,
    agents: Vec<AgentSettings>,
    known_agent: &impl Fn(&str) -> bool,
) -> Result<(), RpcError> {
    for agent in &agents {
        require_agent(next, known_agent, &agent.agent_id)?;
        validate_agent(agent)?;
    }
    for agent in agents {
        let mut agent = normalize(agent);
        if let Some(instance) = next.provider_instances.get_mut(&agent.agent_id) {
            instance.take_legacy_runtime(&mut agent);
        }
        next.upsert(agent);
    }
    Ok(())
}

fn apply_model_patch(
    next: &mut Settings,
    patch: AgentModelPatch,
    known_agent: &impl Fn(&str) -> bool,
) -> Result<(), RpcError> {
    require_agent(next, known_agent, &patch.agent_id)?;
    let mut agent = next
        .agent(&patch.agent_id)
        .cloned()
        .unwrap_or_else(|| AgentSettings::new(&patch.agent_id));
    patch.apply(&mut agent);
    validate_agent(&agent)?;
    next.upsert(normalize(agent));
    Ok(())
}

fn apply_worktrees_directory(next: &mut Settings, directory: String) -> Result<(), RpcError> {
    let directory = directory.trim().to_owned();
    if !directory.is_empty() {
        crate::worktree::directory::resolve(&directory, Path::new(""))?;
    }
    if directory != next.worktrees_directory {
        let previous = &mut next.previous_worktrees_directories;
        previous.retain(|old| *old != directory);
        let old = std::mem::replace(&mut next.worktrees_directory, directory);
        if !old.is_empty() && !previous.contains(&old) {
            previous.push(old);
        }
    }
    Ok(())
}

fn validate_cleanup(cleanup: &WorktreeCleanupRules) -> Result<(), RpcError> {
    for (field, value, range) in [
        ("worktree_after_days", cleanup.worktree_after_days, 1..=3650),
        (
            "worktree_settled_after_days",
            cleanup.worktree_settled_after_days,
            0..=3650,
        ),
        ("cache_after_days", cleanup.cache_after_days, 1..=3650),
        (
            "storage_budget_gb",
            cleanup.storage_budget_gb,
            1..=1_000_000,
        ),
    ] {
        if value.is_some_and(|value| !range.contains(&value)) {
            return Err(invalid(field));
        }
    }
    Ok(())
}

fn diff(before: &Settings, next: Settings, known_agent: &impl Fn(&str) -> bool) -> Change {
    let ids: BTreeSet<String> = before
        .agents
        .iter()
        .chain(next.agents.iter())
        .map(|a| a.agent_id.clone())
        .chain(
            before
                .provider_instances
                .keys()
                .chain(next.provider_instances.keys())
                .cloned(),
        )
        .collect();
    let relaunch = ids
        .into_iter()
        .filter(|id| {
            before
                .agent_or_default(id)
                .launch_differs(&next.agent_or_default(id))
                || instance_changed(before, &next, id, known_agent)
        })
        .collect();
    Change {
        maintenance: before.maintenance != next.maintenance,
        cleanup: before.worktree_cleanup != next.worktree_cleanup
            || before.worktrees_directory != next.worktrees_directory,
        settings: next,
        relaunch,
    }
}

fn instance_changed(
    before: &Settings,
    next: &Settings,
    id: &str,
    known_agent: &impl Fn(&str) -> bool,
) -> bool {
    let old_config = before.provider_instances.get(id);
    let new_config = next.provider_instances.get(id);
    match (old_config, new_config) {
        (Some(old), Some(new)) => {
            old.driver != new.driver
                || old.acp_registry != new.acp_registry
                || old.config.shadow_home_path != new.config.shadow_home_path
        }
        (None, None) => false,
        (Some(_), None) | (None, Some(_)) => {
            !known_agent(id)
                || old_config.or(new_config).is_some_and(|config| {
                    config.config.shadow_home_path.is_some() || config.driver.as_str() != id
                })
        }
    }
}

fn mutate_provider(
    settings: &mut Settings,
    mutation: ProviderInstanceMutation,
    known_default: impl Fn(&str) -> bool,
) -> Result<(), RpcError> {
    let create = matches!(mutation, ProviderInstanceMutation::Create { .. });
    let (id, mut instance) = match mutation {
        ProviderInstanceMutation::Create {
            instance_id,
            instance,
        }
        | ProviderInstanceMutation::Upsert {
            instance_id,
            instance,
        } => (instance_id.trim().to_owned(), instance),
        ProviderInstanceMutation::Patch {
            instance_id,
            driver,
            patch,
        } => {
            let id = instance_id.trim().to_owned();
            let mut instance = if let Some(instance) = settings.provider_instances.get(&id) {
                if instance.driver != driver {
                    return Err(invalid("driver"));
                }
                instance.clone()
            } else if known_default(&id) && driver.as_str() == id {
                let mut instance = ProviderInstance::new(driver);
                instance.take_legacy_runtime(&mut settings.agent_or_default(&id));
                instance
            } else {
                return Err(RpcError::new(ErrorCode::AgentNotFound).with("agent_id", id));
            };
            patch.apply(&mut instance);
            (id, instance)
        }
        ProviderInstanceMutation::Remove { instance_id } => {
            if settings.provider_instances.remove(&instance_id).is_none() {
                return Err(invalid("instance_id"));
            }
            if !known_default(&instance_id) {
                settings.agents.retain(|a| a.agent_id != instance_id);
                settings.model_memory.forget_agent(&instance_id);
                if settings.defaults.agent_id.as_ref() == Some(&instance_id) {
                    settings.defaults.agent_id = None;
                }
            }
            return Ok(());
        }
    };
    let previous = settings.provider_instances.get(&id);
    if (!valid_provider_instance_id(&id) && previous.is_none())
        || (create && (previous.is_some() || known_default(&id)))
        || (previous.is_none() && known_default(&id) && instance.driver.as_str() != id)
    {
        return Err(invalid("instance_id"));
    }
    if instance.driver == AgentKind::Fake && (id != "fake" || !known_default(&id))
        || previous.is_some_and(|old| old.driver != instance.driver)
    {
        return Err(invalid("driver"));
    }
    instance.display_name = blank_to_none(instance.display_name);
    if instance.display_name.as_deref().is_some_and(has_control) {
        return Err(invalid("display_name"));
    }
    instance.config.shadow_home_path = blank_to_none(instance.config.shadow_home_path);
    if instance
        .config
        .shadow_home_path
        .as_deref()
        .is_some_and(|path| instance.driver != AgentKind::Codex || has_control(path))
    {
        return Err(invalid("shadow_home_path"));
    }
    let legacy = settings.agent_or_default(&id);
    let mut agent = AgentSettings {
        enabled: instance.enabled,
        binary_path: instance.config.binary_path.take(),
        home_dir: instance.config.home_path.take(),
        launch_args: instance.config.launch_args.take(),
        env: std::mem::take(&mut instance.environment),
        ..legacy
    };
    validate_agent(&agent)?;
    agent = normalize(agent);
    if let Some(registry) = &instance.acp_registry
        && (instance.driver != AgentKind::Acp
            || registry.launch.is_none()
            || registry.auth_method_id.as_deref().is_some_and(has_control))
    {
        return Err(invalid("acp_registry"));
    }
    if instance.driver == AgentKind::Acp
        && agent.binary().is_none()
        && instance.acp_registry.is_none()
    {
        return Err(invalid("binary_path"));
    }
    instance.take_legacy_runtime(&mut agent);
    settings.upsert(agent);
    settings.provider_instances.insert(id, instance);
    Ok(())
}

fn invalid(field: &str) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("field", field)
}

fn has_control(value: &str) -> bool {
    value.chars().any(|c| c.is_control())
}

fn valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn validate_agent(agent: &AgentSettings) -> Result<(), RpcError> {
    for (field, value) in [
        ("binary_path", agent.binary_path.as_deref()),
        ("home_dir", agent.home_dir.as_deref()),
        ("default_model", agent.default_model.as_deref()),
        ("default_effort", agent.default_effort.as_deref()),
    ] {
        if value.is_some_and(has_control) {
            return Err(invalid(field));
        }
    }
    if let Some(args) = agent.launch_args.as_deref() {
        let words = split_words(args).ok_or_else(|| invalid("launch_args"))?;
        if words.len() > MAX_LAUNCH_ARGS {
            return Err(invalid("launch_args"));
        }
    }
    if agent.env.len() > MAX_ENV {
        return Err(invalid("env"));
    }
    for (key, value) in &agent.env {
        if key.len() > 128 || !valid_env_key(key) || value.contains('\0') {
            return Err(invalid("env").with("key", key.clone()));
        }
    }
    for (field, list) in [
        ("custom_models", &agent.custom_models),
        ("hidden_models", &agent.hidden_models),
        ("more_models", &agent.more_models),
        ("favorite_models", &agent.favorite_models),
        ("model_order", &agent.model_order),
    ] {
        if list.len() > MAX_MODELS {
            return Err(invalid(field));
        }
    }
    if agent.custom_model_names.len() > MAX_MODELS
        || agent
            .custom_model_names
            .values()
            .any(|name| has_control(name))
    {
        return Err(invalid("custom_model_names"));
    }
    if agent
        .custom_models
        .iter()
        .map(|m| m.trim())
        .any(|m| m.is_empty() || has_control(m) || m.chars().any(char::is_whitespace))
    {
        return Err(invalid("custom_models"));
    }
    Ok(())
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn normalize(mut agent: AgentSettings) -> AgentSettings {
    agent.binary_path = blank_to_none(agent.binary_path);
    agent.home_dir = blank_to_none(agent.home_dir);
    agent.launch_args = blank_to_none(agent.launch_args);
    agent.default_model = blank_to_none(agent.default_model);
    agent.default_effort = blank_to_none(agent.default_effort);
    let mut custom = Vec::new();
    for model in agent.custom_models.drain(..) {
        let model = model.trim().to_owned();
        if !custom.contains(&model) {
            custom.push(model);
        }
    }
    agent.custom_models = custom;
    agent.hidden_models.sort();
    agent.hidden_models.dedup();
    agent.more_models.sort();
    agent.more_models.dedup();
    agent
        .more_models
        .retain(|id| agent.hidden_models.binary_search(id).is_err());
    agent.favorite_models.sort();
    agent.favorite_models.dedup();
    let mut seen = std::collections::BTreeSet::new();
    agent.model_order.retain(|model| seen.insert(model.clone()));
    agent.custom_model_names.retain(|id, name| {
        *name = name.trim().to_owned();
        !name.is_empty() && agent.custom_models.contains(id)
    });
    agent
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::settings::{ChatDefaults, Maintenance};

    fn known(id: &str) -> bool {
        id == "claude" || id == "codex"
    }

    #[test]
    fn update_persists_and_reports_relaunch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let store = SettingsStore::load(&path);
        assert_eq!(store.get(), Settings::default());
        let mut codex = AgentSettings::new("codex");
        codex.binary_path = Some("  /opt/codex  ".into());
        codex.custom_models = vec!["gpt-x".into(), " gpt-x ".into()];
        let change = store
            .update(
                SettingsUpdateParams {
                    agents: vec![codex],
                    defaults: Some(ChatDefaults {
                        agent_id: Some("codex".into()),
                        ..ChatDefaults::default()
                    }),
                    maintenance: Some(Maintenance {
                        keep_awake: true,
                        health_check_minutes: Some(15),
                        agent_update_checks: None,
                    }),
                    ..SettingsUpdateParams::default()
                },
                known,
            )
            .unwrap();
        assert_eq!(change.relaunch, vec!["codex".to_owned()]);
        assert!(change.maintenance);
        let saved = change.settings.agent("codex").unwrap();
        assert_eq!(saved.binary(), Some("/opt/codex"));
        assert_eq!(saved.custom_models, vec!["gpt-x".to_owned()]);
        let reloaded = SettingsStore::load(&path);
        assert_eq!(reloaded.get(), change.settings);
        let mut hidden = reloaded.get().agent_or_default("codex");
        hidden.hidden_models = vec!["gpt-y".into()];
        let again = reloaded
            .update(
                SettingsUpdateParams {
                    agents: vec![hidden],
                    ..SettingsUpdateParams::default()
                },
                known,
            )
            .unwrap();
        assert!(again.relaunch.is_empty());
        assert_eq!(
            again.settings.agent("codex").unwrap().hidden_models,
            vec!["gpt-y".to_owned()]
        );
        assert!(!again.maintenance);
    }

    #[test]
    fn rejects_bad_input_without_saving() {
        let store = SettingsStore::in_memory(Settings::default());
        let update = |agent: AgentSettings| {
            store.update(
                SettingsUpdateParams {
                    agents: vec![agent],
                    ..SettingsUpdateParams::default()
                },
                known,
            )
        };
        assert_eq!(
            update(AgentSettings::new("gemini")).unwrap_err().code,
            ErrorCode::AgentNotFound
        );
        let mut env = AgentSettings::new("claude");
        env.env.insert("1BAD".into(), "x".into());
        assert_eq!(update(env).unwrap_err().code, ErrorCode::InvalidParams);
        let mut args = AgentSettings::new("claude");
        args.launch_args = Some("'unterminated".into());
        assert_eq!(update(args).unwrap_err().code, ErrorCode::InvalidParams);
        let mut model = AgentSettings::new("claude");
        model.custom_models = vec!["has space".into()];
        assert_eq!(update(model).unwrap_err().code, ErrorCode::InvalidParams);
        let too_long = store.update(
            SettingsUpdateParams {
                maintenance: Some(Maintenance {
                    keep_awake: false,
                    health_check_minutes: Some(MAX_HEALTH_MINUTES + 1),
                    agent_update_checks: None,
                }),
                ..SettingsUpdateParams::default()
            },
            known,
        );
        assert_eq!(too_long.unwrap_err().code, ErrorCode::InvalidParams);
        assert_eq!(store.get(), Settings::default());
    }

    #[test]
    fn invalid_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        let store = SettingsStore::load(&path);
        assert_eq!(store.get(), Settings::default());
        assert!(dir.path().join("settings.json.invalid").exists());
        assert!(!store.continue_after_restart(&ProjectId::new()));
    }

    #[test]
    fn invalid_file_is_never_overwritten_when_it_cannot_be_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        std::fs::create_dir(dir.path().join("settings.json.invalid")).unwrap();
        let store = SettingsStore::load(&path);
        assert_eq!(store.get(), Settings::default());
        let result = store.update(
            SettingsUpdateParams {
                agents: vec![AgentSettings {
                    enabled: false,
                    ..AgentSettings::new("codex")
                }],
                ..SettingsUpdateParams::default()
            },
            known,
        );
        assert_eq!(result.unwrap_err().code, ErrorCode::Internal);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        assert_eq!(store.get(), Settings::default());
    }
}

#[cfg(test)]
mod provider_tests {
    use super::*;

    #[test]
    fn migrates_toml_and_json_once_and_keeps_models() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let legacy = dir.path().join("agents.toml");
        std::fs::write(&legacy, "[[agents]]\nid = 'work'\nkind = 'codex'\nname = 'Work'\ncommand = '/old/codex'\n[agents.env]\nOLD = 'yes'\nKEY = 'old'\n").unwrap();
        std::fs::write(&path, r#"{"agents":[{"agent_id":"work","binary_path":"/new/codex","env":{"KEY":"new"},"default_model":"model"}]}"#).unwrap();
        let legacy = AgentRegistry::load(&legacy).unwrap();
        let defaults = AgentRegistry::builtin();
        let store = SettingsStore::load(&path);
        store.migrate_providers(&legacy, &defaults).unwrap();
        let saved = SettingsStore::load(&path).get();
        let work = &saved.provider_instances["work"];
        assert_eq!(work.driver, AgentKind::Codex);
        assert_eq!(work.display_name.as_deref(), Some("Work"));
        assert_eq!(work.environment["OLD"], "yes");
        assert_eq!(work.environment["KEY"], "new");
        assert_eq!(saved.agent_or_default("work").binary(), Some("/new/codex"));
        assert_eq!(
            saved.agent_or_default("work").default_model.as_deref(),
            Some("model")
        );

        store
            .update(
                SettingsUpdateParams {
                    provider_instance_mutation: Some(ProviderInstanceMutation::Remove {
                        instance_id: "work".into(),
                    }),
                    ..SettingsUpdateParams::default()
                },
                |id| defaults.get(id).is_some(),
            )
            .unwrap();
        let reopened = SettingsStore::load(&path);
        reopened.migrate_providers(&legacy, &defaults).unwrap();
        assert!(!reopened.get().provider_instances.contains_key("work"));
        assert!(reopened.get().agent("work").is_none());
    }

    #[test]
    fn mutations_reserve_builtins_and_distinguish_instances() {
        let store = SettingsStore::in_memory(Settings::default());
        let known = |id: &str| id == "codex";
        let instance = ProviderInstance::new(AgentKind::Codex);
        let apply = |mutation| {
            store.update(
                SettingsUpdateParams {
                    provider_instance_mutation: Some(mutation),
                    ..SettingsUpdateParams::default()
                },
                known,
            )
        };
        let create = |id: &str| ProviderInstanceMutation::Create {
            instance_id: id.into(),
            instance: instance.clone(),
        };
        assert!(apply(create("codex")).is_err());
        assert!(apply(create("2invalid")).is_err());
        let change = apply(create("codex-work")).unwrap();
        assert_eq!(change.relaunch, ["codex-work"]);
        assert!(apply(create("codex-work")).is_err());
        let change = apply(ProviderInstanceMutation::Remove {
            instance_id: "codex-work".into(),
        })
        .unwrap();
        assert_eq!(change.relaunch, ["codex-work"]);
        assert!(change.settings.provider_instances.is_empty());
    }
}
