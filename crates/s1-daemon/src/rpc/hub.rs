use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::ids::ThreadId;
use s1_protocol::model::ThreadSummary;
use s1_protocol::rpc::EventFrame;
use tokio::sync::broadcast;

use crate::sync::LockExt;

const ENV_CAPACITY: usize = 1024;
const THREAD_CAPACITY: usize = 4096;

pub struct Hub {
    env: broadcast::Sender<EventFrame>,
    env_seq: AtomicU64,
    env_lock: Mutex<()>,
    threads: Mutex<HashMap<ThreadId, broadcast::Sender<EventFrame>>>,
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    pub fn new() -> Self {
        let (env, _) = broadcast::channel(ENV_CAPACITY);
        Self {
            env,
            env_seq: AtomicU64::new(0),
            env_lock: Mutex::new(()),
            threads: Mutex::new(HashMap::new()),
        }
    }

    pub fn env_seq(&self) -> u64 {
        self.env_seq.load(Ordering::SeqCst)
    }

    pub fn publish_env(&self, event: &EnvEvent) -> u64 {
        let _guard = self.env_lock.locked();
        let seq = self.env_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.env.send(EventFrame::env(seq, event));
        seq
    }

    pub fn thread_upserted(&self, thread: &ThreadSummary) {
        self.publish_env(&EnvEvent::ThreadUpserted {
            thread: Box::new(thread.clone()),
        });
    }

    pub fn subscribe_env(&self) -> broadcast::Receiver<EventFrame> {
        self.env.subscribe()
    }

    pub fn publish_thread(&self, thread: &ThreadId, seq: u64, event: &ThreadEvent) {
        let sender = self.thread_sender(thread);
        let event = crate::workbench::tool_images::project_event(event);
        let _ = sender.send(EventFrame::thread(thread.clone(), seq, &event));
    }

    pub fn subscribe_thread(&self, thread: &ThreadId) -> broadcast::Receiver<EventFrame> {
        self.thread_sender(thread).subscribe()
    }

    fn thread_sender(&self, thread: &ThreadId) -> broadcast::Sender<EventFrame> {
        self.threads
            .locked()
            .entry(thread.clone())
            .or_insert_with(|| broadcast::channel(THREAD_CAPACITY).0)
            .clone()
    }
}

#[cfg(test)]
pub(crate) fn next_thread_upsert(
    events: &mut broadcast::Receiver<EventFrame>,
    expected: &ThreadId,
) -> ThreadSummary {
    let event = events
        .try_recv()
        .expect("thread upsert was published")
        .env_event();
    let Some(EnvEvent::ThreadUpserted { thread }) = event else {
        panic!("expected thread upsert, got {event:?}");
    };
    assert_eq!(&thread.thread_id, expected);
    *thread
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::TurnTrigger;
    use s1_protocol::ids::TurnId;

    #[tokio::test]
    async fn env_sequence_increments_and_reaches_subscribers() {
        let hub = Hub::new();
        let mut rx = hub.subscribe_env();
        let seq = hub.publish_env(&EnvEvent::AgentsChanged { agents: vec![] });
        assert_eq!(seq, 1);
        assert_eq!(hub.env_seq(), 1);
        let frame = rx.recv().await.unwrap();
        assert_eq!(frame.seq, 1);
        assert!(frame.env_event().is_some());
    }

    #[tokio::test]
    async fn thread_events_are_scoped() {
        let hub = Hub::new();
        let a = ThreadId::new();
        let b = ThreadId::new();
        let mut rx_a = hub.subscribe_thread(&a);
        let mut rx_b = hub.subscribe_thread(&b);
        let event = ThreadEvent::TurnStarted {
            turn_id: TurnId::new(),
            trigger: TurnTrigger::User,
            at: 1,
        };
        hub.publish_thread(&a, 7, &event);
        assert_eq!(rx_a.recv().await.unwrap().seq, 7);
        assert!(rx_b.try_recv().is_err());
    }
}
