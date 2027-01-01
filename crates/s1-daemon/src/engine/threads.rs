use std::path::{Path, PathBuf};
use std::sync::Arc;

use s1_protocol::checkpoint::{CheckpointRollbackParams, CheckpointRollbackResult};
use s1_protocol::context::ThreadContext;
use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::model::{Actor, CreationSource, ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::model_selection::{ModelMemoryUpdate, ModelSelection};
use s1_protocol::ops::{
    ThreadCreateParams, ThreadProvisionParams, ThreadUpdateParams, WorkspaceStrategy,
};
use s1_protocol::task::InteractionMode;
use s1_protocol::workbench::ThreadForkParams;
use s1_protocol::workstream::{Workstream, WorkstreamCreateParams, goal};
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::runtime::Command;
use crate::store::NewThread;
use crate::sync::LockExt;
use crate::workstream::asks;
use crate::workstream::folder::refused;
use crate::worktree::ThreadStart;

pub(crate) struct Caller {
    pub owner: String,
    pub session: Option<String>,
}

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
        self.store().thread_workspace(thread_id)
    }

    pub(crate) async fn discard_unused_side(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        let (_, _reservation) = self.reserve_thread(thread_id).await?;
        if self.store().discard_unused_side(thread_id)? {
            self.terminals.close_thread(thread_id);
            self.browsers.close_thread(thread_id);
            self.titles().cancel(thread_id);
            self.hub().publish_env(&EnvEvent::ThreadRemoved {
                thread_id: thread_id.clone(),
            });
        }
        Ok(())
    }

    pub(crate) async fn delete_thread(
        &self,
        thread_id: &ThreadId,
    ) -> Result<s1_protocol::worktree::ThreadDeleted, RpcError> {
        let chats = match self.store().thread(thread_id)?.workstream {
            Some(_) => self.store().project_chats(thread_id)?,
            None => Vec::new(),
        };
        for chat in &chats {
            if crate::store::setup_in_progress(&self.store().thread(chat)?) {
                return Err(ErrorCode::ThreadBusy.into());
            }
        }
        let deleted = self.delete_one_thread(thread_id, &chats).await?;
        for chat in &chats {
            if self.store().has_thread(chat)? {
                self.delete_one_thread(chat, &chats).await?;
            }
        }
        Ok(deleted)
    }

    async fn delete_one_thread(
        &self,
        thread_id: &ThreadId,
        leaving: &[ThreadId],
    ) -> Result<s1_protocol::worktree::ThreadDeleted, RpcError> {
        crate::workstream::drop_queued(self, thread_id)?;
        let thread = self.store().thread(thread_id)?;
        if crate::store::setup_in_progress(&thread) {
            return Err(ErrorCode::ThreadBusy.into());
        }
        for member in self.deleted_with(&thread)? {
            self.discard_queue(&member)?;
            self.stop_runtime(&member).await;
            self.terminals.close_thread(&member);
            self.browsers.close_thread(&member);
            self.titles().cancel(&member);
            self.store().delete_thread(&member)?;
            self.hub()
                .publish_env(&EnvEvent::ThreadRemoved { thread_id: member });
        }
        self.discard_queue(thread_id)?;
        self.stop_runtime(thread_id).await;
        self.terminals.close_thread(thread_id);
        self.browsers.close_thread(thread_id);
        let (_, _reservation) = self.reserve_thread(thread_id).await?;
        let thread = self.store().thread(thread_id)?;
        self.titles().cancel(thread_id);
        let children = self.store().delete_thread(thread_id)?;
        if thread.workstream.is_some() {
            crate::workstream::folder::Folder::of(&self.home(), thread_id).delete();
        }
        self.request_worktree_cleanup();
        self.clean_up_deleted_threads();
        self.hub().publish_env(&EnvEvent::ThreadRemoved {
            thread_id: thread_id.clone(),
        });
        if let Some(parent) = &thread.parent_thread_id {
            asks::read_again(self.store(), self.hub(), parent)?;
        }
        for child in children
            .into_iter()
            .filter(|child| !leaving.contains(child))
        {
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

    fn deleted_with(&self, thread: &ThreadSummary) -> Result<Vec<ThreadId>, RpcError> {
        if thread.archived {
            let mut members = self.store().descendants(&thread.thread_id)?;
            members.reverse();
            return Ok(members);
        }
        let sides = self.store().side_chats(&thread.thread_id)?;
        Ok(sides.into_iter().map(|side| side.thread_id).collect())
    }

    pub(super) fn leave_archived(&self, thread: &ThreadId) {
        self.terminals.close_thread(thread);
        self.browsers.close_thread(thread);
        self.reload(thread);
    }

    pub(crate) async fn launch_side(
        &self,
        params: s1_protocol::ops::SideLaunchParams,
    ) -> Result<ThreadSummary, RpcError> {
        let command = &params.command_id;
        let _guard = self.reserve_request(&format!("launch/{command}")).await;
        let (digest, session) = self.command_digest(command, &params.fork)?;
        let receipt = crate::store::Launch {
            command,
            digest,
            session: session.as_deref(),
            initial: None,
        };
        if let Some(thread) = self.store().launched(receipt)? {
            return Ok(thread);
        }
        self.fork_once(&params.fork, Some(receipt)).await
    }

    pub async fn fork_thread(&self, params: &ThreadForkParams) -> Result<ThreadSummary, RpcError> {
        self.fork_once(params, None).await
    }

    async fn fork_once(
        &self,
        params: &ThreadForkParams,
        launch: Option<crate::store::Launch<'_>>,
    ) -> Result<ThreadSummary, RpcError> {
        let (_, _reservation) = self.reserve_thread(&params.parent_thread_id).await?;
        self.thread_workspace(&params.parent_thread_id)?;
        let parent = self.store().thread(&params.parent_thread_id)?;
        if parent.creation_source == CreationSource::SideChat {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "side_chat_parent"));
        }
        if !self.store().has_user_message(&parent.thread_id)? {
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
        let source_run_id = self.store().last_run(&parent.thread_id)?;
        let thread = self.store().create_thread_at(
            NewThread {
                title,
                ..NewThread::child_of(&parent, Actor::User, CreationSource::SideChat)
            },
            at,
            parent.worktree_path.clone().filter(|path| !path.is_empty()),
            parent.branch.clone(),
            crate::store::BranchName::Final,
            crate::store::ThreadInitialization {
                launch,
                side: Some((&parent.thread_id, source_run_id)),
                ..Default::default()
            },
        )?;
        self.hub().thread_upserted(&thread);
        Ok(thread)
    }

    pub(super) fn valid_service_tier(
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
        let configured = self.settings().agent_or_default(agent_id).default_model;
        agent
            .chosen_model(model_id, configured.as_deref())
            .filter(|model| model.supports_tier(&tier))
            .map(|_| tier)
    }

    pub(crate) fn remember_thread_selection(&self, thread: &ThreadSummary, options_only: bool) {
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
        let marking = self.done_change(params, &before)?;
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
                if permission > parent.child_permission_cap()
                    || interaction > parent.interaction_mode
                {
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
            self.shared
                .update_thread(&patch, self.caller()?.session.as_deref())?
        };
        let thread = match marking {
            Some(done) => self.write_done(&thread, done)?,
            None => thread,
        };
        if thread.permission_mode != before.permission_mode {
            self.runtime(&params.thread_id).send(Command::ModeChanged);
        }
        if thread.interaction_mode != before.interaction_mode
            || thread.model_id != before.model_id
            || thread.effort != before.effort
            || thread.service_tier != before.service_tier
        {
            self.runtime(&params.thread_id).send(Command::Configure);
        }
        if thread.archived {
            self.terminals.close_thread(&thread.thread_id);
            self.browsers.close_thread(&thread.thread_id);
            if !before.archived {
                self.reload(&thread.thread_id);
                self.request_worktree_cleanup();
            }
        }
        self.hub().thread_upserted(&thread);
        if let Some(archived) = params.archived {
            self.cascade_archive(&params.thread_id, archived)?;
            asks::read_again(self.store(), self.hub(), &params.thread_id)?;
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
        for side in self.store().side_chats(parent)? {
            if side.archived == archived
                || (archived && self.running_children(&side.thread_id)? > 0)
            {
                continue;
            }
            let patch = ThreadUpdateParams {
                archived: Some(archived),
                ..ThreadUpdateParams::new(side.thread_id)
            };
            let side = self.shared.update_thread(&patch, None)?;
            if archived {
                self.leave_archived(&side.thread_id);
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
        self.create_in_place(plan, ThreadStart::default()).await
    }

    pub(crate) fn caller(&self) -> Result<Caller, RpcError> {
        let principal = crate::rpc::server::SETUP_OWNER
            .try_with(Clone::clone)
            .unwrap_or_else(|_| "local".into());
        let session = principal.strip_prefix("paired/").map(str::to_owned);
        let owner = match session.as_deref() {
            Some(id) => self
                .store()
                .command_owner(id, self.clock().now_ms())?
                .ok_or(ErrorCode::InsufficientScope)?,
            None => principal,
        };
        Ok(Caller { owner, session })
    }

    pub(crate) fn command_digest(
        &self,
        command: &ClientMsgId,
        payload: &impl serde::Serialize,
    ) -> Result<([u8; 32], Option<String>), RpcError> {
        use sha2::{Digest, Sha256};
        if command.as_str().is_empty() || command.as_str().len() > 256 {
            return Err(ErrorCode::InvalidParams.into());
        }
        let caller = self.caller()?;
        let digest = Sha256::digest(
            serde_json::to_vec(&(caller.owner, payload)).map_err(RpcError::internal)?,
        );
        Ok((digest.into(), caller.session))
    }

    pub(crate) async fn launch_thread(
        self: &Arc<Self>,
        params: s1_protocol::ops::ThreadLaunchParams,
    ) -> Result<ThreadSummary, RpcError> {
        let key = &params.command_id;
        let _guard = self.reserve_request(&format!("launch/{key}")).await;
        let provision = params.provision;
        let (digest, session) = self.command_digest(key, &provision)?;
        let initial = provision.initial_message.as_deref();
        if initial.is_some_and(|s| s.trim().is_empty()) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let receipt = crate::store::Launch {
            command: key,
            session: session.as_deref(),
            digest,
            initial,
        };
        if let Some(thread) = self.store().launched(receipt)? {
            return Ok(thread);
        }
        let plan = self.plan_thread(provision.create)?;
        let setup = plan.provisions_worktree();
        let thread = if setup {
            self.provision_with_receipt(plan.new, plan.strategy, None, Some(receipt))?
                .0
        } else {
            if plan.project.is_scratch() && initial.is_some() {
                return Err(ErrorCode::InvalidParams.into());
            }
            let start = ThreadStart {
                launch: Some(receipt),
                ..ThreadStart::default()
            };
            self.create_in_place(plan, start).await?
        };
        if let Some(text) = initial {
            if provision.generate_title {
                self.start_initial_title(
                    &thread.thread_id,
                    &ClientMsgId::initial(&thread.thread_id),
                    &thread.title,
                    text,
                    &[],
                );
            }
            if !setup {
                self.wake(&thread.thread_id);
            }
        }
        Ok(thread)
    }

    pub(crate) async fn create_workstream(
        self: &Arc<Self>,
        params: WorkstreamCreateParams,
    ) -> Result<ThreadSummary, RpcError> {
        let command = &params.command_id;
        let _guard = self.reserve_request(&format!("launch/{command}")).await;
        let asked = (
            &params.create,
            &params.look,
            &params.fallback_model,
            &params.goal,
        );
        let (digest, session) = match &params.opening {
            None => self.command_digest(command, &asked)?,
            Some(language) => self.command_digest(command, &(asked, language))?,
        };
        let receipt = crate::store::Launch {
            command,
            digest,
            session: session.as_deref(),
            initial: None,
        };
        if let Some(thread) = self.store().launched(receipt)? {
            return Ok(thread);
        }
        let plan = self.plan_thread(params.create)?;
        if !params.look.is_valid() || !matches!(plan.strategy, WorkspaceStrategy::Root { .. }) {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "workstream"));
        }
        let goal = goal(params.goal.as_deref().unwrap_or_default()).map_err(refused)?;
        let mut workstream = Workstream::new(params.look, plan.new.permission_mode);
        workstream.fallback_model = params.fallback_model;
        workstream.goal = goal;
        let opening = params.opening.map(|language| {
            crate::workstream::opening::text(
                &plan.new.title,
                workstream.goal.as_deref(),
                (!plan.project.is_scratch()).then_some(plan.project.workspace_root.as_str()),
                language,
            )
        });
        let start = ThreadStart {
            launch: Some(receipt),
            workstream: Some(&workstream),
            opening: opening.as_deref(),
        };
        let thread = self.create_in_place(plan, start).await?;
        let project = &thread.thread_id;
        crate::workstream::folder::Folder::of(&self.home(), project)
            .prepare()
            .map_err(RpcError::internal)?;
        crate::workstream::outside::seed(self, project)?;
        if opening.is_some() {
            self.wake(project);
        }
        Ok(self.store().thread(project)?)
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
        self.create_in_place(plan, ThreadStart::default()).await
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
        start: ThreadStart<'_>,
    ) -> Result<ThreadSummary, RpcError> {
        let ThreadPlan {
            project,
            new,
            strategy,
        } = plan;
        let (thread, prepared) = self
            .create_placed_thread(&project, &strategy, new, start)
            .await?;
        let seed = thread.title.clone();
        self.settle_thread_in(&project, thread, Some(prepared), &seed)
            .await
    }
}

#[cfg(test)]
mod tests {
    use s1_provider::{AgentRegistry, Env};

    use super::*;
    use crate::agent::launcher::Launcher;
    use crate::store::{BranchName, Launch, Store, ThreadInitialization, fixtures};

    #[tokio::test]
    async fn a_project_asked_for_before_openings_existed_is_found_again() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let launcher = Launcher::new(AgentRegistry::empty(), Env::new());
        let engine = Engine::new(store.clone(), Arc::new(launcher), "test");
        let place = store.create_project("/tmp/repo", "repo", None, 1).unwrap();
        let params = WorkstreamCreateParams {
            command_id: ClientMsgId::from_raw("one"),
            create: ThreadCreateParams {
                workspace_strategy: None,
                project_id: place.project_id.clone(),
                agent_id: "fake".into(),
                title: Some("Speed up launch".into()),
                permission_mode: None,
                model_id: None,
                effort: None,
                service_tier: None,
                interaction_mode: None,
            },
            look: Default::default(),
            fallback_model: None,
            goal: Some("Start in one second".into()),
            opening: None,
        };
        let older = (
            &params.create,
            &params.look,
            &params.fallback_model,
            &params.goal,
        );
        let (digest, session) = engine.command_digest(&params.command_id, &older).unwrap();
        let made = store
            .create_thread_at(
                fixtures::new_thread(place.project_id),
                1,
                None,
                None,
                BranchName::Final,
                ThreadInitialization {
                    launch: Some(Launch {
                        command: &params.command_id,
                        session: session.as_deref(),
                        digest,
                        initial: None,
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
        let again = engine.create_workstream(params.clone()).await.unwrap();
        assert_eq!(again.thread_id, made.thread_id);
        let opens = WorkstreamCreateParams {
            opening: Some(s1_protocol::workstream::InterfaceLanguage::English),
            ..params
        };
        assert!(engine.create_workstream(opens).await.is_err());
    }
}
