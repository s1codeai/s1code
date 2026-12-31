use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::acp_registry::AcpRegistryInstance;
use crate::ids::ProjectId;
use crate::model::AgentKind;
use crate::model_selection::ModelSelection;
use crate::permission::PermissionMode;
use crate::pull_request::PullRequestMergeMethod;
use crate::string_enum;

fn enabled_by_default() -> bool {
    true
}

fn keep<T>(slot: &mut T, update: Option<T>) {
    if let Some(value) = update {
        *slot = value;
    }
}

fn keep_some<T>(slot: &mut Option<T>, update: Option<T>) {
    if update.is_some() {
        *slot = update;
    }
}

string_enum! {
    #[derive(Default)]
    pub enum FollowUp {
        #[default]
        Queue => "queue",
        Steer => "steer",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<FollowUp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_after_restart: Option<bool>,
}

pub const HEALTH_CHECK_MINUTES: u32 = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Maintenance {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_awake: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_check_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_update_checks: Option<bool>,
}

impl Maintenance {
    pub fn agent_update_checks(&self) -> bool {
        self.agent_update_checks.unwrap_or(true)
    }

    pub fn health_check_minutes(&self) -> u32 {
        self.health_check_minutes.unwrap_or(HEALTH_CHECK_MINUTES)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSettings {
    pub agent_id: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_dir: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_args: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_models: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_models: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_models: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorite_models: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_order: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_model_names: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    #[serde(default, skip_serializing, rename = "service_tier")]
    pub legacy_service_tier: Option<String>,
    #[serde(default = "enabled_by_default", skip_serializing_if = "is_true")]
    pub auto_compact: bool,
}

fn is_true(value: &bool) -> bool {
    *value
}

impl AgentSettings {
    pub fn new(agent_id: &str) -> Self {
        Self {
            agent_id: agent_id.to_owned(),
            enabled: true,
            binary_path: None,
            home_dir: None,
            env: BTreeMap::new(),
            launch_args: None,
            custom_models: Vec::new(),
            hidden_models: Vec::new(),
            more_models: Vec::new(),
            favorite_models: Vec::new(),
            model_order: Vec::new(),
            custom_model_names: BTreeMap::new(),
            default_model: None,
            default_effort: None,
            legacy_service_tier: None,
            auto_compact: true,
        }
    }

    pub fn binary(&self) -> Option<&str> {
        trimmed(self.binary_path.as_deref())
    }

    pub fn home(&self) -> Option<&str> {
        trimmed(self.home_dir.as_deref())
    }

    pub fn args(&self) -> Option<&str> {
        trimmed(self.launch_args.as_deref())
    }

    pub fn launch_differs(&self, other: &AgentSettings) -> bool {
        self.enabled != other.enabled
            || self.binary() != other.binary()
            || self.home() != other.home()
            || self.args() != other.args()
            || self.env != other.env
            || self.auto_compact != other.auto_compact
    }

    pub fn is_default(&self) -> bool {
        *self == Self::new(&self.agent_id)
    }
}

fn trimmed(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderRuntimeConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_home_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_args: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInstance {
    pub driver: AgentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub environment: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub config: ProviderRuntimeConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_registry: Option<AcpRegistryInstance>,
}

impl ProviderInstance {
    pub fn new(driver: AgentKind) -> Self {
        Self {
            driver,
            display_name: None,
            enabled: true,
            environment: BTreeMap::new(),
            config: ProviderRuntimeConfig::default(),
            acp_registry: None,
        }
    }

    pub fn take_legacy_runtime(&mut self, agent: &mut AgentSettings) {
        self.enabled = std::mem::replace(&mut agent.enabled, true);
        self.config.binary_path = agent.binary_path.take();
        self.config.home_path = agent.home_dir.take();
        self.config.launch_args = agent.launch_args.take();
        self.environment = std::mem::take(&mut agent.env);
    }

    fn apply_runtime(&self, agent: &mut AgentSettings) {
        agent.enabled = self.enabled;
        agent.binary_path.clone_from(&self.config.binary_path);
        agent.home_dir.clone_from(&self.config.home_path);
        agent.launch_args.clone_from(&self.config.launch_args);
        agent.env.clone_from(&self.environment);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInstancePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<ProviderRuntimeConfig>,
}

impl ProviderInstancePatch {
    pub fn apply(self, instance: &mut ProviderInstance) {
        keep_some(&mut instance.display_name, self.display_name);
        keep(&mut instance.enabled, self.enabled);
        keep(&mut instance.environment, self.environment);
        if let Some(config) = self.config {
            instance.config.apply(config);
        }
    }
}

impl ProviderRuntimeConfig {
    fn apply(&mut self, config: Self) {
        keep_some(&mut self.binary_path, config.binary_path);
        keep_some(&mut self.home_path, config.home_path);
        keep_some(&mut self.shadow_home_path, config.shadow_home_path);
        keep_some(&mut self.launch_args, config.launch_args);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelTier {
    Main,
    More,
    Off,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentModelPatch {
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_tiers: BTreeMap<String, ModelTier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite_models: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_favorite: Option<ModelFavorite>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_model_names: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_compact: Option<bool>,
}

impl AgentModelPatch {
    pub fn apply(self, agent: &mut AgentSettings) {
        keep(&mut agent.custom_models, self.custom_models);
        keep(&mut agent.hidden_models, self.hidden_models);
        keep(&mut agent.more_models, self.more_models);
        for (id, tier) in self.model_tiers {
            agent.hidden_models.retain(|model| model != &id);
            agent.more_models.retain(|model| model != &id);
            match tier {
                ModelTier::Main => {}
                ModelTier::More => agent.more_models.push(id),
                ModelTier::Off => agent.hidden_models.push(id),
            }
        }
        agent
            .more_models
            .retain(|id| !agent.hidden_models.contains(id));
        keep(&mut agent.favorite_models, self.favorite_models);
        if let Some(favorite) = self.model_favorite {
            agent.favorite_models.retain(|id| *id != favorite.model_id);
            if favorite.favorite {
                agent.favorite_models.push(favorite.model_id);
            }
        }
        keep(&mut agent.model_order, self.model_order);
        keep(&mut agent.custom_model_names, self.custom_model_names);
        keep_some(&mut agent.default_model, self.default_model);
        keep_some(&mut agent.default_effort, self.default_effort);
        keep(&mut agent.auto_compact, self.auto_compact);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFavorite {
    pub model_id: String,
    pub favorite: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum ProviderInstanceMutation {
    Create {
        instance_id: String,
        instance: ProviderInstance,
    },
    Upsert {
        instance_id: String,
        instance: ProviderInstance,
    },
    Patch {
        instance_id: String,
        driver: AgentKind,
        patch: ProviderInstancePatch,
    },
    Remove {
        instance_id: String,
    },
}

pub fn valid_provider_instance_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    id.len() <= 64
        && bytes.next().is_some_and(|c| c.is_ascii_alphabetic())
        && bytes.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadEnvMode {
    Local,
    Worktree,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeLaunchSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ThreadEnvMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_from_origin: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectChatDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<FollowUp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_after_restart: Option<bool>,
    #[serde(flatten)]
    pub worktree_launch: WorktreeLaunchSettings,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatDefaultsUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub agent_id: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub permission_mode: Option<Option<PermissionMode>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub follow_up: Option<Option<FollowUp>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub continue_after_restart: Option<Option<bool>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub mode: Option<Option<ThreadEnvMode>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub start_from_origin: Option<Option<bool>>,
}

string_enum! {
    #[derive(Default)]
    pub enum BranchNamingMode {
        #[default]
        Static => "static",
        Semantic => "semantic",
        Custom => "custom",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GitFetchInterval(pub u64);

impl Default for GitFetchInterval {
    fn default() -> Self {
        Self(30_000)
    }
}

string_enum! {
    #[derive(Default)]
    pub enum DefaultPullRequestMergeMethod {
        #[default]
        LastSelected => "last-selected",
        Merge => "merge",
        Squash => "squash",
        Rebase => "rebase",
    }
}

impl DefaultPullRequestMergeMethod {
    pub fn method(self) -> Option<PullRequestMergeMethod> {
        match self {
            Self::LastSelected => None,
            Self::Merge => Some(PullRequestMergeMethod::Merge),
            Self::Squash => Some(PullRequestMergeMethod::Squash),
            Self::Rebase => Some(PullRequestMergeMethod::Rebase),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSettingsOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_merge_method: Option<DefaultPullRequestMergeMethod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove_agent_credits_on_merge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_auto_pull: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_naming_mode: Option<BranchNamingMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_name_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_name_instructions: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAutoPullUpdate {
    pub project_id: ProjectId,
    pub enabled: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryDefaultsUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub default_merge_method: Option<Option<DefaultPullRequestMergeMethod>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub remove_agent_credits_on_merge: Option<Option<bool>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchNamingUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub mode: Option<Option<BranchNamingMode>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub prefix: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub instructions: Option<Option<String>>,
}

#[derive(Clone, Copy)]
pub struct BranchNaming<'a> {
    pub mode: BranchNamingMode,
    pub prefix: &'a str,
    pub instructions: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSettings {
    #[serde(default, skip_serializing_if = "is_default")]
    pub default_merge_method: DefaultPullRequestMergeMethod,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_agent_credits_on_merge: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub automatic_git_fetch_interval: GitFetchInterval,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default_auto_pull: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_settings_overrides: BTreeMap<ProjectId, ProjectSettingsOverride>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub branch_naming_mode: BranchNamingMode,
    #[serde(
        default = "default_branch_name_prefix",
        skip_serializing_if = "is_default_branch_name_prefix"
    )]
    pub branch_name_prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch_name_instructions: String,
}

pub const DEFAULT_BRANCH_NAME_PREFIX: &str = "s1code";

fn default_branch_name_prefix() -> String {
    DEFAULT_BRANCH_NAME_PREFIX.to_owned()
}

fn is_default_branch_name_prefix(prefix: &str) -> bool {
    prefix == DEFAULT_BRANCH_NAME_PREFIX
}

impl Default for GitSettings {
    fn default() -> Self {
        Self {
            automatic_git_fetch_interval: GitFetchInterval::default(),
            default_auto_pull: false,
            default_merge_method: DefaultPullRequestMergeMethod::default(),
            remove_agent_credits_on_merge: false,
            project_settings_overrides: BTreeMap::new(),
            branch_naming_mode: BranchNamingMode::default(),
            branch_name_prefix: default_branch_name_prefix(),
            branch_name_instructions: String::new(),
        }
    }
}

impl GitSettings {
    pub fn auto_pull(&self, project_id: &ProjectId) -> bool {
        self.project_settings_overrides
            .get(project_id)
            .and_then(|overrides| overrides.default_auto_pull)
            .unwrap_or(self.default_auto_pull)
    }

    pub fn project_default_merge_method(
        &self,
        project_id: &ProjectId,
    ) -> DefaultPullRequestMergeMethod {
        self.project_settings_overrides
            .get(project_id)
            .and_then(|overrides| overrides.default_merge_method)
            .unwrap_or(self.default_merge_method)
    }

    pub fn project_removes_agent_credits(&self, project_id: &ProjectId) -> bool {
        self.project_settings_overrides
            .get(project_id)
            .and_then(|overrides| overrides.remove_agent_credits_on_merge)
            .unwrap_or(self.remove_agent_credits_on_merge)
    }

    pub fn branch_naming(&self, project_id: &ProjectId) -> BranchNaming<'_> {
        let project = self.project_settings_overrides.get(project_id);
        BranchNaming {
            mode: project
                .and_then(|p| p.branch_naming_mode)
                .unwrap_or(self.branch_naming_mode),
            prefix: project
                .and_then(|p| p.branch_name_prefix.as_deref())
                .unwrap_or(&self.branch_name_prefix),
            instructions: project
                .and_then(|p| p.branch_name_instructions.as_deref())
                .unwrap_or(&self.branch_name_instructions),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorktreeSubmodules {
    #[default]
    Recursive,
    TopLevel,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceControlWritingStyleMode {
    #[default]
    RepoConventions,
    ConventionalCommits,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceControlWritingStyle {
    pub mode: SourceControlWritingStyleMode,
    pub custom_instructions: String,
    #[serde(skip_serializing_if = "is_true")]
    pub follow_change_request_templates: bool,
}

impl Default for SourceControlWritingStyle {
    fn default() -> Self {
        Self {
            mode: SourceControlWritingStyleMode::default(),
            custom_instructions: String::new(),
            follow_change_request_templates: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlWritingStylePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SourceControlWritingStyleMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_change_request_templates: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsagePrice {
    pub input: u64,
    pub output: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<u64>,
}

string_enum! {
    #[derive(Default)]
    pub enum DiffLayout {
        #[default]
        Stacked => "stacked",
        Split => "split",
    }
}

string_enum! {
    #[derive(Default)]
    pub enum DiffColorScheme {
        #[default]
        RedGreen => "red-green",
        BlueOrange => "blue-orange",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiffSettings {
    pub layout: DiffLayout,
    pub color_scheme: DiffColorScheme,
    pub ignore_whitespace: bool,
    pub files_collapsed: bool,
    pub wrap_lines: bool,
    pub pull_request_links_open_in_app: bool,
    pub proactive_panels: bool,
}

impl Default for DiffSettings {
    fn default() -> Self {
        Self {
            layout: DiffLayout::default(),
            color_scheme: DiffColorScheme::default(),
            ignore_whitespace: true,
            files_collapsed: true,
            wrap_lines: true,
            pull_request_links_open_in_app: true,
            proactive_panels: false,
        }
    }
}

impl DiffSettings {
    pub fn apply(&mut self, patch: DiffSettingsPatch) {
        keep(&mut self.layout, patch.layout);
        keep(&mut self.color_scheme, patch.color_scheme);
        keep(&mut self.ignore_whitespace, patch.ignore_whitespace);
        keep(&mut self.files_collapsed, patch.files_collapsed);
        keep(&mut self.wrap_lines, patch.wrap_lines);
        keep(
            &mut self.pull_request_links_open_in_app,
            patch.pull_request_links_open_in_app,
        );
        keep(&mut self.proactive_panels, patch.proactive_panels);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<DiffLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<DiffColorScheme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_whitespace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_lines: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_links_open_in_app: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proactive_panels: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectSettings {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatRetention {
    pub archive_after_days: Option<u32>,
    pub delete_after_days: Option<u32>,
}

impl Default for ChatRetention {
    fn default() -> Self {
        Self {
            archive_after_days: Some(30),
            delete_after_days: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatRetentionPatch {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub archive_after_days: Option<Option<u32>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub delete_after_days: Option<Option<u32>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct AutoDoneDays(u32);

impl TryFrom<u32> for AutoDoneDays {
    type Error = &'static str;

    fn try_from(days: u32) -> Result<Self, Self::Error> {
        if matches!(days, 1 | 3 | 7 | 14 | 30) {
            Ok(Self(days))
        } else {
            Err("sidebar_auto_done_after_days")
        }
    }
}

impl AutoDoneDays {
    pub fn get(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(
        default,
        deserialize_with = "crate::browser::read_settings",
        skip_serializing_if = "is_default"
    )]
    pub browser: crate::browser::BrowserSettings,
    #[serde(
        default,
        deserialize_with = "deserialize_environment_name",
        skip_serializing_if = "String::is_empty"
    )]
    pub environment_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect: Option<ConnectSettings>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub model_memory: crate::model_selection::ModelMemory,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub usage_price_overrides: BTreeMap<String, UsagePrice>,
    #[serde(default)]
    pub defaults: ChatDefaults,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_chat_defaults: BTreeMap<ProjectId, ProjectChatDefaults>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<AgentSettings>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provider_instances: BTreeMap<String, ProviderInstance>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub providers_migrated: bool,
    #[serde(default)]
    pub maintenance: Maintenance,
    #[serde(
        default,
        rename = "sidebar_auto_settle_on_merge",
        alias = "sidebar_auto_done_on_merge",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub sidebar_auto_done_on_merge: bool,
    #[serde(
        default,
        rename = "sidebar_auto_settle_after_days",
        alias = "sidebar_auto_done_after_days",
        skip_serializing_if = "Option::is_none"
    )]
    pub sidebar_auto_done_after_days: Option<AutoDoneDays>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub chat_retention: ChatRetention,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub worktrees_directory: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub worktree_launch: WorktreeLaunchSettings,
    #[serde(default, skip_serializing_if = "is_default")]
    pub worktree_cleanup: crate::worktree::WorktreeCleanupRules,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previous_worktrees_directories: Vec<String>,
    #[serde(flatten)]
    pub git: GitSettings,
    #[serde(default, skip_serializing_if = "is_default")]
    pub diff: DiffSettings,
    #[serde(default, skip_serializing_if = "is_default")]
    pub source_control_writing_style: SourceControlWritingStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_control_writer_model_selection: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_generation_model_selection: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub review_guides_enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub add_project_base_directory: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ghq_clone_layout: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub worktree_submodules: WorktreeSubmodules,
    #[serde(flatten)]
    pub github_app: GitHubAppSettings,
}

pub const DEFAULT_GITHUB_APP_CLIENT_ID: &str = "Iv23liifBn8pOz93g7qj";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubAppSettings {
    #[serde(
        rename = "github_app_client_id",
        default = "default_github_app_client_id",
        skip_serializing_if = "is_default_github_app_client_id"
    )]
    pub client_id: Option<String>,
}

impl Default for GitHubAppSettings {
    fn default() -> Self {
        Self {
            client_id: default_github_app_client_id(),
        }
    }
}

fn default_github_app_client_id() -> Option<String> {
    Some(DEFAULT_GITHUB_APP_CLIENT_ID.to_owned())
}

fn is_default_github_app_client_id(client_id: &Option<String>) -> bool {
    client_id.as_deref() == Some(DEFAULT_GITHUB_APP_CLIENT_ID)
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

pub const ENVIRONMENT_NAME_MAX_LENGTH: usize = 64;

pub fn environment_name(value: &str) -> Option<&str> {
    let name = value.trim();
    (name.encode_utf16().count() <= ENVIRONMENT_NAME_MAX_LENGTH).then_some(name)
}

fn deserialize_environment_name<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<String, D::Error> {
    let value = String::deserialize(input)?;
    environment_name(&value)
        .map(str::to_owned)
        .ok_or_else(|| serde::de::Error::custom("environment_name"))
}

pub(crate) fn deserialize_nullable_update<'de, D, T>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer).map(Some)
}

impl Settings {
    pub fn for_new_chats(&self) -> Self {
        Self {
            environment_name: self.environment_name.clone(),
            model_memory: self.model_memory.clone(),
            defaults: self.defaults.clone(),
            project_chat_defaults: self.project_chat_defaults.clone(),
            worktree_launch: self.worktree_launch.clone(),
            ..Self::default()
        }
    }

    pub fn environment_label<'a>(&'a self, machine: &'a str) -> &'a str {
        let name = self.environment_name.trim();
        if name.is_empty() { machine } else { name }
    }

    pub fn agent(&self, agent_id: &str) -> Option<&AgentSettings> {
        self.agents.iter().find(|a| a.agent_id == agent_id)
    }

    pub fn agent_or_default(&self, agent_id: &str) -> AgentSettings {
        let mut agent = self
            .agent(agent_id)
            .cloned()
            .unwrap_or_else(|| AgentSettings::new(agent_id));
        if let Some(instance) = self.provider_instances.get(agent_id) {
            instance.apply_runtime(&mut agent);
        }
        agent
    }

    pub fn upsert(&mut self, agent: AgentSettings) {
        match self
            .agents
            .iter_mut()
            .find(|a| a.agent_id == agent.agent_id)
        {
            Some(existing) => *existing = agent,
            None => self.agents.push(agent),
        }
        self.agents.retain(|a| !a.is_default());
        self.agents.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));
    }

    pub fn permission_mode(&self) -> PermissionMode {
        self.defaults
            .permission_mode
            .unwrap_or(PermissionMode::ApprovalRequired)
    }

    pub fn follow_up(&self) -> FollowUp {
        self.defaults.follow_up.unwrap_or_default()
    }

    pub fn continue_after_restart(&self) -> bool {
        self.defaults.continue_after_restart.unwrap_or(true)
    }

    pub fn project_continue_after_restart(&self, project_id: &ProjectId) -> bool {
        self.project_chat_defaults
            .get(project_id)
            .and_then(|defaults| defaults.continue_after_restart)
            .unwrap_or_else(|| self.continue_after_restart())
    }

    pub fn project_permission_mode(&self, project_id: &ProjectId) -> PermissionMode {
        self.project_chat_defaults
            .get(project_id)
            .and_then(|defaults| defaults.permission_mode)
            .unwrap_or_else(|| self.permission_mode())
    }

    pub fn project_follow_up(&self, project_id: &ProjectId) -> FollowUp {
        self.project_chat_defaults
            .get(project_id)
            .and_then(|defaults| defaults.follow_up)
            .unwrap_or_else(|| self.follow_up())
    }

    pub fn project_worktree_launch(&self, project_id: &ProjectId) -> WorktreeLaunchSettings {
        let project = self
            .project_chat_defaults
            .get(project_id)
            .map(|defaults| &defaults.worktree_launch);
        WorktreeLaunchSettings {
            mode: project
                .and_then(|launch| launch.mode)
                .or(self.worktree_launch.mode),
            start_from_origin: project
                .and_then(|launch| launch.start_from_origin)
                .or(self.worktree_launch.start_from_origin),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsUpdateParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<crate::browser::BrowserPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember_model: Option<crate::model_selection::ModelMemoryUpdate>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub usage_price_overrides: BTreeMap<String, Option<UsagePrice>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defaults: Option<ChatDefaults>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_defaults: Option<ChatDefaultsUpdate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<AgentSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_model_patch: Option<AgentModelPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_instance_mutation: Option<ProviderInstanceMutation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance: Option<Maintenance>,
    #[serde(
        default,
        rename = "sidebar_auto_settle_on_merge",
        alias = "sidebar_auto_done_on_merge",
        skip_serializing_if = "Option::is_none"
    )]
    pub sidebar_auto_done_on_merge: Option<bool>,
    #[serde(
        default,
        rename = "sidebar_auto_settle_after_days",
        alias = "sidebar_auto_done_after_days",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub sidebar_auto_done_after_days: Option<Option<AutoDoneDays>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_retention: Option<ChatRetentionPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic_git_fetch_interval: Option<GitFetchInterval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<DiffSettingsPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_auto_pull: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_auto_pull: Option<ProjectAutoPullUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_defaults: Option<RepositoryDefaultsUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_naming: Option<BranchNamingUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktrees_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_launch: Option<WorktreeLaunchSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_cleanup: Option<crate::worktree::WorktreeCleanupRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_control_writing_style: Option<SourceControlWritingStylePatch>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub source_control_writer_model_selection: Option<Option<ModelSelection>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_nullable_update"
    )]
    pub text_generation_model_selection: Option<Option<ModelSelection>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_guides_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_project_base_directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ghq_clone_layout: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_submodules: Option<WorktreeSubmodules>,
}

impl Settings {
    pub fn patched_agent(&self, patch: AgentModelPatch) -> AgentSettings {
        let mut agent = self
            .agent(&patch.agent_id)
            .cloned()
            .unwrap_or_else(|| AgentSettings::new(&patch.agent_id));
        patch.apply(&mut agent);
        agent
    }

    pub fn apply_preferences(&mut self, params: SettingsUpdateParams) {
        keep(&mut self.defaults, params.defaults);
        if let Some(update) = params.chat_defaults {
            apply_chat_defaults(self, update);
        }
        if let Some(patch) = params.agent_model_patch {
            self.upsert(self.patched_agent(patch));
        }
        if let Some(update) = params.remember_model {
            self.model_memory
                .remember(update.selection, update.options_only);
        }
        keep(
            &mut self.review_guides_enabled,
            params.review_guides_enabled,
        );
        keep(
            &mut self.source_control_writer_model_selection,
            params.source_control_writer_model_selection,
        );
        keep(
            &mut self.text_generation_model_selection,
            params.text_generation_model_selection,
        );
        if let Some(style) = params.source_control_writing_style {
            let current = &mut self.source_control_writing_style;
            keep(&mut current.mode, style.mode);
            keep(
                &mut current.custom_instructions,
                style.custom_instructions.map(|text| text.trim().to_owned()),
            );
            keep(
                &mut current.follow_change_request_templates,
                style.follow_change_request_templates,
            );
        }
        keep(&mut self.ghq_clone_layout, params.ghq_clone_layout);
        keep(&mut self.maintenance, params.maintenance);
        keep(
            &mut self.sidebar_auto_done_on_merge,
            params.sidebar_auto_done_on_merge,
        );
        keep(
            &mut self.sidebar_auto_done_after_days,
            params.sidebar_auto_done_after_days,
        );
        if let Some(retention) = params.chat_retention {
            let current = &mut self.chat_retention;
            keep(
                &mut current.archive_after_days,
                retention.archive_after_days,
            );
            keep(&mut current.delete_after_days, retention.delete_after_days);
        }
        keep(
            &mut self.git.automatic_git_fetch_interval,
            params.automatic_git_fetch_interval,
        );
        if let Some(diff) = params.diff {
            self.diff.apply(diff);
        }
        keep(&mut self.git.default_auto_pull, params.default_auto_pull);
        if let Some(update) = params.project_auto_pull {
            self.git
                .update_project_override(update.project_id, |entry| {
                    entry.default_auto_pull = update.enabled;
                });
        }
        if let Some(update) = params.repository_defaults {
            self.git.apply_repository_defaults(update);
        }
        keep(&mut self.worktree_launch, params.worktree_launch);
        keep(&mut self.worktree_submodules, params.worktree_submodules);
    }
}

fn apply_chat_defaults(settings: &mut Settings, update: ChatDefaultsUpdate) {
    let (permission, follow_up, restart, launch) = if let Some(project_id) = &update.project_id {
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
}

impl GitSettings {
    pub fn update_project_override(
        &mut self,
        project_id: ProjectId,
        update: impl FnOnce(&mut ProjectSettingsOverride),
    ) {
        let entry = self
            .project_settings_overrides
            .entry(project_id.clone())
            .or_default();
        update(entry);
        if *entry == ProjectSettingsOverride::default() {
            self.project_settings_overrides.remove(&project_id);
        }
    }

    fn apply_repository_defaults(&mut self, update: RepositoryDefaultsUpdate) {
        if let Some(project_id) = update.project_id {
            self.update_project_override(project_id, |entry| {
                if let Some(method) = update.default_merge_method {
                    entry.default_merge_method = method;
                }
                if let Some(remove) = update.remove_agent_credits_on_merge {
                    entry.remove_agent_credits_on_merge = remove;
                }
            });
        } else {
            if let Some(method) = update.default_merge_method {
                self.default_merge_method = method.unwrap_or_default();
            }
            if let Some(remove) = update.remove_agent_credits_on_merge {
                self.remove_agent_credits_on_merge = remove.unwrap_or_default();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_auto_done_patches_merge_and_inactivity_independently() {
        let mut settings = Settings::default();
        let patch = |value| serde_json::from_value::<SettingsUpdateParams>(value).unwrap();
        settings.apply_preferences(patch(
            serde_json::json!({"sidebar_auto_done_on_merge": true}),
        ));
        for days in [1, 3, 7, 14, 30] {
            settings.apply_preferences(patch(
                serde_json::json!({"sidebar_auto_done_after_days": days}),
            ));
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["sidebar_auto_settle_after_days"], days);
            assert_eq!(saved["sidebar_auto_settle_on_merge"], true);
            settings = serde_json::from_value(saved).unwrap();
        }
        let disable = patch(serde_json::json!({"sidebar_auto_done_after_days": null}));
        settings.apply_preferences(patch(serde_json::to_value(disable).unwrap()));
        let saved = serde_json::to_value(settings).unwrap();
        assert!(saved["sidebar_auto_settle_after_days"].is_null());
        assert_eq!(saved["sidebar_auto_settle_on_merge"], true);
        for days in [0, 2, 31] {
            let invalid = serde_json::json!({"sidebar_auto_done_after_days": days});
            assert!(serde_json::from_value::<SettingsUpdateParams>(invalid.clone()).is_err());
            assert!(serde_json::from_value::<Settings>(invalid).is_err());
        }
    }

    #[test]
    fn chat_retention_archives_after_a_month_and_never_deletes_until_asked() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.chat_retention.archive_after_days, Some(30));
        assert_eq!(settings.chat_retention.delete_after_days, None);
        let patch = |value| {
            serde_json::from_value::<SettingsUpdateParams>(
                serde_json::json!({"chat_retention": value}),
            )
            .unwrap()
        };
        settings.apply_preferences(patch(serde_json::json!({"delete_after_days": 90})));
        settings.apply_preferences(patch(serde_json::json!({"archive_after_days": null})));
        let saved: Settings =
            serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert_eq!(saved.chat_retention.archive_after_days, None);
        assert_eq!(saved.chat_retention.delete_after_days, Some(90));
    }

    #[test]
    fn model_tier_patch_preserves_disjoint_preferences() {
        let mut agent: AgentSettings = serde_json::from_str(
            r#"{"agent_id":"codex","hidden_models":["older"],"model_order":["older","new"]}"#,
        )
        .unwrap();
        assert!(agent.more_models.is_empty());
        AgentModelPatch {
            model_tiers: BTreeMap::from([
                ("older".into(), ModelTier::More),
                ("new".into(), ModelTier::Off),
            ]),
            ..AgentModelPatch::default()
        }
        .apply(&mut agent);
        assert_eq!(agent.more_models, ["older"]);
        assert_eq!(agent.hidden_models, ["new"]);
        assert_eq!(agent.model_order, ["older", "new"]);
        AgentModelPatch {
            more_models: Some(vec!["older".into(), "new".into()]),
            model_tiers: BTreeMap::from([("older".into(), ModelTier::Main)]),
            ..AgentModelPatch::default()
        }
        .apply(&mut agent);
        assert!(agent.more_models.is_empty());
        assert_eq!(agent.hidden_models, ["new"]);
    }

    #[test]
    fn review_guides_are_opt_in_and_can_be_turned_off() {
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(!old.review_guides_enabled);
        for enabled in [true, false] {
            let patch: SettingsUpdateParams =
                serde_json::from_value(serde_json::json!({"review_guides_enabled":enabled}))
                    .unwrap();
            assert_eq!(patch.review_guides_enabled, Some(enabled));
        }
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "agents": [{ "agent_id": "codex", "binary_path": "/opt/codex" }]
        }))
        .unwrap();
        let codex = settings.agent("codex").unwrap();
        assert!(codex.enabled);
        assert_eq!(codex.binary(), Some("/opt/codex"));
        assert_eq!(settings.permission_mode(), PermissionMode::ApprovalRequired);
        assert_eq!(
            settings.git.automatic_git_fetch_interval,
            GitFetchInterval(30_000)
        );
        assert!(!settings.git.default_auto_pull);
        assert_eq!(settings.git.branch_naming_mode, BranchNamingMode::Static);
        assert_eq!(settings.git.branch_name_prefix, "s1code");
        assert!(settings.git.branch_name_instructions.is_empty());
        assert_eq!(
            settings.agent_or_default("claude"),
            AgentSettings::new("claude")
        );
    }

    #[test]
    fn upsert_drops_entries_back_at_defaults() {
        let mut settings = Settings::default();
        let mut claude = AgentSettings::new("claude");
        claude.enabled = false;
        settings.upsert(claude);
        assert_eq!(settings.agents.len(), 1);
        settings.upsert(AgentSettings::new("claude"));
        assert!(settings.agents.is_empty());
        let mut blank = AgentSettings::new("codex");
        blank.binary_path = Some("   ".into());
        assert_eq!(blank.binary(), None);
    }

    #[test]
    fn serialized_form_omits_unset_values() {
        let mut settings = Settings::default();
        settings.defaults.permission_mode = Some(PermissionMode::AutoAcceptEdits);
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "defaults": { "permission_mode": "auto-accept-edits" },
                "maintenance": {}
            })
        );
        assert_eq!(settings.follow_up(), FollowUp::Queue);
        assert_eq!(
            settings.maintenance.health_check_minutes(),
            HEALTH_CHECK_MINUTES
        );
    }

    #[test]
    fn git_settings_round_trip_with_disabled_fetch_and_project_overrides() {
        let value = serde_json::json!({
            "defaults": {},
            "maintenance": {},
            "automatic_git_fetch_interval": 0,
            "default_auto_pull": true,
            "project_settings_overrides": {
                "prj_disabled": { "default_auto_pull": false },
                "prj_enabled": { "default_auto_pull": true }
            },
            "branch_naming_mode": "custom",
            "branch_name_prefix": "",
            "branch_name_instructions": "Use the issue ID"
        });
        let mut settings: Settings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            settings.git.automatic_git_fetch_interval,
            GitFetchInterval(0)
        );
        assert_eq!(settings.git.branch_naming_mode, BranchNamingMode::Custom);
        assert!(settings.git.auto_pull(&ProjectId::from_raw("prj_inherits")));
        assert!(!settings.git.auto_pull(&ProjectId::from_raw("prj_disabled")));
        assert_eq!(serde_json::to_value(&settings).unwrap(), value);
        settings.git.default_auto_pull = false;
        assert!(settings.git.auto_pull(&ProjectId::from_raw("prj_enabled")));
        assert!(!settings.git.auto_pull(&ProjectId::from_raw("prj_inherits")));
    }

    #[test]
    fn branch_naming_mode_accepts_semantic_and_rejects_unknown_values() {
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "branch_naming_mode": "semantic"
        }))
        .unwrap();
        assert_eq!(settings.git.branch_naming_mode, BranchNamingMode::Semantic);
        assert!(
            serde_json::from_value::<Settings>(serde_json::json!({
                "branch_naming_mode": "unknown"
            }))
            .is_err()
        );
    }

    #[test]
    fn launch_changes_ignore_model_choices() {
        let base = AgentSettings::new("codex");
        let mut models = base.clone();
        models.default_model = Some("gpt-6.2-sol".into());
        models.hidden_models = vec!["gpt-5.6-luna".into()];
        assert!(!base.launch_differs(&models));
        let mut args = base.clone();
        args.launch_args = Some(" -c model=o3 ".into());
        assert!(base.launch_differs(&args));
        let mut blank = base.clone();
        blank.launch_args = Some("  ".into());
        assert!(!base.launch_differs(&blank));
        let mut manual = base.clone();
        manual.auto_compact = false;
        assert!(base.launch_differs(&manual));
    }

    #[test]
    fn auto_compact_defaults_on_and_round_trips_only_when_off() {
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "agents": [{ "agent_id": "claude" }]
        }))
        .unwrap();
        assert!(settings.agent("claude").unwrap().auto_compact);
        let mut off = AgentSettings::new("claude");
        off.auto_compact = false;
        assert!(!off.is_default());
        assert_eq!(
            serde_json::to_value(&off).unwrap(),
            serde_json::json!({ "agent_id": "claude", "enabled": true, "auto_compact": false })
        );
    }
}
