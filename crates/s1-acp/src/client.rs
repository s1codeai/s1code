use std::collections::VecDeque;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::jsonrpc::{Incoming, RpcFailure, RpcPeer, Tap};
use crate::schema::{
    ContentBlock, CreateTerminalRequest, InitializeResponse, KillTerminalRequest, McpServer,
    NewSessionResponse, PromptResponse, ReleaseTerminalRequest, RequestPermissionRequest,
    SessionNotification, TerminalOutputRequest, WaitForTerminalExitRequest,
};

pub mod method {
    pub const INITIALIZE: &str = "initialize";
    pub const SESSION_NEW: &str = "session/new";
    pub const SESSION_LOAD: &str = "session/load";
    pub const SESSION_PROMPT: &str = "session/prompt";
    pub const SESSION_CANCEL: &str = "session/cancel";
    pub const SESSION_SET_MODE: &str = "session/set_mode";
    pub const SESSION_UPDATE: &str = "session/update";
    pub const REQUEST_PERMISSION: &str = "session/request_permission";
    pub const TERMINAL_CREATE: &str = "terminal/create";
    pub const TERMINAL_OUTPUT: &str = "terminal/output";
    pub const TERMINAL_WAIT: &str = "terminal/wait_for_exit";
    pub const TERMINAL_KILL: &str = "terminal/kill";
    pub const TERMINAL_RELEASE: &str = "terminal/release";
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

pub struct AgentProcess {
    child: Child,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
}

const STDERR_LINES: usize = 40;

impl AgentProcess {
    pub fn spawn(
        command: &AgentCommand,
        cwd: &Path,
        tap: Option<Tap>,
    ) -> std::io::Result<(Self, RpcPeer, mpsc::UnboundedReceiver<Incoming>)> {
        let mut cmd = Command::new(&command.program);
        cmd.args(&command.args)
            .envs(command.env.iter().cloned())
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd.spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("no stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("no stdout"))?;
        let stderr_tail: Arc<Mutex<VecDeque<String>>> = Arc::default();
        if let Some(stderr) = child.stderr.take() {
            let tail = stderr_tail.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    tracing::debug!(target: "agent_stderr", "{line}");
                    let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
                    if tail.len() == STDERR_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(line);
                }
            });
        }
        let (peer, incoming) = RpcPeer::start(stdout, stdin, tap);
        Ok((Self { child, stderr_tail }, peer, incoming))
    }

    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }

    pub async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        self.child.wait().await
    }

    pub async fn shutdown(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            use nix::sys::signal::{Signal, killpg};
            use nix::unistd::Pid;
            let _ = killpg(Pid::from_raw(pid as i32), Signal::SIGTERM);
            let graceful =
                tokio::time::timeout(std::time::Duration::from_millis(1500), self.child.wait())
                    .await;
            if graceful.is_ok() {
                return;
            }
            let _ = killpg(Pid::from_raw(pid as i32), Signal::SIGKILL);
        }
        let _ = self.child.kill().await;
    }
}

#[derive(Clone)]
pub struct AcpClient {
    peer: RpcPeer,
}

impl AcpClient {
    pub fn new(peer: RpcPeer) -> Self {
        Self { peer }
    }

    pub fn peer(&self) -> &RpcPeer {
        &self.peer
    }

    pub async fn initialize(
        &self,
        client_name: &str,
        client_version: &str,
    ) -> Result<InitializeResponse, RpcFailure> {
        let params = json!({
            "protocolVersion": 1,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": true,
                "_meta": { "terminal_output_delta": true }
            },
            "clientInfo": { "name": client_name, "version": client_version }
        });
        self.call(method::INITIALIZE, params).await
    }

    pub async fn new_session(
        &self,
        cwd: &Path,
        mcp_servers: &[McpServer],
    ) -> Result<NewSessionResponse, RpcFailure> {
        let params = json!({ "cwd": cwd, "mcpServers": mcp_servers });
        self.call(method::SESSION_NEW, params).await
    }

    pub async fn load_session(
        &self,
        session_id: &str,
        cwd: &Path,
        mcp_servers: &[McpServer],
    ) -> Result<Value, RpcFailure> {
        let params = json!({ "sessionId": session_id, "cwd": cwd, "mcpServers": mcp_servers });
        self.peer.request_value(method::SESSION_LOAD, params).await
    }

    pub async fn prompt(
        &self,
        session_id: &str,
        prompt: Vec<ContentBlock>,
    ) -> Result<PromptResponse, RpcFailure> {
        let params = json!({ "sessionId": session_id, "prompt": prompt });
        self.call(method::SESSION_PROMPT, params).await
    }

    pub async fn prompt_text(
        &self,
        session_id: &str,
        text: &str,
    ) -> Result<PromptResponse, RpcFailure> {
        let block: ContentBlock = serde_json::from_value(json!({ "type": "text", "text": text }))?;
        self.prompt(session_id, vec![block]).await
    }

    pub fn cancel(&self, session_id: &str) -> Result<(), RpcFailure> {
        self.peer
            .notify(method::SESSION_CANCEL, &json!({ "sessionId": session_id }))
    }

    pub async fn set_mode(&self, session_id: &str, mode_id: &str) -> Result<(), RpcFailure> {
        self.peer
            .request_value(
                method::SESSION_SET_MODE,
                json!({ "sessionId": session_id, "modeId": mode_id }),
            )
            .await
            .map(|_| ())
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, RpcFailure> {
        let value = self.peer.request_value(method, params).await?;
        Ok(serde_json::from_value(value)?)
    }
}

