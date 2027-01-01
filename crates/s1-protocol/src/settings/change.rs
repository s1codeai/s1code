use std::collections::BTreeMap;

use super::{
    AgentModelPatch, AgentSettings, AutoDoneDays, BranchNamingUpdate, ChatDefaultsUpdate,
    ChatRetentionPatch, DEFAULT_BRANCH_NAME_PREFIX, GitFetchInterval, GitSettings,
    ProjectAutoPullUpdate, ProjectChatDefaults, ProjectSettingsOverride, ProviderInstance,
    ProviderInstanceMutation, ProviderInstancePatch, RepositoryDefaultsUpdate, Settings,
    SettingsUpdateParams, SourceControlWritingStylePatch, UsagePrice, environment_name, keep,
    trimmed,
};
use crate::ids::ProjectId;
use crate::model::AgentKind;
use crate::model_selection::ModelSelection;

fn has_control(value: &str) -> bool {
    value.chars().any(char::is_control)
}

fn trim_or_none(value: &mut Option<String>) {
    *value = trimmed(value.as_deref()).map(str::to_owned);
}

impl AgentSettings {
    pub fn normalized(mut self) -> Self {
        for value in [
            &mut self.binary_path,
            &mut self.home_dir,
            &mut self.launch_args,
            &mut self.default_model,
            &mut self.default_effort,
        ] {
            trim_or_none(value);
        }
        let mut custom: Vec<String> = Vec::new();
        for model in self.custom_models.drain(..) {
            let model = model.trim();
            if !custom.iter().any(|kept| kept == model) {
                custom.push(model.to_owned());
            }
        }
        self.custom_models = custom;
        for list in [
            &mut self.hidden_models,
            &mut self.more_models,
            &mut self.favorite_models,
        ] {
            list.sort();
            list.dedup();
        }
        self.more_models
            .retain(|id| self.hidden_models.binary_search(id).is_err());
        let mut seen = std::collections::BTreeSet::new();
        self.model_order.retain(|model| seen.insert(model.clone()));
        self.custom_model_names.retain(|id, name| {
            *name = name.trim().to_owned();
            !name.is_empty() && self.custom_models.contains(id)
        });
        self
    }
}

impl ProviderInstance {
    pub fn normalized(mut self) -> Self {
        let config = &mut self.config;
        for value in [
            &mut self.display_name,
            &mut config.binary_path,
            &mut config.home_path,
            &mut config.shadow_home_path,
            &mut config.launch_args,
        ] {
            trim_or_none(value);
        }
        self
    }
}

impl Settings {
    pub fn patched_agent(&self, patch: AgentModelPatch) -> AgentSettings {
        let mut agent = self
            .agent(&patch.agent_id)
            .cloned()
            .unwrap_or_else(|| AgentSettings::new(&patch.agent_id));
        patch.apply(&mut agent);
        agent.normalized()
    }

    pub fn put_agent(&mut self, agent: AgentSettings) {
        let mut agent = agent.normalized();
        if let Some(instance) = self.provider_instances.get_mut(&agent.agent_id) {
            instance.take_legacy_runtime(&mut agent);
        }
        self.upsert(agent);
    }

