use s1_protocol::model_selection::{ModelMemoryUpdate, ModelSelection};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ClientMsgId, RequestId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::{
    Actor, AgentStatus, CreationSource, ProjectSummary, ThreadStatus, ThreadSummary, Timestamp,
    now_ms,
};
use s1_protocol::ops::{
    AgentList, AgentRefresh, AgentWorkspaceCatalog, DaemonInfo, DaemonInfoGet, EditorList,
    EditorOpen, Empty, EnvSnapshot, GitCommitsList, GitDiffGet, GitRefsList, GitStatusRefresh,
    GitSummaryGet, Hello, HelloParams, HelloResult, MessageAccepted, MessageSend,
    PermissionResolve, ProjectCreate, ProjectEnsureScratch, ProjectRemove, ProjectUpdate,
    ProjectWorktreeRefsGet, ProviderRefresh, QuestionAnswer, RunCancel, SettingsGet,
    SettingsUpdate, ThreadContextGet, ThreadCreate, ThreadDelete, ThreadFork, ThreadUpdate,
    ThreadUpdateParams, ToolOutputImageRead, WorkspaceEntriesList, WorkspaceFileRead,
    WorkspaceImageRead, WorkspaceSearchQuery, WorkspaceStrategy,
};
use s1_protocol::permission::Decision;
use s1_protocol::rpc::{Op, Request};
use s1_protocol::settings::Settings;
use s1_protocol::task::{TransferKind, TransferStatus};
use s1_protocol::terminal::{
    ProviderLogin, TerminalClose, TerminalList, TerminalOpen, TerminalResize, TerminalWrite,
};
use s1_protocol::version::PROTOCOL_VERSION;
use s1_protocol::workbench::ThreadForkParams;
use s1_protocol::workbench::WorkspaceSearchRoot;
use s1_protocol::{ErrorCode, RpcError};
use serde_json::Value;

use crate::clock::Clock;
use crate::hub::Hub;
use crate::launcher::Launcher;
use crate::runtime::{self, Command, RuntimeHandle, Shared};
use crate::store::{
    ContextTransfer, Enqueued, NewMessage, NewThread, PermissionStatus, RecoveryReport, Store,
};

const AGENT_RECHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Clone, Debug, Default)]
pub struct DaemonPaths {
    pub home: PathBuf,
    pub socket: PathBuf,
    pub database: PathBuf,
    pub log: Option<PathBuf>,
}

pub struct Engine {
    shared: Shared,
    clock: Clock,
    name: String,
    started_at: Timestamp,
    paths: Mutex<DaemonPaths>,
    health_interval_changed: tokio::sync::Notify,
    settings_updates: Mutex<()>,
    acp_registry: crate::acp_registry::Registry,
    usage_scanner: Arc<Mutex<crate::usage_logs::Scanner>>,
    usage_pricing: Arc<tokio::sync::Mutex<crate::usage_pricing::Pricing>>,
    terminals: Arc<crate::terminal::Terminals>,
    pub(crate) worktree_cleanup_requested: Arc<tokio::sync::Notify>,
    pub(crate) manual_worktree_cleanup:
        Mutex<Option<tokio::sync::mpsc::Sender<crate::worktree_cleanup::CleanupRequest>>>,
    pub(crate) disk_pressure: Mutex<Option<s1_protocol::worktree::WorktreeDiskPressure>>,
    pub(crate) worktree_sizes: Arc<crate::worktree_cleanup::WorktreeSizes>,
    pub(crate) worktree_setups:
        Mutex<std::collections::HashMap<ThreadId, tokio::sync::watch::Sender<bool>>>,
    pub(crate) worktree_sweep: tokio::sync::Mutex<()>,
}

impl Engine {
    pub fn new(store: Arc<Store>, launcher: Arc<Launcher>, name: &str) -> Arc<Self> {
        Self::with_clock(store, launcher, name, Clock::default())
    }

    pub fn with_clock(
        store: Arc<Store>,
        launcher: Arc<Launcher>,
        name: &str,
        clock: Clock,
    ) -> Arc<Self> {
        let hub = Arc::new(Hub::new());
        let worktree_cleanup_requested = Arc::new(tokio::sync::Notify::new());
        let worktree_sizes = Arc::new(crate::worktree_cleanup::WorktreeSizes::default());
        let registry_home = launcher.settings().path().and_then(Path::parent);
        let acp_registry = crate::acp_registry::Registry::new(registry_home);
        #[cfg(feature = "fake-agent")]
        let acp_registry = match std::env::var_os("S1_TEST_ACP_REGISTRY_EXECUTABLE") {
            Some(path) => acp_registry.with_fixture(PathBuf::from(path)),
            None => acp_registry,
        };
        Arc::new_cyclic(|engine| Self {
            shared: Shared {
                engine: engine.clone(),
                store,
                hub: hub.clone(),
                launcher,
                mcp: Arc::new(crate::mcp::Mcp::with_clock(clock)),
                runtimes: Arc::default(),
                checkpoints: Arc::new(crate::checkpoint::Checkpoints::with_hub(hub)),
                checkout_reservations: Arc::default(),
                worktree_cleanup_requested: worktree_cleanup_requested.clone(),
                worktree_sizes: worktree_sizes.clone(),
            },
            clock,
            name: name.to_owned(),
            started_at: now_ms(),
            paths: Mutex::new(DaemonPaths::default()),
            health_interval_changed: tokio::sync::Notify::new(),
            settings_updates: Mutex::default(),
            acp_registry,
            usage_scanner: Arc::default(),
            usage_pricing: Arc::default(),
            terminals: Arc::default(),
            worktree_cleanup_requested,
            manual_worktree_cleanup: Mutex::default(),
            worktree_sizes,
            disk_pressure: Mutex::default(),
            worktree_setups: Mutex::default(),
            worktree_sweep: tokio::sync::Mutex::default(),
        })
    }

    pub(crate) fn checkout_lock(&self, path: &Path) -> Arc<tokio::sync::Mutex<()>> {
        self.shared.checkout_lock(path)
    }

    pub(crate) async fn reserve_thread(
        &self,
        thread: &ThreadId,
    ) -> crate::store::StoreResult<(PathBuf, tokio::sync::OwnedMutexGuard<()>)> {
        self.shared.reserve_thread(thread).await
    }

    pub(crate) async fn reserve_request(&self, command: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.shared.reserve_request(command).await
    }

    pub(crate) fn runtime_shared(&self) -> &Shared {
        &self.shared
    }

    pub fn clock(&self) -> Clock {
        self.clock
    }

