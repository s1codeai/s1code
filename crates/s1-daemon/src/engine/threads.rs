use std::path::{Path, PathBuf};
use std::sync::Arc;

use s1_protocol::checkpoint::{CheckpointRollbackParams, CheckpointRollbackResult};
use s1_protocol::context::ThreadContext;
use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::{Actor, CreationSource, ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::model_selection::{ModelMemoryUpdate, ModelSelection};
use s1_protocol::ops::{
    ThreadCreateParams, ThreadProvisionParams, ThreadUpdateParams, WorkspaceStrategy,
};
use s1_protocol::task::{InteractionMode, TransferKind};
use s1_protocol::workbench::ThreadForkParams;
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::runtime::Command;
use crate::store::{ContextTransfer, NewThread};
use crate::sync::LockExt;

struct ThreadPlan {
    project: ProjectSummary,
    new: NewThread,
    strategy: WorkspaceStrategy,
}

impl ThreadPlan {
    fn provisions_worktree(&self) -> bool {
        !self.project.is_scratch() && matches!(self.strategy, WorkspaceStrategy::Worktree { .. })
    }
}

impl Engine {
    pub(crate) fn thread_workspace(&self, thread_id: &ThreadId) -> Result<PathBuf, RpcError> {
        let thread = self.store().thread(thread_id)?;
        if thread.worktree_setup.is_some() {
            return Err(ErrorCode::ThreadBusy.into());
        }
        if thread.worktree_removed {
            return Err(RpcError::not_found("worktree", thread_id));
        }
        let project = self.store().project(&thread.project_id)?;
        match thread.worktree_path {
            Some(path) if !path.is_empty() => Ok(PathBuf::from(path)),
            _ => Ok(PathBuf::from(project.workspace_root)),
        }
    }

    fn side_chats(&self, parent: &ThreadId) -> Result<Vec<ThreadSummary>, RpcError> {
        Ok(self
            .store()
            .threads()?
            .into_iter()
            .filter(|t| {
                t.parent_thread_id.as_ref() == Some(parent)
                    && t.creation_source == CreationSource::SideChat
            })
            .collect())
    }

    pub(crate) async fn delete_thread(
        &self,
        thread_id: &ThreadId,
    ) -> Result<s1_protocol::worktree::ThreadDeleted, RpcError> {
        let thread = self.store().thread(thread_id)?;
        if crate::store::setup_in_progress(&thread) {
            return Err(ErrorCode::ThreadBusy.into());
        }
        for side in self.side_chats(thread_id)? {
            self.stop_runtime(&side.thread_id).await;
            self.terminals.close_thread(&side.thread_id);
            self.titles().cancel(&side.thread_id);
            self.store().delete_thread(&side.thread_id)?;
            self.hub().publish_env(&EnvEvent::ThreadRemoved {
                thread_id: side.thread_id,
            });
        }
        self.stop_runtime(thread_id).await;
        self.terminals.close_thread(thread_id);
        let (_, _reservation) = self.reserve_thread(thread_id).await?;
        let thread = self.store().thread(thread_id)?;
        self.titles().cancel(thread_id);
        let children = self.store().delete_thread(thread_id)?;
        self.request_worktree_cleanup();
        self.clean_up_checkpoints();
        self.hub().publish_env(&EnvEvent::ThreadRemoved {
            thread_id: thread_id.clone(),
        });
        for child in children {
            if let Ok(thread) = self.store().thread(&child) {
                self.hub().thread_upserted(&thread);
            }
        }
        let worktree_path = match thread.worktree_path {
            Some(path)
                if !thread.worktree_removed
                    && self.offer_worktree_after_delete(Path::new(&path)).await? =>
            {
                Some(path)
            }
            _ => None,
        };
        Ok(s1_protocol::worktree::ThreadDeleted { worktree_path })
    }

    pub async fn fork_thread(&self, params: &ThreadForkParams) -> Result<ThreadSummary, RpcError> {
        let (_, _reservation) = self.reserve_thread(&params.parent_thread_id).await?;
        self.thread_workspace(&params.parent_thread_id)?;
        let parent = self.store().thread(&params.parent_thread_id)?;
        if parent.creation_source == CreationSource::SideChat {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "side_chat_parent"));
        }
        let asked = self
            .store()
            .timeline(&parent.thread_id)?
            .iter()
            .any(|item| matches!(item.body, ItemBody::UserMsg { .. }));
        if !asked {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "no_user_message"));
        }
        if !self.launcher().is_enabled(&parent.agent_id) {
            return Err(RpcError::new(ErrorCode::AgentDisabled).with("agent_id", parent.agent_id));
        }
        let at = now_ms();
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();
        let thread = self.store().create_thread(
            NewThread {
                title,
                ..NewThread::child_of(&parent, Actor::User, CreationSource::SideChat)
            },
            at,
        )?;
        let thread = self.store().inherit_checkout(&thread.thread_id, &parent)?;
        let source_run_id = self.store().last_run(&parent.thread_id)?;
        self.store().insert_transfer(&ContextTransfer::pending(
            TransferKind::SideChat,
            &parent.thread_id,
            &thread.thread_id,
            source_run_id,
            Actor::User,
            at,
        ))?;
        self.hub().thread_upserted(&thread);
        Ok(thread)
    }

    fn valid_service_tier(
        &self,
        agent_id: &str,
        model_id: Option<&str>,
        tier: Option<String>,
    ) -> Option<String> {
        let tier = tier.filter(|tier| !tier.is_empty())?;
        let agent = self
            .agents()
            .into_iter()
            .find(|agent| agent.agent_id == agent_id)?;
        let model = match model_id.filter(|id| !id.is_empty()) {
            Some(id) => agent.models.iter().find(|model| model.model_id == id),
            None => {
                let configured = self.settings().agent_or_default(agent_id).default_model;
                agent
                    .models
                    .iter()
                    .find(|model| Some(&model.model_id) == configured.as_ref())
                    .or_else(|| {
                        agent
                            .models
                            .iter()
                            .find(|model| model.is_default && !model.hidden)
                    })
                    .or_else(|| agent.models.iter().find(|model| !model.hidden))
            }
        };
        model
            .filter(|model| model.supports_tier(&tier))
            .map(|_| tier)
    }

    fn remember_thread_selection(&self, thread: &ThreadSummary, options_only: bool) {
        let Some(agent) = self
            .agents()
            .into_iter()
            .find(|agent| agent.agent_id == thread.agent_id)
        else {
            return;
        };
        let _update = self.settings_updates.locked();
        let params = s1_protocol::settings::SettingsUpdateParams {
            remember_model: Some(ModelMemoryUpdate {
                selection: ModelSelection::from(thread).normalized(&agent),
                options_only,
            }),
            ..Default::default()
        };
        match self
            .launcher()
            .settings()
            .update(params, |id| id == agent.agent_id)
        {
            Ok(change) => {
                self.hub().publish_env(&EnvEvent::SettingsChanged {
                    settings: Box::new(change.settings),
                });
            }
            Err(error) => tracing::warn!(?error, "could not remember thread model selection"),
        };
    }

    pub(crate) async fn update_thread_and_remember(
        &self,
        params: &ThreadUpdateParams,
    ) -> Result<ThreadSummary, RpcError> {
        let remembers = params.model_id.is_some()
            || params.effort.is_some()
            || params.service_tier.is_some()
            || params.agent_id.is_some();
        let before = remembers
            .then(|| self.store().thread(&params.thread_id))
            .transpose()?;
        let thread = self.update_thread(params).await?;
        if let Some(before) = before {
            let options_only =
                before.agent_id == thread.agent_id && before.model_id == thread.model_id;
            self.remember_thread_selection(&thread, options_only);
        }
        Ok(thread)
    }

    pub async fn update_thread(
        &self,
        params: &ThreadUpdateParams,
    ) -> Result<ThreadSummary, RpcError> {
        let before = self.store().thread(&params.thread_id)?;
        if params.archived == Some(true) && !before.archived {
            let running = self.running_children(&params.thread_id)?;
            if running > 0 {
                return Err(RpcError::new(ErrorCode::HasRunningChildren)
                    .with("thread_id", params.thread_id.to_string())
                    .with("count", running));
            }
        }
        let agent_id = params.agent_id.as_deref().unwrap_or(&before.agent_id);
        if params.permission_mode.is_some()
            || params.interaction_mode.is_some()
            || agent_id != before.agent_id
        {
            let caps = self
                .launcher()
                .capabilities(agent_id)
                .ok_or_else(|| RpcError::new(ErrorCode::AgentNotFound))?;
            let permission = params.permission_mode.unwrap_or(before.permission_mode);
            let interaction = params.interaction_mode.unwrap_or(before.interaction_mode);
            if !caps.permission_modes.contains(&permission)
                || (interaction == s1_protocol::task::InteractionMode::Plan && !caps.plan)
            {
                return Err(RpcError::new(ErrorCode::InvalidParams));
            }
            if let Some(parent_id) = &before.parent_thread_id {
                let parent = self.store().thread(parent_id)?;
                if permission > parent.permission_mode || interaction > parent.interaction_mode {
                    return Err(RpcError::new(ErrorCode::InvalidParams));
                }
            }
        }
        let mut patch = params.clone();
        if patch.service_tier.is_some() {
            let model = patch.model_id.as_deref().or(before.model_id.as_deref());
            patch.service_tier = Some(
                self.valid_service_tier(agent_id, model, patch.service_tier)
                    .unwrap_or_default(),
            );
        }
        let thread = if agent_id != before.agent_id {
            if before.parent_thread_id.is_some() {
                return Err(RpcError::new(ErrorCode::InvalidParams));
            }
            if !self.launcher().is_enabled(agent_id) {
                return Err(RpcError::new(ErrorCode::AgentDisabled));
            }
            self.runtime(&params.thread_id).switch_agent(patch).await?
        } else {
            self.shared.update_thread(&patch)?
        };
        if let Some(mode) = params
            .permission_mode
            .filter(|mode| *mode != before.permission_mode)
        {
            self.runtime(&params.thread_id)
                .send(Command::ModeChanged(mode));
        }
        if thread.interaction_mode != before.interaction_mode {
            self.runtime(&params.thread_id)
                .send(Command::InteractionModeChanged(thread.interaction_mode));
        }
        if thread.model_id != before.model_id
            || thread.effort != before.effort
            || thread.service_tier != before.service_tier
        {
            self.runtime(&params.thread_id).send(Command::Configure);
        }
        if thread.archived {
            self.terminals.close_thread(&thread.thread_id);
            if !before.archived {
                self.reload(&thread.thread_id);
                self.request_worktree_cleanup();
            }
        }
        self.hub().thread_upserted(&thread);
        if let Some(archived) = params.archived {
            self.cascade_archive(&params.thread_id, archived)?;
            self.pr_watches.refresh();
        }
        Ok(thread)
    }

    pub fn running_children(&self, thread: &ThreadId) -> Result<usize, RpcError> {
        Ok(self
            .store()
            .tasks_for_parent(thread)?
            .iter()
            .filter(|task| task.child_thread_id.is_some() && !task.status.is_terminal())
            .count())
    }

    fn cascade_archive(&self, parent: &ThreadId, archived: bool) -> Result<(), RpcError> {
        for side in self.side_chats(parent)? {
            if side.archived == archived
                || (archived && self.running_children(&side.thread_id)? > 0)
            {
                continue;
            }
            let patch = ThreadUpdateParams {
                archived: Some(archived),
                ..ThreadUpdateParams::new(side.thread_id)
            };
            let side = self.shared.update_thread(&patch)?;
            if archived {
                self.terminals.close_thread(&side.thread_id);
                self.reload(&side.thread_id);
            }
            self.hub().thread_upserted(&side);
        }
        Ok(())
    }

    pub(crate) fn thread_context(&self, thread_id: &ThreadId) -> Result<ThreadContext, RpcError> {
        let report = self.store().context_report(thread_id)?;
        Ok(ThreadContext { report })
    }

    pub(crate) async fn roll_back(
        &self,
        params: CheckpointRollbackParams,
    ) -> Result<CheckpointRollbackResult, RpcError> {
        self.runtime(&params.thread_id).roll_back(params).await
    }

    pub(crate) async fn create_thread(
        self: &Arc<Self>,
        params: ThreadCreateParams,
    ) -> Result<ThreadSummary, RpcError> {
        let plan = self.plan_thread(params)?;
        if plan.provisions_worktree() {
            let (_, task) = self.begin_provision(plan.new, plan.strategy, None)?;
            return task
                .await
                .map_err(RpcError::internal)?
                .map_err(RpcError::from);
        }
        self.create_in_place(plan).await
    }

    pub(crate) async fn provision_thread(
        self: &Arc<Self>,
        params: ThreadProvisionParams,
    ) -> Result<ThreadSummary, RpcError> {
        let plan = self.plan_thread(params.create)?;
        if plan.provisions_worktree() {
            let initial = params.initial_message.as_deref();
            let (thread, _task) = self.begin_provision(plan.new, plan.strategy, initial)?;
            if params.generate_title
                && let Some(message) = initial
            {
                self.start_initial_title(
                    &thread.thread_id,
                    &ClientMsgId::initial(&thread.thread_id),
                    &thread.title,
                    message,
                    &[],
                );
            }
            return Ok(thread);
        }
        self.create_in_place(plan).await
    }

    fn plan_thread(&self, params: ThreadCreateParams) -> Result<ThreadPlan, RpcError> {
        if self.project_clones.running(&params.project_id) {
            return Err(RpcError::new(ErrorCode::CheckoutBusy).with("reason", "project_cloning"));
        }
        let project = self.store().project(&params.project_id)?;
        if !self.known_agent(&params.agent_id) {
            return Err(RpcError::new(ErrorCode::AgentNotFound).with("agent_id", params.agent_id));
        }
        if !self.shared.launcher.is_enabled(&params.agent_id) {
            return Err(RpcError::new(ErrorCode::AgentDisabled).with("agent_id", params.agent_id));
        }
        let settings = self.settings();
        let agent = settings.agent_or_default(&params.agent_id);
        let caps = self
            .launcher()
            .capabilities(&params.agent_id)
            .ok_or_else(|| RpcError::new(ErrorCode::AgentNotFound))?;
        if params
            .permission_mode
            .is_some_and(|mode| !caps.permission_modes.contains(&mode))
            || (params.interaction_mode == Some(InteractionMode::Plan) && !caps.plan)
        {
            return Err(RpcError::new(ErrorCode::InvalidParams));
        }
        let permission_mode = params
            .permission_mode
            .unwrap_or_else(|| caps.narrow(settings.project_permission_mode(&params.project_id)));
        let blank = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
        let strategy = params
            .workspace_strategy
            .unwrap_or(WorkspaceStrategy::Root { branch: None });
        let model_id = blank(params.model_id).or(agent.default_model);
        let effort = blank(params.effort.or(agent.default_effort));
        let service_tier =
            self.valid_service_tier(&params.agent_id, model_id.as_deref(), params.service_tier);
        let new = NewThread {
            project_id: params.project_id,
            parent_thread_id: None,
            title: params.title.unwrap_or_default(),
            agent_id: params.agent_id,
            model_id,
            effort,
            service_tier,
            permission_mode,
            interaction_mode: params.interaction_mode.unwrap_or_default(),
            created_by: Actor::default(),
            creation_source: CreationSource::default(),
        };
        Ok(ThreadPlan {
            project,
            new,
            strategy,
        })
    }

    async fn create_in_place(
        self: &Arc<Self>,
        plan: ThreadPlan,
    ) -> Result<ThreadSummary, RpcError> {
        let ThreadPlan {
            project,
            new,
            strategy,
        } = plan;
        let (thread, prepared) = self.create_thread_in(&project, &strategy, new).await?;
        let seed = thread.title.clone();
        self.settle_thread_in(&project, thread, Some(prepared), &seed)
            .await
    }
}
