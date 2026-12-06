use std::collections::HashMap;
use std::io;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use s1_provider::expand_home;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, watch};

use crate::approval;
use crate::session::Input;
use crate::wire;

pub const MAX_INCOMING_MESSAGE_BYTES: usize = 128 * 1024 * 1024;
pub const STDERR_TAIL_MAX_BYTES: usize = 8 * 1024;
pub const STDERR_EXCERPT_MAX_CHARS: usize = 512;
pub const EXIT_STATUS_GRACE: Duration = Duration::from_millis(250);
pub const FORCE_KILL_AFTER: Duration = Duration::from_secs(2);
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(120);
pub const INPUT_STREAM_ENDED: &str = "Codex App Server input stream ended.";

pub type Route = mpsc::UnboundedSender<Input>;

static NEXT_SERVER_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RpcError {
    #[error("{message}")]
    Remote { code: i64, message: String },
    #[error("{0}")]
    Closed(String),
    #[error("{0}")]
    Unresponsive(String),
}

impl RpcError {
    pub fn message(&self) -> &str {
        match self {
            Self::Remote { message, .. } | Self::Closed(message) | Self::Unresponsive(message) => {
                message
            }
        }
    }

    pub fn outcome_unknown(&self) -> bool {
        matches!(self, Self::Closed(_) | Self::Unresponsive(_))
    }
}

struct PendingRequest {
    reply: oneshot::Sender<Result<Value, RpcError>>,
    route: Option<Route>,
}

#[derive(Default)]
struct State {
    pending: HashMap<i64, PendingRequest>,
    routes: HashMap<String, Route>,
    children: HashMap<String, String>,
    closings: HashMap<String, watch::Sender<bool>>,
    terminated: Option<String>,
}

impl State {
    fn route(&self, thread: &str) -> Option<Route> {
        self.routes
            .get(thread)
            .or_else(|| self.routes.get(self.children.get(thread)?))
            .cloned()
    }
}

enum Trigger {
    Ended,
    Failed(String),
    Retire(String),
}

pub struct AppServer {
    id: u64,
    pid: Option<u32>,
    out: mpsc::UnboundedSender<String>,
    state: Mutex<State>,
    next_id: AtomicI64,
    quiet: AtomicBool,
    trigger: mpsc::UnboundedSender<Trigger>,
    exit: watch::Receiver<Option<ExitStatus>>,
    terminated: watch::Receiver<Option<String>>,
    stderr: Arc<Mutex<String>>,
    default_model: tokio::sync::Mutex<Option<Option<String>>>,
}

pub fn spawn_command(program: &str, args: &[&str], env: &s1_provider::Env) -> Command {
    let mut command = Command::new(expand_home(program, env));
    command
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    command
}

pub fn app_server_env(env: &s1_provider::Env) -> s1_provider::Env {
    let mut env = env.clone();
    env.entry(wire::ORIGINATOR_ENV.to_owned())
        .or_insert_with(|| wire::CLIENT_NAME.to_owned());
    env
}

