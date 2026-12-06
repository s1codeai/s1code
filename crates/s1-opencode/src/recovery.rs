use std::collections::HashSet;
use std::io;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::ItemStatus;
use s1_provider::DriverEvent;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::http::Client;
use crate::normalize::tool_body;

pub(crate) struct Snapshot {
    pub messages: Vec<Value>,
    pub active: bool,
    pub pending: Vec<(String, Pending)>,
}

pub(crate) struct Pending {
    pub permissions: Vec<Value>,
    pub forms: Vec<Value>,
}

pub(crate) async fn snapshot(
    client: &Client,
    root: &str,
    prompt: Option<&str>,
    children: &HashSet<String>,
) -> io::Result<Snapshot> {
    let active = get(client, "/api/session/active").await?;
    let active = active["data"]
        .as_object()
        .ok_or_else(|| io::Error::other("Invalid active sessions"))?;
    let messages = match prompt {
        Some(id) => read_messages(client, root, id).await?,
        None => Vec::new(),
    };
    let mut pending = Vec::new();
    if active.contains_key(root) {
        for asker in std::iter::once(root).chain(children.iter().map(String::as_str)) {
            if !active.contains_key(asker) {
                pending.push((
                    asker.to_owned(),
                    Pending {
                        permissions: Vec::new(),
                        forms: Vec::new(),
                    },
                ));
                continue;
            }
            let (permissions, forms) = tokio::try_join!(
                read_pending(client, asker, "permission"),
                read_pending(client, asker, "form"),
            )?;
            pending.push((asker.to_owned(), Pending { permissions, forms }));
        }
    }
    Ok(Snapshot {
        messages,
        active: active.contains_key(root),
        pending,
    })
}

async fn read_pending(client: &Client, session: &str, kind: &str) -> io::Result<Vec<Value>> {
    let reply = get(client, &format!("/api/session/{session}/{kind}")).await?;
    Ok(reply["data"]
        .as_array()
        .or_else(|| reply.as_array())
        .cloned()
        .unwrap_or_default())
}

async fn get(client: &Client, path: &str) -> io::Result<Value> {
    let (status, body) = client.get_json(path).await?;
    if status.is_success() || status == http::StatusCode::NOT_FOUND {
        Ok(body)
    } else {
        Err(io::Error::other(format!(
            "OpenCode reconciliation failed ({status})"
        )))
    }
}

async fn read_messages(client: &Client, session: &str, prompt: &str) -> io::Result<Vec<Value>> {
    let path = format!("/api/session/{session}/message");
    let mut query = "order=desc&limit=50".to_owned();
    let mut messages = Vec::new();
    loop {
        let body = get(client, &format!("{path}?{query}")).await?;
        let Some(page) = body["data"].as_array() else {
            return Ok(Vec::new());
        };
        if let Some(start) = page.iter().position(|message| message["id"] == prompt) {
            messages.extend_from_slice(&page[..start]);
            messages.reverse();
            return Ok(messages);
        }
        let Some(cursor) = body["cursor"]["next"].as_str() else {
            return Ok(Vec::new());
        };
        let next = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("limit", "50")
            .append_pair("cursor", cursor)
            .finish();
        if page.is_empty() || next == query {
            return Ok(Vec::new());
        }
        messages.extend_from_slice(page);
        query = next;
    }
}

#[derive(Default)]
pub(crate) struct TurnState {
    pub total: Usage,
    steps: HashSet<String>,
    model: Option<String>,
    closed_text: HashSet<String>,
}

impl TurnState {
    pub fn emit_text(
        &mut self,
        tx: &mpsc::UnboundedSender<DriverEvent>,
        data: &Value,
        kind: &str,
        channel: DeltaChannel,
        ended: bool,
    ) {
        let id = data["assistantMessageID"].as_str().unwrap_or("m");
        let ordinal = data["ordinal"].as_u64().unwrap_or(0);
        let key = format!("{id}:{kind}:{ordinal}");
        if ended {
            send_text_done(tx, &mut self.closed_text, key, channel, &data["text"]);
        } else if !self.closed_text.contains(&key)
            && let Some(delta) = data["delta"].as_str()
        {
            let _ = tx.send(DriverEvent::Text {
                key,
                channel,
                delta: delta.to_owned(),
            });
        }
    }

    pub fn select_model(&mut self, model: &Value) {
        self.model = model_key(model);
    }