    pub fn patched_provider(
        &self,
        id: &str,
        driver: AgentKind,
        patch: ProviderInstancePatch,
    ) -> Result<ProviderInstance, &'static str> {
        let mut instance = match self.provider_instances.get(id) {
            Some(instance) if instance.driver != driver => return Err("driver"),
            Some(instance) => instance.clone(),
            None if driver.as_str() != id => return Err("instance_id"),
            None => {
                let mut instance = ProviderInstance::new(driver);
                instance.take_legacy_runtime(&mut self.agent_or_default(id));
                instance
            }
        };
        patch.apply(&mut instance);
        Ok(instance.normalized())
    }

    pub fn put_provider(&mut self, id: String, instance: ProviderInstance) {
        let mut agent = self
            .agent(&id)
            .cloned()
            .unwrap_or_else(|| AgentSettings::new(&id));
        ProviderInstance::new(instance.driver).take_legacy_runtime(&mut agent);
        self.upsert(agent);
        self.provider_instances.insert(id, instance);
    }

    pub fn remove_provider(&mut self, id: &str, built_in: bool) -> Result<(), &'static str> {
        if self.provider_instances.remove(id).is_none() {
            return Err("instance_id");
        }
        if !built_in {
            self.agents.retain(|agent| agent.agent_id != id);
            self.model_memory.forget_agent(id);
            if self.defaults.agent_id.as_deref() == Some(id) {
                self.defaults.agent_id = None;
            }
        }
        Ok(())
    }

    fn change_provider(&mut self, mutation: ProviderInstanceMutation) -> Result<(), &'static str> {
        match mutation {
            ProviderInstanceMutation::Patch {
                instance_id,
                driver,
                patch,
            } => {
                let instance = self.patched_provider(&instance_id, driver, patch)?;
                self.put_provider(instance_id, instance);
                Ok(())
            }
            ProviderInstanceMutation::Remove { instance_id } => {
                let built_in = self
                    .provider_instances
                    .get(&instance_id)
                    .is_some_and(|instance| instance.driver.as_str() == instance_id);
                self.remove_provider(&instance_id, built_in)
            }
            ProviderInstanceMutation::Create { .. } | ProviderInstanceMutation::Upsert { .. } => {
                Err("provider_instance_mutation")
            }
        }
    }

    fn change_prices(
        &mut self,
        prices: BTreeMap<String, Option<UsagePrice>>,
    ) -> Result<(), &'static str> {
        for (model, price) in prices {
            let model = model.trim();
            if model.is_empty() || model.len() > 512 || has_control(model) {
                return Err("usage_price_overrides");
            }
            if let Some(price) = price {
                self.usage_price_overrides.insert(model.to_owned(), price);
            } else {
                self.usage_price_overrides.remove(model);
            }
        }
        Ok(())
    }

    fn move_worktrees(&mut self, directory: &str) {
        let directory = directory.trim();
        if directory == self.worktrees_directory {
            return;
        }
        let previous = &mut self.previous_worktrees_directories;
        previous.retain(|old| old != directory);
        let old = std::mem::replace(&mut self.worktrees_directory, directory.to_owned());
        if !old.is_empty() && !previous.contains(&old) {
            previous.push(old);
        }
    }

    fn change_retention(&mut self, patch: ChatRetentionPatch) -> Result<(), &'static str> {
        for (field, days) in [
            ("archive_after_days", patch.archive_after_days),
            ("delete_after_days", patch.delete_after_days),
        ] {
            if days
                .flatten()
                .is_some_and(|days| !(1..=3650).contains(&days))
            {
                return Err(field);
            }
        }
        let current = &mut self.chat_retention;
        keep(&mut current.archive_after_days, patch.archive_after_days);
        keep(&mut current.delete_after_days, patch.delete_after_days);
        Ok(())
    }

    fn change_auto_done(&mut self, on_merge: Option<bool>, after: Option<Option<AutoDoneDays>>) {
        keep(&mut self.sidebar_auto_done_on_merge, on_merge);
        keep(&mut self.sidebar_auto_done_after_days, after);
    }

    fn place_projects(&mut self, path: &str) -> Result<(), &'static str> {
        if has_control(path) {
            return Err("add_project_base_directory");
        }
        path.trim().clone_into(&mut self.add_project_base_directory);
        Ok(())
    }

    fn change_writing(
        &mut self,
        style: Option<SourceControlWritingStylePatch>,
        commits: Option<Option<ModelSelection>>,
        titles: Option<Option<ModelSelection>>,
    ) {
        keep(&mut self.source_control_writer_model_selection, commits);
        keep(&mut self.text_generation_model_selection, titles);
        let Some(style) = style else {
            return;
        };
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

    pub fn apply(&mut self, params: SettingsUpdateParams) -> Result<(), &'static str> {
        let SettingsUpdateParams {
            browser,
            environment_name: name,
            remember_model,
            usage_price_overrides,
            defaults,
            chat_defaults,
            agents,
            agent_model_patch,
            provider_instance_mutation,
            maintenance,
            sidebar_auto_done_on_merge,
            sidebar_auto_done_after_days,
            chat_retention,
            automatic_git_fetch_interval,
            diff,
            default_auto_pull,
            project_auto_pull,
            repository_defaults,
            branch_naming,
            worktrees_directory,
            worktree_launch,
            worktree_cleanup,
            source_control_writing_style,
            source_control_writer_model_selection,
            text_generation_model_selection,
            work_model,
            review_guides_enabled,
            add_project_base_directory,
            ghq_clone_layout,
            worktree_submodules,
        } = params;
        if let Some(patch) = browser {
            self.browser.change(patch, None)?;
        }
        if let Some(name) = name {
            environment_name(&name)
                .ok_or("environment_name")?
                .clone_into(&mut self.environment_name);
        }
        self.change_prices(usage_price_overrides)?;
        if let Some(mutation) = provider_instance_mutation {
            self.change_provider(mutation)?;
        }
        keep(&mut self.defaults, defaults);
        if let Some(update) = chat_defaults {
            apply_chat_defaults(self, update);
        }
        for agent in agents {
            self.put_agent(agent);
        }
        if let Some(patch) = agent_model_patch {
            self.upsert(self.patched_agent(patch));
        }
        if let Some(update) = remember_model {
            self.model_memory
                .remember(update.selection, update.options_only);
        }
        if let Some(path) = add_project_base_directory {
            self.place_projects(&path)?;
        }
        if let Some(update) = branch_naming {
            self.git.apply_branch_naming(update)?;
        }
        if let Some(directory) = worktrees_directory {
            self.move_worktrees(&directory);
        }
        if let Some(rules) = worktree_cleanup {
            rules.check()?;
            self.worktree_cleanup = rules;
        }
        if let Some(retention) = chat_retention {
            self.change_retention(retention)?;
        }
        self.change_writing(
            source_control_writing_style,
            source_control_writer_model_selection,
            text_generation_model_selection,
        );
        if let Some(diff) = diff {
            self.diff.apply(diff);
        }
        if let Some(update) = repository_defaults {
            self.git.apply_repository_defaults(update);
        }
        self.git.change_pull(
            automatic_git_fetch_interval,
            default_auto_pull,
            project_auto_pull,
        );
        if let Some(change) = work_model {
            self.work_models.apply(change);
        }
        keep(&mut self.review_guides_enabled, review_guides_enabled);
        keep(&mut self.ghq_clone_layout, ghq_clone_layout);
        keep(&mut self.maintenance, maintenance);
        self.change_auto_done(sidebar_auto_done_on_merge, sidebar_auto_done_after_days);
        keep(&mut self.worktree_launch, worktree_launch);
        keep(&mut self.worktree_submodules, worktree_submodules);
        Ok(())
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
    fn change_pull(
        &mut self,
        interval: Option<GitFetchInterval>,
        default: Option<bool>,
        project: Option<ProjectAutoPullUpdate>,
    ) {
        keep(&mut self.automatic_git_fetch_interval, interval);
        keep(&mut self.default_auto_pull, default);
        if let Some(update) = project {
            self.update_project_override(update.project_id, |entry| {
                entry.default_auto_pull = update.enabled;
            });
        }
    }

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

    fn apply_branch_naming(&mut self, update: BranchNamingUpdate) -> Result<(), &'static str> {
        let trim = |value: Option<Option<String>>| {
            value.map(|value| value.map(|text| text.trim().to_owned()))
        };
        let (prefix, instructions) = (trim(update.prefix), trim(update.instructions));
        if prefix.iter().flatten().any(|text| has_control(text)) {
            return Err("branch_name_prefix");
        }
        if instructions
            .iter()
            .flatten()
            .any(|text| text.contains('\0'))
        {
            return Err("branch_name_instructions");
        }
        if let Some(project_id) = update.project_id {
            self.update_project_override(project_id, |entry| {
                keep(&mut entry.branch_naming_mode, update.mode);
                keep(&mut entry.branch_name_prefix, prefix);
                keep(&mut entry.branch_name_instructions, instructions);
            });
            return Ok(());
        }
        if let Some(mode) = update.mode {
            self.branch_naming_mode = mode.unwrap_or_default();
        }
        if let Some(prefix) = prefix {
            self.branch_name_prefix =
                prefix.unwrap_or_else(|| DEFAULT_BRANCH_NAME_PREFIX.to_owned());
        }
        if let Some(instructions) = instructions {
            self.branch_name_instructions = instructions.unwrap_or_default();
        }
        Ok(())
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