#[derive(Debug)]
pub enum TerminalRequest {
    Create(CreateTerminalRequest),
    Output(TerminalOutputRequest),
    WaitForExit(WaitForTerminalExitRequest),
    Kill(KillTerminalRequest),
    Release(ReleaseTerminalRequest),
}

#[derive(Debug)]
pub enum AgentEvent {
    Update(Box<SessionNotification>),
    Permission {
        id: Value,
        request: Box<RequestPermissionRequest>,
    },
    Terminal {
        id: Value,
        request: TerminalRequest,
    },
    Unsupported {
        id: Option<Value>,
        method: String,
    },
    Malformed {
        id: Option<Value>,
        method: String,
        error: String,
    },
}

pub fn classify(incoming: Incoming) -> AgentEvent {
    let (id, method, params) = match incoming {
        Incoming::Request { id, method, params } => (Some(id), method, params),
        Incoming::Notification { method, params } => (None, method, params),
    };
    let result = match (method.as_str(), &id) {
        (method::SESSION_UPDATE, None) => parse(params).map(|n| AgentEvent::Update(Box::new(n))),
        (method::REQUEST_PERMISSION, Some(id)) => parse(params).map(|r| AgentEvent::Permission {
            id: id.clone(),
            request: Box::new(r),
        }),
        (method::TERMINAL_CREATE, Some(id)) => terminal(id, params, TerminalRequest::Create),
        (method::TERMINAL_OUTPUT, Some(id)) => terminal(id, params, TerminalRequest::Output),
        (method::TERMINAL_WAIT, Some(id)) => terminal(id, params, TerminalRequest::WaitForExit),
        (method::TERMINAL_KILL, Some(id)) => terminal(id, params, TerminalRequest::Kill),
        (method::TERMINAL_RELEASE, Some(id)) => terminal(id, params, TerminalRequest::Release),
        _ => {
            return AgentEvent::Unsupported { id, method };
        }
    };
    result.unwrap_or_else(|error| AgentEvent::Malformed {
        id,
        method,
        error: error.to_string(),
    })
}

fn parse<T: DeserializeOwned>(params: Value) -> Result<T, serde_json::Error> {
    serde_json::from_value(params)
}

fn terminal<T: DeserializeOwned>(
    id: &Value,
    params: Value,
    wrap: fn(T) -> TerminalRequest,
) -> Result<AgentEvent, serde_json::Error> {
    Ok(AgentEvent::Terminal {
        id: id.clone(),
        request: wrap(parse(params)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::SessionUpdate;

    #[test]
    fn classifies_session_updates() {
        let event = classify(Incoming::Notification {
            method: "session/update".into(),
            params: json!({
                "sessionId": "s1",
                "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "hi" } }
            }),
        });
        match event {
            AgentEvent::Update(n) => {
                assert!(matches!(n.update, SessionUpdate::AgentMessageChunk(_)))
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn classifies_permission_and_terminal_requests() {
        let permission = classify(Incoming::Request {
            id: json!(7),
            method: "session/request_permission".into(),
            params: json!({
                "sessionId": "s1",
                "toolCall": { "toolCallId": "t1", "title": "Run ls", "kind": "execute" },
                "options": [
                    { "optionId": "allow", "name": "Allow", "kind": "allow_once" },
                    { "optionId": "reject", "name": "Reject", "kind": "reject_once" }
                ]
            }),
        });
        match permission {
            AgentEvent::Permission { id, request } => {
                assert_eq!(id, json!(7));
                assert_eq!(request.options.len(), 2);
            }
            other => panic!("unexpected {other:?}"),
        }
        let create = classify(Incoming::Request {
            id: json!("a"),
            method: "terminal/create".into(),
            params: json!({ "sessionId": "s1", "command": "ls" }),
        });
        assert!(matches!(
            create,
            AgentEvent::Terminal {
                request: TerminalRequest::Create(_),
                ..
            }
        ));
    }

    #[test]
    fn unknown_and_malformed_messages_are_reported() {
        let unknown = classify(Incoming::Request {
            id: json!(1),
            method: "fs/read_text_file".into(),
            params: json!({}),
        });
        assert!(matches!(unknown, AgentEvent::Unsupported { .. }));
        let malformed = classify(Incoming::Request {
            id: json!(2),
            method: "terminal/create".into(),
            params: json!({ "nope": true }),
        });
        assert!(matches!(malformed, AgentEvent::Malformed { .. }));
    }
}