    pub fn add(&mut self, step: Option<&str>, tokens: &Value, catalog: &Value) {
        let Some(input) = tokens["input"].as_u64() else {
            return;
        };
        let input = input
            .saturating_add(tokens["cache"]["read"].as_u64().unwrap_or(0))
            .saturating_add(tokens["cache"]["write"].as_u64().unwrap_or(0));
        let output = tokens["output"].as_u64().unwrap_or(0);
        let reasoning = tokens["reasoning"].as_u64().unwrap_or(0);
        if step.is_none_or(|step| self.steps.insert(step.to_owned())) {
            self.total.input_tokens =
                Some(self.total.input_tokens.unwrap_or(0).saturating_add(input));
            self.total.output_tokens = Some(
                self.total
                    .output_tokens
                    .unwrap_or(0)
                    .saturating_add(output)
                    .saturating_add(reasoning),
            );
        }
        self.total.context_tokens = Some(input.saturating_add(output));
        self.total.context_window = self.context_window(catalog);
    }

    pub fn context_window(&self, catalog: &Value) -> Option<u64> {
        let selected = self.model.as_ref()?;
        catalog["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|model| model_key(model).as_ref() == Some(selected))
            .and_then(|model| {
                model["limit"]["input"]
                    .as_u64()
                    .or_else(|| model["limit"]["context"].as_u64())
            })
    }

    pub fn restore(
        &mut self,
        tx: &mpsc::UnboundedSender<DriverEvent>,
        messages: &[Value],
        catalog: &Value,
        active: bool,
    ) -> StopReason {
        let mut outcome = StopReason::Cancelled;
        for message in messages {
            match message["type"].as_str() {
                Some("assistant") => {
                    self.select_model(&message["model"]);
                    self.add(message["id"].as_str(), &message["tokens"], catalog);
                    if let Some(id) = message["id"].as_str() {
                        restore_parts(tx, &mut self.closed_text, id, message, active);
                    }
                }
                Some("idle") => {
                    outcome = match message["outcome"].as_str() {
                        Some("succeeded") => StopReason::EndTurn,
                        Some("failed") => StopReason::Failed,
                        _ => StopReason::Cancelled,
                    }
                }
                _ => {}
            }
        }
        outcome
    }
}

fn model_key(model: &Value) -> Option<String> {
    Some(format!(
        "{}/{}",
        model["providerID"].as_str()?,
        model["id"].as_str()?
    ))
}

fn restore_parts(
    tx: &mpsc::UnboundedSender<DriverEvent>,
    closed: &mut HashSet<String>,
    id: &str,
    message: &Value,
    active: bool,
) {
    let Some(parts) = message["content"].as_array() else {
        return;
    };
    let mut text_ordinal = 0;
    let mut thought_ordinal = 0;
    for (index, part) in parts.iter().enumerate() {
        let (kind, channel, ordinal) = match part["type"].as_str() {
            Some("text") => ("text", DeltaChannel::Message, &mut text_ordinal),
            Some("reasoning") => ("reasoning", DeltaChannel::Thought, &mut thought_ordinal),
            Some("tool") => {
                restore_tool(tx, part);
                continue;
            }
            _ => continue,
        };
        let key = format!("{id}:{kind}:{ordinal}");
        *ordinal += 1;
        if active && index + 1 == parts.len() && message["time"]["streamed"].is_null() {
            continue;
        }
        send_text_done(tx, closed, key, channel, &part["text"]);
    }
}

fn send_text_done(
    tx: &mpsc::UnboundedSender<DriverEvent>,
    closed: &mut HashSet<String>,
    key: String,
    channel: DeltaChannel,
    text: &Value,
) {
    if closed.insert(key.clone()) {
        let _ = tx.send(DriverEvent::TextDone {
            key,
            channel,
            text: text.as_str().map(str::to_owned),
        });
    }
}

fn restore_tool(tx: &mpsc::UnboundedSender<DriverEvent>, part: &Value) {
    let (Some(id), Some(name)) = (part["id"].as_str(), part["name"].as_str()) else {
        return;
    };
    let state = &part["state"];
    let (status, output) = match state["status"].as_str() {
        Some("completed") => (ItemStatus::Completed, Some(&state["content"])),
        Some("error") => (ItemStatus::Failed, Some(&state["error"])),
        _ => return,
    };
    let _ = tx.send(DriverEvent::Tool {
        key: id.to_owned(),
        status,
        body: tool_body(name, &state["input"], output, status == ItemStatus::Failed),
        urgent: true,
    });
}
