use std::time::Duration;

use s1_protocol::event::ThreadEvent;
use s1_protocol::model::now_ms;
use tokio::time::Instant;

use super::Runtime;
use crate::store::StoreResult;

const RETRY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Unsaved {
    events: Vec<ThreadEvent>,
    pub(super) retry_at: Option<Instant>,
}

impl Unsaved {
    fn keep(&mut self, event: ThreadEvent) {
        self.retry_at.get_or_insert_with(|| Instant::now() + RETRY);
        let older = event.item().and_then(|item| {
            self.events
                .iter_mut()
                .find(|kept| kept.item().is_some_and(|kept| kept.item_id == item.item_id))
        });
        match older {
            Some(older) => *older = event,
            None => self.events.push(event),
        }
    }
}

impl Runtime {
    pub(super) fn emit(&mut self, mut event: ThreadEvent) -> Option<u64> {
        if self.unsaved.events.is_empty() {
            match self.write(&mut event) {
                Ok(seq) => {
                    self.shared.hub.publish_thread(&self.thread_id, seq, &event);
                    return Some(seq);
                }
                Err(err) => {
                    tracing::error!(thread = %self.thread_id, "append failed, will retry: {err}");
                }
            }
        }
        self.shared.hub.publish_thread(&self.thread_id, 0, &event);
        self.unsaved.keep(event);
        None
    }

    pub(super) fn save_unsaved(&mut self) -> bool {
        let mut saved = false;
        let mut failed = Vec::new();
        for mut event in std::mem::take(&mut self.unsaved).events {
            match self.write(&mut event) {
                Ok(seq) => {
                    saved = true;
                    self.shared.hub.publish_thread(&self.thread_id, seq, &event);
                    if let ThreadEvent::TurnEnded { stop_reason, .. } = event {
                        self.set_status(stop_reason.into());
                        self.shared
                            .mcp
                            .notices
                            .turn_ended(&self.thread_id, stop_reason);
                    }
                }
                Err(err) => failed.push((event, err)),
            }
        }
        for (event, err) in failed {
            if saved && !matches!(event, ThreadEvent::TurnEnded { .. }) {
                tracing::error!(thread = %self.thread_id, kind = event.event_type(), "event lost: {err}");
            } else {
                self.unsaved.keep(event);
            }
        }
        self.unsaved.events.is_empty()
    }

    fn write(&self, event: &mut ThreadEvent) -> StoreResult<u64> {
        if let ThreadEvent::TurnEnded {
            turn_id,
            stop_reason,
            at,
            usage,
        } = event
        {
            return self
                .store()
                .close_turn(&self.thread_id, turn_id, *stop_reason, usage, *at);
        }
        self.store().append_live(&self.thread_id, event, now_ms())
    }
}
