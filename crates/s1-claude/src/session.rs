use std::collections::HashMap;
use std::io::PipeWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nix::sys::signal::Signal;
use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::{ActionCode, ItemStatus, SystemCode};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::InteractionMode;
use s1_provider::{
    ApprovalRequest, DriverCommand, DriverEvent, DriverHandle, SavedAttachment, SessionConfig,
    StartError, TurnOptions, expand_home,
};
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

use crate::attachments::{self, Budget};
use crate::launch::{
    ExitInfo, LaunchSpec, push_tail, schedule_close_escalation, session_args, session_environment,
    signal_group, spawn_group,
};
use crate::normalize::{
    Ctx, TailRequest, TaskState, Turn, conversation_missing, signed_out_message,
};
use crate::tail::{TailHandle, spawn_tail, task_output_root};
use crate::tools::{
    approval_action, command_text, file_name, summarize_request, write_creates_file,
};
use crate::wire::{
    CANCELLED_MESSAGE, CONVERSATION_NOT_FOUND, DecisionInput, NO_ACTIVE_TURN_MESSAGE,
    OrderedObject, PLAN_CAPTURED_MESSAGE, UserChoice, context_usage_frame, control_request_id,
    elicitation_decline, error_response, initialize_frame, interrupt_frame, parse_can_use_tool,
    permission_result, plain_deny, user_message_frame, uuid_v4,
};

pub const BOOT_TIMEOUT: Duration = Duration::from_secs(300);
pub const INTERRUPT_TIMEOUT: Duration = Duration::from_secs(10);
pub const STOP_CONFIRM_TIMEOUT: Duration = Duration::from_millis(10_000);
pub const IDLE_TIMEOUT: Duration = Duration::from_millis(2 * 60 * 1000);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(8);

const SILENT_SUBTYPES: &[&str] = &[
    "remote_tool_call",
    "remote_plumbing_call",
    "remote_tools_probe",
    "remote_tools_reannounce",
    "request_user_dialog",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Timer {
    InterruptDeadline,
    StopConfirm,
    Idle(u64),
}

enum Internal {
    Line { generation: u64, line: String },
    Exited { generation: u64, exit: ExitInfo },
    Timer { generation: u64, timer: Timer },
    TailChunk { tool_key: String, chunk: String },
}

struct Process {
    generation: u64,
    pid: i32,
    writer: Option<mpsc::UnboundedSender<String>>,
    _watch: Option<PipeWriter>,
    exited: Arc<AtomicBool>,
    stderr: Arc<Mutex<String>>,
    mode: PermissionMode,
    interaction: InteractionMode,
    options: TurnOptions,
    active_mode: String,
    resumed: bool,
    initialize_id: String,
    initialized: bool,
    init_error: Option<String>,
    answered: bool,
    conversation_missing: Option<String>,
    closing: bool,
    interrupt_id: Option<String>,
    context_id: Option<String>,
}

impl Process {
    fn stderr_tail(&self) -> String {
        self.stderr.lock().map(|t| t.clone()).unwrap_or_default()
    }

    fn close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.writer = None;
        schedule_close_escalation(self.pid, self.exited.clone());
    }
}

struct PendingQuestion {
    request_id: String,
    tool_use_id: String,
    input: Value,
    owner: Option<String>,
}

struct PendingApproval {
    request_id: String,
    tool_name: String,
    tool_use_id: String,
    input: Option<Box<RawValue>>,
    suggestions: Option<Vec<OrderedObject>>,
    owner: Option<String>,
}

fn owned(owner: Option<&str>, event: DriverEvent) -> DriverEvent {
    match owner {
        Some(key) => DriverEvent::subagent(key, event),
        None => event,
    }
}

#[derive(PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

enum ExitClass {
    ResumeFailed(String),
    NotInstalled(String),
    Failed(String),
}

pub struct Session {
    config: SessionConfig,
    program: String,
    events: mpsc::UnboundedSender<DriverEvent>,
    commands: mpsc::UnboundedReceiver<DriverCommand>,
    internal_tx: mpsc::UnboundedSender<Internal>,
    internal_rx: mpsc::UnboundedReceiver<Internal>,
    session_id: String,
    resume_at: Option<String>,
    has_turns: bool,
    desired_mode: PermissionMode,
    desired_interaction: InteractionMode,
    desired: TurnOptions,
    background: crate::background::Roster,
    process: Option<Process>,
    retired: Vec<Process>,
    next_generation: u64,
    turn: Option<Turn>,
    subagents: crate::subagent::Subagents,
    pending: Vec<PendingApproval>,
    questions: Vec<PendingQuestion>,
    tasks: TaskState,
    tails: HashMap<String, TailHandle>,
    idle_epoch: u64,
    attachment_budget: Budget,
    signed_out: String,
    task_root: PathBuf,
}

