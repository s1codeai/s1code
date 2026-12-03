use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use futures_channel::oneshot;
use nsh_core::prelude::*;
use s1_client_core::ClientStore;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::ops::{
    Empty, EnvSubscribe, Hello, HelloParams, ThreadHistory, ThreadHistoryParams, ThreadRef,
    ThreadSubscribe, ThreadSubscribeParams, ThreadUnsubscribe,
};
use s1_protocol::rpc::{Op, Request, Response, ServerMessage};
use s1_protocol::{ErrorCode, RpcError};

use crate::codes::{Connection, OfflineReason};
use crate::failure::ActionResult;
use crate::publish::{post_environments, previous_threads, publish, publish_reset};
use crate::state::{Link, STATE, SUBSCRIBERS, Source, replace};

enum Pending {
    Hello,
    Snapshot,
    Thread(ThreadId),
    Reply(oneshot::Sender<Response>),
    Ignore,
}

struct Wire {
    send: Callback<String>,
    namespace: String,
    serial: Cell<u64>,
    pending: RefCell<HashMap<String, Pending>>,
}

#[derive(Clone)]
pub struct Session(Rc<Wire>);

impl Session {
    fn next(&self) -> u64 {
        let next = self.0.serial.get() + 1;
        self.0.serial.set(next);
        next
    }

    pub fn message_id(&self) -> ClientMsgId {
        ClientMsgId::from_raw(format!("cm_{}_{}", self.0.namespace, self.next()))
    }

    fn send<O: Op>(&self, params: &O::Params, pending: Pending) -> Result<(), RpcError> {
        let id = self.next().to_string();
        let request = Request::new::<O>(id.clone(), params).map_err(RpcError::internal)?;
        let text = serde_json::to_string(&request).map_err(RpcError::internal)?;
        self.0.pending.borrow_mut().insert(id, pending);
        self.0.send.post(text);
        Ok(())
    }

    pub async fn request<O: Op>(&self, params: &O::Params) -> Result<O::Output, RpcError> {
        let (tx, rx) = oneshot::channel();
        self.send::<O>(params, Pending::Reply(tx))?;
        rx.await
            .map_err(|_| RpcError::new(ErrorCode::Disconnected))?
            .decode::<O>()
    }
}

pub struct Live {
    pub store: ClientStore,
    pub link: Link,
    session: Option<Session>,
}

fn with_live<T>(f: impl FnOnce(&mut Live) -> T) -> Option<T> {
    STATE.with(|s| match &mut s.borrow_mut().source {
        Source::Live(live) => Some(f(live)),
        _ => None,
    })
}

pub fn session() -> Option<Session> {
    with_live(|live| live.session.clone()).flatten()
}

pub fn opened(namespace: String, send: Callback<String>) {
    let socket = Session(Rc::new(Wire {
        send,
        namespace,
        serial: Cell::new(0),
        pending: RefCell::new(HashMap::new()),
    }));
    if with_live(|live| {
        live.session = Some(socket.clone());
        live.link = Link::plain(Connection::Connecting);
    })
    .is_none()
    {
        let previous = previous_threads();
        replace(Source::Live(Box::new(Live {
            store: ClientStore::default(),
            link: Link::plain(Connection::Connecting),
            session: Some(socket.clone()),
        })));
        publish_reset(previous);
    }
    post_environments();
    let hello = HelloParams {
        version: s1_protocol::version::PROTOCOL_VERSION,
        client_name: "s1code-web".into(),
        client_version: env!("CARGO_PKG_VERSION").into(),
    };
    let _ = socket.send::<Hello>(&hello, Pending::Hello);
}

