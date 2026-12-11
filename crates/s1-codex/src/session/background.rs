use std::collections::BTreeSet;
use std::io;

use s1_provider::DriverEvent;
use serde::Deserialize;
use serde_json::json;

use super::{STOP_CONFIRM_TIMEOUT, Session};
use crate::wire;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Terminals {
    data: Vec<Terminal>,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Terminal {
    process_id: String,
}

impl Session {
    pub(super) fn publish_background(&mut self) {
        let tasks = self.items.background(&self.finished);
        if tasks != self.published {
            self.published.clone_from(&tasks);
            self.events.emit(DriverEvent::BackgroundTasks(tasks));
        }
    }

    pub(super) fn release_items(&mut self) {
        let mut out = Vec::new();
        for (_, child) in self.children.drain() {
            if child.turn.is_some() {
                self.events.subagent(
                    &child.key,
                    DriverEvent::turn_ended(
                        s1_protocol::event::StopReason::Cancelled,
                        None,
                        Default::default(),
                    ),
                );
            }
        }
        self.items.cancel_running(None, &mut out);
        self.emit_all(out);
        self.publish_background();
        self.items.prune();
    }

    async fn live_terminals(&self) -> io::Result<BTreeSet<String>> {
        let mut live = BTreeSet::new();
        let mut cursors = BTreeSet::new();
        let mut params = wire::thread_id_params(&self.native_id);
        loop {
            let reply = self
                .server
                .request("thread/backgroundTerminals/list", params.clone())
                .await
                .map_err(io::Error::other)?;
            let page: Terminals = serde_json::from_value(reply)?;
            live.extend(page.data.into_iter().map(|terminal| terminal.process_id));
            let Some(cursor) = page.next_cursor else {
                return Ok(live);
            };
            if !cursors.insert(cursor.clone()) {
                return Err(io::Error::other(
                    "Repeated Codex background terminal cursor",
                ));
            }
            params["cursor"] = json!(cursor);
        }
    }

    async fn list_terminals(&self) -> Option<BTreeSet<String>> {
        match tokio::time::timeout(STOP_CONFIRM_TIMEOUT, self.live_terminals()).await {
            Ok(Ok(live)) => Some(live),
            result => {
                tracing::warn!(thread = %self.native_id, ?result, "could not list Codex background terminals");
                None
            }
        }
    }

    pub(super) async fn reconcile_terminals(&mut self) {
        if let Some(live) = self.list_terminals().await {
            let mut out = Vec::new();
            self.items.settle_missing(&live, &mut out);
            self.emit_all(out);
        }
    }

    pub(super) async fn stop_terminals(&mut self) {
        let live = self.list_terminals().await;
        let processes = live
            .clone()
            .unwrap_or_else(|| self.items.running_processes(None));
        let mut confirmed = BTreeSet::new();
        for id in &processes {
            let params = wire::terminate_terminal_params(&self.native_id, id);
            let stop = self
                .server
                .request("thread/backgroundTerminals/terminate", params);
            match tokio::time::timeout(STOP_CONFIRM_TIMEOUT, stop).await {
                Ok(Ok(reply)) if reply["terminated"] == true => {
                    confirmed.insert(id.clone());
                }
                result => {
                    tracing::warn!(thread = %self.native_id, process = %id, ?result, "could not confirm Codex terminal stop")
                }
            }
        }
        let mut out = Vec::new();
        self.items.cancel_processes(&confirmed, &mut out);
        self.emit_all(out);
        if live.is_some() && confirmed == processes {
            let mut out = Vec::new();
            self.items.settle_missing(&BTreeSet::new(), &mut out);
            self.emit_all(out);
        } else {
            self.reconcile_terminals().await;
        }
        self.publish_background();
    }
}
