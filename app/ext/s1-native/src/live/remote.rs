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
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use tokio::sync::{mpsc, watch};

pub struct Entry {
    pub label: String,
    pub status: Status,
    wake: watch::Sender<remote::Wake>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PairingPreview {
    pub attempt_id: Option<String>,
    pub env_id: Option<String>,
    pub label: Option<String>,
    pub origin: Option<String>,
    pub code: Option<FailureCode>,
}

thread_local! {
    static INVITES:RefCell<HashMap<String,Invitation>>=RefCell::new(HashMap::new());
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
        Failure::Storage => FailureCode::EnvironmentStorage,
        Failure::ClockSkew
        | Failure::RelayError
        | Failure::ApprovalPending
        | Failure::TunnelDown
        | Failure::OriginUnreachable
        | Failure::Dns
        | Failure::Tls
        | Failure::Refused
        | Failure::Timeout
        | Failure::InvalidResponse
        | Failure::Unknown
        | Failure::EndpointUnavailable
        | Failure::NotLinked
        | Failure::TunnelPending
        | Failure::TunnelNotEnabled => FailureCode::Disconnected,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn worker() -> Result<&'static tokio::runtime::Runtime, Failure> {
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
async fn perform<T: Send + 'static>(
    f: impl Future<Output = Result<T, Failure>> + Send + 'static,
) -> Result<T, Failure> {
    worker()?
        .spawn(f)
        .await
        .map_err(|_| Failure::EndpointUnavailable)?
}
#[cfg(target_arch = "wasm32")]
async fn perform<T>(f: impl Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
    f.await
}

fn start(saved: Saved) -> Result<(), Failure> {
    saved.validate()?;
    let id = saved.id.clone();
    let (tx, rx) = mpsc::unbounded_channel();
    let (wake, signal) = watch::channel(remote::Wake {
        online: ONLINE.get(),
        ..Default::default()
    });
    let (session, inbox) = net::remote_channel();
    let entry = Entry {
        label: saved.label.clone(),
        status: saved.status(),
        wake,
    };
    let run = remote::supervise(saved, inbox, tx, signal);
    #[cfg(not(target_arch = "wasm32"))]
    worker()?.spawn(run);
    #[cfg(target_arch = "wasm32")]
    spawn(run);
    let generation = super::install(
        &id,
        Live {
            remote: Some(entry),
            generation: 0,
            link: Link::Connecting,
            store: ClientStore::default(),
            session: Some(Session::Network(session)),
        },
    );
    for thread in topics::watched_threads(&id) {
        super::watch(&id, &thread)
    }
    spawn(pump(id, generation, rx));
    Ok(())
}

pub fn start_restore() {
    spawn(async {
        restore().await;
    });
}

pub async fn restore() -> ActionResult {
    let edit = EDIT.with(Clone::clone);
    let _guard = edit.lock().await;
    if RESTORED.get() {
        return ActionResult::ok();
    }
    match perform(remote::load_report()).await {
        Ok(report) => {
            let mut invalid = report.invalid;
            for entry in report.entries {
                if crate::state::known(&entry.id) {
                    continue;
                }
                if start(entry).is_err() {
                    invalid = true;
                }
            }
            if invalid {
                return ActionResult::failed(FailureCode::EnvironmentStorage);
            }
            RESTORED.set(true);
            ActionResult::ok()
        }
        Err(error) => ActionResult::failed(code(error)),
    }
}

pub async fn preview(link: String) -> PairingPreview {
    match perform(async move { remote::preview(&link).await }).await {
        Ok(invite) => {
            let id = NEXT.with(|next| {
                let id = next.get() + 1;
                next.set(id);
                format!("pair_{id}")
            });
            let result = PairingPreview {
                attempt_id: Some(id.clone()),
                env_id: Some(invite.descriptor.environment_id.clone()),
                label: Some(invite.descriptor.label.clone()),
                origin: Some(invite.origin().to_owned()),
                code: None,
            };
            INVITES.with_borrow_mut(|invites| invites.insert(id, invite));
            result
        }
        Err(err) => PairingPreview {
            code: Some(code(err)),
            ..Default::default()
        },
    }
}
pub fn cancel(id: &str) {
    INVITES.with_borrow_mut(|invites| invites.remove(id));
}

pub async fn confirm(id: String, label: String) -> ActionResult {
    let edit = EDIT.with(Clone::clone);
    let _guard = edit.lock().await;
    let Some(invite) = INVITES.with_borrow_mut(|invites| invites.remove(&id)) else {
        return ActionResult::failed(FailureCode::InvalidPairingLink);
    };
    let result = perform(remote::register(invite, label)).await;
    match result.and_then(|entry| {
        let id = entry.id.clone();
        start(entry)?;
        Ok(id)
    }) {
        Ok(id) => ActionResult::with_id(id),
        Err(err) => ActionResult::failed(code(err)),
    }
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
        entry
            .wake
            .send_modify(|generation| generation.revision = generation.revision.wrapping_add(1));
        ActionResult::ok()
    })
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
    crate::terminal::forget(&id);
    crate::drafts::forget(&id);
    let previous = topics::previous_threads(&id);
    STATE.with_borrow_mut(|s| s.slots.remove(&id));
    topics::publish_reset(&id, previous);
    ActionResult::ok()
}

pub(super) async fn pump(id: String, generation: u64, mut rx: mpsc::UnboundedReceiver<Update>) {
    while let Some(first) = rx.recv().await {
        let mut batch = vec![first];
        while let Ok(more) = rx.try_recv() {
            batch.push(more)
        }
        let applied = STATE.with_borrow_mut(|state| {
            let live = state.slots.get_mut(&id)?;
            if live.generation != generation {
                return None;
            }
            let mut change = FrameChange::default();
            let mut links = false;
            let mut online = false;
            for update in batch {
                let next = match update {
                    Update::Remote(status) => {
                        let remote = live.remote.as_mut()?;
                        online |= status.phase == Phase::Connected
                            && remote.status.phase != Phase::Connected;
                        live.link = match status.phase {
                            Phase::Connected => Link::Online,
                            Phase::Connecting | Phase::Available => Link::Connecting,
                            Phase::Offline | Phase::Blocked | Phase::Backoff => {
                                Link::Offline(OfflineReason::Disconnected)
                            }
                        };
                        links |= remote.status != status;
                        remote.label = status.label.clone();
                        remote.status = status;
                        continue;
                    }
                    Update::Link(link) => {
                        online |= link == Link::Online && live.link != Link::Online;
                        links |= live.link != link;
                        live.link = link;
                        continue;
                    }
                    Update::Snapshot(s) => live.store.reset_env(*s),
                    Update::Subscribed(thread, s) => live.store.apply_subscription(thread, s),
                    Update::Event(frame) => {
                        crate::terminal::on_frame(&id, &frame);
                        live.store.apply_frame(&frame)
                    }
                    Update::SubscribeFailed(..) => continue,
                };
                change.merge(next);
            }
            Some((change, links, online))
        });
        let Some((change, links, online)) = applied else {
            break;
        };
        if links {
            topics::post_environments()
        }
        topics::publish(&id, &change);
        if online {
            crate::terminal::reattach(&id)
        }
    }
}
