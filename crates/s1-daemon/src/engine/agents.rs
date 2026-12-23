use std::path::{Path, PathBuf};
use std::sync::Arc;

use s1_protocol::acp_registry::{AcpRegistryCatalog, AcpRegistryPrepareParams, AcpRegistryResult};
use s1_protocol::event::EnvEvent;
use s1_protocol::model::{
    AgentInfo, AgentKind, AgentStatus, WorkspaceCatalog, WorkspaceCatalogParams, now_ms,
};
use s1_protocol::ops::{
    AgentRefreshParams, Empty, ProviderRefreshParams, UsageSummary, UsageSummaryParams,
};
use s1_protocol::settings::{ProviderInstanceMutation, Settings, SettingsUpdateParams};
use s1_protocol::terminal::{ProviderLoginParams, TerminalSummary};
use s1_protocol::{ErrorCode, RpcError};

use super::{AGENT_RECHECK_DELAY, Engine, blocking};
use crate::agent::launcher::{Check, Checks};
use crate::runtime::Command;
use crate::sync::LockExt;

impl Engine {
    pub(super) fn publish_agents(&self) {
        self.hub().publish_env(&EnvEvent::AgentsChanged {
            agents: self.agents(),
        });
    }

    fn apply_settings_change(
        self: &Arc<Self>,
        change: crate::settings::Change,
        checks_changed: bool,
    ) -> u64 {
        self.shared
            .fetches
            .set_interval(change.settings.git.automatic_git_fetch_interval);
        let seq = self.hub().publish_env(&EnvEvent::SettingsChanged {
            settings: Box::new(change.settings.clone()),
        });
        if !change.relaunch.is_empty() {
            for (id, handle) in self.live_runtimes() {
                match self.store().thread(&id) {
                    Ok(thread) if change.relaunch.contains(&thread.agent_id) => {
                        handle.send(Command::Reload);
                    }
                    Ok(_) => (),
                    Err(error) => tracing::warn!(%id, %error, "cannot check which agent to reload"),
                }
            }
            self.setup.invalidate_auth(&change.relaunch);
            for id in &change.relaunch {
                self.shared.launcher.forget(id);
            }
        }
        if change.catalog {
            self.publish_agents();
        }
        if change.cleanup {
            self.request_worktree_cleanup();
        }
        if change.maintenance {
            self.health_interval_changed.notify_one();
        }
        let recheck_all = checks_changed && change.settings.maintenance.agent_update_checks();
        if recheck_all {
            self.launcher().maintenance.reset_checks();
        }
        if recheck_all || !change.relaunch.is_empty() {
            let engine = self.clone();
            let ids = (!recheck_all).then_some(change.relaunch);
            tokio::spawn(async move {
                engine.run_provider_checks(ids).await;
            });
        }
        seq
    }

    pub fn agents(&self) -> Vec<s1_protocol::model::AgentInfo> {
        self.shared.launcher.agents()
    }

    pub(super) async fn run_provider_checks(&self, ids: Option<Vec<String>>) {
        let checks = self.launcher().check(ids, Check::Asked);
        self.publish_agents();
        self.publish_checks(checks, true).await;
    }

    async fn publish_checks(&self, mut checks: Checks, shown: bool) {
        let mut unpublished = false;
        while let Some(changed) = checks.next().await {
            unpublished = !(changed || shown);
            if !unpublished {
                self.publish_agents();
            }
        }
        if unpublished {
            self.publish_agents();
        }
    }

    pub async fn refresh_agents(&self) -> bool {
        self.run_provider_checks(None).await;
        self.agents_settled()
    }

    fn agents_settled(&self) -> bool {
        self.agents()
            .iter()
            .all(|a| a.status != AgentStatus::Checking)
    }

