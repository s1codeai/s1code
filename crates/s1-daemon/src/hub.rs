use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::ids::ThreadId;
use s1_protocol::rpc::EventFrame;
use tokio::sync::broadcast;

const ENV_CAPACITY: usize = 1024;
const THREAD_CAPACITY: usize = 4096;

pub struct Hub {
    recording: OnceLock<broadcast::Sender<EventFrame>>,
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
            recording: OnceLock::new(),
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
        let _guard = self.env_lock.lock().unwrap_or_else(|e| e.into_inner());
        let seq = self.env_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.publish(&self.env, EventFrame::env(seq, event));
        seq
    }

    pub fn subscribe_env(&self) -> broadcast::Receiver<EventFrame> {
        self.env.subscribe()
    }

    pub fn publish_thread(&self, thread: &ThreadId, seq: u64, event: &ThreadEvent) {
        let sender = self.thread_sender(thread);
        let event = crate::tool_images::project_event(event);
        self.publish(&sender, EventFrame::thread(thread.clone(), seq, &event));
    }

    pub fn subscribe_thread(&self, thread: &ThreadId) -> broadcast::Receiver<EventFrame> {
        self.thread_sender(thread).subscribe()
    }

    pub fn subscribe_recording(&self) -> broadcast::Receiver<EventFrame> {
        self.recording
            .get_or_init(|| broadcast::channel(THREAD_CAPACITY).0)
            .subscribe()
    }

    fn publish(&self, sender: &broadcast::Sender<EventFrame>, frame: EventFrame) {
        if let Some(recording) = self.recording.get() {
            let _ = recording.send(frame.clone());
        }
        let _ = sender.send(frame);
    }

    fn thread_sender(&self, thread: &ThreadId) -> broadcast::Sender<EventFrame> {
        self.threads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(thread.clone())
            .or_insert_with(|| broadcast::channel(THREAD_CAPACITY).0)
            .clone()
    }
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
