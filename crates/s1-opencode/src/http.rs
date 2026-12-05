use std::io;

use bytes::Bytes;
use http::{Method, Request, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::Value;
use tokio::net::TcpStream;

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
        let stream = TcpStream::connect((self.host.as_str(), self.port)).await?;
        let (mut sender, conn) = http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let payload = match body {
            Some(val) => Bytes::from(serde_json::to_vec(&val)?),
            None => Bytes::new(),
        };
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("{}:{}", self.host, self.port))
            .header("authorization", &self.auth)
            .header("accept", "application/json");
        if !payload.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        let req = builder
            .body(Full::new(payload))
            .map_err(|e| io::Error::other(e.to_string()))?;
        let res = sender
            .send_request(req)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        let status = res.status();
        let bytes = res
            .into_body()
            .collect()
            .await
            .map_err(|e| io::Error::other(e.to_string()))?
            .to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Ok((status, value))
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
        let stream = TcpStream::connect((self.host.as_str(), self.port)).await?;
        let (mut sender, conn) = http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let req = Request::builder()
            .method(Method::GET)
            .uri(path)
            .header("host", format!("{}:{}", self.host, self.port))
            .header("authorization", &self.auth)
            .header("accept", "text/event-stream")
            .body(Full::new(Bytes::new()))
            .map_err(|e| io::Error::other(e.to_string()))?;
        let res = sender
            .send_request(req)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        if !res.status().is_success() {
            return Err(io::Error::other(format!(
                "SSE failed with {}",
                res.status()
            )));
        }
        Ok(res.into_body())
    }
}

#[derive(Default)]
pub struct SseParser {
    buffer: String,
    data_lines: Vec<String>,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Value> {
        self.buffer.push_str(&String::from_utf8_lossy(chunk));
        let mut events = Vec::new();
        while let Some(pos) = self.buffer.find('\n') {
            let line = self.buffer[..pos].trim_end_matches('\r').to_owned();
            self.buffer.drain(..=pos);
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
