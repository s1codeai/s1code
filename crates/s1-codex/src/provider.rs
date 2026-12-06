use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use s1_provider::{
    DriverEvent, DriverHandle, Env, LaunchCommand, ProviderStatus, SessionConfig, StartError,
};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::probe;
use crate::rpc::{AppServer, Route, RpcError, app_server_env};
use crate::session::{self, Input};
use crate::wire;

pub const IDLE_TIMEOUT: Duration = Duration::from_secs(2 * 60);
pub const MAX_IDLE_PIN: Duration = Duration::from_secs(4 * 60 * 60);
pub const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(30);
pub const CLOSING_WAIT: Duration = Duration::from_secs(10);
pub const UNSUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(10);
pub const STOPPED_DETAIL: &str = "Codex app-server stopped.";
pub const RELEASED_DETAIL: &str = "Codex app-server released after being idle.";

#[derive(Clone, Default)]
pub struct CodexProvider {
    inner: Arc<Inner>,
}

impl CodexProvider {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub(crate) fn with_idle_timeout(idle_timeout: Duration) -> Self {
        Self {
            inner: Arc::new(Inner::new(idle_timeout)),
        }
    }

    pub async fn probe(&self, command: &LaunchCommand) -> ProviderStatus {
        probe::probe(command).await
    }

    pub async fn start(&self, config: SessionConfig) -> Result<DriverHandle, StartError> {
        let inner = &self.inner;
        let id = inner.next_session.fetch_add(1, Ordering::Relaxed);
        let (input_tx, input_rx) = mpsc::unbounded_channel();
        inner.register(id, input_tx.clone());
        let opened = match inner
            .open_thread(
                &config,
                &input_tx,
                config.resume.as_deref(),
                ModelChoice::Resolve,
            )
            .await
        {
            Ok(opened) => opened,
            Err(error) => {
                inner.remove(id);
                return Err(error);
            }
        };
        inner.attach(id, opened.server.id(), &opened.native_id);
        let (commands_tx, commands_rx) = mpsc::unbounded_channel();
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        for event in opened.events {
            let _ = events_tx.send(event);
        }
        session::spawn(session::Parts {
            id,
            inner: inner.clone(),
            config,
            server: opened.server,
            native_id: opened.native_id,
            model: opened.model,
            input_tx,
            input_rx,
            commands: commands_rx,
            events: events_tx,
        });
        inner.set_activity(id, false, false);
        Ok(DriverHandle {
            commands: commands_tx,
            events: events_rx,
        })
    }

    pub async fn shutdown(&self) {
        let server = self.inner.proc.lock().await.take();
        if let Some(handle) = self.inner.table().idle.take() {
            handle.abort();
        }
        if let Some(server) = server {
            server.shutdown(STOPPED_DETAIL, false).await;
        }
    }
}

pub(crate) enum ModelChoice {
    Resolve,
    Known(Option<String>),
}

pub(crate) struct Opened {
    pub server: Arc<AppServer>,
    pub native_id: String,
    pub model: Option<String>,
    pub events: Vec<DriverEvent>,
}

struct Entry {
    tx: Route,
    native_id: Option<String>,
    attached_to: Option<u64>,
    busy: bool,
    pinned: bool,
}

