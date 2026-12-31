use super::{BufRead, Read, Session, Source, Value, identity, open};
use s1_protocol::{ItemBody, Timestamp};
use std::collections::{HashMap, HashSet};

pub(super) struct History {
    pub(super) title: String,
    pub(super) model: Option<String>,
    pub(super) items: Vec<(Timestamp, ItemBody)>,
}

struct Entry {
    id: Option<String>,
    parent: Option<String>,
    message: Option<Message>,
}
struct Message {
    user: bool,
    text: String,
    at: Timestamp,
    codex_event: bool,
}

fn content(value: &Value) -> String {
    if let Some(s) = value.as_str() {
        return s.trim().to_owned();
    }
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| {
            matches!(
                b["type"].as_str(),
                Some("text" | "input_text" | "output_text")
            )
        })
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn message(row: &Value, source: Source, fallback: Timestamp) -> Option<Message> {
    let kind = row["type"].as_str()?;
    let event =
        source == Source::Codex && kind == "event_msg" && row["payload"]["type"] == "user_message";
    let (role, text) = match source {
        Source::Claude
            if !["isSidechain", "isMeta", "isCompactSummary"]
                .iter()
                .any(|k| row[k] == true) =>
        {
            (kind, content(&row["message"]["content"]))
        }
        Source::Pi if kind == "message" => (
            row["message"]["role"].as_str()?,
            content(&row["message"]["content"]),
        ),
        Source::Codex if event => ("user", row["payload"]["message"].as_str()?.trim().into()),
        Source::Codex if kind == "response_item" && row["payload"]["type"] == "message" => (
            row["payload"]["role"].as_str()?,
            content(&row["payload"]["content"]),
        ),
        Source::Claude | Source::Pi | Source::Codex => return None,
    };
    if !matches!(role, "user" | "assistant") || text.is_empty() {
        return None;
    }
    let at = row["timestamp"]
        .as_str()
        .and_then(s1_protocol::model::parse_timestamp)
        .unwrap_or(fallback);
    Some(Message {
        user: role == "user",
        text,
        at,
        codex_event: event,
    })
}

fn pi_branch(entries: &[Entry]) -> Option<HashSet<&str>> {
    let mut id = entries.last()?.id.as_deref();
    id?;
    let nodes: HashMap<_, _> = entries
        .iter()
        .filter_map(|e| Some((e.id.as_deref()?, e.parent.as_deref())))
        .collect();
    let mut branch = HashSet::new();
    while let Some(next) = id {
        if !branch.insert(next) {
            break;
        }
        id = nodes.get(next).copied().flatten();
    }
    Some(branch)
}

fn retained(entries: Vec<Entry>, source: Source) -> Vec<Message> {
    let active = (source == Source::Pi)
        .then(|| pi_branch(&entries))
        .flatten();
    let mut selected: Vec<bool> = entries
        .iter()
        .map(|e| {
            active
                .as_ref()
                .is_none_or(|set| e.id.as_deref().is_some_and(|id| set.contains(id)))
        })
        .collect();
    if source == Source::Codex {
        let mut seen = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            let Some(msg) = e.message.as_ref() else {
                continue;
            };
            if !msg.user {
                seen.clear();
                continue;
            }
            if let Some(&(j, was_event)) = seen.get(msg.text.as_str())
                && was_event != msg.codex_event
            {
                if msg.codex_event {
                    selected[j] = false;
                } else {
                    selected[i] = false;
                    continue;
                }
            }
            seen.insert(msg.text.as_str(), (i, msg.codex_event));
        }
    }
    entries
        .into_iter()
        .zip(selected)
        .filter_map(|(e, keep)| if keep { e.message } else { None })
        .collect()
}

#[derive(Default)]
struct Labels {
    title: Option<String>,
    custom: Option<String>,
    model: Option<String>,
}
impl Labels {
    fn update(&mut self, row: &Value, source: Source) {
        let (name, model) = match source {
            Source::Claude => {
                if ["isSidechain", "isMeta", "isCompactSummary"]
                    .iter()
                    .any(|key| row[key] == true)
                {
                    return;
                }
                if let Some(value) = row["customTitle"].as_str() {
                    self.custom = (!value.trim().is_empty()).then(|| value.trim().to_owned());
                }
                (
                    row["aiTitle"].as_str(),
                    row["message"]["model"]
                        .as_str()
                        .filter(|m| *m != "<synthetic>"),
                )
            }
            Source::Pi => (
                row["name"]
                    .as_str()
                    .filter(|_| row["type"] == "session_info"),
                row["modelId"].as_str(),
            ),
            Source::Codex => (
                None,
                row["payload"]["model"]
                    .as_str()
                    .filter(|_| row["type"] == "turn_context"),
            ),
        };
        if let Some(value) = name {
            self.title = Some(value.to_owned());
        }
        if let Some(value) = model {
            self.model = Some(value.to_owned());
        }
    }
}

