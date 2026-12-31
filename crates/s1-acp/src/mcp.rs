use s1_protocol::platform::canonicalize;

use std::collections::HashSet;
use std::io;
use std::time::Duration;

use http::{Request, Uri};
use http_body_util::Full;
use hyper::body::Bytes;
use s1_provider::http::{body as read_body, send};
use s1_provider::{JsonLines, McpServerConfig, TOOL_EXPOSURE_HEADER, ToolExposure};
use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::task::JoinSet;

use crate::protocol::{error_message, is_v2};

pub const STDIO_BRIDGE: &str = "acp-mcp-stdio";
const URL_VAR: &str = "S1_ACP_MCP_URL";
const AUTH_VAR: &str = "S1_ACP_MCP_AUTHORIZATION";
const TIMEOUT_VAR: &str = "S1_ACP_MCP_TIMEOUT_SECONDS";
const EXPOSURE_VAR: &str = "S1_ACP_MCP_TOOL_EXPOSURE";

fn bridged(exposure: Option<ToolExposure>) -> Option<ToolExposure> {
    match exposure {
        Some(ToolExposure::DeferredProxy) => exposure,
        Some(ToolExposure::Deferred) | None => None,
    }
}

pub(crate) fn session_server(
    hello: &Value,
    server: &McpServerConfig,
    exposure: Option<ToolExposure>,
) -> io::Result<(Value, bool)> {
    let legacy = &hello["agentCapabilities"]["mcpCapabilities"];
    let v2 = is_v2(hello);
    let mcp = &hello["capabilities"]["session"]["mcp"];
    if legacy["http"] == true || mcp["http"].is_object() {
        let mut headers = vec![json!({"name": "Authorization", "value": server.authorization})];
        if let Some(exposure) = exposure {
            headers.push(json!({"name": TOOL_EXPOSURE_HEADER, "value": exposure.as_str()}));
        }
        return Ok((
            json!({
                "type": "http",
                "name": server.name,
                "url": server.url,
                "headers": headers
            }),
            false,
        ));
    }
    if !v2 || mcp["stdio"].is_object() {
        let command = canonicalize(std::env::current_exe()?)?;
        let mut stdio = json!({
            "name": server.name,
            "command": command,
            "args": [STDIO_BRIDGE],
            "env": [
                {"name": URL_VAR, "value": server.url},
                {"name": AUTH_VAR, "value": server.authorization},
                {"name": TIMEOUT_VAR, "value": server.timeout.as_secs().max(1).to_string()}
            ]
        });
        if let Some(exposure) = bridged(exposure) {
            stdio["env"]
                .as_array_mut()
                .ok_or_else(|| io::Error::other("Missing stdio bridge environment"))?
                .push(json!({"name": EXPOSURE_VAR, "value": exposure.as_str()}));
        }
        if v2 {
            stdio["type"] = json!("stdio");
        }
        return Ok((stdio, false));
    }
    if mcp["acp"].is_object() {
        return Ok((
            json!({"type": "acp", "name": server.name, "serverId": server.name}),
            true,
        ));
    }
    Ok((Value::Null, false))
}

#[derive(Clone)]
struct Endpoint {
    uri: Uri,
    authorization: String,
    timeout: Duration,
    exposure: Option<ToolExposure>,
}

impl Endpoint {
    fn new(
        url: &str,
        authorization: String,
        timeout: Duration,
        exposure: Option<ToolExposure>,
    ) -> io::Result<Self> {
        let uri: Uri = url.parse().map_err(io::Error::other)?;
        if uri.scheme_str() != Some("http")
            || uri.host() != Some("127.0.0.1")
            || uri.port().is_none()
            || uri.path_and_query().map(|path| path.as_str()) != Some("/mcp")
        {
            return Err(io::Error::other("Expected the local daemon MCP endpoint"));
        }
        Ok(Self {
            uri,
            authorization,
            timeout,
            exposure,
        })
    }

