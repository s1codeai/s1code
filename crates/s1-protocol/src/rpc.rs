use std::fmt;
use std::str::FromStr;

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::error::RpcError;
use crate::event::{EnvEvent, ThreadEvent};
use crate::ids::{TerminalId, ThreadId};
use crate::terminal::TerminalEvent;

pub trait Op {
    const NAME: &'static str;
    const VALIDATOR: Option<crate::conditional::Validator<Self::Output>> = None;
    type Params: Serialize + DeserializeOwned;
    type Output: Serialize + DeserializeOwned;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub op: String,
    #[serde(default)]
    pub params: Value,
}

impl Request {
    pub fn new<O: Op>(
        id: impl Into<String>,
        params: &O::Params,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            id: id.into(),
            op: O::NAME.to_owned(),
            params: serde_json::to_value(params)?,
        })
    }

    pub fn params<O: Op>(&self) -> Result<O::Params, RpcError> {
        let value = if self.params.is_null() {
            Value::Object(Default::default())
        } else {
            self.params.clone()
        };
        serde_json::from_value(value).map_err(RpcError::invalid_params)
    }
}

pub type ClientMessage = Request;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    pub fn success(id: impl Into<String>, result: Value) -> Self {
        Self {
            id: id.into(),
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn failure(id: impl Into<String>, error: RpcError) -> Self {
        Self {
            id: id.into(),
            ok: false,
            result: None,
            error: Some(error),
        }
    }

    pub fn from_result<T: Serialize>(id: impl Into<String>, result: Result<T, RpcError>) -> Self {
        match result.and_then(|v| serde_json::to_value(v).map_err(RpcError::internal)) {
            Ok(value) => Self::success(id, value),
            Err(error) => Self::failure(id, error),
        }
    }

    pub fn into_result(self) -> Result<Value, RpcError> {
        if self.ok {
            Ok(self.result.unwrap_or(Value::Null))
        } else {
            Err(self
                .error
                .unwrap_or_else(|| RpcError::internal("missing error")))
        }
    }

    pub fn decode<O: Op>(self) -> Result<O::Output, RpcError> {
        let value = self.into_result()?;
        serde_json::from_value(value).map_err(RpcError::internal)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum StreamId {
    Env,
    Thread(ThreadId),
    Terminal(TerminalId),
    Browser(crate::ids::BrowserId),
    BrowserTabs(ThreadId),
}

impl fmt::Display for StreamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Env => f.write_str("env"),
            Self::Thread(id) => write!(f, "thread:{id}"),
            Self::Terminal(id) => write!(f, "terminal:{id}"),
            Self::Browser(id) => write!(f, "browser:{id}"),
            Self::BrowserTabs(id) => write!(f, "browser_tabs:{id}"),
        }
    }
}

impl FromStr for StreamId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s == "env" {
            return Ok(Self::Env);
        }
        if let Some(id) = s.strip_prefix("terminal:").filter(|id| !id.is_empty()) {
            return Ok(Self::Terminal(TerminalId::from_raw(id)));
        }
        if let Some(id) = s.strip_prefix("browser:").filter(|id| !id.is_empty()) {
            return Ok(Self::Browser(crate::ids::BrowserId::from_raw(id)));
        }
        if let Some(id) = s.strip_prefix("browser_tabs:").filter(|id| !id.is_empty()) {
            return Ok(Self::BrowserTabs(ThreadId::from_raw(id)));
        }
        match s.strip_prefix("thread:") {
            Some(id) if !id.is_empty() => Ok(Self::Thread(ThreadId::from_raw(id))),
            _ => Err(format!("invalid stream id {s:?}")),
        }
    }
}

