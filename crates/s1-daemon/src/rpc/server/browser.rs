use std::sync::Arc;

use s1_protocol::browser::{Event, PageList};
use s1_protocol::{EventFrame, Op, Request, RpcError, StreamId, ops::*};
use tokio::sync::{Semaphore, mpsc};
use uuid::Uuid;

use crate::browser::Tab;

use super::{Bulk, Client, StreamPacket, response};

impl Client {
    pub(super) async fn browser_stream(&mut self, request: &Request) {
        let result = match request.op.as_str() {
            BrowserWatch::NAME => self.watch_tabs(request),
            BrowserAttach::NAME => self.watch_page(request),
            BrowserUnwatch::NAME => request.params::<BrowserUnwatch>().map(|p| {
                self.untrack(&StreamId::BrowserTabs(p.thread_id));
            }),
            BrowserDetach::NAME => request.params::<BrowserDetach>().map(|p| {
                self.untrack(&StreamId::Browser(p.tab_id));
            }),
            _unknown => unreachable!(),
        };
        match result {
            Ok(())
                if matches!(
                    request.op.as_str(),
                    BrowserWatch::NAME | BrowserAttach::NAME
                ) => {}
            other => {
                self.reply(&request.id, other.map(|_| serde_json::json!({})))
                    .await
            }
        }
    }

    fn watch_tabs(&mut self, request: &Request) -> Result<(), RpcError> {
        let p = request.params::<BrowserWatch>()?;
        let viewer = self.viewer;
        let tab_host = self.engine.browsers.clone();
        let mut changes = tab_host.watch(&p.thread_id);
        let mut presented = changes.borrow_and_update().clone();
        let stream = StreamId::BrowserTabs(p.thread_id.clone());
        let out = self.out.clone();
        let snapshot = tab_host.pages(&p.thread_id, viewer, None);
        let reply = response(
            &request.id,
            serde_json::to_value(&snapshot).map_err(RpcError::internal),
        );
        self.stream(stream.clone(), reply, async move {
            let mut seq = 0;
            let mut last: PageList = snapshot;
            while changes.changed().await.is_ok() {
                let requested = changes.borrow_and_update().clone();
                let show = if requested != presented {
                    presented = requested.clone();
                    requested.map(|(_, tab)| tab)
                } else {
                    None
                };
                let next = tab_host.pages(&p.thread_id, viewer, show);
                if next != last || next.show.is_some() {
                    seq += 1;
                    let packet = EventFrame {
                        stream: stream.clone(),
                        seq,
                        event: serde_json::json!(next),
                    };
                    if out.send(StreamPacket::Event(packet)).await.is_err() {
                        break;
                    }
                    last = next;
                }
            }
        });
        Ok(())
    }

    fn watch_page(&mut self, request: &Request) -> Result<(), RpcError> {
        let params = request.params::<BrowserAttach>()?;
        let tab = self.engine.browsers.target(&params)?;
        let page = tab.page(self.viewer);
        let reply = response(
            &request.id,
            serde_json::to_value(page).map_err(RpcError::internal),
        );
        self.stream(
            StreamId::Browser(params.tab_id),
            reply,
            forward(tab, self.viewer, self.out.clone(), self.bulk.clone()),
        );
        Ok(())
    }
}

async fn forward(tab: Arc<Tab>, viewer: Uuid, out: mpsc::Sender<StreamPacket>, bulk: Arc<Bulk>) {
    let mut state = tab.state.subscribe();
    let mut pointer = tab.pointer.subscribe();
    let mut paint = tab.observe();
    let in_flight = Arc::new(Semaphore::new(1));
    let mut seq = 0;
    let mut frame = |event: Event| {
        seq += 1;
        EventFrame {
            stream: StreamId::Browser(tab.id.clone()),
            seq,
            event: serde_json::json!(event),
        }
    };
    state.mark_changed();
    paint.mark_changed();
    let mut hidden = false;
    loop {
        let send = tokio::select! {
            biased;
            _ = out.closed() => break,
            result = state.changed() => {
                if result.is_err(){break}
                let page = state.borrow_and_update().for_viewer(viewer);
                if hidden && page.owner!=s1_protocol::browser::Owner::Viewer {paint.mark_changed();}
                hidden=page.owner==s1_protocol::browser::Owner::Viewer;
                let closed = page.closed;
                let message = frame(Event::Page{page});
                if out.send(StreamPacket::Event(message)).await.is_err() || closed {break}
                continue
            },
            result = pointer.changed() => {
                if result.is_err(){break}
                let point = *pointer.borrow_and_update();
                if !hidden && let Some(point)=point {
                    let message = frame(Event::Pointer{point});
                    if out.send(StreamPacket::Event(message)).await.is_err(){break}
                }
                continue
            },
            slot = async {
                let slot = in_flight.clone().acquire_owned().await.ok()?;
                paint.changed().await.ok()?;
                Some(slot)
            } => slot,
        };
        let Some(budget) = send else { break };
        let Some(image) = paint.borrow_and_update().clone() else {
            continue;
        };
        if hidden || tab.may_view(viewer).is_err() {
            continue;
        }
        let event = Event::Paint {
            frame_id: Some(image.frame_id),
            jpeg: image.jpeg.clone(),
            scroll: image.scroll,
            document: image.document,
            width: image.width,
            height: image.height,
        };
        if !bulk.picture(frame(event), budget).await {
            break;
        }
    }
}
