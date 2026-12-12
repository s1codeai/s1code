use std::collections::HashMap;
use std::io;
use std::process::Stdio;
use std::time::Duration;

use s1_provider::output::Utf8Carry;
use s1_provider::process::{
    AgentChild, agent_command, configure_background_group, spawn_agent, stop_group,
};
use s1_provider::{HeadTail, SessionConfig};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::{mpsc, oneshot};

use crate::agy::mirror::ToolCalls;

const MAX_LIVE: usize = 16;
const MAX_TERMINALS: usize = 64;
const DEFAULT_BYTES: usize = 4 * 1024 * 1024;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const TOTAL_BYTES: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Create {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    cwd: Option<std::path::PathBuf>,
    #[serde(default)]
    env: Vec<Variable>,
    output_byte_limit: Option<usize>,
}

#[derive(Deserialize)]
struct Variable {
    name: String,
    value: String,
}

pub(crate) struct Update {
    id: String,
    change: Change,
}

enum Change {
    Chunk(String),
    Exit(Value),
}

struct Terminal {
    command: String,
    output: HeadTail,
    display: HeadTail,
    stop: Option<oneshot::Sender<()>>,
    exit: Option<Value>,
    waiting: Vec<Value>,
    released: bool,
}

impl Terminal {
    fn snapshot(&self, display: bool) -> Value {
        let output = if display {
            self.display.to_output()
        } else {
            self.output.to_output()
        };
        let mut value =
            json!({"output":output.head+&output.tail,"truncated":output.omitted_bytes>0});
        if display && output.omitted_bytes > 0 {
            value["omittedBytes"] = json!(output.omitted_bytes);
        }
        if let Some(exit) = &self.exit {
            value["exitStatus"] = exit.clone();
        }
        value
    }
}

pub(crate) struct Terminals {
    next: u64,
    terminals: HashMap<String, Terminal>,
    sender: mpsc::Sender<Update>,
    pub(crate) updates: mpsc::Receiver<Update>,
}

pub(crate) fn error(id: &Value, message: &str) -> Value {
    json!({"id":id,"error":{"code":-32603,"message":message}})
}

fn embedded(content: &Value) -> Option<&str> {
    content
        .as_array()?
        .iter()
        .find(|part| part["type"] == "terminal")?["terminalId"]
        .as_str()
}

impl Terminals {
    pub(crate) fn new() -> Self {
        let (sender, updates) = mpsc::channel(64);
        Self {
            next: 0,
            terminals: HashMap::new(),
            sender,
            updates,
        }
    }

    pub(crate) fn link(&self, update: &Value) -> Option<Value> {
        let id = embedded(&update["content"])?;
        let terminal = self.terminals.get(id)?;
        let mut update = update.clone();
        update["kind"] = json!("execute");
        update["rawInput"] = json!({"command":terminal.command});
        update["rawOutput"] = terminal.snapshot(true);
        Some(update)
    }

    pub(crate) fn apply(&mut self, update: Update, tools: &ToolCalls) -> (Vec<Value>, Vec<Value>) {
        let mut replies = Vec::new();
        let Some(terminal) = self.terminals.get_mut(&update.id) else {
            return (replies, Vec::new());
        };
        match update.change {
            Change::Chunk(text) => {
                terminal.output.push_str(&text);
                terminal.display.push_str(&text);
            }
            Change::Exit(status) => {
                replies.extend(
                    terminal
                        .waiting
                        .drain(..)
                        .map(|id| json!({"id":id,"result":status})),
                );
                terminal.exit = Some(status);
                terminal.stop = None;
            }
        }
        let updates = tools
            .iter()
            .filter_map(|(id, fields)| {
                if !super::session::pending_call(fields)
                    || embedded(fields.get("content")?)? != update.id
                {
                    return None;
                }
                Some(json!({
                    "sessionUpdate":"tool_call_update",
                    "toolCallId":id,
                    "kind":"execute",
                    "rawInput":{"command":terminal.command},
                    "rawOutput":terminal.snapshot(true)
                }))
            })
            .collect();
        if terminal.released && terminal.exit.is_some() {
            self.terminals.remove(&update.id);
        }
        self.trim();
        (replies, updates)
    }

    fn trim(&mut self) {
        let bytes: usize = self
            .terminals
            .values()
            .map(|terminal| terminal.output.tail_len())
            .sum();
        if bytes > TOTAL_BYTES
            && let Some(terminal) = self
                .terminals
                .values_mut()
                .max_by_key(|terminal| terminal.output.tail_len())
        {
            terminal.output.trim_tail(
                terminal
                    .output
                    .tail_len()
                    .saturating_sub(bytes - TOTAL_BYTES),
            );
        }
    }

