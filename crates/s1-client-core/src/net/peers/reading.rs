use super::{LinkError, SessionHandle};
use crate::ThreadState;
use s1_protocol::{
    ids::{RequestId, ThreadId},
    model::ThreadStatus,
    ops::{PeerClose, PeerRead, ThreadSubscription},
    peer::{CloseRead, Failure, Query, ThreadRead, Window},
};
use tokio::sync::mpsc;

pub struct Reading {
    pub title: String,
    pub label: String,
    pub status: ThreadStatus,
    pub timeline: ThreadState,
}

impl Reading {
    fn apply(&mut self, window: Window) -> Result<bool, Failure> {
        match window {
            Window::Current {
                subscription,
                events,
            } => {
                let changed = match &subscription {
                    ThreadSubscription::Snapshot { .. } => true,
                    ThreadSubscription::Catchup { from_seq }
                        if *from_seq != self.timeline.last_seq =>
                    {
                        return Err(Failure::Incompatible);
                    }
                    ThreadSubscription::Catchup { .. } => !events.is_empty(),
                };
                self.timeline.apply_subscription(subscription);
                for (seq, event) in events {
                    if seq <= self.timeline.last_seq {
                        return Err(Failure::Incompatible);
                    }
                    self.timeline.apply(seq, event);
                }
                Ok(changed)
            }
            Window::Earlier { page } => {
                self.timeline
                    .prepend_history(page.items, page.turns, page.has_more);
                Ok(true)
            }
            Window::Item { .. } => Err(Failure::Incompatible),
        }
    }
}

pub async fn watch(
    session: SessionHandle,
    environment: String,
    thread: ThreadId,
    mut earlier: mpsc::Receiver<()>,
    mut publish: impl FnMut(&Reading),
) -> Result<(), LinkError> {
    let mut reading = Reading {
        title: String::new(),
        label: String::new(),
        status: ThreadStatus::Idle,
        timeline: ThreadState::new(thread.clone()),
    };
    let mut cursor = None;
    let mut history = None;
    loop {
        let query = match history.take() {
            Some(before_item) => Query::Earlier { before_item },
            None => Query::Watch { after_seq: cursor },
        };
        let request = ThreadRead {
            environment_id: environment.clone(),
            thread_id: thread.clone(),
            request_id: RequestId::from_raw(
                super::super::remote::nonce()
                    .await
                    .map_err(|_| LinkError::Peer(Failure::Storage))?,
            ),
            query,
        };
        let page = tokio::select! {
            biased;
            action=earlier.recv()=>{
                if let Err(error)=session.request::<PeerClose>(&CloseRead{request_id:request.request_id.clone()}).await {
                    super::super::remote::journal::note(&environment,format_args!("linked read close failed code={}",error.code));
                }
                if action.is_none(){return Ok(())}
                history=reading.timeline.items().next().map(|item|item.item_id.clone());
                continue;
            }
            result=session.request::<PeerRead>(&request)=>result.map_err(LinkError::Rpc)?.map_err(LinkError::Peer)?,
        };
        if page.environment_id != environment || page.thread_id != thread {
            return Err(LinkError::Peer(Failure::WrongEnvironment));
        }
        let changed = reading.apply(page.window).map_err(LinkError::Peer)?;
        cursor = Some(reading.timeline.last_seq);
        if changed
            || reading.title != page.title
            || reading.label != page.label
            || reading.status != page.status
        {
            reading.label = page.label;
            reading.title = page.title;
            reading.status = page.status;
            publish(&reading);
        }
    }
}