impl AppServer {
    pub fn spawn(
        program: &str,
        extra: &[String],
        env: &s1_provider::Env,
    ) -> io::Result<Arc<AppServer>> {
        let env = app_server_env(env);
        let mut args: Vec<&str> = wire::APP_SERVER_ARGS.to_vec();
        args.extend(extra.iter().map(String::as_str));
        let mut child = spawn_command(program, &args, &env).spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("missing stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("missing stderr"))?;
        Ok(Self::start(child, stdin, stdout, stderr))
    }

    fn start(
        child: Child,
        stdin: ChildStdin,
        stdout: ChildStdout,
        stderr: ChildStderr,
    ) -> Arc<Self> {
        let pid = child.id();
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (trigger_tx, trigger_rx) = mpsc::unbounded_channel();
        let (exit_tx, exit_rx) = watch::channel(None);
        let (term_tx, term_rx) = watch::channel(None);
        let (drained_tx, drained_rx) = watch::channel(false);
        let tail = Arc::new(Mutex::new(String::new()));
        let server = Arc::new(AppServer {
            id: NEXT_SERVER_ID.fetch_add(1, Ordering::Relaxed),
            pid,
            out: out_tx,
            state: Mutex::new(State::default()),
            next_id: AtomicI64::new(1),
            quiet: AtomicBool::new(false),
            trigger: trigger_tx.clone(),
            exit: exit_rx.clone(),
            terminated: term_rx,
            stderr: tail.clone(),
            default_model: tokio::sync::Mutex::new(None),
        });
        tokio::spawn(wait_child(child, pid, exit_tx));
        tokio::spawn(drain_stderr(stderr, tail, drained_tx));
        tokio::spawn(write_lines(stdin, out_rx, trigger_tx.clone()));
        tokio::spawn(read_lines(Arc::downgrade(&server), stdout, trigger_tx));
        tokio::spawn(supervise(
            Arc::downgrade(&server),
            trigger_rx,
            exit_rx,
            drained_rx,
            term_tx,
        ));
        server
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn is_alive(&self) -> bool {
        self.terminated.borrow().is_none()
    }

    pub fn is_quiet(&self) -> bool {
        self.quiet.load(Ordering::SeqCst)
    }

    pub async fn wait_terminated(&self) -> String {
        let mut rx = self.terminated.clone();
        loop {
            if let Some(detail) = rx.borrow_and_update().clone() {
                return detail;
            }
            if rx.changed().await.is_err() {
                return INPUT_STREAM_ENDED.to_owned();
            }
        }
    }

    pub fn retire(&self, detail: String) {
        let _ = self.trigger.send(Trigger::Retire(detail));
    }

    pub fn set_quiet(&self) {
        self.quiet.store(true, Ordering::SeqCst);
    }

    pub async fn shutdown(&self, detail: &str, quiet: bool) {
        if quiet {
            self.set_quiet();
        }
        self.retire(detail.to_owned());
        let _ = tokio::time::timeout(
            FORCE_KILL_AFTER + Duration::from_secs(1),
            self.wait_terminated(),
        )
        .await;
        let mut exit = self.exit.clone();
        let _ = tokio::time::timeout(FORCE_KILL_AFTER + Duration::from_secs(1), async {
            while exit.borrow_and_update().is_none() {
                if exit.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
    }

    pub fn unroute(&self, thread_id: &str) {
        let mut state = self.lock();
        state.routes.remove(thread_id);
        state.children.retain(|_, parent| parent != thread_id);
    }

    pub fn adopt(&self, child: &str, parent: &str) {
        if child != parent {
            self.lock()
                .children
                .insert(child.to_owned(), parent.to_owned());
        }
    }

    pub fn mark_closing(&self, thread_id: &str) {
        let (tx, _) = watch::channel(false);
        self.lock().closings.insert(thread_id.to_owned(), tx);
    }

    pub fn closing_waiter(&self, thread_id: &str) -> Option<watch::Receiver<bool>> {
        self.lock()
            .closings
            .get(thread_id)
            .map(watch::Sender::subscribe)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send_line(&self, message: &Value) {
        let mut line = message.to_string();
        line.push('\n');
        let _ = self.out.send(line);
    }

    pub fn notify(&self, method: &str, params: Option<Value>) {
        let mut message = json!({ "method": method });
        if let Some(params) = params {
            message["params"] = params;
        }
        if self.is_alive() {
            self.send_line(&message);
        }
    }

    pub fn respond(&self, id: &Value, result: Value) {
        if self.is_alive() {
            self.send_line(&json!({ "id": id, "result": result }));
        }
    }

    pub fn respond_error(&self, id: &Value, code: i64, message: &str) {
        if self.is_alive() {
            self.send_line(&json!({ "id": id, "error": { "code": code, "message": message } }));
        }
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.request_routed(method, params, None).await
    }

    pub async fn request_routed(
        &self,
        method: &str,
        params: Value,
        route: Option<Route>,
    ) -> Result<Value, RpcError> {
        let (tx, rx) = oneshot::channel();
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        {
            let mut state = self.lock();
            if let Some(detail) = &state.terminated {
                return Err(RpcError::Closed(detail.clone()));
            }
            state
                .pending
                .insert(id, PendingRequest { reply: tx, route });
        }
        self.send_line(&json!({ "id": id, "method": method, "params": params }));
        match rx.await {
            Ok(result) => result,
            Err(_) => Err(RpcError::Closed(INPUT_STREAM_ENDED.to_owned())),
        }
    }

    pub async fn request_deadline(
        &self,
        method: &str,
        params: Value,
        route: Option<Route>,
    ) -> Result<Value, RpcError> {
        self.request_within(method, params, route, REQUEST_DEADLINE)
            .await
    }

    pub async fn request_within(
        &self,
        method: &str,
        params: Value,
        route: Option<Route>,
        deadline: Duration,
    ) -> Result<Value, RpcError> {
        match tokio::time::timeout(deadline, self.request_routed(method, params, route)).await {
            Ok(result) => result,
            Err(_) => {
                let detail = format!(
                    "Codex app-server did not answer {method} within {}.",
                    describe(deadline)
                );
                self.retire(detail.clone());
                Err(RpcError::Unresponsive(detail))
            }
        }
    }

    pub async fn initialize(&self, params: Value) -> Result<Option<String>, RpcError> {
        let user_agent = match self.request("initialize", params).await {
            Ok(result) => result
                .get("userAgent")
                .and_then(Value::as_str)
                .map(str::to_owned),
            Err(RpcError::Remote {
                code: -32600,
                message,
            }) if message == "Already initialized" => None,
            Err(error) => return Err(error),
        };
        self.notify("initialized", None);
        Ok(user_agent)
    }

    pub async fn list_models(&self) -> Option<Vec<Value>> {
        let mut models = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..100 {
            let params = wire::model_list_params(cursor.as_deref());
            let page =
                tokio::time::timeout(Duration::from_secs(20), self.request("model/list", params))
                    .await
                    .ok()?
                    .ok()?;
            if let Some(data) = page.get("data").and_then(Value::as_array) {
                models.extend(data.iter().cloned());
            }
            cursor = page
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
                .map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Some(models)
    }

    pub async fn default_model(&self) -> Option<String> {
        let mut cache = self.default_model.lock().await;
        if let Some(cached) = cache.as_ref() {
            return cached.clone();
        }
        let models = self.list_models().await?;
        let picked = wire::pick_default_model(&models);
        *cache = Some(picked.clone());
        picked
    }

    fn dispatch(&self, message: Value) -> Result<(), String> {
        let Value::Object(map) = &message else {
            return Err("Codex App Server sent a message that is not an object.".into());
        };
        let method = map.get("method").and_then(Value::as_str);
        let id = map
            .get("id")
            .filter(|id| id.is_string() || id.is_i64() || id.is_u64());
        match (method, id) {
            (Some(method), Some(id)) => {
                self.on_request(id.clone(), method, map.get("params").cloned());
                Ok(())
            }
            (Some(method), None) if !map.contains_key("id") => {
                self.on_notification(method, map.get("params").cloned().unwrap_or(Value::Null));
                Ok(())
            }
            (None, Some(id)) if map.contains_key("result") || map.contains_key("error") => {
                self.on_response(id, map);
                Ok(())
            }
            _ => Err("Codex App Server sent a message that could not be routed.".into()),
        }
    }

    fn on_response(&self, id: &Value, map: &serde_json::Map<String, Value>) {
        let Some(id) = id.as_i64() else {
            return;
        };
        let mut state = self.lock();
        let Some(pending) = state.pending.remove(&id) else {
            return;
        };
        let result = match map.get("error") {
            Some(error) => Err(RpcError::Remote {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            }),
            None => Ok(map.get("result").cloned().unwrap_or(Value::Null)),
        };
        if let (Ok(result), Some(route)) = (&result, pending.route)
            && let Some(thread_id) = result
                .get("thread")
                .and_then(|t| t.get("id"))
                .and_then(Value::as_str)
        {
            state.routes.insert(thread_id.to_owned(), route);
        }
        drop(state);
        let _ = pending.reply.send(result);
    }

    fn on_notification(&self, method: &str, params: Value) {
        let thread_id = notification_thread(method, &params);
        let route = {
            let mut state = self.lock();
            if method == "thread/closed"
                && let Some(thread_id) = &thread_id
                && let Some(closing) = state.closings.remove(thread_id)
            {
                let _ = closing.send(true);
            }
            if let Some(parent) = &thread_id {
                for spawn in crate::items::Items::spawned(method, &params) {
                    if spawn.thread != *parent {
                        state.children.insert(spawn.thread, parent.clone());
                    }
                }
            }
            if thread_id.is_none() && method == wire::RATE_LIMITS_UPDATED {
                state.routes.values().cloned().collect()
            } else {
                thread_id
                    .and_then(|t| state.route(&t))
                    .into_iter()
                    .collect::<Vec<_>>()
            }
        };
        for route in route {
            let _ = route.send(Input::Notification {
                method: method.to_owned(),
                params: params.clone(),
            });
        }
    }

    fn on_request(&self, id: Value, method: &str, params: Option<Value>) {
        if !approval::is_handled(method) {
            self.respond_error(&id, -32601, &format!("Method not found: {method}"));
            return;
        }
        let params = params.unwrap_or(Value::Null);
        let thread_id = params
            .get("threadId")
            .or_else(|| params.get("conversationId"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let route = thread_id.and_then(|t| self.lock().route(&t));
        let input = Input::Request {
            id,
            method: method.to_owned(),
            params,
        };
        let undelivered = match route {
            Some(route) => route.send(input).err().map(|e| e.0),
            None => Some(input),
        };
        if let Some(Input::Request { id, method, params }) = undelivered {
            match approval::without_turn(&method, &params) {
                approval::Plan::Reply(result) => self.respond(&id, result),
                approval::Plan::Error { code, message } => self.respond_error(&id, code, &message),
                approval::Plan::Ask(..) | approval::Plan::Question { .. } => {
                    self.respond_error(&id, -32603, "Internal error")
                }
            }
        }
    }

    fn terminate(&self, detail: String) {
        let pending = {
            let mut state = self.lock();
            if state.terminated.is_some() {
                return;
            }
            state.terminated = Some(detail.clone());
            state.routes.clear();
            state.children.clear();
            for (_, closing) in state.closings.drain() {
                let _ = closing.send(true);
            }
            std::mem::take(&mut state.pending)
        };
        for (_, request) in pending {
            let _ = request.reply.send(Err(RpcError::Closed(detail.clone())));
        }
    }

    pub fn stderr_tail(&self) -> String {
        self.stderr.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

fn describe(duration: Duration) -> String {
    let secs = duration.as_secs();
    if secs >= 60 && secs.is_multiple_of(60) {
        let minutes = secs / 60;
        format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
    } else {
        format!("{secs} second{}", if secs == 1 { "" } else { "s" })
    }
}

fn notification_thread(method: &str, params: &Value) -> Option<String> {
    let direct = params.get("threadId").and_then(Value::as_str);
    let nested = || {
        (method == "thread/started")
            .then(|| params.get("thread")?.get("id")?.as_str())
            .flatten()
    };
    direct.or_else(nested).map(str::to_owned)
}

async fn wait_child(mut child: Child, pid: Option<u32>, exit: watch::Sender<Option<ExitStatus>>) {
    let status = child.wait().await;
    if let Ok(status) = status {
        if status.code().is_some_and(|code| code != 0)
            && let Some(pid) = pid
        {
            let _ = killpg(Pid::from_raw(pid as i32), Signal::SIGTERM);
        }
        let _ = exit.send(Some(status));
    }
}

async fn drain_stderr(
    mut stderr: ChildStderr,
    tail: Arc<Mutex<String>>,
    drained: watch::Sender<bool>,
) {
    let mut buf = vec![0u8; 4096];
    let mut carry: Vec<u8> = Vec::new();
    loop {
        match stderr.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                carry.extend_from_slice(&buf[..n]);
                let valid = match std::str::from_utf8(&carry) {
                    Ok(_) => carry.len(),
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    Err(_) => carry.len(),
                };
                let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
                carry.drain(..valid);
                if let Ok(mut tail) = tail.lock() {
                    append_tail(&mut tail, &text);
                }
            }
        }
    }
    let _ = drained.send(true);
}

pub fn append_tail(tail: &mut String, chunk: &str) {
    tail.push_str(chunk);
    if tail.len() > STDERR_TAIL_MAX_BYTES {
        let mut cut = tail.len() - STDERR_TAIL_MAX_BYTES;
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail.drain(..cut);
    }
}

async fn write_lines(
    mut stdin: ChildStdin,
    mut lines: mpsc::UnboundedReceiver<String>,
    trigger: mpsc::UnboundedSender<Trigger>,
) {
    while let Some(line) = lines.recv().await {
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            let _ = trigger.send(Trigger::Ended);
            return;
        }
    }
}

pub async fn read_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    line: &mut Vec<u8>,
    max: usize,
) -> io::Result<bool> {
    line.clear();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(!line.is_empty());
        }
        if let Some(pos) = available.iter().position(|b| *b == b'\n') {
            if line.len() + pos > max {
                return Err(io::Error::other(format!(
                    "Incoming message exceeded {max} bytes."
                )));
            }
            line.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            return Ok(true);
        }
        let len = available.len();
        if line.len() + len > max {
            return Err(io::Error::other(format!(
                "Incoming message exceeded {max} bytes."
            )));
        }
        line.extend_from_slice(available);
        reader.consume(len);
    }
}

pub fn decode_line(raw: &[u8]) -> Option<Result<Value, String>> {
    let text = String::from_utf8_lossy(raw);
    let text = text.strip_suffix('\r').unwrap_or(&text);
    if text.trim().is_empty() {
        return None;
    }
    Some(
        serde_json::from_str(text)
            .map_err(|e| format!("Codex App Server sent a line that is not JSON: {e}")),
    )
}

async fn read_lines(
    server: std::sync::Weak<AppServer>,
    stdout: ChildStdout,
    trigger: mpsc::UnboundedSender<Trigger>,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        match read_line(&mut reader, &mut line, MAX_INCOMING_MESSAGE_BYTES).await {
            Ok(true) => {}
            Ok(false) => {
                let _ = trigger.send(Trigger::Ended);
                return;
            }
            Err(error) => {
                let _ = trigger.send(Trigger::Failed(error.to_string()));
                return;
            }
        }
        let Some(decoded) = decode_line(&line) else {
            continue;
        };
        let Some(server) = server.upgrade() else {
            return;
        };
        let routed = decoded.and_then(|message| server.dispatch(message));
        if let Err(detail) = routed {
            let _ = trigger.send(Trigger::Failed(detail));
            return;
        }
    }
}

async fn supervise(
    server: std::sync::Weak<AppServer>,
    mut trigger: mpsc::UnboundedReceiver<Trigger>,
    mut exit: watch::Receiver<Option<ExitStatus>>,
    mut drained: watch::Receiver<bool>,
    terminated: watch::Sender<Option<String>>,
) {
    let first = trigger.recv().await.unwrap_or(Trigger::Ended);
    let pid = server.upgrade().and_then(|s| s.pid());
    let detail = match first {
        Trigger::Retire(detail) | Trigger::Failed(detail) => detail,
        Trigger::Ended => {
            let status = wait_exit(&mut exit, EXIT_STATUS_GRACE).await;
            let _ = tokio::time::timeout(EXIT_STATUS_GRACE, async {
                while !*drained.borrow_and_update() {
                    if drained.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await;
            let tail = server
                .upgrade()
                .map(|s| s.stderr_tail())
                .unwrap_or_default();
            match status {
                Some(status) => exit_message(status.code(), &tail),
                None => INPUT_STREAM_ENDED.to_owned(),
            }
        }
    };
    if let Some(server) = server.upgrade() {
        server.terminate(detail.clone());
    }
    let _ = terminated.send(Some(detail));
    if let Some(pid) = pid {
        kill_group(pid, &mut exit).await;
    }
}

async fn wait_exit(
    exit: &mut watch::Receiver<Option<ExitStatus>>,
    within: Duration,
) -> Option<ExitStatus> {
    tokio::time::timeout(within, async {
        loop {
            if let Some(status) = *exit.borrow_and_update() {
                return Some(status);
            }
            if exit.changed().await.is_err() {
                return None;
            }
        }
    })
    .await
    .ok()
    .flatten()
}

pub async fn kill_group(pid: u32, exit: &mut watch::Receiver<Option<ExitStatus>>) {
    let group = Pid::from_raw(pid as i32);
    let _ = killpg(group, Signal::SIGTERM);
    if wait_exit(exit, FORCE_KILL_AFTER).await.is_none() {
        let _ = killpg(group, Signal::SIGKILL);
    }
}

pub fn exit_message(code: Option<i32>, stderr_tail: &str) -> String {
    let base = match code {
        Some(code) => format!("Codex App Server process exited with code {code}"),
        None => "Codex App Server process exited".to_owned(),
    };
    match stderr_excerpt(stderr_tail) {
        Some(excerpt) => format!("{base}: {excerpt}"),
        None => base,
    }
}

fn strip_vt(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {
                    chars.next();
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn is_error_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    let head_len = lower.chars().take_while(|c| c.is_ascii_lowercase()).count();
    let (head, rest) = lower.split_at(head_len);
    let named = head.ends_with("error") || head == "fatal";
    if !named {
        return false;
    }
    let rest = rest
        .strip_prefix(' ')
        .filter(|r| r.starts_with('['))
        .unwrap_or(rest);
    let rest = match rest.strip_prefix('[') {
        Some(inner) => match inner.find(']') {
            Some(end) if end > 0 => &inner[end + 1..],
            _ => return false,
        },
        None => rest,
    };
    rest.strip_prefix(':').is_some_and(|after| {
        after
            .trim_start()
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace())
    })
}

fn is_exit_summary(line: &str) -> bool {
    let lower = line.to_lowercase();
    let trimmed = lower.strip_suffix('.').unwrap_or(&lower);
    let digits = trimmed
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .count();
    if digits == 0 {
        return false;
    }
    let head = trimmed[..trimmed.len() - digits].trim_end();
    if head.len() == trimmed.len() - digits {
        return false;
    }
    ["exit status", "exit code", "exited with code"]
        .iter()
        .any(|phrase| {
            head.ends_with(phrase)
                && head[..head.len() - phrase.len()]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric() && c != '_')
        })
}

pub fn stderr_excerpt(tail: &str) -> Option<String> {
    let lines: Vec<String> = strip_vt(tail)
        .split('\n')
        .map(|line| {
            line.strip_suffix('\r')
                .unwrap_or(line)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect();
    let last = lines.last()?;
    let error_index = lines.iter().rposition(|l| is_error_line(l));
    let index = match error_index {
        Some(index) if !is_exit_summary(last) => index,
        _ => lines.len() - 1,
    };
    let line = &lines[index];
    let excerpt = if is_exit_summary(line) {
        lines[index.saturating_sub(2)..=index].join(" | ")
    } else {
        line.clone()
    };
    let count = excerpt.chars().count();
    if count <= STDERR_EXCERPT_MAX_CHARS {
        return Some(excerpt);
    }
    if &excerpt != line {
        let keep: String = excerpt
            .chars()
            .skip(count - (STDERR_EXCERPT_MAX_CHARS - 1))
            .collect();
        Some(format!("…{keep}"))
    } else {
        let keep: String = excerpt.chars().take(STDERR_EXCERPT_MAX_CHARS - 1).collect();
        Some(format!("{keep}…"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lines_are_split_and_bounded() {
        let data: &[u8] = b"{\"a\":1}\r\n\n{\"b\":2}";
        let mut reader = BufReader::new(data);
        let mut line = Vec::new();
        assert!(read_line(&mut reader, &mut line, 1024).await.unwrap());
        assert_eq!(decode_line(&line), Some(Ok(json!({ "a": 1 }))));
        assert!(read_line(&mut reader, &mut line, 1024).await.unwrap());
        assert_eq!(decode_line(&line), None);
        assert!(read_line(&mut reader, &mut line, 1024).await.unwrap());
        assert_eq!(decode_line(&line), Some(Ok(json!({ "b": 2 }))));
        assert!(!read_line(&mut reader, &mut line, 1024).await.unwrap());
        let big: &[u8] = b"0123456789\n";
        let mut reader = BufReader::new(big);
        assert!(read_line(&mut reader, &mut line, 4).await.is_err());
    }

    #[test]
    fn stderr_tail_keeps_last_bytes_on_char_boundary() {
        let mut tail = String::new();
        append_tail(&mut tail, &"x".repeat(STDERR_TAIL_MAX_BYTES));
        append_tail(&mut tail, "中文");
        assert!(tail.len() <= STDERR_TAIL_MAX_BYTES);
        assert!(tail.ends_with("中文"));
    }

    #[test]
    fn excerpt_prefers_last_error_line() {
        let tail = "\u{1b}[31mstarting\u{1b}[0m\nError: config invalid\n    at foo (x.js:1)\n";
        assert_eq!(
            stderr_excerpt(tail).as_deref(),
            Some("Error: config invalid")
        );
        let summary = "a\nb\nreal failure\nprocess exited with code 3\n";
        assert_eq!(
            stderr_excerpt(summary).as_deref(),
            Some("b | real failure | process exited with code 3")
        );
        assert_eq!(stderr_excerpt("  \n"), None);
        assert_eq!(
            exit_message(Some(3), "error: boom\n"),
            "Codex App Server process exited with code 3: error: boom"
        );
        assert_eq!(exit_message(None, ""), "Codex App Server process exited");
        assert!(is_error_line("Error [ERR_MODULE_NOT_FOUND]: nope"));
        assert!(is_error_line("TypeError: x"));
        assert!(!is_error_line("errors are fine"));
    }

    #[test]
    fn deadline_messages_match_t3() {
        assert_eq!(describe(REQUEST_DEADLINE), "2 minutes");
        assert_eq!(describe(Duration::from_secs(30)), "30 seconds");
    }

    #[test]
    fn app_server_env_sets_originator() {
        let mut env = s1_provider::Env::new();
        env.insert("HOME".into(), "/Users/me".into());
        let merged = app_server_env(&env);
        assert_eq!(merged[wire::ORIGINATOR_ENV], "s1code");
        env.insert(wire::ORIGINATOR_ENV.into(), "mine".into());
        assert_eq!(app_server_env(&env)[wire::ORIGINATOR_ENV], "mine");
        assert!(!app_server_env(&env).contains_key("CODEX_HOME"));
    }
}