#[derive(Default)]
struct Table {
    sessions: HashMap<u64, Entry>,
    idle: Option<tokio::task::JoinHandle<()>>,
    idle_since: Option<Instant>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Launch {
    program: String,
    args: Vec<String>,
    env: Env,
}

impl Launch {
    fn of(config: &SessionConfig) -> Self {
        Self {
            program: config.program.clone(),
            args: config.args.clone(),
            env: app_server_env(&config.env),
        }
    }
}

pub(crate) struct Inner {
    proc: tokio::sync::Mutex<Option<Arc<AppServer>>>,
    launch: Mutex<Launch>,
    table: Mutex<Table>,
    next_session: AtomicU64,
    idle_timeout: Duration,
}

impl Default for Inner {
    fn default() -> Self {
        Self::new(IDLE_TIMEOUT)
    }
}

fn spawn_error(program: &str, error: io::Error) -> StartError {
    if error.kind() == io::ErrorKind::NotFound {
        StartError::NotInstalled(probe::not_installed_message(program))
    } else {
        StartError::Failed(format!(
            "Failed to spawn Codex App Server process for command: {program} app-server: {error}"
        ))
    }
}

fn thread_id_of(result: &Value) -> Option<String> {
    result
        .get("thread")?
        .get("id")?
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

async fn resume_thread(
    server: &AppServer,
    thread_id: &str,
    cwd: &str,
    model: Option<&str>,
    mcp: Option<&s1_provider::McpServerConfig>,
    route: &Route,
) -> Result<String, RpcError> {
    let params = wire::thread_resume_params(thread_id, cwd, model, mcp);
    let resume = || server.request_deadline("thread/resume", params.clone(), Some(route.clone()));
    let result = match resume().await {
        Err(RpcError::Remote { message, .. }) if wire::is_archived_error(&message) => {
            server
                .request_deadline("thread/unarchive", wire::thread_id_params(thread_id), None)
                .await?;
            resume().await
        }
        Err(RpcError::Remote { message, .. }) if wire::is_closing_error(&message) => {
            if let Some(mut closed) = server.closing_waiter(thread_id) {
                let _ = tokio::time::timeout(CLOSING_WAIT, closed.wait_for(|done| *done)).await;
            }
            resume().await
        }
        other => other,
    }?;
    thread_id_of(&result).ok_or_else(|| RpcError::Remote {
        code: 0,
        message: "Codex returned a thread/resume response without a thread id.".into(),
    })
}

async fn revert_after(server: &AppServer, thread_id: &str, kept: &str) -> Result<(), RpcError> {
    let mut cursor: Option<String> = None;
    let mut seen = std::collections::HashSet::new();
    let mut newer: Option<String> = None;
    loop {
        if !seen.insert(cursor.clone()) {
            return Err(RpcError::Remote {
                code: 0,
                message: "Codex repeated a thread history page.".into(),
            });
        }
        let page = server
            .request_deadline(
                "thread/turns/list",
                wire::thread_turns_page_params(thread_id, cursor.as_deref()),
                None,
            )
            .await?;
        for turn in page["data"].as_array().into_iter().flatten() {
            let Some(id) = turn["id"].as_str() else {
                continue;
            };
            if id == kept {
                if let Some(before) = newer {
                    server
                        .request_deadline(
                            "thread/revert",
                            wire::thread_revert_params(thread_id, &before),
                            None,
                        )
                        .await?;
                }
                return Ok(());
            }
            newer = Some(id.to_owned());
        }
        cursor = page["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            return Err(RpcError::Remote {
                code: 0,
                message: format!("Turn {kept} is not in Codex thread {thread_id}."),
            });
        }
    }
}

impl Inner {
    fn new(idle_timeout: Duration) -> Self {
        Self {
            proc: tokio::sync::Mutex::new(None),
            launch: Mutex::new(Launch::default()),
            table: Mutex::new(Table::default()),
            next_session: AtomicU64::new(1),
            idle_timeout,
        }
    }

    fn table(&self) -> std::sync::MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn register(self: &Arc<Self>, id: u64, tx: Route) {
        self.table().sessions.insert(
            id,
            Entry {
                tx,
                native_id: None,
                attached_to: None,
                busy: true,
                pinned: false,
            },
        );
        self.refresh_idle();
    }

    pub(crate) fn remove(self: &Arc<Self>, id: u64) {
        self.table().sessions.remove(&id);
        self.refresh_idle();
    }

    pub(crate) fn attach(&self, id: u64, server_id: u64, native_id: &str) {
        if let Some(entry) = self.table().sessions.get_mut(&id) {
            entry.attached_to = Some(server_id);
            entry.native_id = Some(native_id.to_owned());
        }
    }

    pub(crate) fn detach(&self, id: u64) {
        if let Some(entry) = self.table().sessions.get_mut(&id) {
            entry.attached_to = None;
        }
    }

    pub(crate) fn is_attached(&self, id: u64) -> bool {
        self.table()
            .sessions
            .get(&id)
            .is_some_and(|e| e.attached_to.is_some())
    }

    pub(crate) fn begin_turn(self: &Arc<Self>, id: u64) -> bool {
        let attached = {
            let mut table = self.table();
            match table.sessions.get_mut(&id) {
                Some(entry) => {
                    entry.busy = true;
                    entry.attached_to.is_some()
                }
                None => false,
            }
        };
        self.refresh_idle();
        attached
    }