impl Serialize for StreamId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for StreamId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(D::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventFrame {
    pub stream: StreamId,
    pub seq: u64,
    pub event: Value,
}

impl EventFrame {
    pub fn env(seq: u64, event: &EnvEvent) -> Self {
        Self {
            stream: StreamId::Env,
            seq,
            event: serde_json::to_value(event).unwrap_or(Value::Null),
        }
    }

    pub fn thread(thread_id: ThreadId, seq: u64, event: &ThreadEvent) -> Self {
        Self {
            stream: StreamId::Thread(thread_id),
            seq,
            event: serde_json::to_value(event).unwrap_or(Value::Null),
        }
    }

    pub fn terminal(terminal_id: TerminalId, seq: u64, event: &TerminalEvent) -> Self {
        Self {
            stream: StreamId::Terminal(terminal_id),
            seq,
            event: serde_json::to_value(event).unwrap_or(Value::Null),
        }
    }

    pub fn env_event(&self) -> Option<EnvEvent> {
        match self.stream {
            StreamId::Env => EnvEvent::deserialize(&self.event).ok(),
            _ => None,
        }
    }

    pub fn thread_event(&self) -> Option<(ThreadId, ThreadEvent)> {
        match &self.stream {
            StreamId::Thread(id) => ThreadEvent::deserialize(&self.event)
                .ok()
                .map(|e| (id.clone(), e)),
            _ => None,
        }
    }

    pub fn terminal_event(&self) -> Option<(TerminalId, TerminalEvent)> {
        match &self.stream {
            StreamId::Terminal(id) => TerminalEvent::deserialize(&self.event)
                .ok()
                .map(|e| (id.clone(), e)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ServerMessage {
    Response(Response),
    Event(EventFrame),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::ops::{MessageSend, MessageSendParams};
    use serde_json::json;

    #[test]
    fn request_shape_matches_architecture() {
        let params = MessageSendParams {
            follow_up: None,
            title_seed: None,
            thread_id: ThreadId::from_raw("thr_1"),
            client_msg_id: "cm_1".into(),
            text: "hi".into(),
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        };
        let req = Request::new::<MessageSend>("r_01J", &params).unwrap();
        let value = serde_json::to_value(&req).unwrap();
        assert_eq!(value["id"], "r_01J");
        assert_eq!(value["op"], "message.send");
        assert_eq!(value["params"]["thread_id"], "thr_1");
        assert_eq!(req.params::<MessageSend>().unwrap(), params);
        assert!(req.params.get("follow_up").is_none());
        let mut req = req;
        req.params["follow_up"] = json!("steer");
        assert_eq!(
            req.params::<MessageSend>().unwrap().follow_up,
            Some(crate::settings::FollowUp::Steer)
        );
        req.params["follow_up"] = json!("unknown");
        assert_eq!(
            req.params::<MessageSend>().unwrap_err().code,
            ErrorCode::InvalidParams
        );
    }

    #[test]
    fn bad_params_become_invalid_params() {
        let req = Request {
            id: "r".into(),
            op: "message.send".into(),
            params: json!({ "thread_id": 5 }),
        };
        let err = req.params::<MessageSend>().unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams);
    }

    #[test]
    fn server_messages_are_distinguished_by_shape() {
        let failure: ServerMessage = serde_json::from_value(json!({
            "id": "r_01J", "ok": false, "error": { "code": "thread_busy", "params": {} }
        }))
        .unwrap();
        match failure {
            ServerMessage::Response(r) => {
                assert_eq!(r.into_result().unwrap_err().code, ErrorCode::ThreadBusy)
            }
            other @ ServerMessage::Event(_) => panic!("unexpected {other:?}"),
        }

        let event: ServerMessage = serde_json::from_value(json!({
            "stream": "thread:thr_01J", "seq": 143, "event": { "type": "turn_started", "turn_id": "trn_1", "trigger": "user", "at": 1 }
        }))
        .unwrap();
        match event {
            ServerMessage::Event(frame) => {
                let (id, ev) = frame.thread_event().unwrap();
                assert_eq!(id.as_str(), "thr_01J");
                assert_eq!(ev.event_type(), "turn_started");
            }
            other @ ServerMessage::Response(_) => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn stream_id_parses_and_prints() {
        assert_eq!("env".parse::<StreamId>().unwrap(), StreamId::Env);
        let t: StreamId = "thread:thr_9".parse().unwrap();
        assert_eq!(t.to_string(), "thread:thr_9");
        assert!("thread:".parse::<StreamId>().is_err());
        let term: StreamId = "terminal:term_1".parse().unwrap();
        assert_eq!(term.to_string(), "terminal:term_1");
        assert!("terminal:".parse::<StreamId>().is_err());
        assert!("other".parse::<StreamId>().is_err());
    }
}