    pub fn spawn_agent_refresh(self: &Arc<Self>) {
        let engine = self.clone();
        tokio::spawn(async move {
            let mut settled = engine.refresh_agents().await;
            loop {
                let minutes = engine.settings().maintenance.health_check_minutes();
                if minutes == 0 {
                    engine.health_interval_changed.notified().await;
                    continue;
                }
                let delay = if settled {
                    std::time::Duration::from_secs(u64::from(minutes) * 60)
                } else {
                    AGENT_RECHECK_DELAY
                };
                tokio::select! {
                    biased;
                    _ = engine.health_interval_changed.notified() => {}
                    _ = tokio::time::sleep(delay) => {
                        let checks = engine.launcher().check(None, Check::Routine);
                        engine.publish_checks(checks, false).await;
                        settled = engine.agents_settled();
                    }
                }
            }
        });
    }

    pub(super) fn known_agent(&self, agent_id: &str) -> bool {
        self.shared.launcher.spec(agent_id).is_some()
    }

    pub(crate) async fn refresh_all_agents(
        &self,
        params: AgentRefreshParams,
    ) -> Result<Vec<AgentInfo>, RpcError> {
        if params.limits_only {
            let check = if params.setup {
                Check::Setup
            } else {
                Check::Limits {
                    fresh: params.fresh,
                }
            };
            let checks = self.launcher().check(None, check);
            self.publish_checks(checks, false).await;
        } else {
            self.reprobe_agent_catalogs().await;
        }
        Ok(self.agents())
    }

    pub(crate) async fn reprobe_agent_catalogs(&self) {
        self.launcher().maintenance.reset_checks();
        self.launcher().forget_catalogs();
        self.refresh_agents().await;
    }

    pub(crate) async fn refresh_provider(
        &self,
        params: ProviderRefreshParams,
    ) -> Result<Vec<AgentInfo>, RpcError> {
        if !self.known_agent(&params.instance_id) {
            return Err(
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", params.instance_id)
            );
        }
        self.launcher().maintenance.reset_checks();
        self.launcher().forget_catalogs();
        self.run_provider_checks(Some(self.sharing_credentials(&params.instance_id)))
            .await;
        Ok(self.agents())
    }