    async fn send(&self, frame: &Value) -> io::Result<Option<Value>> {
        tokio::time::timeout(self.timeout, self.post(frame)).await?
    }

    async fn post(&self, frame: &Value) -> io::Result<Option<Value>> {
        let authority = self
            .uri
            .authority()
            .ok_or_else(|| io::Error::other("Missing MCP authority"))?;
        let mut request = Request::post(self.uri.path());
        if let Some(exposure) = self.exposure {
            request = request.header(TOOL_EXPOSURE_HEADER, exposure.as_str());
        }
        let request = request
            .header("Host", authority.as_str())
            .header("Authorization", &self.authorization)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header("Connection", "close")
            .body(Full::new(Bytes::from(serde_json::to_vec(frame)?)))
            .map_err(io::Error::other)?;
        let response = send(authority.as_str(), request).await?;
        if !response.status().is_success() {
            return Err(io::Error::other(format!(
                "MCP endpoint returned HTTP {}",
                response.status()
            )));
        }
        let body = read_body(response).await?;
        if body.is_empty() {
            Ok(None)
        } else {
            Ok(Some(serde_json::from_slice(&body)?))
        }
    }
}

pub async fn run_stdio_bridge() -> io::Result<()> {
    let env = |key| std::env::var(key).map_err(io::Error::other);
    let timeout = env(TIMEOUT_VAR)?.parse().map_err(io::Error::other)?;
    let exposure =
        match std::env::var(EXPOSURE_VAR) {
            Ok(value) => Some(ToolExposure::parse(&value).ok_or_else(|| {
                io::Error::other(format!("Unknown {EXPOSURE_VAR} value: {value}"))
            })?),
            Err(std::env::VarError::NotPresent) => None,
            Err(error) => return Err(io::Error::other(error)),
        };
    let endpoint = Endpoint::new(
        &env(URL_VAR)?,
        env(AUTH_VAR)?,
        Duration::from_secs(timeout),
        exposure,
    )?;
    let mut io = JsonLines::new(tokio::io::stdout(), BufReader::new(tokio::io::stdin()));
    while let Some(frame) = io.next().await? {
        let result = match endpoint.send(&frame).await {
            Ok(Some(result)) => result,
            Ok(None) => continue,
            Err(error) if frame.get("id").is_some() => {
                json!({"jsonrpc": "2.0", "id": frame["id"], "error": {"code": -32603, "message": error.to_string()}})
            }
            Err(_) => continue,
        };
        io.send(&result).await?;
    }
    Ok(())
}

pub(crate) struct AcpBridge {
    endpoint: Endpoint,
    server_id: String,
    connections: HashSet<String>,
    serial: u64,
}

impl AcpBridge {
    pub fn new(server: &McpServerConfig, exposure: Option<ToolExposure>) -> io::Result<Self> {
        Ok(Self {
            endpoint: Endpoint::new(
                &server.url,
                server.authorization.clone(),
                server.timeout,
                bridged(exposure),
            )?,
            server_id: server.name.clone(),
            connections: HashSet::new(),
            serial: 0,
        })
    }