fn on_response(session: &Session, response: Response) -> Result<(), RpcError> {
    let pending = session.0.pending.borrow_mut().remove(&response.id);
    match pending {
        Some(Pending::Hello) => {
            response.decode::<Hello>()?;
            session.send::<EnvSubscribe>(&Empty {}, Pending::Snapshot)?;
        }
        Some(Pending::Snapshot) => {
            let snapshot = response.decode::<EnvSubscribe>()?;
            let watched: Vec<_> =
                SUBSCRIBERS.with(|s| s.borrow().items.keys().map(|(_, id)| id.clone()).collect());
            let change = with_live(|live| {
                live.link = Link::plain(Connection::Online);
                live.store.reset_env(snapshot)
            });
            for id in watched {
                watch(&id);
            }
            crate::terminal::reattach();
            post_environments();
            if let Some(change) = change {
                publish(&change);
            }
        }
        Some(Pending::Thread(id)) => {
            if let Ok(sub) = response.decode::<ThreadSubscribe>()
                && let Some(change) = with_live(|live| live.store.apply_subscription(id, sub))
            {
                publish(&change);
            }
        }
        Some(Pending::Reply(tx)) => {
            let _ = tx.send(response);
        }
        _ => {}
    }
    Ok(())
}

pub fn closed() {
    if with_live(|live| {
        if let Some(session) = live.session.take() {
            session.0.pending.borrow_mut().clear();
        }
        live.link = Link {
            connection: Connection::Offline,
            error: Some(OfflineReason::Disconnected),
            rejection: None,
        };
    })
    .is_some()
    {
        post_environments();
    }
}

pub fn receive(text: &str) {
    match serde_json::from_str::<ServerMessage>(text) {
        Ok(ServerMessage::Response(response)) => {
            if let Some(session) = session()
                && let Err(error) = on_response(&session, response)
            {
                closed();
                with_live(|live| {
                    live.link.error = Some(OfflineReason::Rejected);
                    live.link.rejection = Some(error.code.into());
                });
                post_environments();
            }
        }
        Ok(ServerMessage::Event(frame)) => {
            crate::terminal::on_frame(&frame);
            if let Some(change) = with_live(|live| live.store.apply_frame(&frame)) {
                publish(&change);
            }
        }
        Err(_) => {}
    }
}

pub fn watch(thread: &str) {
    let id = ThreadId::from_raw(thread);
    let Some((Some(session), after_seq)) = with_live(|live| {
        (
            live.session.clone(),
            live.store
                .thread(&id)
                .map(|t| t.last_seq)
                .filter(|s| *s > 0),
        )
    }) else {
        return;
    };
    let params = ThreadSubscribeParams {
        thread_id: id.clone(),
        after_seq,
    };
    let _ = session.send::<ThreadSubscribe>(&params, Pending::Thread(id));
}

pub fn unwatch(thread: &str) {
    if let Some(session) = session() {
        let params = ThreadRef {
            thread_id: ThreadId::from_raw(thread),
        };
        let _ = session.send::<ThreadUnsubscribe>(&params, Pending::Ignore);
    }
}

pub fn has_more(thread: &str) -> bool {
    with_live(|live| {
        live.store
            .thread(&ThreadId::from_raw(thread))
            .is_some_and(|t| t.has_more_before)
    })
    .unwrap_or(false)
}

pub async fn load_older(session: Session, thread: String) -> ActionResult {
    let id = ThreadId::from_raw(thread);
    let Some(before_item) = with_live(|live| {
        live.store
            .thread(&id)
            .filter(|t| t.has_more_before)
            .and_then(|t| t.item_ids().first().cloned())
    })
    .flatten() else {
        return ActionResult::ok();
    };
    let params = ThreadHistoryParams {
        thread_id: id.clone(),
        before_item,
        limit: 50,
    };
    match session.request::<ThreadHistory>(&params).await {
        Ok(page) => {
            if let Some(change) = with_live(|live| {
                live.store
                    .prepend_history(&id, page.items, page.turns, page.has_more)
            }) {
                publish(&change);
            }
            ActionResult::ok()
        }
        Err(err) => ActionResult::failed(err.code),
    }
}