pub async fn start(config: SessionConfig) -> Result<DriverHandle, StartError> {
    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let mut session = Session::new(config, event_tx, command_rx);
    if let Err(error) = session.boot().await {
        session.kill_all();
        return Err(error);
    }
    tokio::spawn(session.run());
    Ok(DriverHandle {
        commands: command_tx,
        events: event_rx,
    })
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub fn strip_vt_control(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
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
                Some(_) => {
                    chars.next();
                }
                None => {}
            },
            '\u{9b}' => {
                for next in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&next) {
                        break;
                    }
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn boundary_after(text: &str, end: usize) -> bool {
    text[end..].chars().next().is_none_or(|c| !is_word_char(c))
}

pub fn is_dangerous_removal(reason: &str) -> bool {
    let lower = reason.to_lowercase();
    let starts = lower.strip_prefix("dangerous rm").is_some_and(|rest| {
        let base = lower.len() - rest.len();
        boundary_after(&lower, base)
            || (rest.starts_with("dir") && boundary_after(&lower, base + 3))
    });
    let needle = "dangerous removal";
    let contains = lower.match_indices(needle).any(|(i, _)| {
        lower[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c))
            && boundary_after(&lower, i + needle.len())
    });
    starts
        || contains
        || reason == "This shell -c script runs rm and could not be checked"
        || reason == "A permission rule denies a command in this shell -c script"
}

pub fn removal_denial_message(reason: &str) -> String {
    format!(
        "Claude Code's removal safety check denied this command; the user did not reject it. The command did not run. Do not bypass the check by splitting the removal, putting it in a script, or using another tool or shell. If the warning below supplies a safe rewrite, use it and let the same check evaluate it. Otherwise continue the rest of the task without the removal and tell the user what you needed to delete and why. Warning: {reason}"
    )
}

fn task_store_dir(env: &s1_provider::Env, cwd: &Path, session_id: &str) -> Option<PathBuf> {
    let config_dir = match env
        .get("CLAUDE_CONFIG_DIR")
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
    {
        Some(dir) => {
            let dir = Path::new(dir);
            if dir.is_absolute() {
                dir.to_path_buf()
            } else {
                cwd.join(dir)
            }
        }
        None => PathBuf::from(env.get("HOME")?).join(".claude"),
    };
    let list_id = env
        .get("CLAUDE_CODE_TASK_LIST_ID")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| session_id.to_owned());
    let sanitized: String = list_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    Some(config_dir.join("tasks").join(sanitized))
}

impl Session {
    fn new(
        config: SessionConfig,
        events: mpsc::UnboundedSender<DriverEvent>,
        commands: mpsc::UnboundedReceiver<DriverCommand>,
    ) -> Self {
        let (internal_tx, internal_rx) = mpsc::unbounded_channel();
        let session_id = config.resume.clone().unwrap_or_else(uuid_v4);
        let program = expand_home(&config.program, &config.env);
        let task_root = task_output_root(&config.env, &config.cwd);
        let signed_out = signed_out_message(
            config.env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
            &config.cwd,
        );
        let tasks = TaskState {
            known: false,
            list: None,
            store: task_store_dir(&config.env, &config.cwd, &session_id),
        };
        Self {
            resume_at: config.resume.as_ref().and(config.resume_at.clone()),
            has_turns: config.resume.is_some(),
            desired_mode: config.mode,
            desired_interaction: config.interaction_mode,
            desired: TurnOptions::of(&config),
            background: crate::background::Roster::default(),
            program,
            events,
            commands,
            internal_tx,
            internal_rx,
            session_id,
            process: None,
            retired: Vec::new(),
            next_generation: 0,
            turn: None,
            subagents: crate::subagent::Subagents::default(),
            pending: Vec::new(),
            questions: Vec::new(),
            tasks,
            tails: HashMap::new(),
            idle_epoch: 0,
            attachment_budget: Budget::default(),
            signed_out,
            task_root,
            config,
        }
    }

    fn emit(&self, event: DriverEvent) {
        let _ = self.events.send(event);
    }

    fn emit_all(&mut self, events: Vec<DriverEvent>) {
        let events = self
            .subagents
            .close_before_turn_end(events, &self.config.cwd);
        let mut ended = false;
        for event in events {
            if matches!(event, DriverEvent::TurnEnded { .. }) {
                ended = true;
            }
            if matches!(event, DriverEvent::TurnCursor { .. }) {
                self.resume_at = None;
            }
            self.emit(event);
        }
        if ended {
            self.after_turn();
        }
    }