    pub fn set_paths(&self, paths: DaemonPaths) {
        self.shared.mcp.attachments.set_home(paths.home.clone());
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = paths;
    }

    pub fn settings(&self) -> Settings {
        self.shared.launcher.settings().get()
    }

    pub fn daemon_info(&self) -> DaemonInfo {
        let paths = self.paths.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let text = |p: &Path| p.display().to_string();
        DaemonInfo {
            daemon_name: self.name.clone(),
            daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
            protocol: PROTOCOL_VERSION,
            pid: std::process::id(),
            started_at: self.started_at,
            home: text(&paths.home),
            socket: text(&paths.socket),
            settings_path: self
                .shared
                .launcher
                .settings()
                .path()
                .map(text)
                .unwrap_or_default(),
            database_path: text(&paths.database),
            log_path: paths.log.as_deref().map(text),
            shell_path: self.shared.launcher.env().get("PATH").cloned(),
        }
    }

    fn live_runtimes(&self) -> Vec<(ThreadId, RuntimeHandle)> {
        self.shared
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(id, h)| (id.clone(), h.clone()))
            .collect()
    }

    async fn stop_runtime(&self, thread: &ThreadId) {
        let handle = self
            .shared
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(thread);
        if let Some(handle) = handle {
            handle.shutdown().await;
        }
    }

    fn publish_agents(&self) {
        self.hub().publish_env(&EnvEvent::AgentsChanged {
            agents: self.agents(),
        });
    }

    fn apply_settings_change(self: &Arc<Self>, change: crate::settings::Change) {
        self.hub().publish_env(&EnvEvent::SettingsChanged {
            settings: change.settings.clone(),
        });
        let threads = self.store().threads().unwrap_or_default();
        for (id, handle) in self.live_runtimes() {
            let agent = threads
                .iter()
                .find(|t| t.thread_id == id)
                .map(|t| t.agent_id.as_str());
            if agent.is_some_and(|a| change.relaunch.iter().any(|r| r == a)) {
                handle.send(Command::Reload);
            }
        }
        for id in &change.relaunch {
            self.shared.launcher.forget(id);
        }
        self.publish_agents();
        if change.cleanup {
            self.request_worktree_cleanup();
        }
        if change.maintenance {
            self.health_interval_changed.notify_one();
        }
        if !change.relaunch.is_empty() {
            let engine = self.clone();
            let ids = change.relaunch.clone();
            tokio::spawn(async move {
                engine.run_provider_checks(Some(ids)).await;
            });
        }
    }

    pub fn mcp(&self) -> &Arc<crate::mcp::Mcp> {
        &self.shared.mcp
    }

    pub async fn start_mcp(self: &Arc<Self>) -> std::io::Result<String> {
        crate::mcp::start(self).await
    }

    pub fn notices(&self) -> &crate::mcp::Notices {
        &self.shared.mcp.notices
    }

    pub fn home(&self) -> PathBuf {
        self.paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .home
            .clone()
    }

    pub fn wake(&self, thread: &ThreadId) {
        self.runtime(thread).send(Command::Wake);
    }

    pub fn interrupt(&self, thread: &ThreadId) {
        self.runtime(thread).send(Command::Cancel);
    }

    pub async fn answer_question(
        &self,
        thread: &ThreadId,
        request_id: RequestId,
        answers: std::collections::BTreeMap<String, Vec<String>>,
    ) -> Result<(), RpcError> {
        self.runtime(thread)
            .answer_question(request_id, answers)
            .await
    }

    pub fn reload(&self, thread: &ThreadId) {
        self.runtime(thread).send(Command::Reload);
    }

    pub fn steer_queued(&self, thread: &ThreadId, queued: &s1_protocol::ids::TurnId) {
        self.runtime(thread).send(Command::Steer(queued.clone()));
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.shared.store
    }

    pub fn launcher(&self) -> &Arc<Launcher> {
        &self.shared.launcher
    }

    pub fn terminals(&self) -> &Arc<crate::terminal::Terminals> {
        &self.terminals
    }

    pub fn hub(&self) -> &Arc<Hub> {
        &self.shared.hub
    }

    pub fn recover(&self) -> Result<RecoveryReport, RpcError> {
        let report = self.store().reconcile(now_ms())?;
        self.resume_checkpoints()?;
        for thread in self.store().threads()? {
            if self.store().queue_len(&thread.thread_id)? > 0 {
                self.runtime(&thread.thread_id).send(Command::Wake);
            }
        }
        Ok(report)
    }

    pub fn checkpoints(&self) -> &Arc<crate::checkpoint::Checkpoints> {
        &self.shared.checkpoints
    }

    fn checkpoint_range(
        &self,
        params: &s1_protocol::workbench::GitDiffParams,
    ) -> Result<Option<(String, String)>, RpcError> {
        use s1_protocol::checkpoint::CheckpointStatus;
        use s1_protocol::workbench::DiffScope;
        if !matches!(params.scope, DiffScope::Turn | DiffScope::Thread) {
            return Ok(None);
        }
        let saved = self.store().checkpoints(&params.thread_id)?;
        let ready = |ordinal: u32| {
            saved
                .iter()
                .any(|c| c.ordinal == ordinal && c.status == CheckpointStatus::Ready)
        };
        let target = match &params.turn_id {
            Some(turn) => saved.iter().find(|c| c.turn_id.as_ref() == Some(turn)),
            None => saved.iter().rfind(|c| c.turn_id.is_some()),
        }
        .filter(|c| c.status == CheckpointStatus::Ready)
        .ok_or_else(crate::git::missing_checkpoint)?;
        let from = match params.scope {
            DiffScope::Turn => target.ordinal.saturating_sub(1),
            _ => 0,
        };
        if target.ordinal == 0 || !ready(from) {
            return Err(crate::git::missing_checkpoint());
        }
        Ok(Some((
            crate::checkpoint::checkpoint_ref(&params.thread_id, from),
            crate::checkpoint::checkpoint_ref(&params.thread_id, target.ordinal),
        )))
    }

    fn resume_checkpoints(&self) -> Result<(), RpcError> {
        self.clean_up_checkpoints();
        for turn in self.store().turns_missing_checkpoints()? {
            let (thread_id, _) = self.store().turn_ordinal(&turn)?;
            let thread = self.store().thread(&thread_id)?;
            let project = self.store().project(&thread.project_id)?;
            let cwd = PathBuf::from(thread.worktree_path.unwrap_or(project.workspace_root));
            self.shared
                .checkpoints
                .spawn_capture(self.shared.store.clone(), turn, cwd);
        }
        Ok(())
    }

    fn runtime(&self, thread: &ThreadId) -> RuntimeHandle {
        runtime::handle(&self.shared, thread)
    }

    pub async fn shutdown(&self) {
        self.terminals.close_all();
        let handles: Vec<RuntimeHandle> = self
            .shared
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .map(|(_, h)| h)
            .collect();
        for handle in handles {
            handle.shutdown().await;
        }
        self.shared.launcher.shutdown().await;
    }

    pub fn hello(&self, params: HelloParams) -> Result<HelloResult, RpcError> {
        Ok(HelloResult {
            version: PROTOCOL_VERSION.negotiate(params.version)?,
            daemon_name: self.name.clone(),
            daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
        })
    }

    pub fn env_snapshot(&self, env_seq: u64) -> Result<EnvSnapshot, RpcError> {
        Ok(EnvSnapshot {
            env_seq,
            projects: self.store().projects()?,
            threads: self.store().threads()?,
            permissions: self.store().pending_permissions()?,
            agents: self.agents(),
            settings: self.settings(),
            worktree_cleanup: self.store().last_worktree_cleanup()?.map(Box::new),
            worktree_disk_pressure: self
                .disk_pressure
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
                .map(Box::new),
        })
    }

    pub fn agents(&self) -> Vec<s1_protocol::model::AgentInfo> {
        self.shared.launcher.agents()
    }

    async fn run_provider_checks(&self, ids: Option<Vec<String>>) {
        let probes = self.launcher().refresh_only(ids);
        self.publish_agents();
        probes.await;
        self.publish_agents();
    }

    pub async fn refresh_agents(&self) -> bool {
        self.run_provider_checks(None).await;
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
                        settled = engine.refresh_agents().await;
                    }
                }
            }
        });
    }

    pub async fn ensure_scratch_project(&self) -> Result<ProjectSummary, RpcError> {
        let ensured = crate::scratch::ensure_project(self.store(), &self.home(), now_ms()).await?;
        if ensured.changed {
            self.hub().publish_env(&EnvEvent::ProjectUpserted {
                project: ensured.project.clone(),
            });
        }
        Ok(ensured.project)
    }

    pub async fn place_in_scratch(
        &self,
        project: &ProjectSummary,
        thread: &ThreadId,
        seed: &str,
    ) -> Result<ThreadSummary, RpcError> {
        let placed = crate::scratch::thread_folder(
            Path::new(&project.workspace_root),
            seed,
            thread,
            now_ms(),
        )
        .await;
        match placed {
            Ok(folder) => Ok(self
                .store()
                .set_worktree(thread, &folder.to_string_lossy(), None)?),
            Err(err) => {
                if let Err(cleanup) = self.store().delete_thread(thread) {
                    tracing::warn!(%thread, "discarding the unplaced scratch thread failed: {cleanup}");
                }
                Err(err.into())
            }
        }
    }

    fn known_agent(&self, agent_id: &str) -> bool {
        self.shared.launcher.spec(agent_id).is_some()
    }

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

    fn path_env(&self) -> Option<&str> {
        self.shared.launcher.env().get("PATH").map(String::as_str)
    }

    pub(crate) fn git_at(&self, root: &Path) -> crate::git::Git {
        crate::git::Git::new(root, self.path_env())
    }

    fn thread_git(&self, thread_id: &ThreadId) -> Result<crate::git::Git, RpcError> {
        Ok(self.git_at(&self.thread_workspace(thread_id)?))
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

    async fn delete_thread(
        &self,
        thread_id: &ThreadId,
    ) -> Result<s1_protocol::worktree::ThreadDeleted, RpcError> {
        let thread = self.store().thread(thread_id)?;
        if thread.worktree_setup.is_some_and(|stage| {
            thread.worktree_path.is_some()
                || !matches!(
                    stage,
                    s1_protocol::worktree::WorktreeSetup::Failed
                        | s1_protocol::worktree::WorktreeSetup::Cancelled
                )
        }) {
            return Err(ErrorCode::ThreadBusy.into());
        }
        for side in self.side_chats(thread_id)? {
            self.stop_runtime(&side.thread_id).await;
            self.terminals.close_thread(&side.thread_id);
            self.store().delete_thread(&side.thread_id)?;
            self.hub().publish_env(&EnvEvent::ThreadRemoved {
                thread_id: side.thread_id,
            });
        }
        self.stop_runtime(thread_id).await;
        self.terminals.close_thread(thread_id);
        let (_, _reservation) = self.reserve_thread(thread_id).await?;
        let thread = self.store().thread(thread_id)?;
        let children = self.store().delete_thread(thread_id)?;
        self.request_worktree_cleanup();
        self.clean_up_checkpoints();
        self.hub().publish_env(&EnvEvent::ThreadRemoved {
            thread_id: thread_id.clone(),
        });
        for child in children {
            if let Ok(thread) = self.store().thread(&child) {
                self.hub().publish_env(&EnvEvent::ThreadUpserted {
                    thread: Box::new(thread),
                });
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

    fn clean_up_checkpoints(&self) {
        let checkpoints = Arc::clone(&self.shared.checkpoints);
        let store = Arc::clone(&self.shared.store);
        tokio::spawn(async move { checkpoints.clean_up(&store).await });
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
                project_id: parent.project_id.clone(),
                parent_thread_id: Some(parent.thread_id.clone()),
                title,
                agent_id: parent.agent_id.clone(),
                model_id: parent.model_id.clone(),
                effort: parent.effort.clone(),
                service_tier: parent.service_tier.clone(),
                permission_mode: parent.permission_mode,
                interaction_mode: parent.interaction_mode,
                created_by: Actor::User,
                creation_source: CreationSource::SideChat,
            },
            at,
        )?;
        let thread = match parent.worktree_path.as_deref().filter(|p| !p.is_empty()) {
            Some(path) => {
                self.store()
                    .set_worktree(&thread.thread_id, path, parent.branch.as_deref())?
            }
            None => {
                self.store()
                    .set_branch(&thread.thread_id, parent.branch.as_deref())?;
                self.store().thread(&thread.thread_id)?
            }
        };
        let source_run_id = self
            .store()
            .runs(&parent.thread_id)?
            .last()
            .map(|run| run.turn_id.clone());
        self.store().insert_transfer(&ContextTransfer {
            transfer_id: crate::mcp::tools::transfer::transfer_id(
                TransferKind::SideChat,
                &parent.thread_id,
                &thread.thread_id,
            ),
            kind: TransferKind::SideChat,
            source_thread_id: parent.thread_id.clone(),
            target_thread_id: thread.thread_id.clone(),
            source_run_id,
            status: TransferStatus::Pending,
            error: None,
            created_by: Actor::User,
            created_at: at,
            updated_at: at,
        })?;
        self.hub().publish_env(&EnvEvent::ThreadUpserted {
            thread: Box::new(thread.clone()),
        });
        Ok(thread)
    }

    pub async fn handle(self: &Arc<Self>, request: &Request) -> Result<Value, RpcError> {
        use s1_protocol::ops::{AcpRegistryList, AcpRegistryPrepare};
        use s1_protocol::settings::ProviderInstanceMutation;

        match request.op.as_str() {
            AcpRegistryList::NAME => {
                request.params::<AcpRegistryList>()?;
                to_value(Ok(self.acp_registry.list(self.launcher().env()).await))
            }
            AcpRegistryPrepare::NAME => {
                let params = request.params::<AcpRegistryPrepare>()?;
                let result = self
                    .acp_registry
                    .prepare(params, self.launcher().env())
                    .await;
                to_value(Ok(result.map(|()| Empty {})))
            }
            Hello::NAME => to_value(self.hello(request.params::<Hello>()?)),
            AgentList::NAME => to_value(Ok(self.agents())),
            AgentRefresh::NAME => {
                request.params::<AgentRefresh>()?;
                self.launcher().forget_catalogs();
                self.refresh_agents().await;
                to_value(Ok(self.agents()))
            }
            ProviderRefresh::NAME => {
                let params = request.params::<ProviderRefresh>()?;
                if !self.known_agent(&params.instance_id) {
                    return Err(RpcError::new(ErrorCode::AgentNotFound)
                        .with("agent_id", params.instance_id));
                }
                self.launcher().forget_catalogs();
                self.run_provider_checks(Some(vec![params.instance_id]))
                    .await;
                to_value(Ok(self.agents()))
            }
            AgentWorkspaceCatalog::NAME => {
                let params = request.params::<AgentWorkspaceCatalog>()?;
                if self.launcher().spec(&params.agent_id).is_none() {
                    return Err(RpcError::new(ErrorCode::InvalidParams));
                }
                let root = match params.root {
                    WorkspaceSearchRoot::ThreadId(id) => self.thread_workspace(&id)?,
                    WorkspaceSearchRoot::ProjectId(id) => {
                        PathBuf::from(self.store().project(&id)?.workspace_root)
                    }
                };
                let catalog = self
                    .launcher()
                    .workspace_catalog(&params.agent_id, &root)
                    .await
                    .unwrap_or_default();
                to_value(Ok(s1_protocol::model::WorkspaceCatalog {
                    agent_id: params.agent_id,
                    cwd: root.display().to_string(),
                    checked_at: s1_protocol::model::now_ms(),
                    catalog,
                }))
            }
            SettingsGet::NAME => to_value(Ok(self.settings())),
            SettingsUpdate::NAME => {
                let mut params = request.params::<SettingsUpdate>()?;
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
                                RpcError::new(ErrorCode::InvalidParams)
                                    .with("field", "acp_registry")
                            })?,
                    );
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
                let memory_only = params.remember_model.is_some()
                    && params
                        == s1_protocol::settings::SettingsUpdateParams {
                            remember_model: params.remember_model.clone(),
                            ..Default::default()
                        };
                let _update = self
                    .settings_updates
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let change = self
                    .shared
                    .launcher
                    .settings()
                    .update(params, |id| self.launcher().registry().get(id).is_some())?;
                let settings = change.settings.clone();
                if memory_only {
                    self.hub().publish_env(&EnvEvent::SettingsChanged {
                        settings: settings.clone(),
                    });
                } else {
                    self.apply_settings_change(change);
                }
                to_value(Ok(settings))
            }
            DaemonInfoGet::NAME => to_value(Ok(self.daemon_info())),
            ThreadDelete::NAME => {
                let params = request.params::<ThreadDelete>()?;
                to_value(self.delete_thread(&params.thread_id).await)
            }
            ProjectUpdate::NAME => {
                let params = request.params::<ProjectUpdate>()?;
                let name = params.name.as_deref().map(str::trim);
                if name.is_some_and(str::is_empty) {
                    return Err(RpcError::invalid_params("name is empty"));
                }
                if name.is_some() && self.store().project(&params.project_id)?.is_scratch() {
                    return Err(scratch_refused());
                }
                if let Some(agent) = params.default_agent_id.as_deref().filter(|a| !a.is_empty())
                    && !self.known_agent(agent)
                {
                    return Err(RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent));
                }
                let project = self.store().update_project(
                    &params.project_id,
                    name,
                    params.default_agent_id.as_deref(),
                    now_ms(),
                )?;
                self.hub().publish_env(&EnvEvent::ProjectUpserted {
                    project: project.clone(),
                });
                to_value(Ok(project))
            }
            ProjectRemove::NAME => {
                let params = request.params::<ProjectRemove>()?;
                if self.store().project(&params.project_id)?.is_scratch() {
                    return Err(scratch_refused());
                }
                if self.store().threads()?.iter().any(|thread| {
                    thread.project_id == params.project_id && thread.worktree_setup.is_some()
                }) {
                    return Err(ErrorCode::ThreadBusy.into());
                }
                let threads: Vec<ThreadId> = self
                    .store()
                    .threads()?
                    .into_iter()
                    .filter(|t| t.project_id == params.project_id)
                    .map(|t| t.thread_id)
                    .collect();
                for thread in &threads {
                    self.stop_runtime(thread).await;
                    self.terminals.close_thread(thread);
                }
                self.store().remove_project(&params.project_id)?;
                self.clean_up_checkpoints();
                self.hub().publish_env(&EnvEvent::ProjectRemoved {
                    project_id: params.project_id,
                });
                to_value(Ok(Empty {}))
            }
            WorkspaceEntriesList::NAME => {
                let params = request.params::<WorkspaceEntriesList>()?;
                let root = self.thread_workspace(&params.thread_id)?;
                to_value(crate::files::entries(&root, &params.dir, &self.git_at(&root)).await)
            }
            WorkspaceSearchQuery::NAME => {
                let params = request.params::<WorkspaceSearchQuery>()?;
                let root = match params.root {
                    WorkspaceSearchRoot::ThreadId(id) => self.thread_workspace(&id)?,
                    WorkspaceSearchRoot::ProjectId(id) => {
                        PathBuf::from(self.store().project(&id)?.workspace_root)
                    }
                };
                let git = self.git_at(&root);
                to_value(
                    crate::files::search(&root, &params.query, params.limit, &git, params.kind)
                        .await,
                )
            }
            s1_protocol::ops::UsageSummaryGet::NAME => {
                let params = request.params::<s1_protocol::ops::UsageSummaryGet>()?;
                let home = self
                    .paths
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .home
                    .clone();
                let roots = crate::usage_logs::roots(self.launcher());
                let rates = if home.as_os_str().is_empty()
                    || self
                        .launcher()
                        .registry()
                        .specs()
                        .iter()
                        .all(|spec| spec.kind == s1_protocol::model::AgentKind::Fake)
                {
                    Arc::new(crate::usage_pricing::Table::default())
                } else {
                    crate::usage_pricing::Pricing::rates(self.usage_pricing.clone(), &home).await
                };
                let scanner = self.usage_scanner.clone();
                let launcher = self.shared.launcher.clone();
                let store = self.shared.store.clone();
                let overrides = self.settings().usage_price_overrides;
                let summary = tokio::task::spawn_blocking(move || {
                    let oldest = s1_protocol::model::now_ms() - 372 * 86_400_000;
                    let history_since = params.history_since.map(|at| at.max(oldest));
                    let mut summary = crate::usage_logs::Summary::new(params.since, history_since);
                    if params.bucket_starts.len() <= 100 && params.history_starts.len() <= 371 {
                        summary =
                            summary.with_boundaries(params.bucket_starts, params.history_starts);
                    }
                    store.add_usage(summary.scan_since(), |at, agent, model, session, usage| {
                        use s1_protocol::model::AgentKind;
                        let kind = launcher.registry().get(&agent).map(|spec| &spec.kind);
                        if kind == Some(&AgentKind::Fake) || agent == "fake" {
                            return;
                        }
                        let local = kind.and_then(crate::usage_logs::Source::for_kind).is_some()
                            || matches!(agent.as_str(), "claude" | "codex" | "agy");
                        let estimate = if local {
                            Default::default()
                        } else {
                            summary.add_session(at, &agent, &session);
                            rates.estimate(
                                &overrides,
                                model.as_deref(),
                                None,
                                Default::default(),
                                &usage,
                            )
                        };
                        summary.add(at, &agent, model.as_deref(), &usage, estimate, local);
                    })?;
                    if !roots.is_empty() {
                        let mut scanner = scanner.lock().unwrap_or_else(|e| e.into_inner());
                        scanner.set_home(&home);
                        scanner.add(&roots, &rates, &overrides, &mut summary);
                    }
                    Ok::<_, crate::store::StoreError>(summary.finish())
                })
                .await
                .map_err(|_| RpcError::new(ErrorCode::Internal))??;
                to_value(Ok(summary))
            }
            ThreadContextGet::NAME => {
                let params = request.params::<ThreadContextGet>()?;
                let report = self.store().context_report(&params.thread_id)?;
                to_value(Ok(s1_protocol::context::ThreadContext { report }))
            }
            s1_protocol::ops::ThreadMoveToWorktree::NAME => {
                let params = request.params::<s1_protocol::ops::ThreadMoveToWorktree>()?;
                to_value(
                    self.move_to_worktree(params, crate::workspace::MoveOrigin::Client)
                        .await,
                )
            }
            s1_protocol::ops::WorktreeList::NAME => {
                request.params::<s1_protocol::ops::WorktreeList>()?;
                to_value(self.managed_worktrees().await)
            }
            s1_protocol::ops::WorktreeRefresh::NAME => {
                request.params::<s1_protocol::ops::WorktreeRefresh>()?;
                self.worktree_sizes.clear();
                to_value(self.managed_worktrees().await)
            }
            s1_protocol::ops::WorktreeRemove::NAME => {
                let params = request.params::<s1_protocol::ops::WorktreeRemove>()?;
                to_value(self.remove_managed_worktree(Path::new(&params.path)).await)
            }
            s1_protocol::ops::WorktreeRestore::NAME => {
                let params = request.params::<s1_protocol::ops::WorktreeRestore>()?;
                self.restore_worktree(&params.thread_id).await?;
                to_value(Ok(Empty {}))
            }
            s1_protocol::ops::WorktreeBulkPreview::NAME => {
                let params = request.params::<s1_protocol::ops::WorktreeBulkPreview>()?;
                to_value(self.preview_bulk_worktree_removal(&params.project_id).await)
            }
            s1_protocol::ops::WorktreeBulkRemove::NAME => {
                let params = request.params::<s1_protocol::ops::WorktreeBulkRemove>()?;
                to_value(self.remove_previewed_worktrees(params).await)
            }
            s1_protocol::ops::WorktreeClearCaches::NAME => {
                let params = request.params::<s1_protocol::ops::WorktreeClearCaches>()?;
                to_value(self.clear_worktree_caches(params).await)
            }
            s1_protocol::ops::WorktreeCleanup::NAME => {
                request.params::<s1_protocol::ops::WorktreeCleanup>()?;
                to_value(self.run_manual_worktree_cleanup().await)
            }
            GitStatusRefresh::NAME => {
                let params = request.params::<GitStatusRefresh>()?;
                let path = self.shared.checkout_path(&params.thread_id)?;
                let thread = self.store().thread(&params.thread_id)?;
                if (thread.worktree_removed
                    || thread.worktree_path.is_some() && !path.join(".git").exists())
                    && let Ok(_guard) = self.checkout_lock(&path).try_lock_owned()
                    && let Err(error) = self.reconcile_worktree(&params.thread_id).await
                {
                    if error.code == ErrorCode::WorktreeUnavailable {
                        return to_value(Ok(Option::<s1_protocol::model::GitStatus>::None));
                    }
                    return Err(error);
                }
                to_value(crate::git::status::refresh_thread(&self.shared, &params.thread_id).await)
            }
            s1_protocol::ops::GitActionInfoGet::NAME => {
                let params = request.params::<s1_protocol::ops::GitActionInfoGet>()?;
                to_value(self.git_action_info(&params.thread_id).await)
            }
            s1_protocol::ops::GitCommitCreate::NAME => {
                let params = request.params::<s1_protocol::ops::GitCommitCreate>()?;
                to_value(self.commit_checkout(params).await)
            }
            s1_protocol::ops::GitCommitMessageGenerate::NAME => {
                let params = request.params::<s1_protocol::ops::GitCommitMessageGenerate>()?;
                to_value(self.generate_commit_message(params).await)
            }
            s1_protocol::ops::GitPush::NAME => {
                let params = request.params::<s1_protocol::ops::GitPush>()?;
                to_value(self.push_checkout(params).await)
            }
            s1_protocol::ops::GitPull::NAME => {
                let params = request.params::<s1_protocol::ops::GitPull>()?;
                self.pull_checkout(&params.thread_id).await?;
                to_value(Ok(Empty {}))
            }
            GitSummaryGet::NAME => {
                let params = request.params::<GitSummaryGet>()?;
                to_value(self.thread_git(&params.thread_id)?.summary().await)
            }
            GitDiffGet::NAME => {
                let params = request.params::<GitDiffGet>()?;
                let checkpoints = self.checkpoint_range(&params)?;
                to_value(
                    self.thread_git(&params.thread_id)?
                        .diff(&params, checkpoints)
                        .await,
                )
            }
            s1_protocol::ops::CheckpointRollback::NAME => {
                let params = request.params::<s1_protocol::ops::CheckpointRollback>()?;
                to_value(self.runtime(&params.thread_id).roll_back(params).await)
            }
            ProjectWorktreeRefsGet::NAME => {
                let params = request.params::<ProjectWorktreeRefsGet>()?;
                let project = self.store().project(&params.project_id)?;
                let mut refs = if project.is_scratch() {
                    Default::default()
                } else {
                    self.git_at(Path::new(&project.workspace_root))
                        .project_worktree_refs()
                        .await?
                };
                for thread in self
                    .store()
                    .threads()?
                    .into_iter()
                    .filter(|thread| thread.project_id == project.project_id)
                {
                    if let Some(path) = thread.worktree_path
                        && let Ok(real) = Path::new(&path).canonicalize()
                        && let Some(real) = real.to_str()
                        && path != real
                        && refs
                            .worktree_paths
                            .iter()
                            .any(|registered| registered == real)
                    {
                        refs.worktree_aliases.insert(path, real.to_owned());
                    }
                }
                to_value(Ok(refs))
            }
            GitRefsList::NAME => {
                let params = request.params::<GitRefsList>()?;
                to_value(self.thread_git(&params.thread_id)?.refs().await)
            }
            GitCommitsList::NAME => {
                let params = request.params::<GitCommitsList>()?;
                let git = self.thread_git(&params.thread_id)?;
                to_value(git.commits(params.base.as_deref()).await)
            }
            EditorList::NAME => {
                request.params::<EditorList>()?;
                to_value(Ok(crate::editors::Locator::system(self.path_env()).list()))
            }
            EditorOpen::NAME => {
                let params = request.params::<EditorOpen>()?;
                let root = self.thread_workspace(&params.thread_id)?;
                let file = params
                    .path
                    .as_deref()
                    .filter(|path| !path.is_empty())
                    .map(|path| crate::files::resolve(&root, path))
                    .transpose()?;
                let locator = crate::editors::Locator::system(self.path_env());
                let launch = crate::editors::launch_for(
                    &locator,
                    params.editor,
                    &root,
                    file.as_deref(),
                    params.line,
                )?;
                crate::editors::spawn(launch, self.path_env(), params.editor)?;
                to_value(Ok(Empty {}))
            }
            ThreadFork::NAME => {
                let params = request.params::<ThreadFork>()?;
                to_value(self.fork_thread(&params).await)
            }
            WorkspaceFileRead::NAME => {
                let params = request.params::<WorkspaceFileRead>()?;
                let root = self.thread_workspace(&params.thread_id)?;
                to_value(crate::files::read(&root, &params.path))
            }
            WorkspaceImageRead::NAME => {
                let params = request.params::<WorkspaceImageRead>()?;
                let root = self.thread_workspace(&params.thread_id)?;
                to_value(crate::files::read_image(&root, &params.path))
            }
            ToolOutputImageRead::NAME => {
                let params = request.params::<ToolOutputImageRead>()?;
                let store = self.shared.store.clone();
                tokio::task::spawn_blocking(move || {
                    to_value(crate::tool_images::read(&store, &params))
                })
                .await
                .map_err(RpcError::internal)?
            }
            ProviderLogin::NAME => {
                let params = request.params::<ProviderLogin>()?;
                let command = self.launcher().login(&params.instance_id)?;
                let cwd = self
                    .launcher()
                    .env()
                    .get("HOME")
                    .map(PathBuf::from)
                    .filter(|path| path.is_dir())
                    .unwrap_or_else(|| self.home());
                let terminals = self.terminals.clone();
                tokio::task::spawn_blocking(move || {
                    to_value(terminals.open_login(&cwd, &command, params.cols, params.rows))
                })
                .await
                .map_err(RpcError::internal)?
            }
            TerminalOpen::NAME => {
                let params = request.params::<TerminalOpen>()?;
                let (_, _reservation) = self.reserve_thread(&params.thread_id).await?;
                if self
                    .store()
                    .thread(&params.thread_id)?
                    .worktree_path
                    .is_some()
                {
                    self.restore_reserved_worktree(&params.thread_id, false)
                        .await?;
                }
                let cwd = self.thread_workspace(&params.thread_id)?;
                to_value(self.terminals.open(
                    params.thread_id,
                    &cwd,
                    self.shared.launcher.env(),
                    params.cols,
                    params.rows,
                ))
            }
            TerminalList::NAME => {
                let params = request.params::<TerminalList>()?;
                self.store().thread(&params.thread_id)?;
                let terminals = self.terminals.clone();
                let list = tokio::task::spawn_blocking(move || terminals.list(&params.thread_id))
                    .await
                    .map_err(RpcError::internal)?;
                to_value(Ok(list))
            }
            TerminalWrite::NAME => {
                let params = request.params::<TerminalWrite>()?;
                let terminals = self.terminals.clone();
                tokio::task::spawn_blocking(move || {
                    terminals.write(&params.terminal_id, &params.data)
                })
                .await
                .map_err(RpcError::internal)??;
                to_value(Ok(Empty {}))
            }
            TerminalResize::NAME => {
                let params = request.params::<TerminalResize>()?;
                self.terminals
                    .resize(&params.terminal_id, params.cols, params.rows)?;
                to_value(Ok(Empty {}))
            }
            TerminalClose::NAME => {
                let params = request.params::<TerminalClose>()?;
                self.terminals.close(&params.terminal_id)?;
                to_value(Ok(Empty {}))
            }
            ProjectCreate::NAME => {
                let params = request.params::<ProjectCreate>()?;
                let root = canonical_dir(&params.workspace_root)?;
                let name = params.name.unwrap_or_else(|| {
                    Path::new(&root)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.clone())
                });
                let project = self.store().create_project(
                    &root,
                    &name,
                    params.default_agent_id.as_deref(),
                    now_ms(),
                )?;
                self.hub().publish_env(&EnvEvent::ProjectUpserted {
                    project: project.clone(),
                });
                to_value(Ok(project))
            }
            ProjectEnsureScratch::NAME => {
                request.params::<ProjectEnsureScratch>()?;
                to_value(self.ensure_scratch_project().await)
            }
            s1_protocol::ops::WorktreeSetupCancel::NAME => {
                self.cancel_setup(
                    &request
                        .params::<s1_protocol::ops::WorktreeSetupCancel>()?
                        .thread_id,
                )?;
                to_value(Ok(Empty {}))
            }
            s1_protocol::ops::WorktreeSetupRetry::NAME
            | s1_protocol::ops::WorktreeSetupLocal::NAME => {
                self.resume_setup(
                    &request
                        .params::<s1_protocol::ops::WorktreeSetupRetry>()?
                        .thread_id,
                    request.op == s1_protocol::ops::WorktreeSetupLocal::NAME,
                )
                .await?;
                to_value(Ok(Empty {}))
            }
            ThreadCreate::NAME | s1_protocol::ops::ThreadProvision::NAME => {
                let params = request.params::<ThreadCreate>()?;
                let project = self.store().project(&params.project_id)?;
                if !self.known_agent(&params.agent_id) {
                    return Err(
                        RpcError::new(ErrorCode::AgentNotFound).with("agent_id", params.agent_id)
                    );
                }
                if !self.shared.launcher.is_enabled(&params.agent_id) {
                    return Err(
                        RpcError::new(ErrorCode::AgentDisabled).with("agent_id", params.agent_id)
                    );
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
                    || (params.interaction_mode == Some(s1_protocol::task::InteractionMode::Plan)
                        && !caps.plan)
                {
                    return Err(RpcError::new(ErrorCode::InvalidParams));
                }
                let permission_mode = params
                    .permission_mode
                    .unwrap_or_else(|| caps.narrow(settings.permission_mode()));
                let blank = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
                let strategy = params
                    .workspace_strategy
                    .unwrap_or(WorkspaceStrategy::Root { branch: None });
                let model_id = blank(params.model_id).or(agent.default_model);
                let effort = blank(params.effort.or(agent.default_effort));
                let service_tier = self.valid_service_tier(
                    &params.agent_id,
                    model_id.as_deref(),
                    params.service_tier,
                );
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
                    created_by: Default::default(),
                    creation_source: Default::default(),
                };
                if !project.is_scratch() && matches!(strategy, WorkspaceStrategy::Worktree { .. }) {
                    let initial = if request.op == s1_protocol::ops::ThreadProvision::NAME {
                        request
                            .params::<s1_protocol::ops::ThreadProvision>()?
                            .initial_message
                    } else {
                        None
                    };
                    let (thread, task) = self.begin_provision(new, strategy, initial.as_deref())?;
                    if request.op == s1_protocol::ops::ThreadProvision::NAME {
                        return to_value(Ok(thread));
                    }
                    return to_value(
                        task.await
                            .map_err(RpcError::internal)?
                            .map_err(RpcError::from),
                    );
                }
                let prepared = self.prepare_workspace(&project, &strategy).await?;
                let thread = match prepared.record(self, new, now_ms()) {
                    Ok(thread) => thread,
                    Err(err) => {
                        prepared.rollback(self).await;
                        return Err(err.into());
                    }
                };
                prepared.release(self).await;
                let thread = if project.is_scratch() {
                    let seed = thread.title.clone();
                    self.place_in_scratch(&project, &thread.thread_id, &seed)
                        .await?
                } else {
                    thread
                };
                self.hub().publish_env(&EnvEvent::ThreadUpserted {
                    thread: Box::new(thread.clone()),
                });
                to_value(Ok(thread))
            }
            ThreadUpdate::NAME => {
                let params = request.params::<ThreadUpdate>()?;
                let remembers = params.model_id.is_some()
                    || params.effort.is_some()
                    || params.service_tier.is_some()
                    || params.agent_id.is_some();
                let before = remembers
                    .then(|| self.store().thread(&params.thread_id))
                    .transpose()?;
                let thread = self.update_thread(&params).await?;
                if let Some(before) = before {
                    let options_only =
                        before.agent_id == thread.agent_id && before.model_id == thread.model_id;
                    self.remember_thread_selection(&thread, options_only);
                }
                to_value(Ok(thread))
            }
            MessageSend::NAME => {
                let params = request.params::<MessageSend>()?;
                if params.fresh_context
                    && !self
                        .store()
                        .pending_transfers_into(&params.thread_id)?
                        .is_empty()
                {
                    return Err(RpcError::new(ErrorCode::ContextTransferPending)
                        .with("thread_id", params.thread_id.to_string()));
                }
                let (accepted, _) = self
                    .enqueue_for_delivery(
                        &params.thread_id,
                        &params.client_msg_id,
                        NewMessage {
                            fresh_context: params.fresh_context,
                            context: params.context,
                            ..NewMessage::text(params.text)
                        },
                    )
                    .await?;
                self.wake(&params.thread_id);
                to_value(Ok(accepted))
            }
            RunCancel::NAME => {
                let params = request.params::<RunCancel>()?;
                self.store().thread(&params.thread_id)?;
                self.stop_run(&params.thread_id)?;
                to_value(Ok(Empty {}))
            }
            QuestionAnswer::NAME => {
                let params = request.params::<QuestionAnswer>()?;
                self.store().thread(&params.thread_id)?;
                self.runtime(&params.thread_id)
                    .answer_question(params.request_id, params.answers)
                    .await?;
                to_value(Ok(Empty {}))
            }
            PermissionResolve::NAME => {
                let params = request.params::<PermissionResolve>()?;
                self.resolve_permission(params.request_id, params.decision, None)
                    .await?;
                to_value(Ok(Empty {}))
            }
            other => Err(RpcError::new(ErrorCode::UnknownOp).with("op", other)),
        }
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
        let _update = self
            .settings_updates
            .lock()
            .unwrap_or_else(|e| e.into_inner());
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
                    settings: change.settings,
                });
            }
            Err(error) => tracing::warn!(?error, "could not remember thread model selection"),
        };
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
            self.store().update_thread(&patch, now_ms())?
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
        self.hub().publish_env(&EnvEvent::ThreadUpserted {
            thread: Box::new(thread.clone()),
        });
        if let Some(archived) = params.archived {
            self.cascade_archive(&params.thread_id, archived)?;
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
                thread_id: side.thread_id,
                title: None,
                permission_mode: None,
                model_id: None,
                effort: None,
                service_tier: None,
                agent_id: None,
                archived: Some(archived),
                interaction_mode: None,
                pinned: None,
            };
            let side = self.store().update_thread(&patch, now_ms())?;
            if archived {
                self.terminals.close_thread(&side.thread_id);
                self.reload(&side.thread_id);
            }
            self.hub().publish_env(&EnvEvent::ThreadUpserted {
                thread: Box::new(side),
            });
        }
        Ok(())
    }

    pub(crate) fn mutate_queue(
        &self,
        thread: &ThreadId,
        mutation: crate::store::QueueMutation<'_>,
    ) -> crate::store::StoreResult<usize> {
        let (count, update) = self.store().mutate_queue(thread, mutation)?;
        if let Some((seq, event)) = update {
            self.hub().publish_thread(thread, seq, &event);
        }
        Ok(count)
    }

    pub fn send_message(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
    ) -> Result<MessageAccepted, RpcError> {
        let (accepted, _) = self.enqueue_message(thread_id, client_msg_id, message)?;
        self.wake(thread_id);
        Ok(accepted)
    }

    pub(crate) async fn enqueue_for_delivery(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
    ) -> Result<(MessageAccepted, Option<Box<crate::store::QueuedMessage>>), RpcError> {
        let path = self.shared.checkout_path(thread_id)?;
        let guard = self.checkout_lock(&path).try_lock_owned().ok();
        let thread = self.store().thread(thread_id)?;
        if guard.is_some()
            && thread.worktree_setup.is_none()
            && thread.worktree_path.is_some()
            && (thread.worktree_removed || !path.join(".git").exists())
        {
            if let Some(item_id) = self.store().accepted_item(thread_id, client_msg_id)? {
                return Ok((
                    MessageAccepted {
                        item_id,
                        queued: false,
                        duplicate: true,
                    },
                    None,
                ));
            }
            self.restore_reserved_worktree(thread_id, false).await?;
        }
        self.enqueue_reserved(thread_id, client_msg_id, message, guard)
    }

    pub(crate) fn enqueue_message(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
    ) -> Result<(MessageAccepted, Option<Box<crate::store::QueuedMessage>>), RpcError> {
        let guard = self
            .checkout_lock(&self.shared.checkout_path(thread_id)?)
            .try_lock_owned()
            .ok();
        self.enqueue_reserved(thread_id, client_msg_id, message, guard)
    }

    fn enqueue_reserved(
        &self,
        thread_id: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
        guard: Option<tokio::sync::OwnedMutexGuard<()>>,
    ) -> Result<(MessageAccepted, Option<Box<crate::store::QueuedMessage>>), RpcError> {
        let thread = self.store().thread(thread_id)?;
        if guard.is_some() && thread.worktree_setup.is_none() {
            self.verify_worktree_present(&thread)?;
        }
        let busy = guard.is_none()
            || thread.worktree_setup.is_some()
            || thread.status.is_busy()
            || self.store().queue_len(thread_id)? > 0;
        let accepted = match self
            .store()
            .enqueue(thread_id, client_msg_id, message, now_ms())?
        {
            Enqueued::New(entry) => (
                MessageAccepted {
                    item_id: entry.item_id.clone(),
                    queued: busy,
                    duplicate: false,
                },
                Some(entry),
            ),
            Enqueued::Duplicate(item_id) => (
                MessageAccepted {
                    item_id,
                    queued: false,
                    duplicate: true,
                },
                None,
            ),
        };
        Ok(accepted)
    }

    pub fn stop_run(&self, thread_id: &ThreadId) -> Result<(), RpcError> {
        self.interrupt(thread_id);
        crate::mcp::tools::tasks::stop_children(
            self,
            thread_id,
            s1_protocol::item::DelegationStatus::Interrupted,
        )
        .map_err(|err| {
            tracing::warn!(thread = %thread_id, "stopping delegated tasks failed: {err}");
            RpcError::new(ErrorCode::ChildStopFailed).with("thread_id", thread_id.to_string())
        })
    }

    pub async fn resolve_permission(
        &self,
        request_id: RequestId,
        decision: Decision,
        by: Option<String>,
    ) -> Result<(), RpcError> {
        let (permission, status) = self.store().permission(&request_id)?;
        if status != PermissionStatus::Pending {
            return Err(RpcError::new(ErrorCode::AlreadyResolved));
        }
        self.runtime(&permission.thread_id)
            .resolve(request_id, decision, by)
            .await
    }

    pub fn thread_status(&self, thread: &ThreadId) -> Option<ThreadStatus> {
        self.store().thread(thread).ok().map(|t| t.status)
    }
}