    pub(crate) fn request(&mut self, frame: &Value, config: &SessionConfig) -> Option<Value> {
        let id = &frame["id"];
        let params = &frame["params"];
        let method = frame["method"].as_str()?;
        if method == "terminal/create" {
            return Some(match self.create(params, config) {
                Ok(terminal_id) => json!({"id":id,"result":{"terminalId":terminal_id}}),
                Err(err) => error(id, &err.to_string()),
            });
        }
        let key = params["terminalId"].as_str().unwrap_or_default();
        let Some(terminal) = self
            .terminals
            .get_mut(key)
            .filter(|terminal| !terminal.released)
        else {
            return Some(error(id, "Unknown terminal"));
        };
        let result = match method {
            "terminal/output" => terminal.snapshot(false),
            "terminal/wait_for_exit" => {
                let Some(status) = &terminal.exit else {
                    terminal.waiting.push(id.clone());
                    return None;
                };
                status.clone()
            }
            "terminal/kill" | "terminal/release" => {
                terminal.stop.take();
                if method == "terminal/release" {
                    terminal.released = true;
                    if terminal.exit.is_some() {
                        self.terminals.remove(key);
                    }
                }
                json!({})
            }
            unknown => return Some(error(id, &format!("Unknown terminal operation {unknown}"))),
        };
        Some(json!({"id":id,"result":result}))
    }

    fn create(&mut self, params: &Value, config: &SessionConfig) -> io::Result<String> {
        if self.terminals.len() >= MAX_TERMINALS
            || self
                .terminals
                .values()
                .filter(|term| term.exit.is_none())
                .count()
                >= MAX_LIVE
        {
            return Err(io::Error::other("Terminal limit reached"));
        }
        let request: Create = serde_json::from_value(params.clone())?;
        let mut command = agent_command(&request.command, &config.env);
        command
            .args(&request.args)
            .current_dir(request.cwd.as_ref().unwrap_or(&config.cwd))
            .env_clear()
            .envs(&config.env)
            .envs(
                request
                    .env
                    .into_iter()
                    .map(|entry| (entry.name, entry.value)),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        configure_background_group(&mut command);
        let child = spawn_agent(&mut command)?;
        let (stop, cancel) = oneshot::channel();
        self.next += 1;
        let id = format!("s1-term-{}", self.next);
        let limit = request
            .output_byte_limit
            .unwrap_or(DEFAULT_BYTES)
            .min(MAX_BYTES);
        self.terminals.insert(
            id.clone(),
            Terminal {
                command: std::iter::once(request.command)
                    .chain(request.args)
                    .collect::<Vec<_>>()
                    .join(" "),
                output: HeadTail::new(0, limit),
                display: HeadTail::new(
                    0,
                    limit
                        .min(s1_provider::output::DEFAULT_HEAD + s1_provider::output::DEFAULT_TAIL),
                ),
                stop: Some(stop),
                exit: None,
                waiting: Vec::new(),
                released: false,
            },
        );
        tokio::spawn(run(child, cancel, id.clone(), self.sender.clone()));
        Ok(id)
    }
}

async fn pump(mut pipe: impl AsyncRead + Unpin, id: &str, sender: &mpsc::Sender<Update>) {
    let mut buf = [0; 8192];
    let mut carry = Utf8Carry::default();
    loop {
        let count = pipe.read(&mut buf).await.unwrap_or(0);
        let text = if count == 0 {
            carry.flush()
        } else {
            carry.push(&buf[..count])
        };
        if !text.is_empty()
            && sender
                .send(Update {
                    id: id.into(),
                    change: Change::Chunk(text),
                })
                .await
                .is_err()
        {
            return;
        }
        if count == 0 {
            return;
        }
    }
}

async fn run(
    mut child: AgentChild,
    mut cancel: oneshot::Receiver<()>,
    id: String,
    sender: mpsc::Sender<Update>,
) {
    let pipes = (child.stdout.take(), child.stderr.take());
    let mut drains = std::pin::pin!(async {
        if let (Some(stdout), Some(stderr)) = pipes {
            tokio::join!(pump(stdout, &id, &sender), pump(stderr, &id, &sender));
        }
    });
    let mut drained = false;
    let status = loop {
        tokio::select! {
            _ = &mut cancel => {
                stop_group(&mut child, Duration::from_secs(1)).await;
                break child.wait().await;
            }
            exit = child.wait() => break exit,
            _ = &mut drains, if !drained => drained = true,
        }
    };
    if !drained {
        let _ = tokio::time::timeout(Duration::from_secs(1), drains).await;
    }
    let code = status.ok().and_then(|status| status.code());
    let _ = sender
        .send(Update {
            id: id.clone(),
            change: Change::Exit(json!({"exitCode":code})),
        })
        .await;
}