    pub fn dispatch(&mut self, frame: &Value, pending: &mut JoinSet<Option<Value>>) -> bool {
        let params = &frame["params"];
        let id = frame.get("id").cloned();
        let connection = params["connectionId"].as_str().unwrap_or_default();
        let reply = match frame["method"].as_str() {
            Some("mcp/connect")
                if params["serverId"] == self.server_id && self.connections.len() < 16 =>
            {
                self.serial += 1;
                let connection_id = self.serial.to_string();
                self.connections.insert(connection_id.clone());
                Ok(json!({"connectionId": connection_id}))
            }
            Some("mcp/disconnect") if self.connections.remove(connection) => Ok(json!({})),
            Some("mcp/message")
                if self.connections.contains(connection) && params["method"].is_string() =>
            {
                let mut message = json!({"jsonrpc": "2.0", "method": params["method"]});
                if params["params"].is_object() {
                    message["params"] = params["params"].clone();
                }
                if id.is_some() {
                    message["id"] = json!(1);
                }
                let endpoint = self.endpoint.clone();
                pending.spawn(async move {
                    let result = endpoint.send(&message).await;
                    id.map(|id| {
                        let response = result.and_then(|payload| {
                            let payload =
                                payload.ok_or_else(|| io::Error::other("MCP response missing"))?;
                            if let Some(error) = payload.get("error") {
                                return Err(io::Error::other(
                                    error_message(error).unwrap_or("MCP call failed").to_owned(),
                                ));
                            }
                            Ok(payload["result"].clone())
                        });
                        reply(id, response)
                    })
                });
                return true;
            }
            Some("mcp/connect" | "mcp/disconnect" | "mcp/message") => {
                Err(io::Error::other("Invalid MCP connection or request"))
            }
            _ => return false,
        };
        if let Some(id) = id {
            pending.spawn(async move { Some(self::reply(id, reply)) });
        }
        true
    }
}

fn reply(id: Value, result: io::Result<Value>) -> Value {
    match result {
        Ok(result) => json!({"id": id, "result": result}),
        Err(error) => json!({"id": id, "error": {"code": -32603, "message": error.to_string()}}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> McpServerConfig {
        McpServerConfig {
            name: "fixture".into(),
            direct_name: "fixture-direct".into(),
            url: "http://127.0.0.1:1/mcp".into(),
            authorization: "Bearer fixture".into(),
            direct_tools: vec![],
            unasked_tools: vec![],
            timeout: Duration::from_secs(1),
        }
    }

    #[test]
    fn prefers_http_then_stdio_then_acp() {
        let server = fixture();
        for (mcp, expected) in [
            (json!({"http": {}, "stdio": {}, "acp": {}}), "http"),
            (json!({"stdio": {}, "acp": {}}), "stdio"),
            (json!({"acp": {}}), "acp"),
        ] {
            let hello = json!({"info": {}, "capabilities": {"session": {"mcp": mcp}}});
            let (wire, bridge) = session_server(&hello, &server, None).unwrap();
            assert_eq!(wire["type"], expected);
            assert_eq!(bridge, expected == "acp");
        }
        let (legacy, _) = session_server(&json!({"protocolVersion": 1}), &server, None).unwrap();
        assert!(legacy.get("type").is_none());
        assert_eq!(legacy["args"], json!([STDIO_BRIDGE]));
    }

    #[test]
    fn exposure_reaches_http_always_and_bridges_only_in_proxy_mode() {
        let server = fixture();
        let http =
            json!({"protocolVersion": 1, "agentCapabilities": {"mcpCapabilities": {"http": true}}});
        let stdio = json!({"protocolVersion": 1});
        for exposure in ToolExposure::ALL.iter().copied() {
            let (wire, _) = session_server(&http, &server, Some(exposure)).unwrap();
            assert_eq!(
                wire["headers"][1],
                json!({"name": "s1code-tool-exposure", "value": exposure.as_str()})
            );
            let (wire, _) = session_server(&stdio, &server, Some(exposure)).unwrap();
            let forwarded = wire["env"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["name"] == EXPOSURE_VAR)
                .map(|entry| entry["value"].clone());
            let expected = match exposure {
                ToolExposure::DeferredProxy => Some(json!("deferred-proxy")),
                ToolExposure::Deferred => None,
            };
            assert_eq!(forwarded, expected);
            assert_eq!(
                AcpBridge::new(&server, Some(exposure))
                    .unwrap()
                    .endpoint
                    .exposure,
                bridged(Some(exposure))
            );
        }
        let (wire, _) = session_server(&http, &server, None).unwrap();
        assert_eq!(wire["headers"].as_array().unwrap().len(), 1);
    }
}
