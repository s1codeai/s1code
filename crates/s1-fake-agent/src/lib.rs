use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

pub const BASIC: &str = include_str!("../fixtures/basic.jsonl");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    C2a,
    A2c,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Frame {
    pub dir: Dir,
    #[serde(default)]
    pub t_ms: u64,
    pub msg: Value,
}

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error("line {line}: {source}")]
    Parse {
        line: usize,
        source: serde_json::Error,
    },
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("client closed the connection before frame {0}")]
    ClientClosed(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct ReplayOptions {
    pub speed: f64,
    pub max_gap_ms: u64,
}

impl Default for ReplayOptions {
    fn default() -> Self {
        Self {
            speed: 1.0,
            max_gap_ms: 400,
        }
    }
}

impl ReplayOptions {
    pub fn instant() -> Self {
        Self {
            speed: 0.0,
            max_gap_ms: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplayStats {
    pub sent: usize,
    pub received: usize,
    pub unexpected: usize,
}

pub fn parse(text: &str) -> Result<Vec<Frame>, ReplayError> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            serde_json::from_str(l).map_err(|source| ReplayError::Parse {
                line: i + 1,
                source,
            })
        })
        .collect()
}

pub fn load(path: &Path) -> Result<Vec<Frame>, ReplayError> {
    parse(&std::fs::read_to_string(path)?)
}

pub async fn replay<R, W>(
    frames: &[Frame],
    reader: R,
    mut writer: W,
    options: ReplayOptions,
) -> Result<ReplayStats, ReplayError>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut lines = BufReader::new(reader).lines();
    let mut ids: HashMap<String, Value> = HashMap::new();
    let mut subst: Vec<(String, String)> = Vec::new();
    let mut stats = ReplayStats::default();
    let mut last_t = frames.first().map(|f| f.t_ms).unwrap_or(0);
    for (index, frame) in frames.iter().enumerate() {
        match frame.dir {
            Dir::C2a => loop {
                let Some(line) = lines.next_line().await? else {
                    return Err(ReplayError::ClientClosed(index));
                };
                let Ok(incoming) = serde_json::from_str::<Value>(line.trim()) else {
                    continue;
                };
                if matches(&frame.msg, &incoming) {
                    learn(&frame.msg, &incoming, &mut ids, &mut subst);
                    stats.received += 1;
                    break;
                }
                stats.unexpected += 1;
                reject_if_request(&incoming, &mut writer).await?;
            },
            Dir::A2c => {
                let gap = frame.t_ms.saturating_sub(last_t);
                let wait = ((gap as f64) * options.speed) as u64;
                let wait = wait.min(options.max_gap_ms);
                if wait > 0 {
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                }
                let mut msg = frame.msg.clone();
                substitute(&mut msg, &subst);
                if is_response(&msg)
                    && let Some(actual) = msg.get("id").and_then(|id| ids.get(&key(id)))
                {
                    msg["id"] = actual.clone();
                }
                write_line(&mut writer, &msg).await?;
                stats.sent += 1;
            }
        }
        last_t = frame.t_ms;
    }
    while let Some(line) = lines.next_line().await? {
        if let Ok(incoming) = serde_json::from_str::<Value>(line.trim()) {
            stats.unexpected += 1;
            reject_if_request(&incoming, &mut writer).await?;
        }
    }
    Ok(stats)
}

fn key(id: &Value) -> String {
    id.to_string()
}

fn method(msg: &Value) -> Option<&str> {
    msg.get("method").and_then(Value::as_str)
}

fn has_id(msg: &Value) -> bool {
    msg.get("id").is_some_and(|v| !v.is_null())
}

fn is_response(msg: &Value) -> bool {
    method(msg).is_none() && has_id(msg)
}

fn matches(expected: &Value, incoming: &Value) -> bool {
    match method(expected) {
        Some(m) => method(incoming) == Some(m) && has_id(expected) == has_id(incoming),
        None => is_response(incoming),
    }
}

fn learn(
    expected: &Value,
    incoming: &Value,
    ids: &mut HashMap<String, Value>,
    subst: &mut Vec<(String, String)>,
) {
    if method(expected).is_some() {
        if let (Some(recorded), Some(actual)) = (expected.get("id"), incoming.get("id")) {
            ids.insert(key(recorded), actual.clone());
        }
        return;
    }
    if let (Some(recorded), Some(actual)) = (expected.get("result"), incoming.get("result")) {
        diff_strings(recorded, actual, subst);
    }
}

