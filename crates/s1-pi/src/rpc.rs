use std::io;
use std::time::Duration;

use s1_provider::process::AgentChild;
use s1_provider::process::kill_child;
use s1_provider::{JsonLines, SessionConfig, StartError};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufRead, AsyncWrite};

pub(crate) const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const EXIT_GRACE: Duration = Duration::from_secs(3);
const SERVICE_TIER_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Legacy,
    Current,
}

impl Dialect {
    pub fn of(version: &str) -> Self {
        let mut numbers = version.trim_start_matches('v').split('.');
        let before_settled_events = matches!(numbers.next(), Some("0"))
            && numbers
                .next()
                .and_then(|minor| minor.parse::<u64>().ok())
                .is_some_and(|minor| minor < 99);
        if before_settled_events {
            Self::Legacy
        } else {
            Self::Current
        }
    }
}

pub(crate) fn answers(frame: &Value, id: &str, command: &str) -> bool {
    frame["type"] == "response"
        && match frame["id"].as_str() {
            Some(frame_id) => frame_id == id,
            None => frame["command"] == command,
        }
}

fn selected_window(frame: &Value) -> Option<u64> {
    let model = match frame["command"].as_str()? {
        "get_state" => &frame["data"]["model"],
        "set_model" => &frame["data"],
        _ => return None,
    };
    model["contextWindow"].as_u64()
}

pub(crate) async fn request<W, R>(
    io: &mut JsonLines<W, R>,
    id: &str,
    command: &str,
) -> io::Result<Value>
where
    W: AsyncWrite + Unpin,
    R: AsyncBufRead + Unpin,
{
    io.send(&json!({"id": id, "type": command})).await?;
    loop {
        let frame = io
            .next()
            .await?
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "pi RPC closed"))?;
        if answers(&frame, id, command) {
            return if frame["success"] == true {
                Ok(frame["data"].clone())
            } else {
                Err(io::Error::other("pi inventory request failed"))
            };
        }
    }
}

pub(crate) struct Peer<W, R> {
    child: Option<AgentChild>,
    _bridge_dir: Option<TempDir>,
    io: JsonLines<W, R>,
    pub dialect: Dialect,
    pub serial: u64,
    pub context_window: u64,
}

impl<W, R> Peer<W, R>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    pub fn new(writer: W, reader: R, dialect: Dialect) -> Self {
        Self::over(JsonLines::new(writer, reader), dialect)
    }

    pub fn over(io: JsonLines<W, R>, dialect: Dialect) -> Self {
        Self {
            child: None,
            _bridge_dir: None,
            io,
            dialect,
            serial: 0,
            context_window: 0,
        }
    }

    pub fn owning(mut self, child: AgentChild, bridge_dir: TempDir) -> Self {
        self.child = Some(child);
        self._bridge_dir = Some(bridge_dir);
        self
    }

    pub async fn ready(&mut self, config: &SessionConfig) -> Result<String, StartError> {
        tokio::time::timeout(STARTUP_TIMEOUT, self.init_state(config))
            .await
            .map_err(|_| StartError::Failed("pi RPC startup timed out".into()))?
            .map_err(StartError::from)
    }

    pub async fn stop(&mut self) {
        self.io.close_writer().await;
        if let Some(child) = &mut self.child
            && tokio::time::timeout(EXIT_GRACE, child.wait())
                .await
                .is_err()
        {
            kill_child(child).await;
        }
    }

    pub fn next_id(&mut self, prefix: &str) -> String {
        self.serial += 1;
        format!("{prefix}-{}", self.serial)
    }

    pub async fn send(&mut self, payload: Value) -> io::Result<()> {
        self.io.send(&payload).await
    }

    pub async fn receive(&mut self) -> io::Result<Value> {
        let frame = self.io.next().await?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::UnexpectedEof, "pi RPC connection closed")
        })?;
        if let Some(window) = selected_window(&frame) {
            self.context_window = window;
        }
        Ok(frame)
    }

    async fn init_state(&mut self, config: &SessionConfig) -> io::Result<String> {
        let id = self.next_id("state");
        self.send(json!({"id": id, "type": "get_state"})).await?;
        loop {
            let frame = self.receive().await?;
            if !answers(&frame, &id, "get_state") {
                continue;
            }
            if frame["success"] != true {
                let message = frame["error"].as_str().unwrap_or("get_state failed");
                return Err(io::Error::other(message));
            }
            let data = &frame["data"];
            return Ok(data["sessionFile"]
                .as_str()
                .or_else(|| data["sessionId"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| config.thread_key.clone()));
        }
    }

    pub async fn set_service_tier(&mut self, tier: Option<&str>) -> io::Result<()> {
        let id = self.next_id("tier");
        let message = match tier {
            Some(tier) => format!("/s1-service-tier {tier}"),
            None => "/s1-service-tier".to_owned(),
        };
        self.send(json!({"id": id, "type": "prompt", "message": message}))
            .await?;
        tokio::time::timeout(SERVICE_TIER_TIMEOUT, self.service_tier_applied(&id))
            .await
            .map_err(|_| io::Error::other("pi service tier setup timed out"))?
    }

    async fn service_tier_applied(&mut self, id: &str) -> io::Result<()> {
        loop {
            let frame = self.receive().await?;
            if !answers(&frame, id, "prompt") {
                continue;
            }
            let disposition = frame["data"]["disposition"].as_str();
            return if frame["success"] == true && matches!(disposition, None | Some("handled")) {
                Ok(())
            } else {
                Err(io::Error::other("pi service tier setup failed"))
            };
        }
    }

    pub async fn confirm(&mut self, id: &str, confirmed: bool) -> io::Result<()> {
        self.send(json!({"type": "extension_ui_response", "id": id, "confirmed": confirmed}))
            .await
    }

    pub async fn cancel_request(&mut self, id: &str) -> io::Result<()> {
        self.send(json!({"type": "extension_ui_response", "id": id, "cancelled": true}))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_responses_by_id() {
        let command = "get_available_models";
        let frame = json!({"id": "p-2", "type": "response", "command": command});
        assert!(answers(&frame, "p-2", command));
        assert!(!answers(&frame, "p-1", command));
    }

    #[test]
    fn matches_recorded_legacy_error_without_id_by_command() {
        let record: Value = serde_json::from_str(
            include_str!("../tests/fixtures/command-0.73.1.jsonl")
                .lines()
                .last()
                .unwrap(),
        )
        .unwrap();
        assert!(answers(
            &record["receive"],
            "levels-4",
            "get_available_thinking_levels"
        ));
        assert!(!answers(&record["receive"], "p-state", "get_state"));
    }
}
