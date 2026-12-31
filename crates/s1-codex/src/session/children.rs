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
    run: ChildRun,
}

enum ChildRun {
    Pending,
    Running(String),
    Idle,
}

impl Child {
    pub(super) fn active(&self) -> bool {
        !matches!(self.run, ChildRun::Idle)
    }

    fn turn(&self) -> Option<&str> {
        match &self.run {
            ChildRun::Running(id) => Some(id),
            ChildRun::Pending | ChildRun::Idle => None,
        }
    }
}

impl Session {
    pub(super) fn interrupt_children(&self) {
        for (thread, child) in &self.children {
            if let Some(turn) = child.turn() {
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
                run: ChildRun::Pending,
            },
        );
    }

    pub(super) fn settle_pending_child(&mut self, item: &Value) {
        let Some(thread) = item["agentThreadId"].as_str() else {
            return;
        };
        if item["type"] != "subAgentActivity"
            || !self
                .children
                .get(thread)
                .is_some_and(|child| matches!(child.run, ChildRun::Pending))
        {
            return;
        }
        let stop = match item["kind"].as_str() {
            Some("interrupted") => StopReason::Cancelled,
            Some("completed") => StopReason::EndTurn,
            _ => return,
        };
        self.finish_child(thread, None, stop);
    }

    pub(super) fn on_child(&mut self, thread: &str, method: &str, params: &Value) {
        if method == "serverRequest/resolved" {
            if let Some(id) = params.get("requestId") {
                self.on_resolved(&approval::id_key(id));
            }
            return;
        }
        if params["item"]["type"] == "subAgentActivity"
            && params["item"]["agentThreadId"] == self.native_id
        {
            return;
        }
        if matches!(method, "turn/completed" | "thread/closed") {
            let stop = match (method, params["turn"]["status"].as_str()) {
                ("thread/closed", _) | (_, Some("interrupted")) => StopReason::Cancelled,
                (_, Some("failed")) => StopReason::Failed,
                _ => StopReason::EndTurn,
            };
            self.finish_child(thread, wire::id_in(params, "turn"), stop);
            return;
        }
        let mut out = Vec::new();
        self.items.on_child(thread, method, params, &mut out);
        let mut inner = Vec::new();
        let Some(child) = self.children.get_mut(thread) else {
            return;
        };
        let key = child.key.clone();
        let item = params.get("item");
        match method {
            "turn/started" => {
                if let Some(id) = wire::id_in(params, "turn") {
                    if !child.active() {
                        out.push(DriverEvent::Subagent {
                            key: key.clone(),
                            update: SubagentUpdate::Started {
                                title: None,
                                model: None,
                            },
                        });
                    }
                    child.run = ChildRun::Running(id.to_owned());
                }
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

    pub(super) fn finish_child(&mut self, thread: &str, turn: Option<&str>, stop: StopReason) {
        let Some(child) = self.children.get_mut(thread) else {
            return;
        };
        if !child.active()
            || child
                .turn()
                .zip(turn)
                .is_some_and(|(active, done)| active != done)
        {
            return;
        }
        child.run = ChildRun::Idle;
        let mut inner = Vec::new();
        child.items.cancel_running(None, &mut inner);
        child.items.prune();
        self.withdraw_approvals(Some(thread), &mut inner);
        inner.push(DriverEvent::turn_ended(stop, None, Usage::default()));
        self.emit_for(Some(thread), inner);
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
                native_id: child.turn(),
            }),
            cwd: &self.config.cwd,
            items: &child.items,
        };
        let plan = approval::plan(&id, method, params, &ctx);
        self.apply_plan(plan, id, params, Some(thread));
    }
}
