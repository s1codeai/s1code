use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use futures_channel::oneshot;
use nsh_core::prelude::*;
use s1_client_core::attachment::upload_params;
use s1_client_core::net::remote::Sending;
use s1_client_core::upload::Fault;
use s1_client_core::{ClientStore, FrameChange, Link, OfflineReason};
use s1_protocol::attachment::Attachment;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::ops::{
    AttachmentUpload, EnvSubscribe, EnvWatch, Hello, HelloParams, ThreadRef, ThreadSubscribe,
    ThreadSubscribeParams, ThreadUnsubscribe,
};
use s1_protocol::ops::{Timeline, TimelineParams};
use s1_protocol::rpc::{Op, Request, Response, ServerMessage};
use s1_protocol::{ErrorCode, RpcError};

use super::{Live, Session, install, session, watch, with_live};
use crate::bridge::ActionResult;
use crate::state::LOCAL;
use crate::topics::{post_environments, publish, watched_threads};

enum Pending {
    Hello,
    Snapshot,
    Thread(ThreadId),
    Reply(oneshot::Sender<Response>),
    Ignore,
}

struct Page {
    name: String,
    serial: u64,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page {
        name: format!("{:x}", nsh_core::time::unix_ms() as u64),
        serial: 0,
    });
}

pub fn name_page(name: String) {
    PAGE.with_borrow_mut(|page| page.name = name);
}

struct Wire {
    send: Callback<String>,
    serial: Cell<u64>,
    pending: RefCell<HashMap<String, Pending>>,
}

#[derive(Clone)]
pub struct DevSession(Rc<Wire>);

impl DevSession {
    fn next(&self) -> u64 {
        let next = self.0.serial.get() + 1;
        self.0.serial.set(next);
        next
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

    pub async fn upload(&self, sending: Sending) -> Result<Attachment, Fault> {
        let Sending { file, source, .. } = sending;
        let bytes = source.read_all().map_err(Fault::Rejected)?;
        let (_, params) =
            upload_params(&file.name, &file.mime_type, &bytes).map_err(Fault::Rejected)?;
        Ok(self.request::<AttachmentUpload>(&params).await?)
    }

    pub fn watch(&self, thread: ThreadId, after_seq: Option<u64>) {
        let params = ThreadSubscribeParams {
            thread_id: thread.clone(),
            after_seq,
        };
        let _ = self.send::<Timeline<ThreadSubscribe>>(
            &TimelineParams {
                read: params,
                compact_commands: true,
                coalesce_events: true,
                lead_outline: true,
                project_asks: true,
                project_cards: true,
                project_news: true,
            },
            Pending::Thread(thread),
        );
    }

    pub fn unwatch(&self, thread: ThreadId) {
        self.0
            .pending
            .borrow_mut()
            .retain(|_, pending| !matches!(pending, Pending::Thread(id) if *id == thread));
        let params = ThreadRef { thread_id: thread };
        let _ = self.send::<ThreadUnsubscribe>(&params, Pending::Ignore);
    }
}

pub fn client_msg_id() -> ClientMsgId {
    PAGE.with_borrow_mut(|Page { name, serial }| {
        *serial += 1;
        ClientMsgId::from_raw(format!("{}{name}_{serial}", ClientMsgId::PREFIX))
    })
}

pub fn history_failed(error: RpcError) -> ActionResult {
    ActionResult::failed(error.code)
}

pub fn opened(send: Callback<String>) {
    let socket = DevSession(Rc::new(Wire {
        send,
        serial: Cell::new(0),
        pending: RefCell::new(HashMap::new()),
    }));
    let attached = with_live(LOCAL, |live| {
        live.session = Some(Session::Dev(socket.clone()));
        live.link = Link::Connecting;
    });
    if attached.is_none() {
        install(
            LOCAL,
            Live {
                remote: None,
                generation: 0,
                store: ClientStore::default(),
                link: Link::Connecting,
                session: Some(Session::Dev(socket.clone())),
            },
        );
    }
    post_environments();
    let hello = HelloParams {
        version: s1_protocol::version::PROTOCOL_VERSION,
        client_name: "s1code-web".into(),
        client_version: s1_protocol::update::VERSION.into(),
        joins_parts: false,
    };
    let _ = socket.send::<Hello>(&hello, Pending::Hello);
}

fn changed(change: &FrameChange) {
    publish(LOCAL, change);
    crate::thread_cache::after_change(LOCAL, change);
}

fn on_response(session: &DevSession, response: Response) -> Result<(), RpcError> {
    let pending = session.0.pending.borrow_mut().remove(&response.id);
    match pending {
        Some(Pending::Hello) => {
            crate::state::primary(response.decode::<Hello>()?);
            crate::connect::refresh_discovery();
            session.send::<EnvWatch>(&EnvWatch::LIVE, Pending::Snapshot)?;
        }
        Some(Pending::Snapshot) => {
            let snapshot = response.decode::<EnvSubscribe>()?;
            let watched = watched_threads(LOCAL);
            let change = with_live(LOCAL, |live| {
                live.link = Link::Online;
                live.store.reset_env(snapshot)
            });
            for id in watched {
                watch(LOCAL, &id);
            }
            post_environments();
            if let Some(change) = change {
                changed(&change);
            }
            super::resume(LOCAL);
        }
        Some(Pending::Thread(id)) => match response.decode::<ThreadSubscribe>() {
            Ok(sub) => {
                if let Some(change) =
                    with_live(LOCAL, |live| live.store.apply_subscription(id, sub))
                {
                    changed(&change);
                }
            }
            Err(error) => crate::topics::post_thread_error(LOCAL, &id, &error),
        },
        Some(Pending::Reply(tx)) => {
            let _ = tx.send(response);
        }
        _ => {}
    }
    Ok(())
}

pub fn closed() {
    crate::assets::disconnect(LOCAL);
    let detached = with_live(LOCAL, |live| {
        if let Some(Session::Dev(session)) = live.session.take() {
            session.0.pending.borrow_mut().clear();
        }
        live.link = Link::Offline(OfflineReason::Disconnected);
    });
    if detached.is_some() {
        post_environments();
    }
}

pub fn receive(text: &str) {
    match serde_json::from_str::<ServerMessage>(text) {
        Ok(ServerMessage::Response(response)) => {
            if let Some(Session::Dev(session)) = session(LOCAL)
                && let Err(error) = on_response(&session, response)
            {
                closed();
                with_live(LOCAL, |live| {
                    live.link = Link::Offline(OfflineReason::from(&error))
                });
                post_environments();
            }
        }
        Ok(ServerMessage::Event(frame)) => {
            if crate::browser::on_frame(LOCAL, &frame) {
                return;
            }
            crate::terminal::on_frame(LOCAL, &frame);
            if let Some(change) = with_live(LOCAL, |live| live.store.apply_frame(&frame)) {
                changed(&change);
            }
        }
        Err(_) => {}
    }
}
