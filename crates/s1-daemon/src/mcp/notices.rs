use std::sync::Mutex;

use s1_protocol::event::StopReason;
use s1_protocol::ids::{RequestId, ThreadId};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::sync::LockExt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    TurnEnded {
        thread: ThreadId,
        stop: StopReason,
    },
    QuestionAsked {
        thread: ThreadId,
        request_id: RequestId,
    },
    QuestionSettled {
        thread: ThreadId,
        request_id: RequestId,
    },
    SlotsChanged {
        parent: ThreadId,
    },
}

pub struct Notices {
    tx: mpsc::UnboundedSender<Notice>,
    rx: Mutex<Option<mpsc::UnboundedReceiver<Notice>>>,
    changes: watch::Sender<u64>,
}

impl Default for Notices {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            tx,
            rx: Mutex::new(Some(rx)),
            changes: watch::Sender::new(0),
        }
    }
}

impl Notices {
    pub fn turn_ended(&self, thread: &ThreadId, stop: StopReason) {
        let notice = Notice::TurnEnded {
            thread: thread.clone(),
            stop,
        };
        if self.tx.send(notice).is_err() {
            tracing::debug!("orchestration notice dropped after shutdown");
        }
    }

    pub fn question_asked(&self, thread: &ThreadId, request_id: &RequestId) {
        let notice = Notice::QuestionAsked {
            thread: thread.clone(),
            request_id: request_id.clone(),
        };
        if self.tx.send(notice).is_err() {
            tracing::debug!("orchestration notice dropped after shutdown");
        }
    }

    pub fn question_settled(&self, thread: &ThreadId, request_id: &RequestId) {
        let notice = Notice::QuestionSettled {
            thread: thread.clone(),
            request_id: request_id.clone(),
        };
        if self.tx.send(notice).is_err() {
            tracing::debug!("orchestration notice dropped after shutdown");
        }
    }

    pub fn slots_changed(&self, parent: &ThreadId) {
        let notice = Notice::SlotsChanged {
            parent: parent.clone(),
        };
        if self.tx.send(notice).is_err() {
            tracing::debug!("orchestration notice dropped after shutdown");
        }
    }

    pub fn status_changed(&self) {
        self.changes.send_modify(|generation| *generation += 1);
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    pub async fn settle<T, E>(
        &self,
        deadline: Instant,
        mut observe: impl FnMut() -> Result<Option<T>, E>,
    ) -> Result<Option<T>, E> {
        let mut changes = self.subscribe();
        loop {
            changes.borrow_and_update();
            if let Some(settled) = observe()? {
                return Ok(Some(settled));
            }
            if !matches!(
                tokio::time::timeout_at(deadline, changes.changed()).await,
                Ok(Ok(()))
            ) {
                return Ok(None);
            }
        }
    }

    pub(super) fn take_receiver(&self) -> Option<mpsc::UnboundedReceiver<Notice>> {
        self.rx.locked().take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn buffers_notices_until_the_consumer_starts() {
        let notices = Notices::default();
        let thread = ThreadId::new();
        notices.turn_ended(&thread, StopReason::EndTurn);
        let mut rx = notices.take_receiver().unwrap();
        assert!(notices.take_receiver().is_none());
        assert_eq!(
            rx.recv().await,
            Some(Notice::TurnEnded {
                thread,
                stop: StopReason::EndTurn
            })
        );
    }

    #[tokio::test]
    async fn settle_observes_again_after_each_status_change() {
        let notices = std::sync::Arc::new(Notices::default());
        let mut observations = 0;
        let changer = notices.clone();
        let settled = notices
            .settle(Instant::now() + std::time::Duration::from_secs(60), || {
                observations += 1;
                if observations < 3 {
                    changer.status_changed();
                    return Ok::<_, ()>(None);
                }
                Ok(Some(observations))
            })
            .await;
        assert_eq!(settled, Ok(Some(3)));
    }

    #[tokio::test(start_paused = true)]
    async fn settle_gives_up_at_the_deadline() {
        let notices = Notices::default();
        let start = Instant::now();
        let settled = notices
            .settle(start + std::time::Duration::from_secs(5), || {
                Ok::<Option<()>, ()>(None)
            })
            .await;
        assert_eq!(settled, Ok(None));
        assert_eq!(start.elapsed(), std::time::Duration::from_secs(5));
    }

    #[tokio::test]
    async fn status_changes_wake_subscribers() {
        let notices = Notices::default();
        let mut changes = notices.subscribe();
        notices.status_changed();
        changes.changed().await.unwrap();
        assert_eq!(*changes.borrow_and_update(), 1);
    }
}