    fn schedule(&self, after: Duration, generation: u64, timer: Timer) {
        let tx = self.internal_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let _ = tx.send(Internal::Timer { generation, timer });
        });
    }

    fn write(&self, frame: String) {
        if let Some(writer) = self.process.as_ref().and_then(|p| p.writer.as_ref()) {
            let _ = writer.send(frame);
        }
    }

    fn live_process(&self) -> Option<&Process> {
        self.process.as_ref().filter(|p| !p.closing)
    }

    fn cancel_subagents(&mut self) {
        let mut out = Vec::new();
        self.subagents.cancel_all(&self.config.cwd, &mut out);
        for event in out {
            self.emit(event);
        }
    }

    fn spawn_process(&mut self, resume: bool) -> std::io::Result<()> {
        self.cancel_subagents();
        if self.background.clear() {
            self.emit(DriverEvent::BackgroundTasks(Vec::new()));
        }
        let launch = crate::launch::split_append_system_prompt(
            &self.config.args,
            &self.config.cwd,
            &self.config.env,
        );
        let append_system_prompt = self
            .config
            .instructions
            .iter()
            .map(|instruction| instruction.text.clone())
            .chain(launch.append_system_prompt)
            .collect::<Vec<_>>()
            .join("\n\n");
        let spec = LaunchSpec {
            program: self.program.clone(),
            cwd: self.config.cwd.clone(),
            session_id: self.session_id.clone(),
            resume,
            resume_at: self.resume_at.clone().filter(|_| resume),
            mode: self.desired_mode,
            interaction_mode: self.desired_interaction,
            model: self.desired.model.clone(),
            effort: self.desired.effort.clone(),
            fast: self
                .desired
                .service_tier
                .as_deref()
                .map(|tier| tier == crate::FAST_TIER),
            auto_disabled: crate::launch::auto_mode_disabled(&self.config.env, &self.config.cwd),
            mcp_server: self.config.mcp.as_ref().map(|mcp| mcp.name.clone()),
            extra: launch.rest,
        };
        let args = session_args(&spec);
        let active_mode = spec.permission_mode_flag().to_owned();
        let env = session_environment(&self.config.env, resume, self.config.auto_compact);
        let spawned = spawn_group(&self.config.cwd, &self.program, &args, &env)?;
        self.next_generation += 1;
        let generation = self.next_generation;
        let pid = spawned.pid;
        let exited = Arc::new(AtomicBool::new(false));
        let stderr_tail = Arc::new(Mutex::new(String::new()));

        let (writer_tx, mut writer_rx) = mpsc::unbounded_channel::<String>();
        let mut stdin = spawned.stdin;
        tokio::spawn(async move {
            while let Some(frame) = writer_rx.recv().await {
                if stdin.write_all(frame.as_bytes()).await.is_err() {
                    break;
                }
                let _ = stdin.flush().await;
            }
            let _ = stdin.shutdown().await;
        });

        let (status_tx, status_rx) = oneshot::channel::<ExitInfo>();
        let mut child = spawned.child;
        let waiter_exited = exited.clone();
        tokio::spawn(async move {
            let status = child.wait().await.ok();
            waiter_exited.store(true, Ordering::SeqCst);
            signal_group(pid, Signal::SIGKILL);
            let _ = status_tx.send(ExitInfo::from_status(status));
        });

        let mut stderr = spawned.stderr;
        let tail = stderr_tail.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 8192];
            loop {
                match stderr.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                        if let Ok(mut t) = tail.lock() {
                            push_tail(&mut t, &text);
                        }
                    }
                }
            }
        });

        let stdout = spawned.stdout;
        let tx = self.internal_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf);
                        let line = line.trim_end_matches(['\n', '\r']);
                        if line.trim().is_empty() {
                            continue;
                        }
                        let _ = tx.send(Internal::Line {
                            generation,
                            line: line.to_owned(),
                        });
                    }
                }
            }
            let exit = status_rx.await.unwrap_or(ExitInfo {
                code: None,
                signal: None,
            });
            let _ = tx.send(Internal::Exited { generation, exit });
        });

        let initialize_id = control_request_id();
        let _ = writer_tx.send(initialize_frame(
            &initialize_id,
            self.config.title.as_deref(),
            Some(append_system_prompt.as_str()).filter(|text| !text.is_empty()),
        ));
        self.process = Some(Process {
            generation,
            pid,
            writer: Some(writer_tx),
            _watch: Some(spawned.watch),
            exited,
            stderr: stderr_tail,
            mode: self.desired_mode,
            interaction: self.desired_interaction,
            options: self.desired.clone(),
            active_mode,
            resumed: resume,
            initialize_id,
            initialized: false,
            init_error: None,
            answered: false,
            conversation_missing: None,
            closing: false,
            interrupt_id: None,
            context_id: None,
        });
        Ok(())
    }

    fn kill_all(&mut self) {
        for process in self.process.iter().chain(self.retired.iter()) {
            signal_group(process.pid, Signal::SIGKILL);
        }
    }

    fn classify_exit(&self, process: &Process, exit: ExitInfo) -> ExitClass {
        let stderr = process.stderr_tail();
        let missing = process.conversation_missing.clone().or_else(|| {
            (!process.answered && stderr.contains(CONVERSATION_NOT_FOUND)).then(|| {
                stderr
                    .lines()
                    .find(|l| l.contains(CONVERSATION_NOT_FOUND))
                    .unwrap_or(CONVERSATION_NOT_FOUND)
                    .trim()
                    .to_owned()
            })
        });
        if process.resumed
            && let Some(detail) = missing
        {
            return ExitClass::ResumeFailed(detail);
        }
        let detail = exit.describe(&stderr);
        if exit.code == Some(127) && !process.answered {
            return ExitClass::NotInstalled(detail);
        }
        ExitClass::Failed(detail)
    }

    async fn boot(&mut self) -> Result<(), StartError> {
        loop {
            let resume = self.has_turns;
            self.spawn_process(resume).map_err(|e| {
                StartError::Failed(format!("Failed to spawn Claude Code process: {e}"))
            })?;
            let deadline = tokio::time::Instant::now() + BOOT_TIMEOUT;
            loop {
                let message = tokio::time::timeout_at(deadline, self.internal_rx.recv()).await;
                let message = match message {
                    Ok(Some(message)) => message,
                    Ok(None) => return Err(StartError::Failed("driver channel closed".into())),
                    Err(_) => {
                        return Err(StartError::Failed(
                            "Timed out waiting for Claude Code to initialize.".into(),
                        ));
                    }
                };
                let current = self.process.as_ref().map(|p| p.generation);
                match message {
                    Internal::Line { generation, line } if Some(generation) == current => {
                        self.handle_line(&line);
                        let process = self.process.as_ref().expect("current process");
                        if let Some(error) = process.init_error.clone() {
                            return Err(StartError::Failed(error));
                        }
                        if process.initialized {
                            self.emit(DriverEvent::Ready {
                                native_id: self.session_id.clone(),
                            });
                            self.arm_idle();
                            return Ok(());
                        }
                    }
                    Internal::Exited { generation, exit } if Some(generation) == current => {
                        let process = self.process.take().expect("current process");
                        match self.classify_exit(&process, exit) {
                            ExitClass::ResumeFailed(detail) => {
                                self.emit(DriverEvent::ResumeFailed { detail });
                                self.reset_session();
                                break;
                            }
                            ExitClass::NotInstalled(detail) => {
                                return Err(StartError::NotInstalled(detail));
                            }
                            ExitClass::Failed(detail) => return Err(StartError::Failed(detail)),
                        }
                    }
                    other => {
                        self.on_internal(other);
                    }
                }
            }
        }
    }

    fn reset_session(&mut self) {
        self.session_id = uuid_v4();
        self.has_turns = false;
        self.attachment_budget = Budget::default();
        self.tasks = TaskState {
            known: false,
            list: None,
            store: task_store_dir(&self.config.env, &self.config.cwd, &self.session_id),
        };
    }

    async fn run(mut self) {
        loop {
            let flow = tokio::select! {
                biased;
                command = self.commands.recv() => match command {
                    Some(DriverCommand::Shutdown) | None => {
                        self.shutdown().await;
                        Flow::Stop
                    }
                    Some(command) => self.on_command(command),
                },
                Some(message) = self.internal_rx.recv() => self.on_internal(message),
            };
            if flow == Flow::Stop {
                break;
            }
        }
    }

    async fn shutdown(&mut self) {
        self.cancel_subagents();
        for (_, tail) in self.tails.drain() {
            tail.stop();
        }
        if let Some(process) = self.process.as_mut() {
            process.close();
        }
        let mut waiting: Vec<u64> = self
            .process
            .iter()
            .chain(self.retired.iter())
            .map(|p| p.generation)
            .collect();
        let deadline = tokio::time::Instant::now() + SHUTDOWN_GRACE;
        while !waiting.is_empty() {
            match tokio::time::timeout_at(deadline, self.internal_rx.recv()).await {
                Ok(Some(Internal::Exited { generation, .. })) => {
                    waiting.retain(|g| *g != generation);
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => break,
            }
        }
        self.kill_all();
        self.process = None;
        self.retired.clear();
    }

    fn on_command(&mut self, command: DriverCommand) -> Flow {
        match command {
            DriverCommand::Prompt {
                text, attachments, ..
            } => self.on_prompt(&text, &attachments),
            DriverCommand::Interrupt => {
                self.on_interrupt();
                Flow::Continue
            }
            DriverCommand::SetMode(mode) => {
                self.desired_mode = mode;
                Flow::Continue
            }
            DriverCommand::SetInteractionMode(mode) => {
                self.desired_interaction = mode;
                Flow::Continue
            }
            DriverCommand::Configure(options) => {
                self.desired = options;
                Flow::Continue
            }
            DriverCommand::Answer {
                request_key,
                decision,
            } => {
                self.on_answer(&request_key, decision);
                Flow::Continue
            }
            DriverCommand::AnswerQuestion {
                request_key,
                answers,
            } => {
                self.on_answer_question(&request_key, &answers);
                Flow::Continue
            }
            DriverCommand::Shutdown => Flow::Stop,
        }
    }

    fn on_prompt(&mut self, text: &str, attachments: &[SavedAttachment]) -> Flow {
        self.idle_epoch += 1;
        if self
            .turn
            .as_ref()
            .is_some_and(|turn| turn.interrupted || self.process.as_ref().is_none_or(|p| p.closing))
        {
            self.emit(DriverEvent::SteerRejected {
                attachments: attachments.to_vec(),
                text: text.to_owned(),
            });
            return Flow::Continue;
        }
        let content = attachments::content(text, attachments, &mut self.attachment_budget);
        if let Some(turn) = self.turn.as_mut() {
            if self.process.as_ref().is_some_and(|p| !p.closing) && !turn.interrupted {
                match content {
                    Ok(content) => {
                        let uuid = uuid_v4();
                        turn.steered = true;
                        turn.pending_steers.insert(uuid.clone());
                        self.write(user_message_frame(&content, &uuid, true));
                    }
                    Err(error) => {
                        tracing::warn!("steer rejected: {error}");
                        self.emit(DriverEvent::SteerRejected {
                            text: text.to_owned(),
                            attachments: attachments.to_vec(),
                        });
                    }
                }
            }
            return Flow::Continue;
        }
        let content = match content {
            Ok(content) => content,
            Err(error) => {
                self.turn = Some(Turn::default());
                self.finish_turn(
                    StopReason::Failed,
                    Some((SystemCode::AgentError, error.to_string())),
                    Usage::default(),
                );
                return Flow::Continue;
            }
        };
        self.turn = Some(Turn::new(content.clone()));
        let needs_new = match &self.process {
            None => true,
            Some(process) => {
                process.closing
                    || process.mode != self.desired_mode
                    || process.interaction != self.desired_interaction
                    || (process.active_mode == "plan"
                        && self.desired_interaction == InteractionMode::Default)
                    || process.options != self.desired
            }
        };
        if needs_new {
            if let Some(mut old) = self.process.take() {
                old.close();
                self.retired.push(old);
            }
            if let Err(error) = self.spawn_process(self.has_turns) {
                return self.fail_hard(format!("Failed to spawn Claude Code process: {error}"));
            }
        }
        self.write(user_message_frame(&content, &uuid_v4(), false));
        Flow::Continue
    }

    fn fail_hard(&mut self, detail: String) -> Flow {
        self.withdraw_pending();
        self.cancel_subagents();
        if let Some(mut turn) = self.turn.take() {
            let mut out = Vec::new();
            turn.finish(
                StopReason::Failed,
                Some((SystemCode::AgentExited, detail.clone())),
                Usage::default(),
                &self.config.cwd,
                &mut out,
            );
            for event in out {
                self.emit(event);
            }
        }
        self.emit(DriverEvent::Exited { detail });
        Flow::Stop
    }

    fn on_interrupt(&mut self) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        if turn.interrupted {
            return;
        }
        turn.interrupted = true;
        let Some(process) = self.process.as_mut().filter(|p| !p.closing) else {
            self.finish_turn(StopReason::Cancelled, None, Usage::default());
            return;
        };
        let id = control_request_id();
        process.interrupt_id = Some(id.clone());
        let generation = process.generation;
        self.write(interrupt_frame(&id));
        self.schedule(INTERRUPT_TIMEOUT, generation, Timer::InterruptDeadline);
    }

    fn close_after_interrupt(&mut self) {
        let Some(process) = self.process.as_mut() else {
            return;
        };
        process.interrupt_id = None;
        let generation = process.generation;
        process.close();
        self.schedule(STOP_CONFIRM_TIMEOUT, generation, Timer::StopConfirm);
    }

    fn finish_turn(
        &mut self,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        usage: Usage,
    ) {
        let Some(mut turn) = self.turn.take() else {
            return;
        };
        let mut out = Vec::new();
        turn.finish(stop, failure, usage, &self.config.cwd, &mut out);
        self.emit_all(out);
    }

    fn after_turn(&mut self) {
        self.turn = None;
        for (_, tail) in self.tails.drain() {
            tail.stop();
        }
        self.withdraw_pending();
        self.request_context();
        self.arm_idle();
    }

    fn request_context(&mut self) {
        let Some(process) = self
            .process
            .as_mut()
            .filter(|p| p.initialized && !p.closing && p.context_id.is_none())
        else {
            return;
        };
        let id = control_request_id();
        process.context_id = Some(id.clone());
        self.write(context_usage_frame(&id));
    }

    fn withdraw_pending(&mut self) {
        for pending in std::mem::take(&mut self.pending) {
            self.emit(owned(
                pending.owner.as_deref(),
                DriverEvent::ApprovalWithdrawn {
                    request_key: pending.request_id,
                },
            ));
        }
        for question in std::mem::take(&mut self.questions) {
            self.emit(owned(
                question.owner.as_deref(),
                DriverEvent::QuestionWithdrawn {
                    request_key: question.request_id,
                },
            ));
        }
    }

    fn on_answer_question(
        &mut self,
        request_key: &str,
        answers: &std::collections::BTreeMap<String, Vec<String>>,
    ) {
        let Some(index) = self
            .questions
            .iter()
            .position(|question| question.request_id == request_key)
        else {
            return;
        };
        let question = self.questions.remove(index);
        let updated = crate::wire::question_input(&question.input, answers);
        self.write(crate::wire::question_answer(
            &question.request_id,
            &question.tool_use_id,
            &updated,
        ));
    }

    fn arm_idle(&mut self) {
        if self.turn.is_some()
            || !self.pending.is_empty()
            || !self.questions.is_empty()
            || self.live_process().is_none()
        {
            return;
        }
        self.idle_epoch += 1;
        let generation = self
            .process
            .as_ref()
            .map(|p| p.generation)
            .unwrap_or_default();
        self.schedule(IDLE_TIMEOUT, generation, Timer::Idle(self.idle_epoch));
    }

    fn on_answer(&mut self, request_key: &str, decision: Decision) {
        let Some(index) = self
            .pending
            .iter()
            .position(|p| p.request_id == request_key)
        else {
            return;
        };
        let pending = self.pending.remove(index);
        let choice = match decision {
            Decision::AllowOnce => UserChoice::Accept,
            Decision::AllowSession => UserChoice::AcceptForSession,
            Decision::Deny => UserChoice::Decline,
        };
        self.write(permission_result(
            &pending.request_id,
            choice,
            &DecisionInput {
                tool_name: &pending.tool_name,
                tool_input: pending.input.as_deref(),
                tool_use_id: &pending.tool_use_id,
                suggestions: pending.suggestions.as_deref(),
            },
        ));
        if matches!(choice, UserChoice::Accept | UserChoice::AcceptForSession) {
            let mut out = Vec::new();
            if let Some(owner) = pending.owner.as_deref() {
                self.subagents.set_tool_status(
                    owner,
                    &pending.tool_use_id,
                    ItemStatus::Running,
                    &self.config.cwd,
                    &mut out,
                );
            } else if let Some(turn) = self.turn.as_mut() {
                turn.set_tool_status(
                    &pending.tool_use_id,
                    ItemStatus::Running,
                    &self.config.cwd,
                    &mut out,
                );
            }
            self.emit_all(out);
        }
    }

    fn on_internal(&mut self, message: Internal) -> Flow {
        let current = self.process.as_ref().map(|p| p.generation);
        match message {
            Internal::Line { generation, line } => {
                if Some(generation) == current {
                    self.handle_line(&line);
                }
                Flow::Continue
            }
            Internal::Exited { generation, exit } => {
                if Some(generation) == current {
                    return self.on_process_exit(exit);
                }
                self.retired.retain(|p| p.generation != generation);
                Flow::Continue
            }
            Internal::Timer { generation, timer } => {
                if Some(generation) != current {
                    return Flow::Continue;
                }
                match timer {
                    Timer::InterruptDeadline => {
                        if self
                            .process
                            .as_ref()
                            .is_some_and(|p| p.interrupt_id.is_some())
                        {
                            self.close_after_interrupt();
                        }
                    }
                    Timer::StopConfirm => {
                        if let Some(process) = self.process.as_ref() {
                            signal_group(process.pid, Signal::SIGKILL);
                        }
                    }
                    Timer::Idle(epoch) => {
                        if epoch == self.idle_epoch
                            && self.turn.is_none()
                            && self.pending.is_empty()
                            && let Some(process) = self.process.as_mut()
                        {
                            process.close();
                        }
                    }
                }
                Flow::Continue
            }
            Internal::TailChunk { tool_key, chunk } => {
                let mut out = Vec::new();
                if let Some(turn) = self.turn.as_mut() {
                    turn.on_tail_chunk(&tool_key, &chunk, &self.config.cwd, &mut out);
                }
                self.emit_all(out);
                Flow::Continue
            }
        }
    }

    fn on_process_exit(&mut self, exit: ExitInfo) -> Flow {
        let Some(process) = self.process.take() else {
            return Flow::Continue;
        };
        for (_, tail) in self.tails.drain() {
            tail.stop();
        }
        self.cancel_subagents();
        if process.closing {
            self.withdraw_pending();
            if self.turn.is_some() {
                self.finish_turn(StopReason::Cancelled, None, Usage::default());
            }
            return Flow::Continue;
        }
        match self.classify_exit(&process, exit) {
            ExitClass::ResumeFailed(detail) => {
                self.withdraw_pending();
                self.emit(DriverEvent::ResumeFailed { detail });
                self.reset_session();
                if let Err(error) = self.spawn_process(false) {
                    return self.fail_hard(format!("Failed to spawn Claude Code process: {error}"));
                }
                self.emit(DriverEvent::Ready {
                    native_id: self.session_id.clone(),
                });
                match self.turn.as_ref().map(|t| t.prompt.clone()) {
                    Some(prompt) => {
                        self.turn = Some(Turn::new(prompt.clone()));
                        self.write(user_message_frame(&prompt, &uuid_v4(), false));
                    }
                    None => self.arm_idle(),
                }
                Flow::Continue
            }
            ExitClass::NotInstalled(detail) | ExitClass::Failed(detail) => self.fail_hard(detail),
        }
    }

    fn handle_line(&mut self, line: &str) {
        let Ok(frame) = serde_json::from_str::<Value>(line) else {
            tracing::debug!(line, "non-JSON stdout from Claude Code");
            return;
        };
        match str_field(&frame, "type") {
            Some("control_response") => self.on_control_response(&frame),
            Some("control_request") => self.on_control_request(&frame, line),
            Some("control_cancel_request") => {
                if let Some(id) = str_field(&frame, "request_id") {
                    self.on_cancel(id);
                }
            }
            Some("keep_alive" | "transcript_mirror") => {}
            _ => {
                if let Some(process) = self.process.as_mut() {
                    process.answered = true;
                }
                self.on_message(&frame);
            }
        }
    }

    fn on_control_response(&mut self, frame: &Value) {
        let Some(response) = frame.get("response") else {
            return;
        };
        let id = str_field(response, "request_id").unwrap_or_default();
        let success = str_field(response, "subtype") == Some("success");
        let Some(process) = self.process.as_mut() else {
            return;
        };
        if id == process.initialize_id {
            if success {
                process.initialized = true;
                if let Some(mcp) = self.config.mcp.as_ref() {
                    let frame = crate::wire::mcp_set_servers_frame(&control_request_id(), mcp);
                    self.write(frame);
                }
            } else {
                process.init_error = Some(
                    str_field(response, "error")
                        .unwrap_or("Claude Code control request failed (initialize)")
                        .to_owned(),
                );
            }
        } else if process.interrupt_id.as_deref() == Some(id) {
            self.close_after_interrupt();
        } else if process.context_id.as_deref() == Some(id) {
            process.context_id = None;
            if let Some(report) = response
                .get("response")
                .filter(|_| success)
                .and_then(crate::context::report)
            {
                self.emit(DriverEvent::Context(report));
            }
        }
    }

    fn on_control_request(&mut self, frame: &Value, line: &str) {
        let Some(id) = str_field(frame, "request_id").map(str::to_owned) else {
            return;
        };
        let Some(request) = frame.get("request") else {
            return;
        };
        let subtype = str_field(request, "subtype").unwrap_or_default();
        match subtype {
            "can_use_tool" => self.on_can_use_tool(&id, request, line),
            "hook_callback" => self.write(error_response(
                &id,
                &format!(
                    "No hook callback found for ID: {}",
                    str_field(request, "callback_id").unwrap_or_default()
                ),
            )),
            "mcp_message" => self.write(error_response(
                &id,
                &format!(
                    "SDK MCP server not found: {}",
                    str_field(request, "server_name").unwrap_or_default()
                ),
            )),
            "elicitation" => self.write(elicitation_decline(&id)),
            "oauth_token_refresh" => self.write(error_response(
                &id,
                "getOAuthToken callback is not provided.",
            )),
            "host_auth_token_refresh" => self.write(error_response(
                &id,
                "getHostAuthToken callback is not provided.",
            )),
            "remote_control_work_secret" => self.write(error_response(
                &id,
                "refreshWorkSecret callback is not provided.",
            )),
            s if SILENT_SUBTYPES.contains(&s) => {}
            other => self.write(error_response(
                &id,
                &format!("Unsupported control request subtype: {other}"),
            )),
        }
    }

    fn on_can_use_tool(&mut self, request_id: &str, request: &Value, line: &str) {
        let tool_name = str_field(request, "tool_name")
            .unwrap_or_default()
            .to_owned();
        let tool_use_id = str_field(request, "tool_use_id")
            .unwrap_or_default()
            .to_owned();
        let input = request.get("input").cloned().unwrap_or(Value::Null);
        let raw = parse_can_use_tool(line);
        if self.turn.is_none() {
            self.write(plain_deny(request_id, NO_ACTIVE_TURN_MESSAGE, &tool_use_id));
            return;
        }
        let cwd = self.config.cwd.clone();
        let mut out = Vec::new();
        let ask = !matches!(tool_name.as_str(), "AskUserQuestion" | "ExitPlanMode");
        let reason = strip_vt_control(str_field(request, "decision_reason").unwrap_or_default())
            .trim()
            .to_owned();
        let active_mode = self
            .process
            .as_ref()
            .map(|p| p.active_mode.clone())
            .unwrap_or_default();
        let auto_deny = tool_name == "Bash"
            && active_mode == "bypassPermissions"
            && request.get("matched_ask_rule").is_none_or(Value::is_null)
            && is_dangerous_removal(&reason);
        let status = if ask && !auto_deny {
            ItemStatus::Pending
        } else {
            ItemStatus::Running
        };
        let owner = self.subagents.owner_of(&tool_use_id);
        if let Some(key) = owner.as_deref() {
            self.subagents.ensure_tool(
                key,
                (&tool_use_id, &tool_name, input.clone()),
                status,
                &cwd,
                &mut out,
            );
        } else if let Some(turn) = self.turn.as_mut() {
            turn.ensure_tool(
                &tool_use_id,
                &tool_name,
                input.clone(),
                status,
                &cwd,
                &mut out,
            );
        }
        self.emit_all(out);
        match tool_name.as_str() {
            "AskUserQuestion" => {
                let questions = crate::wire::questions_of(&input);
                if questions.is_empty() {
                    self.write(plain_deny(request_id, CANCELLED_MESSAGE, &tool_use_id));
                    return;
                }
                self.questions.push(PendingQuestion {
                    request_id: request_id.to_owned(),
                    tool_use_id: tool_use_id.clone(),
                    input: input.clone(),
                    owner: owner.clone(),
                });
                self.emit(owned(
                    owner.as_deref(),
                    DriverEvent::Question {
                        request_key: request_id.to_owned(),
                        tool_key: Some(tool_use_id.clone()),
                        questions,
                    },
                ));
                return;
            }
            "ExitPlanMode" => {
                self.write(plain_deny(request_id, PLAN_CAPTURED_MESSAGE, &tool_use_id));
                return;
            }
            _ => {}
        }
        if auto_deny {
            self.write(plain_deny(
                request_id,
                &removal_denial_message(&reason),
                &tool_use_id,
            ));
            return;
        }
        let creates = write_creates_file(&tool_name, &input, &cwd);
        let action = approval_action(&tool_name, &input, creates);
        let command = command_text(&input)
            .filter(|c| !c.trim().is_empty())
            .map(str::to_owned);
        let non_empty = |key: &str| {
            str_field(request, key)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
        };
        let title = non_empty("title")
            .or_else(|| non_empty("description"))
            .or_else(|| (!reason.is_empty()).then(|| reason.clone()))
            .or_else(|| {
                command
                    .is_none()
                    .then(|| summarize_request(&tool_name, &input))
            });
        let path = non_empty("blocked_path").or_else(|| file_name(&input).map(str::to_owned));
        let cwd_text = matches!(action, ActionCode::Execute | ActionCode::Delete)
            .then(|| cwd.display().to_string());
        let offers_session = request
            .get("suppress_always_allow_rule")
            .and_then(Value::as_bool)
            != Some(true);
        let (raw_input, suggestions) = match raw {
            Some(envelope) => (
                envelope.request.input,
                envelope.request.permission_suggestions,
            ),
            None => (
                serde_json::to_string(&input)
                    .ok()
                    .and_then(|s| RawValue::from_string(s).ok()),
                None,
            ),
        };
        self.pending.push(PendingApproval {
            request_id: request_id.to_owned(),
            tool_name,
            tool_use_id: tool_use_id.clone(),
            input: raw_input,
            suggestions,
            owner: owner.clone(),
        });
        self.emit(owned(
            owner.as_deref(),
            DriverEvent::Approval(ApprovalRequest {
                request_key: request_id.to_owned(),
                tool_key: Some(tool_use_id),
                action,
                title,
                command,
                path,
                cwd: cwd_text,
                offers_session,
                session_covers_kind: false,
                always_ask: false,
            }),
        ));
    }

    fn on_cancel(&mut self, request_id: &str) {
        let Some(index) = self.pending.iter().position(|p| p.request_id == request_id) else {
            return;
        };
        let pending = self.pending.remove(index);
        self.write(permission_result(
            &pending.request_id,
            UserChoice::Cancel,
            &DecisionInput {
                tool_name: &pending.tool_name,
                tool_input: pending.input.as_deref(),
                tool_use_id: &pending.tool_use_id,
                suggestions: pending.suggestions.as_deref(),
            },
        ));
        self.emit(owned(
            pending.owner.as_deref(),
            DriverEvent::ApprovalWithdrawn {
                request_key: pending.request_id,
            },
        ));
    }

    fn on_message(&mut self, frame: &Value) {
        if let Some(missing) = conversation_missing(frame) {
            if let Some(process) = self.process.as_mut() {
                process.conversation_missing = Some(missing);
            }
            return;
        }
        let kind = str_field(frame, "type").unwrap_or_default();
        let subtype = str_field(frame, "subtype").unwrap_or_default();
        if kind == "assistant" {
            self.background.on_assistant(frame);
        }
        if kind == "rate_limit_event"
            && let Some(limits) =
                crate::normalize::usage_limits(frame, s1_protocol::model::now_ms())
        {
            self.emit(DriverEvent::Limits(limits));
        }
        if kind == "system" && self.background.on_system(frame) {
            self.emit(DriverEvent::BackgroundTasks(
                self.background.tasks().to_vec(),
            ));
        }
        if kind == "system" {
            if let Some(mode) = str_field(frame, "permissionMode")
                && let Some(process) = self.process.as_mut()
            {
                process.active_mode = mode.to_owned();
            }
            if subtype == "init" {
                if self.turn.is_some() {
                    self.has_turns = true;
                }
                if let Some(id) = str_field(frame, "session_id")
                    && !id.is_empty()
                    && id != self.session_id
                {
                    self.session_id = id.to_owned();
                    self.tasks.store =
                        task_store_dir(&self.config.env, &self.config.cwd, &self.session_id);
                    self.emit(DriverEvent::Ready {
                        native_id: self.session_id.clone(),
                    });
                }
            }
        }
        let cwd = self.config.cwd.clone();
        let mut out = Vec::new();
        let mut stopped = Vec::new();
        let mut tail: Option<TailRequest> = None;
        let Some(turn) = self.turn.as_mut() else {
            self.subagents.observe(frame, None, &cwd, &mut out);
            self.emit_all(out);
            return;
        };
        turn.accept_steers(frame);
        let mut ctx = Ctx {
            cwd: &cwd,
            tasks: &mut self.tasks,
            signed_out: &self.signed_out,
        };
        match kind {
            "system" if subtype == "task_started" => tail = turn.tail_target(frame),
            "system" if subtype == "compact_boundary" => turn.on_compact_boundary(frame, &mut out),
            "rate_limit_event" => turn.on_rate_limit(frame),
            "stream_event" => turn.on_stream_event(frame, &mut out),
            "assistant" => turn.on_assistant(frame, &mut ctx, &mut out),
            "user" => stopped = turn.on_user(frame, &mut ctx, &mut out),
            "result" => {
                self.has_turns = true;
                turn.on_result(frame, &cwd, &mut out);
            }
            _ => {}
        }
        self.subagents.observe(frame, Some(&*turn), &cwd, &mut out);
        for key in stopped {
            if let Some(handle) = self.tails.remove(&key) {
                handle.stop();
            }
        }
        if let Some(request) = tail {
            self.start_tail(request);
        }
        self.emit_all(out);
    }

    fn start_tail(&mut self, request: TailRequest) {
        if self.tails.contains_key(&request.tool_key) {
            return;
        }
        let tx = self.internal_tx.clone();
        let key = request.tool_key.clone();
        let handle = spawn_tail(
            self.task_root.clone(),
            request.session_id,
            request.task_id,
            move |chunk| {
                let _ = tx.send(Internal::TailChunk {
                    tool_key: key.clone(),
                    chunk,
                });
            },
        );
        self.tails.insert(request.tool_key, handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_removal_patterns_match_t3() {
        assert!(is_dangerous_removal("Dangerous rm -rf of /"));
        assert!(is_dangerous_removal("dangerous rmdir target"));
        assert!(!is_dangerous_removal("Dangerous rmx"));
        assert!(is_dangerous_removal("This is a dangerous removal."));
        assert!(!is_dangerous_removal("undangerous removals"));
        assert!(is_dangerous_removal(
            "This shell -c script runs rm and could not be checked"
        ));
        assert!(!is_dangerous_removal("Reads a file"));
    }

    #[test]
    fn strips_terminal_escapes() {
        assert_eq!(
            strip_vt_control("\u{1b}[31mDangerous rm\u{1b}[0m -rf \u{1b}]8;;x\u{7}y"),
            "Dangerous rm -rf y"
        );
    }

    #[test]
    fn task_store_follows_config_dir_and_list_id() {
        let env: s1_provider::Env = [("HOME".to_owned(), "/Users/u".to_owned())]
            .into_iter()
            .collect();
        assert_eq!(
            task_store_dir(&env, Path::new("/w"), "abc-1"),
            Some(PathBuf::from("/Users/u/.claude/tasks/abc-1"))
        );
        let env: s1_provider::Env = [
            ("CLAUDE_CONFIG_DIR".to_owned(), "cfg".to_owned()),
            ("CLAUDE_CODE_TASK_LIST_ID".to_owned(), "a/b".to_owned()),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            task_store_dir(&env, Path::new("/w"), "x"),
            Some(PathBuf::from("/w/cfg/tasks/a-b"))
        );
    }
}