    pub(crate) async fn workspace_catalog(
        &self,
        params: WorkspaceCatalogParams,
    ) -> Result<WorkspaceCatalog, RpcError> {
        let spec = self
            .launcher()
            .spec(&params.agent_id)
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams))?;
        let can_delegate = self.mcp().endpoint().is_some()
            && match spec.kind {
                AgentKind::Claude
                | AgentKind::Codex
                | AgentKind::Grok
                | AgentKind::Pi
                | AgentKind::Opencode
                | AgentKind::Fake => true,
                AgentKind::Acp | AgentKind::Agy | AgentKind::Dsh => false,
            };
        let root = self.search_root(params.root)?;
        let catalog = self
            .launcher()
            .workspace_catalog(&params.agent_id, &root)
            .await
            .unwrap_or_default();
        Ok(WorkspaceCatalog {
            agent_id: params.agent_id,
            can_delegate,
            cwd: root.display().to_string(),
            checked_at: now_ms(),
            catalog,
        })
    }

    pub(crate) async fn update_settings(
        self: &Arc<Self>,
        params: SettingsUpdateParams,
    ) -> Result<Settings, RpcError> {
        self.save_settings(params)
            .await
            .map(|(settings, _)| settings)
    }

    pub(crate) async fn save_settings(
        self: &Arc<Self>,
        mut params: SettingsUpdateParams,
    ) -> Result<(Settings, u64), RpcError> {
        use s1_protocol::browser::BrowserPatch;
        self.attach_registry_launch(&mut params).await?;
        let removal = match params.browser.as_ref() {
            Some(BrowserPatch::RemoveProfile { id }) => {
                Some((id.clone(), self.browsers.reserve_profile(id).await?))
            }
            _other => None,
        };
        let projects = [
            if let Some(BrowserPatch::ProjectAccess { project_id, .. }) = &params.browser {
                Some(project_id)
            } else {
                None
            },
            params
                .chat_defaults
                .as_ref()
                .and_then(|update| update.project_id.as_ref()),
            params
                .project_auto_pull
                .as_ref()
                .map(|update| &update.project_id),
            params
                .repository_defaults
                .as_ref()
                .and_then(|update| update.project_id.as_ref()),
            params
                .branch_naming
                .as_ref()
                .and_then(|update| update.project_id.as_ref()),
        ];
        for id in projects.into_iter().flatten() {
            if self.store().project(id)?.is_scratch() {
                return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "project_id"));
            }
        }
        if let Some(update) = &mut params.remember_model {
            let agent = self
                .agents()
                .into_iter()
                .find(|agent| agent.agent_id == update.selection.agent_id)
                .ok_or_else(|| RpcError::new(ErrorCode::AgentNotFound))?;
            update.selection.options = update.selection.options.clone().normalized(
                agent
                    .models
                    .iter()
                    .find(|model| model.model_id == update.selection.model_id),
            );
        }
        let _update = self.settings_updates.locked();
        let checked = self.settings().maintenance.agent_update_checks();
        let change = self
            .shared
            .launcher
            .settings()
            .update(params, |id| self.launcher().registry().get(id).is_some())?;
        let settings = change.settings.clone();
        let seq = self.apply_settings_change(
            change,
            checked != settings.maintenance.agent_update_checks(),
        );
        self.browsers.apply_settings(&settings.browser);
        if let Some((id, _guard)) = removal {
            self.browsers.remove_profile_data(&self.home(), &id);
        }
        Ok((settings, seq))
    }

    async fn attach_registry_launch(
        &self,
        params: &mut SettingsUpdateParams,
    ) -> Result<(), RpcError> {
        if let Some(
            ProviderInstanceMutation::Create { instance, .. }
            | ProviderInstanceMutation::Upsert { instance, .. },
        ) = &mut params.provider_instance_mutation
            && let Some(registry) = &mut instance.acp_registry
        {
            registry.launch = Some(
                self.acp_registry
                    .prepared(&registry.target)
                    .await
                    .ok_or_else(|| {
                        RpcError::new(ErrorCode::InvalidParams).with("field", "acp_registry")
                    })?,
            );
        }
        Ok(())
    }

    pub(crate) async fn acp_registry_list(
        &self,
    ) -> Result<AcpRegistryResult<AcpRegistryCatalog>, RpcError> {
        Ok(self.acp_registry.list(self.launcher().env()).await)
    }

    pub(crate) async fn acp_registry_prepare(
        &self,
        params: AcpRegistryPrepareParams,
    ) -> Result<AcpRegistryResult<Empty>, RpcError> {
        let result = self
            .acp_registry
            .prepare(params, self.launcher().env())
            .await;
        Ok(result.map(|()| Empty {}))
    }

    pub(crate) async fn provider_login(
        &self,
        params: ProviderLoginParams,
    ) -> Result<TerminalSummary, RpcError> {
        let command = self.launcher().login(&params.instance_id).await?;
        let cwd = s1_provider::shell_env::home_from_env(self.launcher().env())
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| self.home());
        let terminals = self.terminals.clone();
        blocking(move || terminals.open_login(&cwd, &command, params.cols, params.rows)).await?
    }

    pub(crate) async fn usage_summary(
        &self,
        params: UsageSummaryParams,
    ) -> Result<UsageSummary, RpcError> {
        let home = self.home();
        let roots = crate::usage::logs::roots(self.launcher());
        let rates = self.usage_rates(&home).await;
        let request = crate::usage::logs::SummaryRequest {
            params,
            home,
            roots,
            rates,
            scanner: self.usage_scanner.clone(),
            launcher: self.shared.launcher.clone(),
            store: self.shared.store.clone(),
            overrides: self.settings().usage_price_overrides,
        };
        let summary = tokio::task::spawn_blocking(move || request.run())
            .await
            .map_err(|_| RpcError::new(ErrorCode::Internal))??;
        Ok(summary)
    }

    async fn usage_rates(&self, home: &Path) -> Arc<crate::usage::pricing::Table> {
        if crate::engine::configured_home(home).is_none() || self.only_fake_agents() {
            Arc::new(crate::usage::pricing::Table::default())
        } else {
            self.usage_pricing.rates(home).await
        }
    }

    fn only_fake_agents(&self) -> bool {
        self.launcher()
            .registry()
            .specs()
            .iter()
            .all(|spec| spec.kind == AgentKind::Fake)
    }
}