    pub(crate) fn set_activity(self: &Arc<Self>, id: u64, busy: bool, pinned: bool) {
        let changed = {
            let mut table = self.table();
            match table.sessions.get_mut(&id) {
                Some(entry) if entry.busy != busy || entry.pinned != pinned => {
                    entry.busy = busy;
                    entry.pinned = pinned;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.refresh_idle();
        }
    }

    fn refresh_idle(self: &Arc<Self>) {
        let mut table = self.table();
        if table.sessions.values().any(|e| e.busy) {
            if let Some(handle) = table.idle.take() {
                handle.abort();
            }
            table.idle_since = None;
        } else if table.idle.is_none() {
            table.idle_since = Some(Instant::now());
            let inner = Arc::downgrade(self);
            let timeout = self.idle_timeout;
            table.idle = Some(tokio::spawn(async move {
                tokio::time::sleep(timeout).await;
                if let Some(inner) = inner.upgrade() {
                    inner.release_when_idle().await;
                }
            }));
        }
    }

    async fn release_when_idle(self: Arc<Self>) {
        loop {
            let mut proc = self.proc.lock().await;
            let Some(server) = proc.clone() else {
                let mut table = self.table();
                table.idle = None;
                table.idle_since = None;
                return;
            };
            let wait = {
                let mut table = self.table();
                if table.sessions.values().any(|e| e.busy) {
                    table.idle = None;
                    return;
                }
                let pinned = table.sessions.values().any(|e| e.pinned);
                let idle_for = table.idle_since.map(|s| s.elapsed()).unwrap_or_default();
                if pinned && idle_for < MAX_IDLE_PIN {
                    Some(self.idle_timeout.min(MAX_IDLE_PIN - idle_for))
                } else {
                    let mut threads = Vec::new();
                    for entry in table.sessions.values_mut() {
                        if entry.attached_to == Some(server.id()) {
                            entry.attached_to = None;
                            threads.extend(entry.native_id.clone());
                            let _ = entry.tx.send(Input::Released);
                        }
                    }
                    table.idle = None;
                    table.idle_since = None;
                    *proc = None;
                    drop(table);
                    drop(proc);
                    tokio::spawn(release(server, threads));
                    return;
                }
            };
            drop(proc);
            if let Some(wait) = wait {
                tokio::time::sleep(wait).await;
            }
        }
    }

    pub(crate) async fn ensure_server(
        self: &Arc<Self>,
        config: &SessionConfig,
    ) -> Result<Arc<AppServer>, StartError> {
        let mut proc = self.proc.lock().await;
        let launch = Launch::of(config);
        let same = *self.launch.lock().unwrap_or_else(|e| e.into_inner()) == launch;
        if let Some(server) = proc.as_ref()
            && server.is_alive()
        {
            if same
                || self
                    .table()
                    .sessions
                    .values()
                    .any(|e| e.busy && e.attached_to == Some(server.id()))
            {
                return Ok(server.clone());
            }
            let server = server.clone();
            let mut threads = Vec::new();
            for entry in self.table().sessions.values_mut() {
                if entry.attached_to == Some(server.id()) {
                    entry.attached_to = None;
                    threads.extend(entry.native_id.clone());
                    let _ = entry.tx.send(Input::Released);
                }
            }
            *proc = None;
            tokio::spawn(release(server, threads));
        }
        let server = AppServer::spawn(&launch.program, &launch.args, &launch.env)
            .map_err(|e| spawn_error(&config.program, e))?;
        *self.launch.lock().unwrap_or_else(|e| e.into_inner()) = launch;
        self.watch_exit(&server);
        let params = wire::initialize_params(&config.client_version);
        match tokio::time::timeout(INITIALIZE_TIMEOUT, server.initialize(params)).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                let detail = error.message().to_owned();
                server.retire(detail.clone());
                return Err(StartError::Failed(detail));
            }
            Err(_) => {
                let detail = "Codex app-server did not answer initialize within 30 seconds.";
                server.retire(detail.to_owned());
                return Err(StartError::Failed(detail.to_owned()));
            }
        }
        *proc = Some(server.clone());
        Ok(server)
    }

    fn watch_exit(self: &Arc<Self>, server: &Arc<AppServer>) {
        let inner: Weak<Inner> = Arc::downgrade(self);
        let server = server.clone();
        tokio::spawn(async move {
            let detail = server.wait_terminated().await;
            if let Some(inner) = inner.upgrade() {
                inner.on_server_exit(server.id(), &detail, server.is_quiet());
            }
        });
    }

    fn on_server_exit(&self, server_id: u64, detail: &str, quiet: bool) {
        let targets: Vec<Route> = self
            .table()
            .sessions
            .values_mut()
            .filter(|e| e.attached_to == Some(server_id))
            .map(|e| {
                e.attached_to = None;
                e.tx.clone()
            })
            .collect();
        if quiet {
            return;
        }
        for tx in targets {
            let _ = tx.send(Input::Exited {
                detail: detail.to_owned(),
            });
        }
    }