fn to_value<T: serde::Serialize>(result: Result<T, RpcError>) -> Result<Value, RpcError> {
    result.and_then(|v| serde_json::to_value(v).map_err(RpcError::internal))
}

fn scratch_refused() -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", "scratch_project")
}

fn expand_home(path: &str, home: Option<&Path>) -> PathBuf {
    let rest = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => rest.trim_start_matches('/'),
        _ => return PathBuf::from(path),
    };
    match home {
        Some(home) if rest.is_empty() => home.to_path_buf(),
        Some(home) => home.join(rest),
        None => PathBuf::from(path),
    }
}

fn canonical_dir(path: &str) -> Result<String, RpcError> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let expanded = expand_home(path.trim(), home.as_deref());
    let canonical =
        std::fs::canonicalize(expanded).map_err(|_| RpcError::not_found("directory", path))?;
    if !canonical.is_dir() {
        return Err(RpcError::invalid_params(
            "workspace_root is not a directory",
        ));
    }
    Ok(canonical.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::expand_home;
    use std::path::{Path, PathBuf};

    #[test]
    fn expand_home_resolves_tilde_paths_only() {
        let home = Some(Path::new("/Users/me"));
        assert_eq!(expand_home("~", home), PathBuf::from("/Users/me"));
        assert_eq!(
            expand_home("~/code/app", home),
            PathBuf::from("/Users/me/code/app")
        );
        assert_eq!(expand_home("/srv/app", home), PathBuf::from("/srv/app"));
        assert_eq!(expand_home("~other/app", home), PathBuf::from("~other/app"));
        assert_eq!(expand_home("~/app", None), PathBuf::from("~/app"));
    }
}
