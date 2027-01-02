mod agents;
mod attachments;
pub(crate) mod done;
mod history;
mod messages;
mod onboarding;
mod project_clones;
mod project_create;
mod projects;
mod queue;
mod threads;
mod updates;
mod workbench;
mod workstreams;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use s1_protocol::ids::{RequestId, ThreadId, TurnId};
use s1_protocol::model::{Actor, Timestamp, now_ms};
use s1_protocol::ops::{DaemonInfo, EnvSnapshot, HelloParams, HelloResult};
use s1_protocol::rpc::Request;
use s1_protocol::settings::Settings;
use s1_protocol::version::PROTOCOL_VERSION;
use s1_protocol::{ErrorCode, RpcError};
use serde_json::Value;

use crate::agent::launcher::Launcher;
use crate::clock::Clock;
use crate::cloud_files;
use crate::rpc::hub::Hub;
use crate::runtime::{self, Command, RuntimeHandle, Shared};
use crate::store::{RecoveryReport, Store};
use crate::sync::LockExt;
pub(crate) use attachments::rejected_attachment;
pub(crate) use queue::editable;

const AGENT_RECHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(30);
const CONNECTION_CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);
pub const RESTART_EXIT_STATUS: u8 = 75;

#[derive(Clone, Debug, Default)]
pub struct DaemonPaths {
    pub home: PathBuf,
    pub socket: PathBuf,
    pub database: PathBuf,
    pub log: Option<PathBuf>,
}

pub(crate) fn configured_home(home: &Path) -> Option<&Path> {
    (!home.as_os_str().is_empty()).then_some(home)
}

