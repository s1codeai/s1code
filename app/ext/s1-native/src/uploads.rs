use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;

use nsh_core::element::timer;
use nsh_core::prelude::*;
use s1_client_core::net::remote::Sending;
use s1_client_core::source::Source;
use s1_client_core::upload::{Fault, Held, Holder, Job, Partial, Stage, Upload, Uploads, is_local};
use s1_client_core::{FrameChange, Link, ThreadChange};
use s1_protocol::attachment::{Attachment, AttachmentRejection};
use s1_protocol::ids::ThreadId;
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::watch;

use crate::background::{self, Running};
use crate::codes::{AttachmentReason, FailureCode};
use crate::live::{self, Session};
use crate::rpc::Failure;
use crate::{actions, drafts, topics};

pub const WAITING_BYTES: u64 = 256 * 1024 * 1024;
const RETAINED_BYTES: u64 = 64 * 1024 * 1024;
const RETRY: Duration = Duration::from_secs(1);
const RETRY_LIMIT: u32 = 5;
const LOST: Fault = Fault::Failed(ErrorCode::Disconnected);

thread_local! {
    static UPLOADS: RefCell<Uploads<Source>> = RefCell::default();
    static RUNNING: RefCell<HashMap<String, Running>> = RefCell::default();
    static DISCARDED: RefCell<HashMap<String, Vec<String>>> = RefCell::default();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum UploadStage {
    Reading,
    Queued,
    Sending,
    Ready,
    Failed,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UploadView {
    pub stage: UploadStage,
    pub local: bool,
    pub sent_bytes: f64,
    pub size_bytes: f64,
    pub retryable: bool,
    pub reason: Option<AttachmentReason>,
    pub code: Option<FailureCode>,
}

impl From<&Upload<Source>> for UploadView {
    fn from(upload: &Upload<Source>) -> Self {
        let (stage, fault) = match &upload.stage {
            Stage::Reading => (UploadStage::Reading, None),
            Stage::Queued => (UploadStage::Queued, None),
            Stage::Sending => (UploadStage::Sending, None),
            Stage::Ready(_) => (UploadStage::Ready, None),
            Stage::Failed(fault) => (UploadStage::Failed, Some(*fault)),
        };
        let (reason, code) = match fault {
            Some(Fault::Rejected(reason)) => (Some(reason.into()), None),
            Some(Fault::Failed(code)) => (None, Some(code.into())),
            None => (None, None),
        };
        Self {
            stage,
            local: upload.source.is_some(),
            sent_bytes: upload.sent() as f64,
            size_bytes: upload.file.size_bytes as f64,
            retryable: upload.retryable(),
            reason,
            code,
        }
    }
}

pub fn view(id: &str) -> Option<UploadView> {
    UPLOADS.with_borrow(|uploads| uploads.get(id).map(UploadView::from))
}

pub fn held(file: &Attachment) -> Held {
    UPLOADS.with_borrow(|uploads| uploads.held(file))
}

pub fn remote_id(id: &str) -> Option<String> {
    UPLOADS.with_borrow(|uploads| uploads.remote_id(id))
}

pub fn image(id: &str) -> Option<(String, Vec<u8>)> {
    let (mime_type, source) = UPLOADS.with_borrow(|uploads| {
        let upload = uploads
            .get(id)
            .filter(|upload| upload.file.is_native_image())?;
        Some((upload.file.mime_type.clone(), upload.source.clone()?))
    })?;
    Some((mime_type, source.read_all().ok()?))
}

pub fn admits(size_bytes: u64) -> Result<(), AttachmentRejection> {
    let waiting = UPLOADS.with_borrow(|uploads| uploads.waiting_bytes(Source::in_memory));
    if waiting + size_bytes > WAITING_BYTES {
        return Err(AttachmentRejection::Backlog);
    }
    Ok(())
}

pub fn add(env_id: &str, file: Attachment, source: Option<Source>) -> Attachment {
    let now = nsh_core::time::unix_ms() as i64;
    UPLOADS.with_borrow_mut(|uploads| uploads.add(env_id, file, source, now))
}

pub fn reupload(env_id: &str, file: &Attachment) -> Attachment {
    let now = nsh_core::time::unix_ms() as i64;
    UPLOADS.with_borrow_mut(|uploads| {
        let data = uploads
            .get(&file.id)
            .and_then(|existing| existing.source.clone());
        let missing = data.is_none();
        let fresh = uploads.add(env_id, file.clone(), data, now);
        if missing {
            uploads.unreadable(&fresh.id, AttachmentRejection::Unavailable);
        }
        fresh
    })
}

pub fn restore(env_id: &str, file: Attachment, remote: Option<String>) {
    UPLOADS.with_borrow_mut(|uploads| uploads.restore(env_id, file, remote));
}

pub fn supply(id: &str, read: Result<Vec<u8>, AttachmentRejection>) {
    let env = UPLOADS.with_borrow_mut(|uploads| {
        let changed = match read {
            Ok(bytes) => {
                let source = Source::from(bytes);
                let size = source.size();
                uploads.supply(id, source, size)
            }
            Err(reason) => uploads.unreadable(id, reason),
        };
        changed.then(|| uploads.get(id).map(|upload| upload.env.clone()))
    });
    if let Some(Some(env)) = env {
        announce(id);
        start(&env);
    }
}

pub fn retry(id: &str) {
    let env = UPLOADS.with_borrow_mut(|uploads| {
        uploads
            .retry(id)
            .then(|| uploads.get(id).map(|upload| upload.env.clone()))
    });
    if let Some(Some(env)) = env {
        announce(id);
        start(&env);
    }
}

pub fn commit(files: &[Attachment]) -> Result<(), Failure> {
    let ids: HashSet<String> = files
        .iter()
        .filter(|file| is_local(&file.id))
        .map(|file| file.id.clone())
        .collect();
    let (again, lost) = UPLOADS.with_borrow_mut(|uploads| {
        let again: Vec<String> = ids.iter().filter(|id| uploads.retry(id)).cloned().collect();
        let lost = files.iter().find_map(|file| match uploads.held(file) {
            Held::Failed(fault) => Some(fault),
            Held::Ready(_) | Held::Moving => None,
        });
        if lost.is_none() {
            uploads.promote(&ids);
        }
        (again, lost)
    });
    for id in again {
        announce(&id);
    }
    match lost {
        Some(fault) => Err(failure(fault)),
        None => Ok(()),
    }
}

fn failure(fault: Fault) -> Failure {
    match fault {
        Fault::Rejected(reason) => RpcError::new(ErrorCode::AttachmentRejected)
            .with("reason", reason.as_str())
            .into(),
        Fault::Failed(code) => FailureCode::from(code).into(),
    }
}

pub fn recover(files: &[Attachment]) -> bool {
    let remote: HashSet<String> = files.iter().map(|file| file.id.clone()).collect();
    let (changed, recovering) = UPLOADS.with_borrow_mut(|uploads| {
        let changed: Vec<String> = uploads
            .iter()
            .filter(
                |upload| matches!(&upload.stage, Stage::Ready(file) if remote.contains(&file.id)),
            )
            .map(|upload| upload.file.id.clone())
            .collect();
        (changed, uploads.expire(&remote))
    });
    for id in &changed {
        announce(id);
    }
    recovering && changed.len() == remote.len()
}

fn announce(id: &str) {
    topics::post_upload(id);
    for (env, thread, change) in holding(id) {
        topics::publish(&env, &FrameChange::of_thread(thread, change));
    }
}

fn holding(id: &str) -> Vec<(String, ThreadId, ThreadChange)> {
    crate::state::STATE.with_borrow(|state| {
        state
            .slots
            .iter()
            .flat_map(|(env, live)| {
                live.store
                    .outboxes()
                    .map(|(thread, outbox)| (env.clone(), thread.clone(), outbox.holding(id)))
            })
            .filter(|(_, _, items)| !items.is_empty())
            .map(|(env, thread, items)| {
                let change = ThreadChange {
                    items,
                    ..ThreadChange::default()
                };
                (env, thread, change)
            })
            .collect()
    })
}

fn online(env_id: &str) -> Option<Session> {
    live::with_live(env_id, |live| {
        live.session.clone().filter(|_| live.link == Link::Online)
    })
    .flatten()
}

pub fn start(env_id: &str) {
    let Some(session) = online(env_id) else {
        return;
    };
    discard(env_id, &session);
    while let Some(job) =
        UPLOADS.with_borrow_mut(|uploads| uploads.next(env_id, session.upload_lanes()))
    {
        let id = job.id.clone();
        topics::post_upload(&id);
        let running = background::run(transfer(env_id.to_owned(), session.clone(), job));
        RUNNING.with_borrow_mut(|tasks| tasks.insert(id, running));
    }
}

fn discard(env_id: &str, session: &Session) {
    DISCARDED.with_borrow_mut(|waiting| {
        if let Some(ids) = waiting.remove(env_id)
            && !session.discard_uploads(&ids)
        {
            waiting.insert(env_id.to_owned(), ids);
        }
    });
}

pub fn forget(env_id: &str) {
    DISCARDED.with_borrow_mut(|waiting| waiting.remove(env_id));
}

async fn transfer(env_id: String, session: Session, job: Job<Source>) {
    let (id, attempt) = (job.id.clone(), job.attempt);
    let result = send(session, job).await;
    RUNNING.with_borrow_mut(|tasks| tasks.remove(&id));
    let ready = result.is_ok();
    let lost = result == Err(LOST);
    let remote = result.as_ref().ok().cloned();
    let settled = UPLOADS.with_borrow_mut(|uploads| {
        let settled = uploads.settle(&id, attempt, result);
        uploads.trim(RETAINED_BYTES, Source::in_memory);
        settled
    });
    if settled {
        announce(&id);
    }
    if let Some(remote) = remote.filter(|_| settled) {
        crate::workstream::uploaded(&id, &remote);
    }
    if settled && ready {
        topics::post_drafts();
        for (env, thread, _) in holding(&id) {
            actions::deliver_later(env, thread);
        }
    }
    if lost {
        let wait = 2u32.pow((attempt as u32).min(RETRY_LIMIT));
        timer(RETRY * wait).await;
    }
    start(&env_id);
}

async fn send(session: Session, job: Job<Source>) -> Result<Attachment, Fault> {
    let (id, attempt) = (job.id, job.attempt);
    let sending = Sending {
        file: job.file,
        source: job.source,
        partial: job.partial,
        urgent: job.urgent,
    };
    let (progress, reports) = watch::channel(None);
    let sent = live::remote::offload_abortable(async move {
        let report = |partial: &Partial| {
            progress.send_replace(Some(partial.clone()));
        };
        session.upload(sending, report).await
    });
    let (sent, ()) = futures::join!(sent, follow(&id, attempt, reports));
    sent.unwrap_or(Err(LOST))
}

async fn follow(id: &str, attempt: u64, mut reports: watch::Receiver<Option<Partial>>) {
    while reports.changed().await.is_ok() {
        let latest = reports.borrow_and_update().clone();
        let moved = latest.is_some_and(|partial| {
            UPLOADS.with_borrow_mut(|uploads| uploads.progress(id, attempt, partial))
        });
        if moved {
            topics::post_upload(id);
        }
    }
}

pub fn sweep() {
    if UPLOADS.with_borrow(Uploads::is_empty) {
        return;
    }
    let (mut live, history) = drafts::holders();
    crate::state::STATE.with_borrow(|state| {
        for (_, outbox) in state.slots.values().flat_map(|slot| slot.store.outboxes()) {
            live.extend(outbox.attachments().map(|file| file.id.clone()));
        }
    });
    let swept = UPLOADS.with_borrow_mut(|uploads| {
        uploads.sweep(|id| {
            if live.contains(id) || crate::workstream::holds(id) {
                Holder::Live
            } else if history.contains(id) {
                Holder::History
            } else {
                Holder::Gone
            }
        })
    });
    let stopped = swept.released.iter().map(|gone| &gone.id);
    for id in stopped.chain(&swept.paused) {
        if let Some(task) = RUNNING.with_borrow_mut(|tasks| tasks.remove(id)) {
            task.cancel();
        }
    }
    let mut affected: BTreeSet<String> = UPLOADS.with_borrow(|uploads| {
        let envs = uploads.iter().map(|upload| upload.env.clone());
        envs.collect()
    });
    for gone in swept.released {
        if let Some(remote) = gone.remote {
            DISCARDED.with_borrow_mut(|waiting| {
                waiting.entry(gone.env.clone()).or_default().push(remote)
            });
            affected.insert(gone.env);
        }
    }
    for env in affected {
        start(&env);
    }
}