pub(super) fn read(s: &Session, remaining: &mut u64) -> Option<History> {
    const MAX_BYTES: usize = 32 * 1024 * 1024;
    let (reader, m) = open(&s.file).ok()?;
    if !s.matches(&m) {
        return None;
    }
    let mut reader = reader.take(*remaining + 1);
    let mut entries = Vec::new();
    let mut total = 0;
    let mut line = Vec::new();
    let mut labels = Labels::default();
    let mut confirmed = false;
    let mut base = None;
    for _ in 0..=100_000 {
        line.clear();
        let n = reader
            .by_ref()
            .take((MAX_BYTES + 1) as u64)
            .read_until(b'\n', &mut line)
            .ok()?;
        if n == 0 {
            break;
        }
        if n as u64 > *remaining {
            *remaining = 0;
            return None;
        }
        *remaining -= n as u64;
        if n > MAX_BYTES {
            return None;
        }
        let Ok(row) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if !confirmed && let Some((cwd, id)) = identity(&row, s.location.source) {
            confirmed = std::path::Path::new(cwd) == s.recorded_cwd
                && (s.location.source == Source::Pi || id == s.native);
            if !confirmed {
                return None;
            }
        }
        if s.location.source == Source::Codex && row["type"] == "session_meta" {
            base = history_base(&row);
        }
        let msg = message(&row, s.location.source, s.at);
        labels.update(&row, s.location.source);
        if msg.is_some() || s.location.source == Source::Pi && row["type"] != "session" {
            let id = row["id"].as_str().map(str::to_owned);
            let parent = row["parentId"].as_str().map(str::to_owned);
            total += msg.as_ref().map_or(0, |m| m.text.len())
                + id.as_ref().map_or(0, String::len)
                + parent.as_ref().map_or(0, String::len);
            if total > MAX_BYTES {
                return None;
            }
            entries.push(Entry {
                id,
                parent,
                message: msg,
            });
        }
    }
    if !reader.fill_buf().ok()?.is_empty()
        || !confirmed
        || !s.matches(&s.file.symlink_metadata().ok()?)
    {
        return None;
    }
    if let Some(start) = base
        && let Some(index) = &s.location.codex
        && let Some(mut prefix) = inherited(index, start, s.at, remaining, MAX_BYTES - total)
    {
        prefix.append(&mut entries);
        entries = prefix;
    }
    finish(
        retained(entries, s.location.source),
        labels.custom.or(labels.title),
        labels.model,
    )
}

fn history_base(v: &Value) -> Option<(String, u64)> {
    let base = &v["payload"]["history_base"];
    Some((
        base["thread_id"].as_str()?.to_owned(),
        base["end_byte_offset"].as_u64()?,
    ))
}

fn inherited(
    index: &super::codex::Index,
    first: (String, u64),
    at: Timestamp,
    remaining: &mut u64,
    mut memory: usize,
) -> Option<Vec<Entry>> {
    let mut next = Some(first);
    let mut seen = HashSet::new();
    let mut prefixes = Vec::new();
    let mut records = 0;
    while let Some((id, bytes)) = next.take() {
        if !seen.insert(id.clone()) || bytes > *remaining {
            return None;
        }
        let path = index.rollout(&id)?;
        let (reader, before) = open(path).ok()?;
        let mut reader = reader.take(bytes);
        let mut line = Vec::new();
        let mut entries = Vec::new();
        while reader.limit() > 0 {
            line.clear();
            let n = reader
                .by_ref()
                .take(32 * 1024 * 1024 + 1)
                .read_until(b'\n', &mut line)
                .ok()?;
            *remaining -= n as u64;
            records += 1;
            if n == 0 || n > 32 * 1024 * 1024 || records > 100_000 {
                return None;
            }
            let Ok(row) = serde_json::from_slice::<Value>(&line) else {
                continue;
            };
            if row["type"] == "session_meta" {
                next = history_base(&row);
                continue;
            }
            if let Some(m) = message(&row, Source::Codex, at) {
                memory = memory.checked_sub(m.text.len())?;
                entries.push(Entry {
                    id: None,
                    parent: None,
                    message: Some(m),
                });
            }
        }
        let after = path.symlink_metadata().ok()?;
        let same_inode = {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                before.dev() == after.dev() && before.ino() == after.ino()
            }
            #[cfg(not(unix))]
            {
                !after.file_type().is_symlink() && before.created().ok() == after.created().ok()
            }
        };
        if !same_inode
            || before.len() != after.len()
            || before.modified().ok() != after.modified().ok()
        {
            return None;
        }
        prefixes.push(entries);
    }
    Some(prefixes.into_iter().rev().flatten().collect())
}

fn finish(
    mut messages: Vec<Message>,
    title: Option<String>,
    model: Option<String>,
) -> Option<History> {
    let first = messages.iter().position(|m| m.user)?;
    let title = title.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
        messages[first]
            .text
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(100)
            .collect()
    });
    if messages.len() > 200 {
        let tail = messages.len() - 199;
        if first < tail {
            messages.drain(first + 1..tail);
            messages.drain(..first);
        } else {
            messages.drain(..messages.len() - 200);
        }
    }
    let items = messages
        .into_iter()
        .map(|m| {
            let body = if m.user {
                ItemBody::UserMsg {
                    text: m.text,
                    client_msg_id: None,
                    delegated_from: None,
                    moved_from: None,
                    attachments: vec![],
                    context: None,
                    selection: None,
                }
            } else {
                ItemBody::AgentMsg { text: m.text }
            };
            (m.at, body)
        })
        .collect();
    Some(History {
        title,
        model,
        items,
    })
}
