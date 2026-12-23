use super::*;
use crate::{rpc::server, sync::LockExt};
use s1_protocol::{
    ids::{RequestId, ThreadId},
    peer::{Query, ThreadPage, ThreadRead, Window},
};
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Readers(Mutex<HashMap<RequestId, oneshot::Sender<()>>>);

struct Active<'a>(&'a Readers, RequestId);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.0.locked().remove(&self.1);
    }
}

impl Readers {
    pub(super) fn close(&self, key: &RequestId) {
        if let Some(sender) = self.0.locked().remove(key) {
            let _ = sender.send(());
        }
    }

    pub(super) async fn read(
        &self,
        peers: &Peers,
        engine: &Engine,
        request: ThreadRead,
    ) -> Result<ThreadPage, Failure> {
        let (sender, mut cancelled) = oneshot::channel();
        let key = request.request_id.clone();
        {
            let mut readers = self.0.locked();
            if key.as_str().len() > 128 || readers.contains_key(&key) {
                return Err(Failure::Refused);
            }
            readers.insert(key.clone(), sender);
        }
        let _active = Active(self, key);
        let mut changed = peers.changes.subscribe();
        let query = peers.read_thread(engine, &request);
        tokio::pin!(query);
        loop {
            tokio::select! {
                biased;
                _=&mut cancelled=>return Err(Failure::Refused),
                change=changed.changed()=>{
                    change.map_err(|_|Failure::Unreachable)?;
                    peers.existing(&request.environment_id,engine.clock().now_ms())?;
                }
                result=&mut query=>return result,
            }
        }
    }
}

fn page_failure(error: RpcError) -> Failure {
    if error.code == ErrorCode::NotFound {
        Failure::ThreadMissing
    } else {
        Failure::Storage
    }
}

fn current(engine: &Engine, thread: &ThreadId, after_seq: Option<u64>) -> Result<Window, Failure> {
    let (subscription, follow) = server::timeline::read_thread(
        engine,
        TimelineParams {
            read: ThreadSubscribeParams {
                thread_id: thread.clone(),
                after_seq,
            },
            compact_commands: true,
            coalesce_events: false,
        },
    )
    .map_err(page_failure)?;
    if let ThreadSubscription::Catchup { .. } = subscription
        && follow.replay.len() > 128
    {
        return current(engine, thread, None);
    }
    Ok(Window::Current {
        subscription,
        events: follow.replay,
    })
}

fn page(engine: &Engine, request: ThreadRead) -> Result<ThreadPage, Failure> {
    let thread_id = request.thread_id;
    let thread = engine
        .store()
        .thread(&thread_id)
        .map_err(|_| Failure::ThreadMissing)?;
    let window = match request.query {
        Query::Watch { after_seq } => current(engine, &thread_id, after_seq)?,
        Query::Earlier { before_item } => Window::Earlier {
            page: server::history_for(
                engine.store(),
                TimelineParams {
                    read: ThreadHistoryParams {
                        thread_id: thread_id.clone(),
                        before_item,
                        limit: HistoryWindow::EARLIER.items,
                    },
                    compact_commands: true,
                    coalesce_events: false,
                },
            )
            .map_err(page_failure)?,
        },
        Query::Item { item_id } => Window::Item {
            item: Box::new(
                engine
                    .store()
                    .item(&thread_id, &item_id)
                    .map_err(|_| Failure::Storage)?
                    .ok_or(Failure::ThreadMissing)?,
            ),
        },
    };
    Ok(ThreadPage {
        environment_id: request.environment_id,
        thread_id,
        title: thread.title,
        label: engine.name(),
        status: thread.status,
        window,
    })
}

pub(super) async fn serve(
    engine: &Engine,
    origin: &Origin,
    headers: &http::HeaderMap,
    body: &[u8],
) -> Result<Reply, AuthError> {
    let mut changes = origin.invalidation.subscribe();
    let (_, session, mut expires) = oauth::authorize(engine, headers)?;
    let request: ThreadRead = decode(body, false)?;
    if request.environment_id != origin.identity.id.to_string() {
        return Err(AuthError::Invalid);
    }
    let now = engine.clock().now_ms();
    if now + SESSION_MS - expires >= 24 * 60 * 60_000 {
        expires = engine.store().renew_peer(&session, now, now + SESSION_MS)?;
    }
    if let Query::Watch {
        after_seq: Some(after),
    } = &request.query
    {
        let mut events = engine.hub().subscribe_thread(&request.thread_id);
        if engine
            .store()
            .thread(&request.thread_id)
            .is_ok_and(|info| info.last_seq == *after)
        {
            tokio::select! {
                _=events.recv()=>(),
                _=changes.changed()=>(),
                ()=tokio::time::sleep(Duration::from_secs(20))=>(),
            }
        }
    }
    oauth::authorize(engine, headers)?;
    let mut response = json(page(engine, request))?;
    response.headers_mut().insert(
        LINK_EXPIRY,
        header::HeaderValue::from_str(&crate::mcp::time::IsoTime(expires).format())
            .map_err(|_| AuthError::Unavailable)?,
    );
    Ok(response)
}
