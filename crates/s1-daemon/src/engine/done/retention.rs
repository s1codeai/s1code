use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ThreadId;
use s1_protocol::model::Timestamp;
use s1_protocol::settings::ChatRetention;
use tokio::sync::broadcast::error::RecvError;

use crate::engine::{Engine, blocking};
use crate::rpc::server;
use crate::store::{Space, StoreResult};
use crate::sync::LockExt;

const FIRST_SWEEP: Duration = Duration::from_secs(120);
const SWEEP: Duration = Duration::from_secs(3600);
const DAY_MS: i64 = 86_400_000;
const REBUILD_MARGIN: u64 = 1024 * 1024 * 1024;

fn cutoff(days: Option<u32>, now: Timestamp) -> Option<Timestamp> {
    days.map(|days| now - i64::from(days) * DAY_MS)
}

impl Engine {
    fn retention_cutoff(&self, rule: fn(&ChatRetention) -> Option<u32>) -> Option<Timestamp> {
        cutoff(rule(&self.settings().chat_retention), self.clock().now_ms())
    }

    pub(super) fn archive_done_chats(&self) -> StoreResult<()> {
        let Some(due) = self.retention_cutoff(|rules| rules.archive_after_days) else {
            return Ok(());
        };
        for id in self.store().done_since(due)? {
            let in_use = self
                .terminals
                .list(&id)
                .iter()
                .any(|term| term.process.is_some());
            if in_use {
                continue;
            }
            let _guard = self.settings_updates.locked();
            let Some(due) = self.retention_cutoff(|rules| rules.archive_after_days) else {
                return Ok(());
            };
            let now = self.clock().now_ms();
            for thread in self.store().archive_done(&id, due, now)? {
                self.leave_archived(&thread.thread_id);
                self.hub().thread_upserted(&thread);
            }
        }
        Ok(())
    }

    pub(super) async fn delete_expired_chats(&self) -> StoreResult<()> {
        let Some(due) = self.retention_cutoff(|rules| rules.delete_after_days) else {
            return Ok(());
        };
        let mut deleted = false;
        for id in self.store().archived_since(due)? {
            let gone = {
                let _guard = self.settings_updates.locked();
                match self.retention_cutoff(|rules| rules.delete_after_days) {
                    Some(due) => self.store().delete_archived(&id, due)?,
                    None => break,
                }
            };
            for id in gone {
                self.forget_deleted(&id).await;
                deleted = true;
            }
        }
        if deleted {
            self.request_worktree_cleanup();
        }
        Ok(())
    }

    async fn forget_deleted(&self, id: &ThreadId) {
        self.removals.forget(id);
        self.stop_runtime(id).await;
        self.terminals.close_thread(id);
        self.browsers.close_thread(id);
        self.titles().cancel(id);
        self.hub().publish_env(&EnvEvent::ThreadRemoved {
            thread_id: id.clone(),
        });
    }

    pub(super) async fn slim_archived_chats(&self) -> StoreResult<()> {
        for id in self.store().unpruned()? {
            loop {
                let store = Arc::clone(&self.shared.store);
                let thread = id.clone();
                let Ok(more) = blocking(move || store.prune_events(&thread)).await else {
                    return Ok(());
                };
                if !more? {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(super) async fn release_space(&self) -> StoreResult<()> {
        while self.store().space()? == Space::Shrinkable {
            let store = Arc::clone(&self.shared.store);
            let Ok(released) = blocking(move || store.release_pages()).await else {
                return Ok(());
            };
            released?;
        }
        Ok(())
    }

    fn unattended(&self) -> bool {
        !self.local_clients.expected() && !server::operations_in_flight()
    }

    pub(crate) async fn rebuild_database(self: &Arc<Self>) {
        let wanted = || -> StoreResult<Option<u64>> {
            Ok(match self.store().space()? {
                Space::NeedsRebuild { live } if self.unattended() && !self.has_work()? => {
                    Some(live)
                }
                Space::NeedsRebuild { .. } | Space::Shrinkable | Space::Tight => None,
            })
        };
        let live = match wanted() {
            Ok(Some(live)) => live,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%error, "could not read the database size");
                return;
            }
        };
        let needed = live * 2 + REBUILD_MARGIN;
        if crate::host::free_space(&self.home()).is_none_or(|free| free < needed) {
            tracing::info!(live, needed, "not enough disk space to shrink the database");
            return;
        }
        let engine = Arc::clone(self);
        match blocking(move || engine.store().rebuild(|| engine.unattended())).await {
            Ok(Ok(())) => tracing::info!(live, "shrank the database"),
            Ok(Err(error)) => tracing::info!(%error, "stopped shrinking the database"),
            Err(error) => tracing::warn!(%error, "could not shrink the database"),
        }
    }

    async fn tidy_chats(self: &Arc<Self>) {
        let archived = self.archive_done_chats();
        let deleted = self.delete_expired_chats().await;
        let slimmed = self.slim_archived_chats().await;
        self.clean_up_deleted_threads();
        let released = self.release_space().await;
        for (step, result) in [
            ("archive", archived),
            ("delete", deleted),
            ("slim", slimmed),
            ("release", released),
        ] {
            if let Err(error) = result {
                tracing::warn!(step, %error, "chat retention failed");
            }
        }
        self.rebuild_database().await;
        if let Err(error) = crate::mcp::tools::tasks::remote::wrap_up(self).await {
            tracing::warn!(%error, "could not finish subagent chats on other machines");
        }
    }

    pub fn start_chat_retention(self: &Arc<Self>) {
        let mut events = self.hub().subscribe_env();
        let mut closing = self.closing();
        let weak = Arc::downgrade(self);
        let mut rules = self.settings().chat_retention;
        tokio::spawn(async move {
            let start = tokio::time::Instant::now() + FIRST_SWEEP;
            let mut interval = tokio::time::interval_at(start, SWEEP);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = closing.changed() => return,
                    _ = interval.tick() => {}
                    event = events.recv() => match event {
                        Ok(frame) => match frame.env_event() {
                            Some(EnvEvent::SettingsChanged { settings })
                                if settings.chat_retention != rules => {}
                            _ => continue,
                        },
                        Err(RecvError::Closed) => return,
                        Err(RecvError::Lagged(_)) => {}
                    },
                }
                let Some(engine) = weak.upgrade() else { return };
                rules = engine.settings().chat_retention;
                engine.tidy_chats().await;
            }
        });
    }
}
