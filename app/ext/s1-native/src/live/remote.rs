use super::{Live, Session};
use crate::{
    bridge::ActionResult,
    codes::FailureCode,
    state::{LOCAL, STATE},
    topics,
};
use nsh_core::prelude::*;
use s1_client_core::{
    ClientStore, FrameChange, Link, OfflineReason,
    net::{
        self, Update,
        remote::{self, Failure, Invitation, Phase, Saved, Status},
    },
};
use s1_protocol::{
    ErrorCode,
    ops::{DeviceLeave, Empty},
    update::ProtocolMismatchData,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use tokio::sync::{mpsc, watch};

pub struct Entry {
    pub label: String,
    pub status: Status,
    pub pinned: bool,
    wake: watch::Sender<remote::Wake>,
    updates: mpsc::WeakSender<Update>,
    ready: watch::Sender<Option<Result<(), Failure>>>,
}

impl Entry {
    pub(super) fn returning(&self) -> bool {
        match self.status.phase {
            Phase::Connected | Phase::Connecting | Phase::Backoff => true,
            Phase::Available | Phase::Offline | Phase::Blocked => false,
        }
    }

    fn interrupted(&self) -> bool {
        self.status.preferences.enabled && self.updates.upgrade().is_none_or(|tx| tx.is_closed())
    }

    fn follow(&mut self, row: &Saved) -> bool {
        let pinned = std::mem::replace(&mut self.pinned, row.preferences.pinned);
        let mut changed = pinned != row.preferences.pinned;
        if self.status.revision == row.connection_revision()
            && (!chosen(&self.status.routes).eq(chosen(&row.routes))
                || self.status.preferences != row.preferences)
        {
            self.status.follow(row);
            self.wake.send_modify(remote::Wake::reread);
            changed = true;
        }
        changed
    }
}

fn chosen(routes: &[remote::Route]) -> impl Iterator<Item = &str> {
    routes
        .iter()
        .filter(|route| !route.learned)
        .map(|route| route.id.as_str())
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PairingPreview {
    pub computer: bool,
    pub attempt_id: Option<String>,
    pub env_id: Option<String>,
    pub label: Option<String>,
    pub origin: Option<String>,
    pub code: Option<FailureCode>,
}

#[derive(Clone, JsObject)]
pub struct SshPromptView {
    pub id: String,
    pub destination: String,
    pub attempt: u32,
    pub fingerprint: Option<String>,
    pub changed: bool,
    pub adding: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl From<&remote::ssh::Prompt> for SshPromptView {
    fn from(prompt: &remote::ssh::Prompt) -> Self {
        use remote::ssh::Question;
        let (attempt, fingerprint, changed) = match &prompt.question {
            Question::Password { attempt } => (u32::from(*attempt), None, false),
            Question::Identity {
                fingerprint,
                changed,
            } => (0, Some(fingerprint.clone()), *changed),
        };
        Self {
            id: prompt.id.clone(),
            destination: prompt.destination.clone(),
            attempt,
            fingerprint,
            changed,
            adding: prompt.adding,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum SshStage {
    Reaching,
    Checking,
    Installing,
    Starting,
    Connecting,
}

#[cfg(not(target_arch = "wasm32"))]
impl From<remote::ssh::Stage> for SshStage {
    fn from(stage: remote::ssh::Stage) -> Self {
        use remote::ssh::Stage;
        match stage {
            Stage::Reaching => Self::Reaching,
            Stage::Checking => Self::Checking,
            Stage::Installing => Self::Installing,
            Stage::Starting => Self::Starting,
            Stage::Connecting => Self::Connecting,
        }
    }
}

#[derive(Clone)]
enum Attempt {
    Preview(Invitation),
    Issued(Saved, bool),
    Registered {
        env: String,
        computer: bool,
        undo: bool,
    },
}

thread_local! {
    #[cfg(not(target_arch = "wasm32"))]
    static PREPARING: RefCell<Option<tokio::sync::oneshot::Sender<()>>> = const { RefCell::new(None) };
    static INVITES:RefCell<HashMap<String,Attempt>>=RefCell::new(HashMap::new());
    static EDIT:Rc<futures::lock::Mutex<()>>=Rc::new(futures::lock::Mutex::new(()));
    static ONLINE:Cell<bool>=const{Cell::new(true)};
    static NEXT:Cell<u64>=const{Cell::new(0)};
    static RESTORED:Cell<bool>=const{Cell::new(false)};
}

pub fn code(failure: Failure) -> FailureCode {
    match failure {
        Failure::InvalidLink => FailureCode::InvalidPairingLink,
        Failure::Permission => FailureCode::InsufficientScope,
        Failure::Authentication => FailureCode::RemoteAuthentication,
        Failure::IdentityMismatch => FailureCode::EnvironmentMismatch,
        Failure::Unsupported => FailureCode::ProtocolMismatch,
        Failure::DaemonUpdateRequired => FailureCode::DaemonUpdateRequired,
        Failure::ClientUpdateRequired => FailureCode::ClientUpdateRequired,
        Failure::Storage => FailureCode::EnvironmentStorage,
        Failure::ClockSkew => FailureCode::RemoteClockSkew,
        Failure::Dns => FailureCode::RemoteDns,
        Failure::Tls => FailureCode::RemoteTls,
        Failure::Refused => FailureCode::RemoteRefused,
        Failure::Timeout => FailureCode::RemoteTimeout,
        Failure::InvalidResponse => FailureCode::RemoteInvalidResponse,
        Failure::EndpointUnavailable => FailureCode::RemoteEndpointUnavailable,
        Failure::RelayError => FailureCode::RelayError,
        Failure::ApprovalPending => FailureCode::ApprovalPending,
        Failure::RequestDenied => FailureCode::RequestDenied,
        Failure::DeviceRemoved => FailureCode::DeviceRemoved,
        Failure::SharingOff => FailureCode::SharingOff,
        Failure::TunnelDown => FailureCode::TunnelDown,
        Failure::OriginUnreachable => FailureCode::OriginUnreachable,
        Failure::NotLinked => FailureCode::NotLinked,
        Failure::TunnelPending => FailureCode::TunnelPending,
        Failure::TunnelNotEnabled => FailureCode::TunnelNotEnabled,
        Failure::TunnelLimit => FailureCode::TunnelLimit,
        Failure::SshTarget => FailureCode::SshTarget,
        Failure::SshMissing => FailureCode::SshMissing,
        Failure::SshAuthentication => FailureCode::SshAuthentication,
        Failure::SshHostUnknown => FailureCode::SshHostUnknown,
        Failure::SshHostChanged => FailureCode::SshHostChanged,
        Failure::SshPlatform => FailureCode::SshPlatform,
        Failure::SshDownload => FailureCode::SshDownload,
        Failure::SshSetup => FailureCode::SshSetup,
        Failure::Unknown => FailureCode::Disconnected,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn worker() -> Result<&'static tokio::runtime::Runtime, Failure> {
    static RUNTIME: std::sync::OnceLock<Result<tokio::runtime::Runtime, Failure>> =
        std::sync::OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("s1-environments")
                .enable_all()
                .build()
                .map_err(|_| Failure::EndpointUnavailable)
        })
        .as_ref()
        .map_err(|e| *e)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn offload<T: Send + 'static>(
    f: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    worker().ok()?.spawn(f).await.ok()
}
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn offload_abortable<T: Send + 'static>(
    f: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    let mut task = tokio::task::JoinSet::new();
    task.spawn_on(f, worker().ok()?.handle());
    task.join_next().await?.ok()
}
#[cfg(target_arch = "wasm32")]
pub(crate) async fn offload_abortable<T>(f: impl Future<Output = T>) -> Option<T> {
    Some(f.await)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn perform<T: Send + 'static>(
    f: impl Future<Output = Result<T, Failure>> + Send + 'static,
) -> Result<T, Failure> {
    offload(f)
        .await
        .unwrap_or(Err(Failure::EndpointUnavailable))
}
#[cfg(target_arch = "wasm32")]
pub(crate) async fn perform<T>(f: impl Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
    f.await
}

fn inherited(id: &str, enabled: bool) -> ClientStore {
    let mut store = super::with_live(id, |l| std::mem::take(&mut l.store)).unwrap_or_default();
    if enabled {
        store.suspend();
    } else {
        store.park();
    }
    store
}

fn start(saved: Saved) -> Result<watch::Receiver<Option<Result<(), Failure>>>, Failure> {
    saved.validate()?;
    let id = saved.id.clone();
    let (tx, rx) = mpsc::channel(128);
    let (wake, signal) = watch::channel(remote::Wake {
        online: ONLINE.get(),
        ..Default::default()
    });
    let (session, inbox) = net::remote_channel();
    let (ready, ack) = watch::channel(None);
    let entry = Entry {
        ready,
        label: saved.status().label,
        status: saved.status(),
        pinned: saved.preferences.pinned,
        wake,
        updates: tx.downgrade(),
    };
    let enabled = saved.preferences.enabled;
    let session = if enabled {
        let run = remote::supervise(saved, inbox, tx, signal);
        #[cfg(not(target_arch = "wasm32"))]
        worker()?.spawn(run);
        #[cfg(target_arch = "wasm32")]
        crate::background::run(run);
        Some(Session::Network(session))
    } else {
        None
    };
    let store = inherited(&id, enabled);
    let generation = super::install(
        &id,
        Live {
            remote: Some(entry),
            generation: 0,
            link: if enabled {
                Link::Connecting
            } else {
                Link::Offline(OfflineReason::Disconnected)
            },
            store,
            session,
        },
    );
    for thread in topics::watched_threads(&id) {
        super::watch(&id, &thread)
    }
    if enabled {
        crate::background::run(pump(id, generation, rx));
    }
    Ok(ack)
}

pub fn start_restore() {
    crate::background::run(async {
        restore().await;
    });
}

pub async fn restore() -> ActionResult {
    reconcile(false).await
}
pub async fn reconcile(force: bool) -> ActionResult {
    reconcile_with(force, perform(remote::load_report())).await
}

async fn reconcile_with(
    force: bool,
    load: impl Future<Output = Result<remote::Catalog, Failure>>,
) -> ActionResult {
    let edit = EDIT.with(Clone::clone);
    let _guard = edit.lock().await;
    let force = force
        || STATE.with_borrow(|state| {
            state
                .slots
                .values()
                .any(|live| live.remote.as_ref().is_some_and(Entry::interrupted))
        });
    if !force && RESTORED.get() {
        return ActionResult::ok();
    }
    let result = match load.await {
        Ok(report) => {
            let primary = match crate::state::primary_id() {
                Ok(id) => id,
                Err(code) => return ActionResult::failed(code),
            };
            let pinned = report.local_pin.is_some_and(|(value, _)| value);
            let mut changed =
                STATE.with_borrow_mut(|s| std::mem::replace(&mut s.local_pinned, pinned) != pinned);
            let mut invalid = report.invalid;
            let mut present = std::collections::HashSet::new();
            for row in report.entries {
                if primary.as_deref() == Some(&row.id) {
                    continue;
                }
                present.insert(row.id.clone());
                let installed = super::with_live(&row.id, |live| {
                    live.remote
                        .as_mut()
                        .filter(|entry| !entry.interrupted())
                        .map(|entry| {
                            changed |= entry.follow(&row);
                            entry.status.revision
                        })
                })
                .flatten();
                if installed.is_some_and(|rev| !force || rev == row.connection_revision()) {
                    continue;
                }
                if start(row).is_err() {
                    invalid = true
                }
            }
            if changed {
                topics::post_environments();
            }
            if force && !invalid {
                let removed = STATE.with_borrow(|s| {
                    s.slots
                        .iter()
                        .filter(|(id, l)| l.remote.is_some() && !present.contains(*id))
                        .map(|(id, _)| id.clone())
                        .collect::<Vec<_>>()
                });
                for id in removed {
                    uninstall(&id);
                    forget_saved(&id).await;
                }
            }
            if invalid {
                Some(FailureCode::EnvironmentStorage)
            } else {
                None
            }
        }
        Err(err) => Some(code(err)),
    };
    RESTORED.set(result.is_none());
    let changed =
        STATE.with_borrow_mut(|s| std::mem::replace(&mut s.restore_error, result) != result);
    if changed {
        topics::post_environments()
    }
    result.map_or_else(ActionResult::ok, ActionResult::failed)
}

#[derive(Clone, JsObject)]
pub struct IncomingPairing {
    pub link: String,
    pub clean_url: Option<String>,
}

pub fn open_incoming(raw: &str) -> Option<IncomingPairing> {
    let (link, clean_url) = remote::incoming_pairing(raw)?;
    Some(IncomingPairing { link, clean_url })
}

pub async fn preview(
    link: String,
    pairing_code: Option<String>,
    expected: Option<String>,
) -> PairingPreview {
    let preview = perform(async move {
        match pairing_code {
            Some(code) => remote::preview_code(&link, &code).await,
            None => remote::preview(&link).await,
        }
    })
    .await;
    previewed(preview, expected)
}

#[cfg(not(target_arch = "wasm32"))]
fn follow<T: 'static>(mut source: watch::Receiver<T>, mut show: impl FnMut(&T) + 'static) -> Stop {
    let task = crate::background::run(async move {
        loop {
            show(&source.borrow_and_update());
            if source.changed().await.is_err() {
                break;
            }
        }
    });
    Stop::new(move || task.cancel())
}

pub fn listen_ssh(listener: Callback<Vec<SshPromptView>>) -> Stop {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = listener;
        Stop::new(|| {})
    }
    #[cfg(not(target_arch = "wasm32"))]
    follow(remote::ssh::prompts(), move |prompt| {
        listener.post(prompt.iter().map(|p| SshPromptView::from(&**p)).collect());
    })
}

pub fn listen_ssh_stage(listener: Callback<Option<SshStage>>) -> Stop {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = listener;
        Stop::new(|| {})
    }
    #[cfg(not(target_arch = "wasm32"))]
    follow(remote::ssh::stages(), move |stage| {
        listener.post(stage.map(SshStage::from));
    })
}

pub fn cancel_ssh_preview() {
    #[cfg(not(target_arch = "wasm32"))]
    PREPARING.take();
}

pub async fn preview_ssh(
    target: String,
    user: String,
    port: String,
    expected: Option<String>,
) -> PairingPreview {
    #[cfg(target_arch = "wasm32")]
    let preview = {
        let _ = (target, user, port);
        Err(Failure::Unsupported)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let preview = {
        let (cancel, stop) = tokio::sync::oneshot::channel();
        PREPARING.replace(Some(cancel));
        let request = offload_abortable(async move {
            let target = remote::ssh::Target::parse_fields(&target, &user, &port)?;
            remote::preview_ssh(&target.to_string()).await
        });
        tokio::select! {
            biased;
            _ = stop => Err(Failure::SshAuthentication),
            reply = request => {
                PREPARING.take();
                reply.unwrap_or(Err(Failure::EndpointUnavailable))
            }
        }
    };
    previewed(preview, expected)
}

pub async fn ssh_hosts() -> Vec<String> {
    #[cfg(target_arch = "wasm32")]
    return Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    offload(async {
        tokio::task::spawn_blocking(|| {
            std::env::home_dir().map_or_else(Vec::new, |home| {
                remote::ssh::discover(&home)
                    .iter()
                    .map(ToString::to_string)
                    .collect()
            })
        })
        .await
        .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

pub(crate) fn previewed(
    preview: Result<Invitation, Failure>,
    expected: Option<String>,
) -> PairingPreview {
    match preview {
        Ok(invite)
            if expected
                .as_ref()
                .is_some_and(|id| id != &invite.descriptor.environment_id) =>
        {
            PairingPreview {
                code: Some(FailureCode::EnvironmentMismatch),
                ..Default::default()
            }
        }
        Ok(invite) => {
            if let Some(result) = crate::state::primary_action(&invite.descriptor.environment_id) {
                return PairingPreview {
                    code: Some(result.code.unwrap_or(FailureCode::AlreadyExists)),
                    ..Default::default()
                };
            }
            let id = next_attempt();
            let result = PairingPreview {
                computer: invite.computer,
                attempt_id: Some(id.clone()),
                env_id: Some(invite.descriptor.environment_id.clone()),
                label: Some(invite.descriptor.label.clone()),
                origin: Some(invite.origin().to_owned()),
                code: None,
            };
            INVITES.with_borrow_mut(|invites| invites.insert(id, Attempt::Preview(invite)));
            result
        }
        Err(err) => PairingPreview {
            code: Some(code(err)),
            ..Default::default()
        },
    }
}
fn close_attempt(id: &str) -> Option<Attempt> {
    INVITES.with_borrow_mut(|invites| invites.remove(id))
}

fn advance(id: &str, next: Attempt) -> bool {
    INVITES.with_borrow_mut(|invites| match invites.get_mut(id) {
        Some(attempt) => {
            *attempt = next;
            true
        }
        None => false,
    })
}

pub fn cancel(id: &str) {
    if let Some(Attempt::Registered {
        env, undo: true, ..
    }) = close_attempt(id)
    {
        crate::background::run(take_back(env));
    }
}

async fn take_back(env: String) {
    if let Some(code) = forget(env).await.code {
        eprintln!("Could not take back a machine whose pairing was cancelled: {code:?}");
    }
}

pub(crate) async fn register_connect(issued: Saved) -> ActionResult {
    let id = next_attempt();
    INVITES.with_borrow_mut(|m| m.insert(id.clone(), Attempt::Issued(issued, false)));
    let result = confirm(
        id.clone(),
        String::new(),
        crate::computers::ComputerAccess::OneWay,
    )
    .await;
    close_attempt(&id);
    result
}

fn next_attempt() -> String {
    NEXT.with(|next| {
        let id = next.get() + 1;
        next.set(id);
        format!("pair_{id}")
    })
}

pub(crate) fn account_changed() {
    crate::connect::refresh_discovery();
    wake_system(ONLINE.get(), true);
}

type Ready = watch::Receiver<Option<Result<(), Failure>>>;

async fn redeem(
    id: &str,
    invite: Invitation,
    label: String,
    computer: bool,
) -> Result<Saved, ActionResult> {
    match perform(remote::confirm(invite, label)).await {
        Ok(issued) if advance(id, Attempt::Issued(issued.clone(), computer)) => Ok(issued),
        Ok(_) => Err(ActionResult::failed(FailureCode::PairingExpired)),
        Err(Failure::Authentication) => {
            close_attempt(id);
            Err(ActionResult::failed(FailureCode::PairingExpired))
        }
        Err(e) => Err(ActionResult::failed(code(e))),
    }
}

async fn register(
    id: &str,
    issued: Saved,
    computer: bool,
) -> Result<(String, Ready), ActionResult> {
    if let Some(result) = crate::state::primary_action(&issued.id) {
        close_attempt(id);
        return Err(result);
    }
    let undo = !crate::state::known(&issued.id);
    let failed = |e| ActionResult::failed(code(e));
    let saved = perform(async move { remote::save_pairing(&issued).await })
        .await
        .map_err(failed)?;
    let env = saved.id.clone();
    let ready = start(saved).map_err(failed)?;
    let registered = Attempt::Registered {
        env: env.clone(),
        computer,
        undo,
    };
    if advance(id, registered) {
        return Ok((env, ready));
    }
    if undo {
        crate::background::run(take_back(env));
    }
    Err(ActionResult::failed(FailureCode::PairingExpired))
}

fn reconnect(env: String) -> Result<(String, Ready), ActionResult> {
    let ready = super::with_live(&env, |l| {
        l.remote.as_ref().map(|e| {
            if e.status.phase != Phase::Connected {
                e.ready.send_replace(None);
                e.wake.send_modify(remote::Wake::nudge);
            }
            e.ready.subscribe()
        })
    })
    .flatten()
    .ok_or_else(|| ActionResult::failed(FailureCode::UnknownEnvironment))?;
    Ok((env, ready))
}

pub async fn confirm(
    id: String,
    label: String,
    access: crate::computers::ComputerAccess,
) -> ActionResult {
    let edit = EDIT.with(Clone::clone);
    let _guard = edit.lock().await;
    let attempt = INVITES.with_borrow(|invites| invites.get(&id).cloned());
    let computer = match &attempt {
        Some(Attempt::Preview(invite)) => invite.computer,
        Some(Attempt::Issued(_, computer) | Attempt::Registered { computer, .. }) => *computer,
        None => return ActionResult::failed(FailureCode::PairingExpired),
    };
    if !computer && access != crate::computers::ComputerAccess::OneWay {
        return ActionResult::failed(FailureCode::InvalidPairingLink);
    }
    let reached = match attempt {
        Some(Attempt::Preview(invite)) => {
            if let Some(result) = crate::state::primary_action(&invite.descriptor.environment_id) {
                close_attempt(&id);
                return result;
            }
            let env = &invite.descriptor.environment_id;
            if let Some(claim) = super::with_live(env, |live| {
                invite.claim(&live.remote.as_ref()?.status, &label)
            })
            .flatten()
            {
                let claimed =
                    crate::rpc::call::<s1_protocol::ops::ComputerClaim>(env, &claim).await;
                if let Err(error) = claimed {
                    if error.code == FailureCode::PermissionExpired {
                        close_attempt(&id);
                        return ActionResult::failed(FailureCode::PairingExpired);
                    }
                    return ActionResult::failed(error.code);
                }
                close_attempt(&id);
                drop(_guard);
                return crate::computers::respond(env.clone(), access).await;
            }
            match redeem(&id, invite, label, computer).await {
                Ok(issued) => register(&id, issued, computer).await,
                Err(refused) => Err(refused),
            }
        }
        Some(Attempt::Issued(issued, _)) => register(&id, issued, computer).await,
        Some(Attempt::Registered { env, .. }) => reconnect(env),
        None => return ActionResult::failed(FailureCode::PairingExpired),
    };
    let (env, ready) = match reached {
        Ok(reached) => reached,
        Err(refused) => return refused,
    };
    drop(_guard);
    let result = first_snapshot(env.clone(), ready, Some(&id)).await;
    if !result.ok {
        let undo = false;
        let kept = Attempt::Registered {
            env,
            computer,
            undo,
        };
        advance(&id, kept);
        return result;
    }
    if computer {
        return crate::computers::respond(env, access).await;
    }
    result
}

async fn first_snapshot(
    env: String,
    mut ready: watch::Receiver<Option<Result<(), Failure>>>,
    attempt: Option<&str>,
) -> ActionResult {
    let result = ready.wait_for(Option::is_some).await.ok().and_then(|v| *v);
    match result {
        Some(Ok(())) => {
            if let Some(id) = attempt {
                close_attempt(id);
            }
            ActionResult::with_id(env)
        }
        Some(Err(e)) => ActionResult::failed(code(e)),
        None => ActionResult::failed(FailureCode::Disconnected),
    }
}

pub(crate) async fn accept_return(
    address: s1_protocol::remote::ComputerAddress,
    label: String,
    returns: remote::pairing::Returns,
) -> ActionResult {
    let env = address.environment_id.clone();
    if let Some(result) = crate::state::primary_action(&env) {
        return ActionResult::failed(result.code.unwrap_or(FailureCode::EnvironmentMismatch));
    }
    let edit = EDIT.with(Clone::clone);
    let guard = edit.lock().await;
    if let Some(matches) = super::with_live(&env, |live| {
        live.remote
            .as_ref()
            .is_some_and(|entry| remote::pairing::connected(&entry.status, &env, &address.origins))
    }) {
        if !matches {
            return ActionResult::failed(FailureCode::AlreadyExists);
        }
        let check =
            crate::rpc::call::<s1_protocol::ops::RemoteEcho>(&env, &s1_protocol::ops::Empty {})
                .await;
        return match check {
            Ok(_) => ActionResult::with_id(env),
            Err(error) => ActionResult::failed(error.code),
        };
    }
    let saved = perform(async move {
        let invite = remote::pairing::preview_return(address).await?;
        let issued = remote::confirm(invite, label).await?;
        returns.save(issued).await
    })
    .await;
    let ready = match saved {
        Ok(Some(entry)) => match start(entry) {
            Ok(ready) => ready,
            Err(err) => return ActionResult::failed(code(err)),
        },
        Ok(None) => return ActionResult::failed(FailureCode::AlreadyExists),
        Err(err) => return ActionResult::failed(code(err)),
    };
    drop(guard);
    first_snapshot(env, ready, None).await
}

pub async fn set_pinned(env: String, pinned: bool) -> ActionResult {
    if !crate::state::known(&env) {
        return ActionResult::failed(FailureCode::UnknownEnvironment);
    }
    if env != LOCAL {
        return edit(env, remote::CatalogEdit::Pinned(pinned)).await;
    }
    let lock = EDIT.with(Clone::clone);
    let _guard = lock.lock().await;
    match perform(remote::pin_local(pinned)).await {
        Ok(()) => {
            STATE.with_borrow_mut(|state| state.local_pinned = pinned);
            topics::post_environments();
            ActionResult::ok()
        }
        Err(e) => ActionResult::failed(code(e)),
    }
}

pub async fn edit(env: String, edit: remote::CatalogEdit) -> ActionResult {
    if env == LOCAL || !crate::state::known(&env) {
        return ActionResult::failed(FailureCode::UnknownEnvironment);
    }
    let lock = EDIT.with(Clone::clone);
    let _guard = lock.lock().await;
    let live = keeps_connection(&env, &edit);
    let result = perform(async move { Ok(remote::edit(&env, edit, live).await) }).await;
    let saved = match result {
        Ok(Ok(saved)) => saved,
        Ok(Err(remote::EditFailure::Storage(e))) | Err(e) => return ActionResult::failed(code(e)),
        Ok(Err(remote::EditFailure::InvalidParams)) => {
            return ActionResult::failed(FailureCode::InvalidParams);
        }
        Ok(Err(remote::EditFailure::UnknownEnvironment)) => {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        }
        Ok(Err(remote::EditFailure::LearnedRoute)) => {
            return ActionResult::failed(FailureCode::LearnedEnvironmentRoute);
        }
        Ok(Err(remote::EditFailure::LastRoute)) => {
            return ActionResult::failed(FailureCode::LastEnvironmentRoute);
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let retiring = retiring_ssh(&saved.id, Some(&saved));
    let applied = if live {
        super::with_live(&saved.id, |live| {
            live.remote
                .as_mut()
                .is_some_and(|entry| entry.follow(&saved))
        });
        topics::post_environments();
        Ok(())
    } else {
        start(saved).map(|_| ())
    };
    match applied {
        Ok(()) => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                drop(_guard);
                if !finish_ssh(retiring).await {
                    return ActionResult::failed(FailureCode::SshReleaseUnconfirmed);
                }
            }
            ActionResult::ok()
        }
        Err(e) => ActionResult::failed(code(e)),
    }
}

pub(crate) fn route_in_use<T>(id: &str, read: impl FnOnce(&remote::Route) -> T) -> Option<T> {
    super::with_live(id, |live| {
        let status = &live.remote.as_ref()?.status;
        let active = status.active_route.as_ref()?;
        let route = status.routes.iter().find(|route| &route.id == active)?;
        Some(read(route))
    })
    .flatten()
}

pub(crate) fn reached_over_connect(id: &str) -> bool {
    super::with_live(id, |live| {
        let entry = live.remote.as_ref()?;
        Some(entry.status.routes.iter().any(|route| route.connect))
    })
    .flatten()
    .unwrap_or(false)
}

fn keeps_connection(id: &str, edit: &remote::CatalogEdit) -> bool {
    let active = route_in_use(id, |route| (route.id.clone(), route.network, route.connect));
    match edit {
        remote::CatalogEdit::Pinned(_) | remote::CatalogEdit::SshAlias(_) => true,
        remote::CatalogEdit::Enabled(_) => false,
        remote::CatalogEdit::RemoveRoute(id) => active.is_some_and(|(route, ..)| &route != id),
        remote::CatalogEdit::LeaveConnect => active.is_some_and(|(.., connect)| !connect),
        remote::CatalogEdit::Order(_) => active.is_some(),
        remote::CatalogEdit::Stop(ids) => active.is_some_and(|(route, ..)| !ids.contains(&route)),
    }
}

pub(crate) fn network_available() -> bool {
    ONLINE.get()
}

pub(crate) fn place_for(id: &str, network: remote::RouteNetwork, connect: bool) -> u32 {
    STATE.with_borrow(|s| {
        let live = s.slots.get(id).and_then(|live| live.remote.as_ref());
        live.map_or(0, |entry| {
            let place = entry.status.place_for(network, connect);
            u32::try_from(place).unwrap_or(u32::MAX)
        })
    })
}

pub fn survey(id: &str) {
    STATE.with_borrow(|s| {
        if let Some(entry) = s.slots.get(id).and_then(|live| live.remote.as_ref()) {
            entry.wake.send_modify(remote::Wake::survey);
        }
    });
}

pub(crate) fn discovered_online(id: &str, revision: u64) {
    if !network_available() {
        return;
    }
    STATE.with_borrow(|s| {
        if let Some(entry) = s.slots.get(id).and_then(|live| live.remote.as_ref())
            && entry.status.revision == revision
            && entry.status.phase == Phase::Backoff
            && entry.status.preferences.enabled
            && entry.status.routes.iter().any(|route| route.connect)
        {
            entry.wake.send_modify(remote::Wake::nudge);
        }
    });
}

pub fn wake_system(online: bool, restart: bool) {
    ONLINE.set(online);
    STATE.with_borrow(|s| {
        for e in s.slots.values().filter_map(|l| l.remote.as_ref()) {
            e.wake.send_modify(|w| {
                w.online = online;
                if restart { w.restart() } else { w.nudge() }
            });
        }
    });
}
pub fn network(online: bool) {
    if ONLINE.replace(online) == online {
        return;
    }
    STATE.with_borrow(|s| {
        for entry in s.slots.values().filter_map(|s| s.remote.as_ref()) {
            entry.wake.send_modify(|wake| wake.online = online)
        }
    })
}

pub fn retry(id: &str) -> ActionResult {
    if id == LOCAL {
        return ActionResult::failed(FailureCode::InvalidParams);
    }
    STATE.with_borrow(|state| {
        let Some(entry) = state.slots.get(id).and_then(|live| live.remote.as_ref()) else {
            return ActionResult::failed(FailureCode::UnknownEnvironment);
        };
        entry.wake.send_modify(remote::Wake::restart);
        ActionResult::ok()
    })
}

pub fn request(id: &str) -> ActionResult {
    remote::request_access(id);
    retry(id)
}

pub async fn forget(id: String) -> ActionResult {
    let edit = EDIT.with(Clone::clone);
    let _guard = edit.lock().await;
    if id == LOCAL {
        return ActionResult::failed(FailureCode::InvalidParams);
    }
    if !crate::state::known(&id) {
        return ActionResult::failed(FailureCode::UnknownEnvironment);
    }
    let key = id.clone();
    if let Err(error) = perform(async move { remote::remove(&key).await }).await {
        return ActionResult::failed(code(error));
    }
    #[cfg(not(target_arch = "wasm32"))]
    let retiring = retiring_ssh(&id, None);
    let session = crate::rpc::session(&id).ok();
    let connected = uninstall(&id);
    forget_saved(&id).await;
    if let Some(session) = session {
        leave(session).await;
    }
    drop(connected);
    #[cfg(not(target_arch = "wasm32"))]
    {
        drop(_guard);
        if !finish_ssh(retiring).await {
            return ActionResult::failed(FailureCode::SshReleaseUnconfirmed);
        }
    }
    ActionResult::ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn retiring_ssh(id: &str, next: Option<&Saved>) -> (String, Vec<String>) {
    let origins = super::with_live(id, |live| {
        live.remote
            .as_ref()
            .map(|entry| remote::ssh::retiring(&entry.status, next))
    })
    .flatten()
    .unwrap_or_default();
    (id.to_owned(), origins)
}

#[cfg(not(target_arch = "wasm32"))]
async fn finish_ssh((id, origins): (String, Vec<String>)) -> bool {
    origins.is_empty()
        || matches!(
            offload(async move { remote::ssh::retire(&id, origins).await }).await,
            Some(Ok(()))
        )
}

async fn leave(session: Session) {
    if let Err(error) = session.request::<DeviceLeave>(&Empty {}).await
        && !matches!(error.code, ErrorCode::Disconnected | ErrorCode::UnknownOp)
    {
        eprintln!("Could not withdraw this device's access: {}", error.code);
    }
}

async fn forget_saved(id: &str) {
    crate::thread_cache::forget_environment(id);
    crate::env_cache::forget(id).await;
}

fn uninstall(id: &str) -> Option<Live> {
    crate::assets::disconnect(id);
    crate::browser::forget(id);
    crate::terminal::forget(id);
    crate::drafts::forget(id);
    let previous = topics::previous_threads(id);
    let removed = STATE.with_borrow_mut(|s| s.slots.remove(id));
    topics::publish_reset(id, previous);
    topics::post_drafts();
    crate::uploads::sweep();
    crate::uploads::forget(id);
    removed
}

fn apply_link(
    id: &str,
    mismatch: &mut Option<ProtocolMismatchData>,
    live: &mut Live,
    link: Link,
) -> (bool, bool) {
    let mut changed = false;
    if id == LOCAL
        && !matches!(
            link,
            Link::Offline(
                OfflineReason::DaemonUpdateRequired | OfflineReason::ClientUpdateRequired
            )
        )
    {
        changed |= mismatch.take().is_some();
    }
    let connected = link == Link::Online && live.link != Link::Online;
    if connected {
        live.store.expect_snapshots();
    }
    changed |= live.link != link;
    live.link = link;
    (changed, connected)
}

fn apply_remote(live: &mut Live, mut status: Status) -> Option<(bool, bool)> {
    let remote = live.remote.as_mut()?;
    status.keep_later_edits(&remote.status);
    let online = status.phase == Phase::Connected
        && (remote.status.phase != Phase::Connected
            || remote.status.connection_epoch != status.connection_epoch);
    live.link = match status.phase {
        Phase::Connected => Link::Online,
        Phase::Connecting | Phase::Available => Link::Connecting,
        Phase::Offline | Phase::Blocked | Phase::Backoff => {
            Link::Offline(OfflineReason::Disconnected)
        }
    };
    let changed = remote.status != status;
    remote.label = status.label.clone();
    if status.phase == Phase::Connected
        || status
            .maintenance
            .as_ref()
            .is_some_and(|data| data.update.self_update && !data.update.daemon_update_denied)
    {
        remote.ready.send_replace(Some(Ok(())));
    } else if let Some(error) = status.failure {
        remote.ready.send_replace(Some(Err(error)));
    }
    remote.status = status;
    Some((changed, online))
}

fn acknowledge_threads(live: &Live, change: &FrameChange) {
    if let Some(Session::Network(session)) = &live.session {
        for (thread, _) in &change.threads {
            if let Some(current) = live.store.thread(thread) {
                session.applied(thread, current.last_seq);
            }
        }
    }
}

fn latest_greeting(batch: &[Update]) -> Option<&s1_protocol::ops::HelloResult> {
    batch.iter().rev().find_map(|update| match update {
        Update::Primary(hello) => Some(hello),
        Update::Remote(_)
        | Update::PrimaryMismatch(_)
        | Update::Link(_)
        | Update::Cached(_)
        | Update::Snapshot(_)
        | Update::Refresh(..)
        | Update::Subscribed(..)
        | Update::Event(_)
        | Update::SubscribeFailed(..) => None,
    })
}

fn apply_batch(id: &str, generation: u64, batch: Vec<Update>) -> Option<(FrameChange, bool, bool)> {
    STATE.with_borrow_mut(|state| {
        let live = state.slots.get_mut(id)?;
        if live.generation != generation {
            return None;
        }
        let mut change = FrameChange::default();
        let mut links = false;
        let mut online = false;
        for update in batch {
            let next = match update {
                Update::Primary(_) => {
                    links |= state.primary_mismatch.take().is_some();
                    continue;
                }
                Update::PrimaryMismatch(data) => {
                    links |= state.primary_mismatch.as_ref() != Some(&data);
                    state.primary_mismatch = Some(data);
                    continue;
                }
                Update::Remote(status) => {
                    let (changed, connected) = apply_remote(live, status)?;
                    links |= changed;
                    if connected {
                        online = true;
                        live.store.expect_snapshots();
                    }
                    continue;
                }
                Update::Link(link) => {
                    let (changed, connected) =
                        apply_link(id, &mut state.primary_mismatch, live, link);
                    links |= changed;
                    online |= connected;
                    continue;
                }
                Update::Cached(s) => live.store.restore_env(*s).unwrap_or_default(),
                Update::Snapshot(s) => live.store.reset_env(*s),
                Update::Refresh(s, removed) => live.store.refresh_env(*s, removed),
                Update::Subscribed(thread, s) => live.store.apply_subscription(thread, s),
                Update::Event(frame) => {
                    if crate::browser::on_frame(id, &frame) {
                        continue;
                    }
                    crate::terminal::on_frame(id, &frame);
                    live.store.apply_frame(&frame)
                }
                Update::SubscribeFailed(thread, error) => {
                    topics::post_thread_error(id, &thread, &error);
                    continue;
                }
            };
            change.merge(next);
        }
        change.env.recheck_reads |= online;
        acknowledge_threads(live, &change);
        Some((change, links, online))
    })
}

pub(super) async fn pump(id: String, generation: u64, mut rx: mpsc::Receiver<Update>) {
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        while batch.len() < 128
            && let Ok(more) = rx.try_recv()
        {
            batch.push(more)
        }
        if id == LOCAL
            && STATE.with_borrow(|s| s.slots.get(&id).is_some_and(|l| l.generation == generation))
            && let Some(hello) = latest_greeting(&batch)
        {
            crate::state::primary(hello.clone());
            crate::connect::refresh_discovery();
        }
        let applied = apply_batch(&id, generation, batch);
        let Some((change, links, online)) = applied else {
            break;
        };
        if links {
            if !super::with_live(&id, |live| live.link == Link::Online).unwrap_or(false) {
                crate::assets::disconnect(&id);
                crate::browser::forget(&id);
            }
            topics::post_environments()
        }
        topics::publish(&id, &change);
        crate::thread_cache::after_change(&id, &change);
        if super::with_live(&id, |live| live.link == Link::Online).unwrap_or(false) {
            crate::env_cache::after_change(&id, &change.env);
        }
        if online {
            super::resume(&id)
        }
        if id == LOCAL && (online || links) {
            crate::updates::maybe_auto_restart_bundled();
        }
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::ids::ThreadId;

    use super::*;
    use crate::view::thread::MessageOptions;

    fn install(id: &str, store: ClientStore) -> u64 {
        let live = Live {
            remote: None,
            generation: 0,
            store,
            link: Link::Connecting,
            session: None,
        };
        crate::state::replace(id, live)
    }

    #[tokio::test]
    async fn restoring_after_a_ui_reload_replaces_only_lost_sessions() {
        let dir = tempfile::tempdir().unwrap();
        net::with_application_home(dir.path().to_owned(), async {
            let id = "0521b66e-0e3e-4094-8abf-f50416cf9005";
            let off = "6262f345-72dc-4681-8b2f-6ffdbacfc8ee";
            let saved: Saved = serde_json::from_value(serde_json::json!({
                "id":id,"label":"Office","paired_origin":"https://office.invalid","token":"test",
                "routes":[{"id":"https://office.invalid","origin":"https://office.invalid","network":"public"}]
            })).unwrap();
            let mut disabled = saved.clone();
            disabled.id = off.into();
            disabled.preferences.enabled = false;
            let restore = || reconcile_with(false, std::future::ready(Ok(remote::Catalog {
                entries: vec![saved.clone(), disabled.clone()],
                ..Default::default()
            })));
            let generation = |key: &str| super::super::with_live(key, |live| live.generation);
            ONLINE.set(false);
            assert!(restore().await.ok);
            let first = generation(id).unwrap();
            let idle = generation(off).unwrap();
            assert!(restore().await.ok);
            assert_eq!(generation(id), Some(first));
            let previous = super::super::with_live(id, |live| live.remote.as_ref().unwrap().wake.clone()).unwrap();
            crate::background::run_queued();
            assert!(restore().await.ok);
            assert_ne!(generation(id), Some(first));
            assert!(super::super::session(id).is_some());
            assert_eq!(generation(off), Some(idle));
            assert!(super::super::session(off).is_none());
            previous.closed().await;
            uninstall(id);
            uninstall(off);
            crate::background::run_queued();
            ONLINE.set(true);
            RESTORED.set(false);
        }).await;
    }

    #[tokio::test]
    async fn another_way_to_reach_a_machine_joins_its_live_session() {
        let id = "7d2c8c5e-3f0b-4c39-9a57-5b8f2a6c1d10";
        let (ssh, relay) = ("ssh://dev@office.invalid", "https://relay.invalid");
        let row = |routes: &[&str]| -> Saved {
            let routes: Vec<_> = routes
                .iter()
                .map(|origin| {
                    let network = if *origin == ssh { "ssh" } else { "public" };
                    serde_json::json!({
                        "id": origin, "origin": origin, "network": network, "connect": *origin == relay
                    })
                })
                .collect();
            serde_json::from_value(serde_json::json!({
                "id": id, "label": "Office", "paired_origin": ssh, "token": "test",
                "connection_revision": 3, "revision": 3 + routes.len(), "routes": routes
            }))
            .unwrap()
        };
        let mut status = row(&[ssh]).status();
        status.phase = Phase::Connected;
        status.active_route = Some(ssh.into());
        let (wake, seen) = watch::channel(remote::Wake::default());
        let (updates, _open) = mpsc::channel(1);
        let generation = install(id, ClientStore::default());
        STATE.with_borrow_mut(|s| {
            s.slots.get_mut(id).unwrap().remote = Some(Entry {
                label: "Office".into(),
                status,
                pinned: false,
                wake,
                updates: updates.downgrade(),
                ready: watch::channel(None).0,
            })
        });
        let catalog = remote::Catalog {
            entries: vec![row(&[ssh, relay])],
            ..Default::default()
        };
        assert!(
            reconcile_with(true, std::future::ready(Ok(catalog)))
                .await
                .ok
        );
        let mut late = row(&[ssh]).status();
        late.phase = Phase::Connected;
        late.active_route = Some(ssh.into());
        let (routes, current) = super::super::with_live(id, |live| {
            apply_remote(live, late).unwrap();
            let status = &live.remote.as_ref().unwrap().status;
            (status.routes.len(), live.generation)
        })
        .unwrap();
        assert_eq!((routes, current), (2, generation));
        assert_eq!(seen.borrow().catalog, 1);
        let over_connect = || route_in_use(id, |route| route.connect);
        assert!(reached_over_connect(id) && !reached_over_connect("absent"));
        assert_eq!(over_connect(), Some(false));

        let keeps = |edit| keeps_connection(id, &edit);
        assert!(keeps(remote::CatalogEdit::RemoveRoute(relay.into())));
        assert!(keeps(remote::CatalogEdit::LeaveConnect));
        assert!(!keeps(remote::CatalogEdit::RemoveRoute(ssh.into())));
        assert!(keeps(remote::CatalogEdit::Order(vec![
            relay.into(),
            ssh.into()
        ])));
        assert!(keeps(remote::CatalogEdit::Order(vec![
            ssh.into(),
            relay.into()
        ])));
        super::super::with_live(id, |live| {
            live.remote.as_mut().unwrap().status.active_route = Some(relay.into());
        });
        assert_eq!(over_connect(), Some(true));
        assert!(!keeps(remote::CatalogEdit::LeaveConnect));
        assert!(keeps(remote::CatalogEdit::Order(vec![
            ssh.into(),
            relay.into()
        ])));
        STATE.with_borrow_mut(|s| s.slots.remove(id));
        RESTORED.set(false);
    }

    #[test]
    fn turning_an_environment_off_and_on_keeps_what_was_not_sent() {
        let id = "switched";
        install(id, ClientStore::default());
        let thread = ThreadId::from_raw("thr_1");
        let options = MessageOptions::default();
        let staged = crate::actions::stage_text(id, thread.clone(), "later".into(), options);
        assert!(staged.is_ok());
        for enabled in [false, true] {
            let store = inherited(id, enabled);
            let held: Vec<_> = store.outboxes().map(|(thread, _)| thread.clone()).collect();
            assert_eq!(held, std::slice::from_ref(&thread), "{enabled}");
            install(id, store);
            assert!(crate::drafts::snapshot().unwrap().contains("later"));
        }
        STATE.with_borrow_mut(|s| s.slots.remove(id));
    }

    #[test]
    fn a_fresh_online_check_wakes_only_the_same_enabled_relay_route_in_backoff() {
        let id = "recent";
        let saved: Saved = serde_json::from_value(serde_json::json!({
            "id":id,"label":"Office","paired_origin":"https://office.invalid","token":"test","revision":7,
            "routes":[{"id":"https://office.invalid","origin":"https://office.invalid","network":"public","connect":true}]
        })).unwrap();
        let mut state = saved.status();
        state.phase = Phase::Backoff;
        let (wake, mut rx) = watch::channel(remote::Wake::default());
        let (ready, _) = watch::channel(None);
        install(id, ClientStore::default());
        STATE.with_borrow_mut(|s| {
            s.slots.get_mut(id).unwrap().remote = Some(Entry {
                label: saved.label.clone(),
                status: state,
                pinned: false,
                wake,
                updates: mpsc::channel(1).0.downgrade(),
                ready,
            })
        });
        let set = |phase, enabled, relay| {
            STATE.with_borrow_mut(|s| {
                let entry = s.slots.get_mut(id).unwrap().remote.as_mut().unwrap();
                entry.status.phase = phase;
                entry.status.preferences.enabled = enabled;
                entry.status.routes[0].connect = relay;
            });
        };
        for (phase, enabled, relay, revision) in [
            (Phase::Connected, true, true, 7),
            (Phase::Blocked, true, true, 7),
            (Phase::Connecting, true, true, 7),
            (Phase::Backoff, false, true, 7),
            (Phase::Backoff, true, false, 7),
            (Phase::Backoff, true, true, 6),
        ] {
            set(phase, enabled, relay);
            discovered_online(id, revision);
            assert!(!rx.has_changed().unwrap());
        }
        set(Phase::Backoff, true, true);
        discovered_online(id, 7);
        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow_and_update().revision, 1);
        assert_eq!(rx.borrow().restart, 0);
        STATE.with_borrow_mut(|s| s.slots.remove(id));
    }

    #[test]
    fn reconnecting_without_a_snapshot_checks_cached_reads_again() {
        let id = "rejoined";
        let generation = install(id, ClientStore::default());
        let connect = || apply_batch(id, generation, vec![Update::Link(Link::Online)]).unwrap();
        let (change, _, online) = connect();
        assert!(online && change.env.recheck_reads && !change.env.reset_reads);
        let (change, _, online) = connect();
        assert!(!online && !change.env.recheck_reads);
        STATE.with_borrow_mut(|s| s.slots.remove(id));
    }
}