    pub(crate) async fn open_thread(
        self: &Arc<Self>,
        config: &SessionConfig,
        route: &Route,
        existing: Option<&str>,
        model: ModelChoice,
    ) -> Result<Opened, StartError> {
        let server = self.ensure_server(config).await?;
        let model = match model {
            ModelChoice::Known(model) => model,
            ModelChoice::Resolve => match &config.model {
                Some(model) => Some(model.clone()),
                None => server.default_model().await,
            },
        };
        let cwd = config.cwd.to_string_lossy().into_owned();
        let mut events = Vec::new();
        if let Some(thread_id) = existing {
            match resume_thread(
                &server,
                thread_id,
                &cwd,
                model.as_deref(),
                config.mcp.as_ref(),
                route,
            )
            .await
            {
                Ok(native_id) => {
                    let reverted = match &config.resume_at {
                        Some(kept) => revert_after(&server, &native_id, kept).await,
                        None => Ok(()),
                    };
                    match reverted {
                        Ok(()) => {
                            events.push(DriverEvent::Ready {
                                native_id: native_id.clone(),
                            });
                            return Ok(Opened {
                                server,
                                native_id,
                                model,
                                events,
                            });
                        }
                        Err(error) => events.push(DriverEvent::ResumeFailed {
                            detail: error.message().to_owned(),
                        }),
                    }
                }
                Err(RpcError::Remote { code, message })
                    if wire::is_active_writer_error(code, &message) =>
                {
                    return Err(StartError::Failed(wire::THREAD_IN_USE_MESSAGE.to_owned()));
                }
                Err(error) if error.outcome_unknown() => {
                    return Err(StartError::Failed(error.message().to_owned()));
                }
                Err(error) => events.push(DriverEvent::ResumeFailed {
                    detail: error.message().to_owned(),
                }),
            }
        }
        let result = server
            .request_deadline(
                "thread/start",
                wire::thread_start_params(&cwd, model.as_deref(), config.mcp.as_ref()),
                Some(route.clone()),
            )
            .await
            .map_err(|e| StartError::Failed(e.message().to_owned()))?;
        let native_id = thread_id_of(&result).ok_or_else(|| {
            StartError::Failed("Codex returned a thread/start response without a thread id.".into())
        })?;
        events.push(DriverEvent::Ready {
            native_id: native_id.clone(),
        });
        Ok(Opened {
            server,
            native_id,
            model,
            events,
        })
    }
}

async fn release(server: Arc<AppServer>, threads: Vec<String>) {
    server.set_quiet();
    let unsubscribes: Vec<_> = threads
        .into_iter()
        .map(|thread| {
            server.unroute(&thread);
            server.mark_closing(&thread);
            let server = server.clone();
            tokio::spawn(async move {
                let _ = tokio::time::timeout(
                    UNSUBSCRIBE_TIMEOUT,
                    server.request("thread/unsubscribe", wire::thread_id_params(&thread)),
                )
                .await;
            })
        })
        .collect();
    for handle in unsubscribes {
        let _ = handle.await;
    }
    server.shutdown(RELEASED_DETAIL, true).await;
}

impl s1_provider::Provider for CodexProvider {
    fn capabilities(&self) -> s1_protocol::model::Capabilities {
        s1_protocol::model::Capabilities {
            auto_compact: false,
            ..s1_protocol::model::Capabilities::native()
        }
    }

    fn start(
        &self,
        config: SessionConfig,
    ) -> s1_provider::BoxFuture<Result<DriverHandle, StartError>> {
        let provider = self.clone();
        Box::pin(async move { CodexProvider::start(&provider, config).await })
    }

    fn workspace_catalog(
        &self,
        command: LaunchCommand,
        cwd: std::path::PathBuf,
    ) -> s1_provider::BoxFuture<Option<s1_protocol::model::ProviderCatalog>> {
        Box::pin(async move { probe::workspace_catalog(&command, &cwd).await })
    }

    fn probe(&self, command: LaunchCommand) -> s1_provider::BoxFuture<ProviderStatus> {
        let provider = self.clone();
        Box::pin(async move { CodexProvider::probe(&provider, &command).await })
    }

    fn shutdown(&self) -> s1_provider::BoxFuture<()> {
        let provider = self.clone();
        Box::pin(async move { CodexProvider::shutdown(&provider).await })
    }

    fn text_model(&self) -> Option<&'static str> {
        Some(crate::text::TEXT_MODEL)
    }

    fn generate(
        &self,
        request: s1_provider::TextRequest,
    ) -> s1_provider::BoxFuture<Result<serde_json::Value, s1_provider::TextError>> {
        Box::pin(crate::text::generate(request))
    }
}