fn diff_strings(recorded: &Value, actual: &Value, out: &mut Vec<(String, String)>) {
    match (recorded, actual) {
        (Value::String(r), Value::String(a)) if r != a && !r.is_empty() => {
            if !out.iter().any(|(k, _)| k == r) {
                out.push((r.clone(), a.clone()));
            }
        }
        (Value::Object(r), Value::Object(a)) => {
            for (k, rv) in r {
                if let Some(av) = a.get(k) {
                    diff_strings(rv, av, out);
                }
            }
        }
        (Value::Array(r), Value::Array(a)) => {
            for (rv, av) in r.iter().zip(a) {
                diff_strings(rv, av, out);
            }
        }
        _ => {}
    }
}

fn substitute(value: &mut Value, subst: &[(String, String)]) {
    if subst.is_empty() {
        return;
    }
    match value {
        Value::String(s) => {
            if let Some((_, actual)) = subst.iter().find(|(r, _)| r == s) {
                *s = actual.clone();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| substitute(v, subst)),
        Value::Object(map) => map.values_mut().for_each(|v| substitute(v, subst)),
        _ => {}
    }
}

async fn reject_if_request<W: AsyncWrite + Unpin>(
    incoming: &Value,
    writer: &mut W,
) -> std::io::Result<()> {
    if let (Some(m), Some(id)) = (
        method(incoming),
        incoming.get("id").filter(|v| !v.is_null()),
    ) {
        let error = json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("not in replay script: {m}") }
        });
        write_line(writer, &error).await?;
    }
    Ok(())
}

async fn write_line<W: AsyncWrite + Unpin>(writer: &mut W, msg: &Value) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(msg).map_err(std::io::Error::other)?;
    line.push(b'\n');
    writer.write_all(&line).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncBufReadExt;

    #[test]
    fn basic_fixture_parses() {
        let frames = parse(BASIC).unwrap();
        assert!(frames.len() > 10);
        assert_eq!(frames[0].dir, Dir::C2a);
        assert_eq!(frames[0].msg["method"], "initialize");
    }

    #[tokio::test]
    async fn remaps_ids_and_learned_values() {
        let script = r#"
{"dir":"c2a","t_ms":0,"msg":{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}}
{"dir":"a2c","t_ms":1,"msg":{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}}
{"dir":"a2c","t_ms":2,"msg":{"jsonrpc":"2.0","id":9,"method":"terminal/create","params":{"command":"ls"}}}
{"dir":"c2a","t_ms":3,"msg":{"jsonrpc":"2.0","id":9,"result":{"terminalId":"rec-1"}}}
{"dir":"a2c","t_ms":4,"msg":{"jsonrpc":"2.0","method":"session/update","params":{"terminalId":"rec-1"}}}
"#;
        let frames = parse(script).unwrap();
        let (client, agent) = tokio::io::duplex(4096);
        let (agent_r, agent_w) = tokio::io::split(agent);
        let task = tokio::spawn(async move {
            replay(&frames, agent_r, agent_w, ReplayOptions::instant()).await
        });
        let (client_r, mut client_w) = tokio::io::split(client);
        let mut lines = BufReader::new(client_r).lines();
        client_w
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":42,\"method\":\"initialize\",\"params\":{}}\n")
            .await
            .unwrap();
        let init: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(init["id"], 42);
        let create: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(create["method"], "terminal/create");
        client_w
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"result\":{\"terminalId\":\"live-7\"}}\n")
            .await
            .unwrap();
        let update: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(update["params"]["terminalId"], "live-7");
        client_w.shutdown().await.unwrap();
        let stats = task.await.unwrap().unwrap();
        assert_eq!(stats.sent, 3);
        assert_eq!(stats.received, 2);
    }

    #[tokio::test]
    async fn unexpected_requests_get_method_not_found() {
        let script = r#"{"dir":"c2a","t_ms":0,"msg":{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}}"#;
        let frames = parse(script).unwrap();
        let (client, agent) = tokio::io::duplex(4096);
        let (agent_r, agent_w) = tokio::io::split(agent);
        let task = tokio::spawn(async move {
            replay(&frames, agent_r, agent_w, ReplayOptions::instant()).await
        });
        let (client_r, mut client_w) = tokio::io::split(client);
        let mut lines = BufReader::new(client_r).lines();
        client_w
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"session/set_mode\",\"params\":{}}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"initialize\",\"params\":{}}\n")
            .await
            .unwrap();
        let reply: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["error"]["code"], -32601);
        client_w.shutdown().await.unwrap();
        let stats = task.await.unwrap().unwrap();
        assert_eq!(stats.unexpected, 1);
    }
}
