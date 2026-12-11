use s1_protocol::event::{StopReason, Usage};
use s1_provider::{DriverEvent, SubagentUpdate};
use serde_json::Value;

use super::Session;
use crate::approval::{self, ActiveTurn, Context};
use crate::normalize::Items;
use crate::wire;

pub(super) struct Child {
    pub(super) key: String,
    pub(super) items: Items,
    pub(super) turn: Option<String>,
}

impl Session {
    pub(super) fn interrupt_children(&self) {
        for (thread, child) in &self.children {
            if let Some(turn) = &child.turn {
                let params = wire::turn_interrupt_params(thread, turn);
                let server = self.server.clone();
                tokio::spawn(async move {
                    if let Err(error) = server
                        .request_deadline("turn/interrupt", params, None)
                        .await
                    {
                        tracing::warn!(%error, "could not interrupt Codex child turn");
                    }
                });
            }
        }
    }

    pub(super) fn adopt(&mut self, spawn: crate::normalize::Spawn, out: &mut Vec<DriverEvent>) {
        if spawn.thread == self.native_id || self.children.contains_key(&spawn.thread) {
            return;
        }
        self.server.adopt(&spawn.thread, &self.native_id);
        out.push(DriverEvent::Subagent {
            key: spawn.key.clone(),
            update: SubagentUpdate::Started {
                title: spawn.title,
                model: spawn.model,
            },
        });
        self.children.insert(
            spawn.thread,
            Child {
                key: spawn.key,
                items: Items::new(self.config.cwd.clone()),
                turn: None,
            },
        );
    }

    pub(super) fn on_child(&mut self, thread: &str, method: &str, params: &Value) {
        let mut out = Vec::new();
        self.items.on_child(thread, method, params, &mut out);
        let Some(child) = self.children.get_mut(thread) else {
            return;
        };
        let key = child.key.clone();
        let mut inner = Vec::new();
        let item = params.get("item");
        match method {
            "thread/closed" => child.turn = None,
            "turn/started" => {
                child.turn = wire::id_in(params, "turn").map(str::to_owned);
            }
            "turn/completed" => {
                child.turn = None;
                let stop = match params
                    .get("turn")
                    .and_then(|t| t.get("status"))
                    .and_then(Value::as_str)
                {
                    Some("interrupted") => StopReason::Cancelled,
                    Some("failed") => StopReason::Failed,
                    _ => StopReason::EndTurn,
                };
                let mut cancelled = Vec::new();
                child.items.cancel_running(None, &mut cancelled);
                inner.extend(cancelled);
                inner.push(DriverEvent::TurnEnded {
                    stop,
                    failure: None,
                    usage: Usage::default(),
                });
            }
            "item/started" | "item/completed"
                if item.and_then(|i| i.get("type")).and_then(Value::as_str)
                    == Some("userMessage") =>
            {
                if let Some(text) = item
                    .filter(|_| method == "item/completed")
                    .and_then(crate::normalize::user_text)
                {
                    out.push(DriverEvent::Subagent {
                        key: key.clone(),
                        update: SubagentUpdate::Prompt(text),
                    });
                }
            }
            _ => child.items.on_notification(method, params, &mut inner),
        }
        out.extend(inner.into_iter().map(|e| DriverEvent::subagent(&key, e)));
        self.emit_all(out);
    }

    pub(super) fn on_child_request(
        &mut self,
        thread: &str,
        id: Value,
        method: &str,
        params: &Value,
    ) {
        let mode = self
            .turn
            .as_ref()
            .map_or(self.policy.mode, |t| t.policy.mode);
        let Some(child) = self.children.get(thread) else {
            return;
        };
        let ctx = Context {
            turn: Some(ActiveTurn {
                mode,
                native_id: child.turn.as_deref(),
            }),
            cwd: &self.config.cwd,
            items: &child.items,
        };
        let plan = approval::plan(&id, method, params, &ctx);
        self.apply_plan(plan, id, params, Some(thread));
    }
}