pub struct Engine {
    pub(crate) assets: crate::asset::Assets,
    pub remote: std::sync::OnceLock<crate::remote::Origin>,
    shared: Shared,
    clock: Clock,
    name: String,
    started_at: Timestamp,
    paths: Mutex<DaemonPaths>,
    supervised: std::sync::atomic::AtomicBool,
    pub(crate) local_clients: crate::lifetime::LocalClients,
    updates: updates::DaemonUpdates,
    restart: tokio::sync::Notify,
    stop: tokio::sync::Notify,
    closing: tokio::sync::watch::Sender<bool>,
    stopping: std::sync::atomic::AtomicBool,
    health_interval_changed: tokio::sync::Notify,
    settings_updates: Mutex<()>,
    pub(crate) setup: onboarding::Setup,
    pub(crate) agent_updates: updates::AgentUpdates,
    history_import: Mutex<()>,
    forge: crate::forge::Forge,
    pub(crate) pull_requests: crate::pull_requests::BranchCache,
    pub(crate) project_clones: project_clones::ProjectClones,
    repositories: projects::Repositories,
    removals: queue::Removals,
    pub(crate) review_guides: Mutex<Vec<s1_protocol::review_guide::GuideRun>>,
    pub(crate) workstream_folder: Mutex<()>,
    pub(crate) workstream_listings: crate::workstream::on_disk::Listings,
    pub(crate) workstream_digests: Mutex<std::collections::HashMap<ThreadId, Timestamp>>,
    pub(crate) workstream_alarm: tokio::sync::Notify,
    pub(crate) workstream_lessons: tokio::sync::Mutex<()>,
    pub(crate) workstream_posting: std::sync::Mutex<()>,
    pub(crate) internet: crate::internet::Internet,
    pub(crate) workstream_looks: crate::workstream::outside::Looks,
    gather_ms: std::sync::atomic::AtomicU64,
    pub(crate) pr_watches: crate::pull_requests::watch::WatchPoller,
    pub(crate) merge_waits: crate::pull_requests::merge_wait::MergeWaits,
    acp_registry: crate::agent::acp_registry::Registry,
    usage_scanner: Arc<Mutex<crate::usage::logs::Scanner>>,
    usage_pricing: crate::usage::pricing::Pricing,
    pub(crate) browsers: Arc<crate::browser::Browsers>,
    terminals: Arc<crate::workbench::terminal::Terminals>,
    pub(crate) ref_snapshots: crate::git::refs::RefSnapshots,
    pub(crate) worktree_cleanup_requested: Arc<tokio::sync::Notify>,
    pub(crate) manual_worktree_cleanup:
        Mutex<Option<tokio::sync::mpsc::Sender<crate::worktree::cleanup::CleanupRequest>>>,
    pub(crate) host_pressure: Mutex<s1_protocol::host::HostPressure>,
    pub(crate) host_reading: Mutex<crate::host::Reading>,
    pub(crate) worktree_sizes: Arc<crate::worktree::cleanup::WorktreeSizes>,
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
        let worktree_sizes = Arc::new(crate::worktree::cleanup::WorktreeSizes::default());
        let registry_home = launcher.settings().path().and_then(Path::parent);
        let acp_registry = crate::agent::acp_registry::Registry::new(registry_home);
        let forge = crate::forge::Forge::new(
            launcher.env().clone(),
            clock,
            launcher.settings().get().github_app.client_id,
        );
        #[cfg(feature = "fake-agent")]
        let acp_registry = match std::env::var_os("S1_TEST_ACP_REGISTRY_EXECUTABLE") {
            Some(path) => acp_registry.with_fixture(PathBuf::from(path)),
            None => acp_registry,
        };
        let fetches = Arc::new(crate::git::background_fetch::Fetches::new(
            launcher.settings().get().git.automatic_git_fetch_interval,
        ));
        Arc::new_cyclic(|engine| Self {
            assets: Default::default(),
            remote: Default::default(),
            shared: Shared {
                engine: engine.clone(),
                store,
                hub: hub.clone(),
                launcher,
                mcp: Arc::new(crate::mcp::Mcp::with_clock(clock)),
                titles: Arc::default(),
                runtimes: Arc::default(),
                checkpoints: Arc::new(crate::checkpoint::Checkpoints::with_hub(hub)),
                checkout_reservations: Arc::default(),
                head_watches: Arc::default(),
                fetches,
                worktree_cleanup_requested: worktree_cleanup_requested.clone(),
                worktree_sizes: worktree_sizes.clone(),
            },
            clock,
            name: name.to_owned(),
            started_at: now_ms(),
            paths: Mutex::new(DaemonPaths::default()),
            supervised: std::sync::atomic::AtomicBool::new(false),
            local_clients: Default::default(),
            updates: Default::default(),
            restart: tokio::sync::Notify::new(),
            stop: tokio::sync::Notify::new(),
            closing: tokio::sync::watch::Sender::new(false),
            stopping: std::sync::atomic::AtomicBool::new(false),
            health_interval_changed: tokio::sync::Notify::new(),
            settings_updates: Mutex::default(),
            setup: Default::default(),
            agent_updates: Default::default(),
            history_import: Default::default(),
            forge,
            pull_requests: Default::default(),
            project_clones: Default::default(),
            repositories: Default::default(),
            removals: Default::default(),
            review_guides: Default::default(),
            workstream_folder: Default::default(),
            workstream_listings: Default::default(),
            workstream_digests: Default::default(),
            workstream_alarm: tokio::sync::Notify::new(),
            workstream_lessons: Default::default(),
            workstream_posting: Default::default(),
            internet: Default::default(),
            workstream_looks: Default::default(),
            gather_ms: std::sync::atomic::AtomicU64::new(crate::mcp::wake::GATHER_MS),
            pr_watches: Default::default(),
            merge_waits: Default::default(),
            acp_registry,
            usage_scanner: Arc::default(),
            usage_pricing: crate::usage::pricing::Pricing::default(),
            terminals: Arc::default(),
            browsers: Arc::default(),
            ref_snapshots: Default::default(),
            worktree_cleanup_requested,
            manual_worktree_cleanup: Mutex::default(),
            worktree_sizes,
            host_pressure: Mutex::default(),
            host_reading: Mutex::default(),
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

    pub fn name(&self) -> String {
        self.settings().environment_label(&self.name).to_owned()
    }

    pub fn clock(&self) -> Clock {
        self.clock
    }

    pub fn forge(&self) -> &crate::forge::Forge {
        &self.forge
    }

    pub fn set_paths(&self, paths: DaemonPaths) {
        self.shared.mcp.attachments.set_home(paths.home.clone());
        self.shared.mcp.secrets.set_home(paths.home.clone());
        *self.paths.locked() = paths;
    }

    pub fn gather_results_for(&self, window: std::time::Duration) {
        let ms = u64::try_from(window.as_millis()).unwrap_or(u64::MAX);
        self.gather_ms
            .store(ms, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn gather(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.gather_ms.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub fn set_supervised(&self, supervised: bool) {
        self.supervised
            .store(supervised, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn restart_unavailable(&self) -> Option<ErrorCode> {
        (!self.supervised.load(std::sync::atomic::Ordering::Relaxed))
            .then_some(ErrorCode::RestartUnsupported)
    }

    pub(crate) fn request_restart(&self) -> Result<(), RpcError> {
        if let Some(code) = self.restart_unavailable() {
            return Err(RpcError::new(code));
        }
        self.restart.notify_one();
        Ok(())
    }

    pub async fn restart_requested(&self) {
        self.restart.notified().await;
    }

    pub(crate) fn stop_unavailable(&self) -> Option<ErrorCode> {
        self.updates.child.get().map(|_| ErrorCode::StopUnsupported)
    }

    pub(crate) fn request_stop(&self) -> Result<(), RpcError> {
        if let Some(code) = self.stop_unavailable() {
            return Err(code.into());
        }
        self.stop.notify_one();
        Ok(())
    }

    pub async fn stop_requested(&self) {
        self.stop.notified().await;
    }

    pub(crate) fn is_stopping(&self) -> bool {
        self.stopping.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn closing(&self) -> tokio::sync::watch::Receiver<bool> {
        self.closing.subscribe()
    }

    pub async fn close_connections(&self) {
        self.closing.send_replace(true);
        let drained = tokio::time::timeout(CONNECTION_CLOSE_GRACE, self.closing.closed()).await;
        if drained.is_err() {
            tracing::warn!("connections did not close in time");
        }
    }

    pub fn settings(&self) -> Settings {
        self.shared.launcher.settings().get()
    }

    pub fn daemon_info(&self) -> DaemonInfo {
        let paths = self.paths.locked().clone();
        let text = |p: &Path| p.display().to_string();
        DaemonInfo {
            daemon_name: self.name(),
            daemon_version: crate::service::update::VERSION.to_owned(),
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
            restart_unavailable: self.restart_unavailable(),
            stop_unavailable: self.stop_unavailable(),
        }
    }

    pub(super) fn live_runtimes(&self) -> Vec<(ThreadId, RuntimeHandle)> {
        self.shared
            .runtimes
            .locked()
            .iter()
            .map(|(id, h)| (id.clone(), h.clone()))
            .collect()
    }

    pub(super) async fn stop_runtime(&self, thread: &ThreadId) {
        let handle = self.shared.runtimes.locked().remove(thread);
        if let Some(handle) = handle {
            handle.abandon_start();
            handle.shutdown().await;
        }
    }

    pub(crate) fn titles(&self) -> &crate::titles::TitleJobs {
        &self.shared.titles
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
        self.paths.locked().home.clone()
    }

    pub fn wake(&self, thread: &ThreadId) {
        self.runtime(thread).send(Command::Wake);
    }

    pub fn interrupt(&self, thread: &ThreadId) {
        if let Err(error) = self.store().request_stop(thread) {
            tracing::error!(%thread, %error, "stop request save failed");
        }
        self.runtime(thread).send(Command::Cancel(None));
    }

    pub async fn answer_question(
        &self,
        thread: &ThreadId,
        request_id: RequestId,
        answers: std::collections::BTreeMap<String, Vec<String>>,
        by: Actor,
    ) -> Result<(), RpcError> {
        self.runtime(thread)
            .answer_question(request_id, answers, by)
            .await
    }

    pub fn reload(&self, thread: &ThreadId) {
        self.runtime(thread).send(Command::Reload);
    }

    pub fn steer_queued(&self, thread: &ThreadId, queued: &TurnId, target: &TurnId) {
        self.runtime(thread).send(Command::Steer {
            queued: queued.clone(),
            target: target.clone(),
        });
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.shared.store
    }

    pub fn launcher(&self) -> &Arc<Launcher> {
        &self.shared.launcher
    }

    pub fn terminals(&self) -> &Arc<crate::workbench::terminal::Terminals> {
        &self.terminals
    }

    pub fn hub(&self) -> &Arc<Hub> {
        &self.shared.hub
    }

    pub fn recover(&self) -> Result<RecoveryReport, RpcError> {
        let report = self.recover_store()?;
        self.resume_recovered_work()?;
        Ok(report)
    }

    pub fn recover_store(&self) -> Result<RecoveryReport, RpcError> {
        Ok(self.store().reconcile(now_ms())?)
    }

    pub fn resume_recovered_work(&self) -> Result<(), RpcError> {
        self.resume_checkpoints()?;
        for thread in self.store().cloud_followers()? {
            self.runtime(&thread).send(Command::FollowCloudAgent);
        }
        for thread in self.store().threads()? {
            if self.store().pending_turn(&thread.thread_id)?.is_some() {
                self.runtime(&thread.thread_id).send(Command::Wake);
            }
        }
        Ok(())
    }

    pub fn checkpoints(&self) -> &Arc<crate::checkpoint::Checkpoints> {
        &self.shared.checkpoints
    }

    fn resume_checkpoints(&self) -> Result<(), RpcError> {
        self.clean_up_deleted_threads();
        for turn in self.store().turns_missing_checkpoints()? {
            let (thread_id, _) = self.store().turn_ordinal(&turn)?;
            let thread = self.store().thread(&thread_id)?;
            let project = self.store().project(&thread.project_id)?;
            let cwd = crate::runtime::checkout_of(&thread, &project.workspace_root);
            self.shared
                .checkpoints
                .spawn_capture(self.shared.store.clone(), turn, cwd);
        }
        Ok(())
    }

    pub(super) fn runtime(&self, thread: &ThreadId) -> RuntimeHandle {
        runtime::handle(&self.shared, thread)
    }

    pub async fn shutdown(&self) {
        self.stopping
            .store(true, std::sync::atomic::Ordering::Release);
        self.agent_updates.shutdown().await;
        self.project_clones.shutdown().await;
        self.terminals.close_all();
        self.browsers.shutdown().await;
        let handles: Vec<RuntimeHandle> = self
            .shared
            .runtimes
            .locked()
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
            session_access: None,
            machine_label: Some(self.name.clone()),
            capabilities: crate::remote::CAPABILITIES,
            settings_write: true,
            forge_access: Some(s1_protocol::ops::ForgeAccess {
                manage_links: true,
                source_control: true,
            }),
            environment_id: self
                .remote
                .get()
                .map(|origin| origin.identity.id.to_string()),
            version: PROTOCOL_VERSION.negotiate(params.version)?,
            daemon_name: self.name(),
            daemon_version: crate::service::update::VERSION.to_owned(),
            update: self.update_capabilities(),
            update_outcome: self.updates.child.get().and_then(|child| child.outcome()),
        })
    }

    pub async fn env_snapshot(&self, env_seq: u64) -> Result<EnvSnapshot, RpcError> {
        self.snapshot_with_projects(
            env_seq,
            self.snapshot_projects().await?,
            self.store().threads()?,
        )
    }

    pub(crate) fn live_snapshot(self: &Arc<Self>, env_seq: u64) -> Result<EnvSnapshot, RpcError> {
        self.snapshot_with_projects(env_seq, self.live_projects()?, self.store().threads()?)
    }

    pub(crate) fn live_changes(
        self: &Arc<Self>,
        env_seq: u64,
        instance: String,
        after: Option<u64>,
    ) -> Result<s1_protocol::env_sync::SnapshotDelta, RpcError> {
        let projects = self.live_projects()?;
        let rows = self.store().sync_threads(after)?;
        Ok(s1_protocol::env_sync::SnapshotDelta {
            snapshot: self.snapshot_with_projects(env_seq, projects, rows.threads)?,
            instance,
            reused: Vec::new(),
            count: rows.count,
            changes: Some(rows.changes),
        })
    }

    fn snapshot_with_projects(
        &self,
        env_seq: u64,
        projects: Vec<s1_protocol::model::ProjectSummary>,
        threads: Vec<s1_protocol::model::ThreadSummary>,
    ) -> Result<EnvSnapshot, RpcError> {
        Ok(EnvSnapshot {
            env_seq,
            projects,
            threads,
            permissions: self.store().pending_permissions()?,
            agents: self.agents(),
            settings: self.settings(),
            project_clones: self.project_clones.snapshots(),
            review_guide_runs: self.review_guides.locked().clone(),
            worktree_cleanup: self.store().last_worktree_cleanup()?.map(Box::new),
            host_pressure: Box::new(self.host_pressure.locked().clone()),
            daemon_update: self.updates.state.locked().clone(),
            desktop_update: Some(self.desktop_update_status()),
        })
    }

    pub(super) fn clean_up_deleted_threads(&self) {
        let checkpoints = Arc::clone(&self.shared.checkpoints);
        let store = Arc::clone(&self.shared.store);
        if let Err(error) = cloud_files::drop_orphans(&self.home(), &store) {
            tracing::error!(%error, "cloud file cleanup failed");
        }
        let (home, now) = (self.home(), self.clock().now());
        tokio::spawn(async move {
            checkpoints.clean_up(&store).await;
            match blocking(move || crate::attachments::drop_orphans(&home, &store, now)).await {
                Ok(Ok(files)) => tracing::debug!(files, "removed files of deleted threads"),
                Ok(Err(error)) => tracing::error!(%error, "attachment cleanup failed"),
                Err(error) => tracing::error!(%error, "attachment cleanup failed"),
            }
        });
    }

    pub async fn handle(self: &Arc<Self>, request: &Request) -> Result<Value, RpcError> {
        crate::rpc::dispatch::handle(self, request).await
    }
}

pub(crate) async fn blocking<T, F>(work: F) -> Result<T, RpcError>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(RpcError::internal)
}
