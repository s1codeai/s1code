use std::path::{Path, PathBuf};
use std::sync::RwLock;

use s1_protocol::settings::{AgentSettings, Settings, SettingsUpdateParams};
use s1_protocol::shell::split_words;
use s1_protocol::{ErrorCode, RpcError};

const MAX_LAUNCH_ARGS: usize = 64;
const MAX_ENV: usize = 128;
const MAX_MODELS: usize = 256;
const MAX_HEALTH_MINUTES: u32 = 24 * 60;

pub struct SettingsStore {
    path: Option<PathBuf>,
    read_only: bool,
    current: RwLock<Settings>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub settings: Settings,
    pub relaunch: Vec<String>,
    pub models: bool,
    pub maintenance: bool,
    pub cleanup: bool,
}

impl SettingsStore {
    pub fn in_memory(settings: Settings) -> Self {
        Self {
            path: None,
            read_only: false,
            current: RwLock::new(settings),
        }
    }

    pub fn load(path: &Path) -> Self {
        let (settings, read_only) = match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(settings) => (settings, false),
                Err(err) => {
                    tracing::warn!(path = %path.display(), "settings file is invalid, using defaults: {err}");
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
                (Settings::default(), true)
            }
        };
        Self {
            path: Some(path.to_owned()),
            read_only,
            current: RwLock::new(settings),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn get(&self) -> Settings {
        self.current
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn update(
        &self,
        params: SettingsUpdateParams,
        known_agent: impl Fn(&str) -> bool,
    ) -> Result<Change, RpcError> {
        for agent in &params.agents {
            if !known_agent(&agent.agent_id) {
                return Err(RpcError::new(ErrorCode::AgentNotFound)
                    .with("agent_id", agent.agent_id.clone()));
            }
            validate_agent(agent)?;
        }
        if let Some(defaults) = &params.defaults
            && let Some(agent_id) = defaults.agent_id.as_deref()
            && !known_agent(agent_id)
        {
            return Err(RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent_id));
        }
        if let Some(maintenance) = &params.maintenance
            && maintenance
                .health_check_minutes
                .is_some_and(|m| m == 0 || m > MAX_HEALTH_MINUTES)
        {
            return Err(invalid("health_check_minutes"));
        }
        let mut guard = self.current.write().unwrap_or_else(|e| e.into_inner());
        let before = guard.clone();
        let mut next = before.clone();
        for (model, price) in params.usage_price_overrides {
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
        if let Some(defaults) = params.defaults {
            next.defaults = defaults;
        }
        for agent in params.agents {
            next.upsert(normalize(agent));
        }
        if let Some(maintenance) = params.maintenance {
            next.maintenance = maintenance;
        }
        if let Some(directory) = params.worktrees_directory {
            let directory = directory.trim().to_owned();
            if !directory.is_empty() {
                crate::worktrees_directory::resolve(&directory, Path::new(""))?;
            }
            if directory != next.worktrees_directory {
                let previous = &mut next.previous_worktrees_directories;
                previous.retain(|old| *old != directory);
                let old = std::mem::replace(&mut next.worktrees_directory, directory);
                if !old.is_empty() && !previous.contains(&old) {
                    previous.push(old);
                }
            }
        }
        if let Some(launch) = params.worktree_launch {
            next.worktree_launch = launch;
        }
        if let Some(cleanup) = params.worktree_cleanup {
            if cleanup
                .worktree_after_days
                .is_some_and(|days| !(1..=3650).contains(&days))
            {
                return Err(invalid("worktree_after_days"));
            }
            if cleanup
                .worktree_settled_after_days
                .is_some_and(|days| days > 3650)
            {
                return Err(invalid("worktree_settled_after_days"));
            }
            if cleanup
                .cache_after_days
                .is_some_and(|days| !(1..=3650).contains(&days))
            {
                return Err(invalid("cache_after_days"));
            }
            if cleanup
                .storage_budget_gb
                .is_some_and(|gb| !(1..=1_000_000).contains(&gb))
            {
                return Err(invalid("storage_budget_gb"));
            }
            next.worktree_cleanup = cleanup;
        }
        if next != before {
            self.persist(&next)?;
            *guard = next.clone();
        }
        let ids: Vec<String> = before
            .agents
            .iter()
            .chain(next.agents.iter())
            .map(|a| a.agent_id.clone())
            .collect();
        let mut relaunch = Vec::new();
        let mut models = false;
        for id in ids {
            let old = before.agent_or_default(&id);
            let new = next.agent_or_default(&id);
            if old.launch_differs(&new) && !relaunch.contains(&id) {
                relaunch.push(id.clone());
            }
            if old.custom_models != new.custom_models || old.hidden_models != new.hidden_models {
                models = true;
            }
        }
        Ok(Change {
            maintenance: before.maintenance != next.maintenance,
            cleanup: before.worktree_cleanup != next.worktree_cleanup
                || before.worktrees_directory != next.worktrees_directory,
            settings: next,
            relaunch,
            models,
        })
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
        let text = serde_json::to_string_pretty(settings).map_err(RpcError::internal)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(RpcError::internal)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, format!("{text}\n")).map_err(RpcError::internal)?;
        std::fs::rename(&tmp, path).map_err(RpcError::internal)?;
        Ok(())
    }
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
        ("service_tier", agent.service_tier.as_deref()),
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
        if !valid_env_key(key) || value.contains('\0') {
            return Err(invalid("env").with("key", key.clone()));
        }
    }
    if agent.custom_models.len() > MAX_MODELS || agent.hidden_models.len() > MAX_MODELS {
        return Err(invalid("custom_models"));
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
    agent.service_tier = blank_to_none(agent.service_tier);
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
                    }),
                    ..SettingsUpdateParams::default()
                },
                known,
            )
            .unwrap();
        assert_eq!(change.relaunch, vec!["codex".to_owned()]);
        assert!(change.models);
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
        assert!(again.models);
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
        let zero = store.update(
            SettingsUpdateParams {
                maintenance: Some(Maintenance {
                    keep_awake: false,
                    health_check_minutes: Some(0),
                }),
                ..SettingsUpdateParams::default()
            },
            known,
        );
        assert_eq!(zero.unwrap_err().code, ErrorCode::InvalidParams);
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
