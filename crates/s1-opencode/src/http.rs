use std::{io, path::Path, time::Duration};

use bytes::Bytes;
use http::{Method, Request, StatusCode};
use http_body_util::Full;
use s1_provider::StartError;
use s1_provider::http::{body as read_body, send};
use serde_json::Value;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct Client {
    pub host: String,
    pub port: u16,
    pub auth: String,
}

impl Client {
    pub fn new(port: u16, auth: String) -> Self {
        Self {
            host: "127.0.0.1".into(),
            port,
            auth,
        }
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> io::Result<(StatusCode, Value)> {
        tokio::time::timeout(REQUEST_TIMEOUT, self.request_inner(method, path, body)).await?
    }

    async fn request_inner(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> io::Result<(StatusCode, Value)> {
        let payload = match body {
            Some(val) => Bytes::from(serde_json::to_vec(&val)?),
            None => Bytes::new(),
        };
        let mut builder = self.builder(method, path, "application/json");
        if !payload.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        let request = builder.body(Full::new(payload)).map_err(io::Error::other)?;
        let response = send(&self.authority(), request).await?;
        let status = response.status();
        let bytes = read_body(response).await?;
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Ok((status, value))
    }

    fn authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    fn builder(&self, method: Method, path: &str, accept: &str) -> http::request::Builder {
        Request::builder()
            .method(method)
            .uri(path)
            .header("host", self.authority())
            .header("authorization", &self.auth)
            .header("accept", accept)
    }

    pub async fn get_json(&self, path: &str) -> io::Result<(StatusCode, Value)> {
        self.request(Method::GET, path, None).await
    }

    pub async fn post_json(&self, path: &str, body: Value) -> io::Result<(StatusCode, Value)> {
        self.request(Method::POST, path, Some(body)).await
    }

    pub async fn put_json(&self, path: &str, body: Value) -> io::Result<(StatusCode, Value)> {
        self.request(Method::PUT, path, Some(body)).await
    }

    pub async fn open_sse(&self, path: &str) -> io::Result<hyper::body::Incoming> {
        let request = self
            .builder(Method::GET, path, "text/event-stream")
            .body(Full::new(Bytes::new()))
            .map_err(io::Error::other)?;
        let response = send(&self.authority(), request).await?;
        if !response.status().is_success() {
            return Err(io::Error::other(format!(
                "SSE failed with {}",
                response.status()
            )));
        }
        Ok(response.into_body())
    }
}

#[derive(Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    data_lines: Vec<String>,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Value> {
        self.buffer.extend_from_slice(chunk);
        let mut events = Vec::new();
        while let Some(pos) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let bytes: Vec<_> = self.buffer.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&bytes);
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if !self.data_lines.is_empty() {
                    let raw = self.data_lines.join("\n");
                    self.data_lines.clear();
                    if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                        events.push(val);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("data:") {
                self.data_lines.push(rest.trim_start().to_owned());
            }
        }
        events
    }
}

pub(crate) fn location_query(path: &str, cwd: &Path) -> String {
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("location[directory]", &cwd.to_string_lossy())
        .finish();
    format!("{path}?{query}")
}

pub(crate) fn check_response(
    response: io::Result<(StatusCode, Value)>,
    operation: &str,
) -> Result<Value, StartError> {
    match response {
        Ok((status, value)) if status.is_success() => Ok(value),
        Ok((status, _)) => Err(StartError::Failed(format!(
            "Failed to {operation} ({status})"
        ))),
        Err(error) => Err(StartError::Failed(format!(
            "Failed to {operation}: {error}"
        ))),
    }
}

pub(crate) async fn read_location(client: &Client, route: &str, cwd: &Path) -> Value {
    match client.get_json(&location_query(route, cwd)).await {
        Ok((status, value)) if status.is_success() => value,
        _ => Value::Null,
    }
}
