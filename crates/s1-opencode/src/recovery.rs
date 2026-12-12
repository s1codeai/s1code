use std::collections::HashSet;
use std::io;

use s1_protocol::event::StopReason;
use s1_protocol::item::ItemStatus;
use s1_provider::EventSink;
use s1_provider::tool::ToolOutput;
use serde_json::Value;

use crate::http::Client;
use crate::normalize::tool_body;
use crate::turn::{TextStream, TurnState, text_key};

const PAGE: &str = "50";

pub(crate) struct Snapshot {
    pub messages: Vec<Value>,
    pub active: bool,
    pub pending: Vec<(String, Pending)>,
}

#[derive(Default)]
pub(crate) struct Pending {
    pub permissions: Vec<Value>,
    pub forms: Vec<Value>,
}

impl Pending {
    pub async fn read(client: &Client, session: &str) -> io::Result<Self> {
        let (permissions, forms) = tokio::try_join!(
            read_pending(client, session, "permission"),
            read_pending(client, session, "form"),
        )?;
        Ok(Self { permissions, forms })
    }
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
                pending.push((asker.to_owned(), Pending::default()));
                continue;
            }
            pending.push((asker.to_owned(), Pending::read(client, asker).await?));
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
    let mut query = format!("order=desc&limit={PAGE}");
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
            .append_pair("limit", PAGE)
            .append_pair("cursor", cursor)
            .finish();
        if page.is_empty() || next == query {
            return Ok(Vec::new());
        }
        messages.extend_from_slice(page);
        query = next;
    }
}

pub(crate) fn restore(
    turn: &mut TurnState,
    events: &EventSink,
    messages: &[Value],
    catalog: &Value,
    active: bool,
) -> StopReason {
    let mut outcome = StopReason::Cancelled;
    for message in messages {
        match message["type"].as_str() {
            Some("assistant") => {
                turn.select_model(&message["model"]);
                turn.add(message["id"].as_str(), &message["tokens"], catalog);
                if let Some(id) = message["id"].as_str() {
                    restore_parts(turn, events, id, message, active);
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

fn restore_parts(
    turn: &mut TurnState,
    events: &EventSink,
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
        let kind = part["type"].as_str().unwrap_or_default();
        if kind == "tool" {
            restore_tool(events, part);
            continue;
        }
        let Some(stream) = TextStream::of_part(kind) else {
            continue;
        };
        let ordinal = match stream {
            TextStream::Text => &mut text_ordinal,
            TextStream::Reasoning => &mut thought_ordinal,
        };
        let key = text_key(id, stream, *ordinal);
        *ordinal += 1;
        if active && index + 1 == parts.len() && message["time"]["streamed"].is_null() {
            continue;
        }
        turn.close_text(events, key, stream, &part["text"]);
    }
}

fn restore_tool(events: &EventSink, part: &Value) {
    let (Some(id), Some(name)) = (part["id"].as_str(), part["name"].as_str()) else {
        return;
    };
    let state = &part["state"];
    let (status, output) = match state["status"].as_str() {
        Some("completed") => (
            ItemStatus::Completed,
            ToolOutput::Succeeded(&state["content"]),
        ),
        Some("error") => (ItemStatus::Failed, ToolOutput::Failed(&state["error"])),
        _ => return,
    };
    events.tool(id, status, tool_body(name, &state["input"], output));
}
