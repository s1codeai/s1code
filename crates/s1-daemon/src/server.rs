use std::collections::HashMap;
use std::sync::Arc;

use s1_protocol::ids::ThreadId;
use s1_protocol::ops::{
    Empty, EnvSubscribe, GitCommitCreate, GitCommitMessageGenerate, GitPull, GitPush,
    GitStatusRefresh, Hello, HistoryPage, ThreadCreate, ThreadDelete, ThreadFork, ThreadHistory,
    ThreadMoveToWorktree, ThreadSubscribe, ThreadSubscription, ThreadUnsubscribe,
    WorktreeBulkPreview, WorktreeBulkRemove, WorktreeCleanup, WorktreeClearCaches, WorktreeList,
    WorktreeRefresh, WorktreeRemove, WorktreeRestore,
};
use s1_protocol::rpc::{EventFrame, Op, Request, Response, ServerMessage, StreamId};
use s1_protocol::terminal::{ProviderLogin, TerminalAttach, TerminalDetach, TerminalOpen};
use s1_protocol::{ErrorCode, RpcError};
use s1_transport::{Connection, LocalListener, TransportError};
use tokio::sync::{Notify, broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::engine::Engine;

const SNAPSHOT_ITEMS: u32 = 50;
const CATCHUP_LIMIT: u64 = 2000;

pub async fn serve(engine: Arc<Engine>, listener: LocalListener) {
    loop {
        match listener.accept().await {
            Ok(conn) => {
                let engine = engine.clone();
                tokio::spawn(async move { handle_connection(engine, conn).await });
            }
            Err(err) => {
                tracing::warn!("accept failed: {err}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
    }
}

pub async fn handle_connection(engine: Arc<Engine>, conn: Connection) {
    let (mut writer, mut reader) = conn.split();
    let (out, mut out_rx) = mpsc::unbounded_channel::<ServerMessage>();
    let writer_task = tokio::spawn(async move {
        while let Some(message) = out_rx.recv().await {
            if writer.send_json(&message).await.is_err() {
                break;
            }
        }
    });
    let lagged = Arc::new(Notify::new());
    let mut session = Session {
        engine,
        out,
        greeted: false,
        subscriptions: HashMap::new(),
        lagged: lagged.clone(),
    };
    loop {
        let received = tokio::select! {
            received = reader.recv_json::<Request>() => received,
            _ = lagged.notified() => {
                tracing::warn!("closing connection whose env subscription lagged");
                break;
            }
        };
        match received {
            Ok(Some(request)) => session.on_request(request).await,
            Ok(None) => break,
            Err(TransportError::Json(err)) => {
                tracing::debug!("malformed request: {err}");
                continue;
            }
            Err(err) => {
                tracing::debug!("connection error: {err}");
                break;
            }
        }
    }
    for (_, task) in session.subscriptions.drain() {
        task.abort();
    }
    drop(session);
    let _ = writer_task.await;
}

struct Session {
    engine: Arc<Engine>,
    out: mpsc::UnboundedSender<ServerMessage>,
    greeted: bool,
    subscriptions: HashMap<StreamId, JoinHandle<()>>,
    lagged: Arc<Notify>,
}

fn response(id: &str, result: Result<serde_json::Value, RpcError>) -> ServerMessage {
    ServerMessage::Response(match result {
        Ok(value) => Response::success(id, value),
        Err(error) => Response::failure(id, error),
    })
}

impl Session {
    fn reply(&self, id: &str, result: Result<serde_json::Value, RpcError>) {
        let _ = self.out.send(response(id, result));
    }

    async fn on_request(&mut self, request: Request) {
        if !self.greeted && request.op != Hello::NAME {
            self.reply(
                &request.id,
                Err(RpcError::new(ErrorCode::HandshakeRequired)),
            );
            return;
        }
        match request.op.as_str() {
            Hello::NAME => {
                let result = self.engine.handle(&request).await;
                self.greeted = result.is_ok();
                self.reply(&request.id, result);
            }
            EnvSubscribe::NAME => self.subscribe_env(&request),
            ThreadSubscribe::NAME => self.subscribe_thread(&request),
            ThreadUnsubscribe::NAME => {
                let result = request.params::<ThreadUnsubscribe>().map(|p| {
                    if let Some(task) = self.subscriptions.remove(&StreamId::Thread(p.thread_id)) {
                        task.abort();
                    }
                    serde_json::json!(Empty {})
                });
                self.reply(&request.id, result);
            }
            TerminalAttach::NAME => {
                let attached = request.params::<TerminalAttach>().and_then(|p| {
                    let (attachment, forward) = self.engine.terminals().attach(
                        &p.terminal_id,
                        p.after,
                        self.out.clone(),
                    )?;
                    let value = serde_json::to_value(attachment).map_err(RpcError::internal)?;
                    Ok((value, StreamId::Terminal(p.terminal_id), forward))
                });
                match attached {
                    Ok((value, stream, forward)) => {
                        self.reply(&request.id, Ok(value));
                        if let Some(old) = self.subscriptions.insert(stream, tokio::spawn(forward))
                        {
                            old.abort();
                        }
                    }
                    Err(err) => self.reply(&request.id, Err(err)),
                }
            }
            TerminalDetach::NAME => {
                let result = request.params::<TerminalDetach>().map(|p| {
                    if let Some(task) = self
                        .subscriptions
                        .remove(&StreamId::Terminal(p.terminal_id))
                    {
                        task.abort();
                    }
                    serde_json::json!(Empty {})
                });
                self.reply(&request.id, result);
            }
            ThreadHistory::NAME => {
                let result = request.params::<ThreadHistory>().and_then(|p| {
                    let (items, has_more) = self.engine.store().history(
                        &p.thread_id,
                        &p.before_item,
                        p.limit.min(200),
                    )?;
                    let turns = self
                        .engine
                        .store()
                        .turns_for(&p.thread_id, &items)
                        .unwrap_or_default();
                    serde_json::to_value(HistoryPage {
                        items,
                        turns,
                        has_more,
                    })
                    .map_err(RpcError::internal)
                });
                self.reply(&request.id, result);
            }
            GitCommitCreate::NAME
            | GitCommitMessageGenerate::NAME
            | GitPull::NAME
            | GitPush::NAME
            | GitStatusRefresh::NAME
            | TerminalOpen::NAME
            | ProviderLogin::NAME
            | s1_protocol::ops::AcpRegistryList::NAME
            | s1_protocol::ops::AcpRegistryPrepare::NAME
            | s1_protocol::ops::AgentRefresh::NAME
            | s1_protocol::ops::ProviderRefresh::NAME
            | s1_protocol::ops::ThreadProvision::NAME
            | s1_protocol::ops::WorktreeSetupRetry::NAME
            | s1_protocol::ops::WorktreeSetupLocal::NAME
            | s1_protocol::ops::MessageSend::NAME
            | ThreadCreate::NAME
            | ThreadDelete::NAME
            | ThreadFork::NAME
            | ThreadMoveToWorktree::NAME
            | WorktreeBulkPreview::NAME
            | WorktreeBulkRemove::NAME
            | WorktreeCleanup::NAME
            | WorktreeClearCaches::NAME
            | WorktreeList::NAME
            | WorktreeRefresh::NAME
            | WorktreeRemove::NAME
            | WorktreeRestore::NAME => {
                let engine = self.engine.clone();
                let out = self.out.downgrade();
                tokio::spawn(async move {
                    let result = engine.handle(&request).await;
                    if let Some(out) = out.upgrade() {
                        let _ = out.send(response(&request.id, result));
                    }
                });
            }
            _ => {
                let result = self.engine.handle(&request).await;
                self.reply(&request.id, result);
            }
        }
    }

    fn subscribe_env(&mut self, request: &Request) {
        let mut live = self.engine.hub().subscribe_env();
        let env_seq = self.engine.hub().env_seq();
        let snapshot = match self.engine.env_snapshot(env_seq) {
            Ok(snapshot) => snapshot,
            Err(err) => return self.reply(&request.id, Err(err)),
        };
        self.reply(
            &request.id,
            serde_json::to_value(snapshot).map_err(RpcError::internal),
        );
        let out = self.out.clone();
        let lagged = self.lagged.clone();
        let task = tokio::spawn(async move {
            loop {
                match live.recv().await {
                    Ok(frame) if frame.seq > env_seq => {
                        if out.send(ServerMessage::Event(frame)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!("env subscriber lagged by {n}");
                        lagged.notify_one();
                        break;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        if let Some(old) = self.subscriptions.insert(StreamId::Env, task) {
            old.abort();
        }
    }

    fn subscribe_thread(&mut self, request: &Request) {
        let params = match request.params::<ThreadSubscribe>() {
            Ok(p) => p,
            Err(err) => return self.reply(&request.id, Err(err)),
        };
        let store = self.engine.store().clone();
        let thread = match store.thread(&params.thread_id) {
            Ok(t) => t,
            Err(err) => return self.reply(&request.id, Err(err.into())),
        };
        let live = self.engine.hub().subscribe_thread(&thread.thread_id);
        let last_seq = store
            .thread(&thread.thread_id)
            .map(|t| t.last_seq)
            .unwrap_or(0);
        let catchup = params.after_seq.filter(|after| {
            thread.worktree_setup.is_none()
                && *after <= last_seq
                && store
                    .event_count_after(&thread.thread_id, *after)
                    .is_ok_and(|n| n <= CATCHUP_LIMIT)
        });
        let (result, cursor, replay) = match catchup {
            Some(after) => (
                Ok(ThreadSubscription::Catchup { from_seq: after }),
                after,
                true,
            ),
            None => match store.snapshot(&thread.thread_id, SNAPSHOT_ITEMS) {
                Ok((snapshot_seq, items, has_more)) => {
                    let turns = store
                        .turns_for(&thread.thread_id, &items)
                        .unwrap_or_default();
                    (
                        Ok(ThreadSubscription::Snapshot {
                            snapshot_seq,
                            items,
                            turns,
                            has_more,
                        }),
                        snapshot_seq,
                        false,
                    )
                }
                Err(err) => (Err(RpcError::from(err)), 0, false),
            },
        };
        let ok = result.is_ok();
        self.reply(
            &request.id,
            result.and_then(|r| serde_json::to_value(r).map_err(RpcError::internal)),
        );
        if !ok {
            return;
        }
        let out = self.out.clone();
        let thread_id = thread.thread_id.clone();
        let task = tokio::spawn(forward_thread(
            store,
            thread_id.clone(),
            live,
            cursor,
            replay,
            out,
        ));
        if let Some(old) = self.subscriptions.insert(StreamId::Thread(thread_id), task) {
            old.abort();
        }
    }
}

async fn forward_thread(
    store: Arc<crate::store::Store>,
    thread: ThreadId,
    mut live: broadcast::Receiver<EventFrame>,
    mut cursor: u64,
    replay: bool,
    out: mpsc::UnboundedSender<ServerMessage>,
) {
    if replay && !send_stored(&store, &thread, &mut cursor, &out) {
        return;
    }
    loop {
        match live.recv().await {
            Ok(frame) if frame.seq > cursor => {
                cursor = frame.seq;
                if out.send(ServerMessage::Event(frame)).is_err() {
                    return;
                }
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => {
                if !send_stored(&store, &thread, &mut cursor, &out) {
                    return;
                }
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

fn send_stored(
    store: &crate::store::Store,
    thread: &ThreadId,
    cursor: &mut u64,
    out: &mpsc::UnboundedSender<ServerMessage>,
) -> bool {
    loop {
        let batch = match store.events_after(thread, *cursor, 500) {
            Ok(batch) => batch,
            Err(err) => {
                tracing::error!("catch-up read failed: {err}");
                return false;
            }
        };
        if batch.is_empty() {
            return true;
        }
        for (seq, event) in batch {
            *cursor = seq;
            if out
                .send(ServerMessage::Event(EventFrame::thread(
                    thread.clone(),
                    seq,
                    &event,
                )))
                .is_err()
            {
                return false;
            }
        }
    }
}
