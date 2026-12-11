use std::collections::HashMap;
use std::io;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_provider::process::{AgentChild, spawn_agent};
use s1_provider::stdio::{ChildPipes, take_pipes};
use serde_json::{Value, json};
use tokio::sync::{OnceCell, mpsc, oneshot, watch};

use crate::approval;
use crate::catalog;
use crate::session::Input;
use crate::wire;

mod exit;
mod process;

pub use process::app_server_env;
use process::{drain_stderr, read_lines, spawn_command, supervise, wait_child, write_lines};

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
    #[cfg(unix)]
    pid: Option<u32>,
    out: mpsc::UnboundedSender<String>,
    state: Mutex<State>,
    next_id: AtomicI64,
    quiet: AtomicBool,
    trigger: mpsc::UnboundedSender<Trigger>,
    exit: watch::Receiver<Option<ExitStatus>>,
    terminated: watch::Receiver<Option<String>>,
    stderr: Arc<Mutex<String>>,
    default_model: OnceCell<Option<String>>,
    pub(crate) login_completed: tokio::sync::broadcast::Sender<Value>,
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
        let mut child = spawn_agent(&mut spawn_command(program, &args, &env))?;
        let pipes = take_pipes(&mut child)?;
        Ok(Self::start(child, pipes))
    }

    fn start(child: AgentChild, pipes: ChildPipes) -> Arc<Self> {
        #[cfg(unix)]
        let pid = child.id();
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (trigger_tx, trigger_rx) = mpsc::unbounded_channel();
        let (exit_tx, exit_rx) = watch::channel(None);
        let (term_tx, term_rx) = watch::channel(None);
        let (drained_tx, drained_rx) = watch::channel(false);
        let tail = Arc::new(Mutex::new(String::new()));
        let server = Arc::new(AppServer {
            id: NEXT_SERVER_ID.fetch_add(1, Ordering::Relaxed),
            #[cfg(unix)]
            pid,
            out: out_tx,
            state: Mutex::new(State::default()),
            next_id: AtomicI64::new(1),
            quiet: AtomicBool::new(false),
            trigger: trigger_tx.clone(),
            exit: exit_rx.clone(),
            terminated: term_rx,
            stderr: tail.clone(),
            default_model: OnceCell::new(),
            login_completed: tokio::sync::broadcast::channel(8).0,
        });
        #[cfg(windows)]
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(wait_child(
            child,
            #[cfg(unix)]
            pid,
            #[cfg(windows)]
            stop_rx,
            exit_tx,
        ));
        tokio::spawn(drain_stderr(pipes.stderr, tail, drained_tx));
        tokio::spawn(write_lines(pipes.stdin, out_rx, trigger_tx.clone()));
        tokio::spawn(read_lines(
            Arc::downgrade(&server),
            pipes.stdout,
            trigger_tx,
        ));
        tokio::spawn(supervise(
            Arc::downgrade(&server),
            trigger_rx,
            exit_rx,
            drained_rx,
            term_tx,
            #[cfg(windows)]
            stop_tx,
        ));
        server
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    #[cfg(unix)]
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
        let mut terminated = self.terminated.clone();
        let ended = terminated.wait_for(Option::is_some).await;
        ended
            .ok()
            .and_then(|detail| detail.clone())
            .unwrap_or_else(|| INPUT_STREAM_ENDED.to_owned())
    }

    pub fn retire(&self, detail: String) {
        let _ = self.trigger.send(Trigger::Retire(detail));
    }

    pub fn set_quiet(&self) {
        self.quiet.store(true, Ordering::SeqCst);
    }

    pub async fn shutdown_quietly(&self, detail: &str) {
        self.set_quiet();
        self.shutdown(detail).await;
    }

    pub async fn shutdown(&self, detail: &str) {
        self.retire(detail.to_owned());
        let _ = tokio::time::timeout(
            FORCE_KILL_AFTER + Duration::from_secs(1),
            self.wait_terminated(),
        )
        .await;
        let mut exit = self.exit.clone();
        let _ = tokio::time::timeout(
            FORCE_KILL_AFTER + Duration::from_secs(1),
            exit.wait_for(Option::is_some),
        )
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
        let listed = async {
            let models = self.list_models().await.ok_or(())?;
            Ok::<_, ()>(catalog::pick_default_model(&models))
        };
        self.default_model
            .get_or_try_init(|| listed)
            .await
            .ok()?
            .clone()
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
            && let Some(thread_id) = wire::id_in(result, "thread")
        {
            state.routes.insert(thread_id.to_owned(), route);
        }
        drop(state);
        let _ = pending.reply.send(result);
    }

    fn on_notification(&self, method: &str, params: Value) {
        if method == "account/login/completed" {
            let _ = self.login_completed.send(params);
            return;
        }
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
                for spawn in crate::normalize::Items::spawned(method, &params) {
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
            .then(|| wire::id_in(params, "thread"))
            .flatten()
    };
    direct.or_else(nested).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_messages_match_t3() {
        assert_eq!(describe(REQUEST_DEADLINE), "2 minutes");
        assert_eq!(describe(Duration::from_secs(30)), "30 seconds");
    }
}
