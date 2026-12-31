use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::{ItemStatus, SystemCode};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use s1_provider::json::str_of;
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, EventSink, Prompt, SessionConfig, StartError,
    SubagentUpdate, TurnOptions, expand_home,
};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};
use tokio::sync::{mpsc, oneshot};

use crate::attachments::{self, Budget, Content};
use crate::launch::{LaunchSpec, SessionEnv, session_args, session_environment};
use crate::normalize::{Ctx, Steer, TailRequest, ToolTrack, Turn};
#[cfg(windows)]
use crate::process::CLOSE_TERM_DELAY;
use crate::process::{ExitInfo, push_tail, spawn_group};
#[cfg(unix)]
use crate::process::{kill_group, schedule_close_escalation};
use crate::result::{conversation_missing, signed_out_message};
use crate::tail::{TailHandle, spawn_tail, task_output_root};
use crate::tasks::{TaskState, fresh_tasks, task_store_dir};
use crate::wire::{
    CONVERSATION_NOT_FOUND, Priority, context_usage_frame, control_request_id, elicitation_decline,
    error_response, flag_settings_frame, initialize_frame, interrupt_frame, set_model_frame,
    stop_task_frame, user_message_frame, uuid_v4,
};
use s1_provider::process::{AgentChild, GroupWatch};

mod permission;

use permission::{PendingApproval, PendingQuestion};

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
    #[cfg(unix)]
    pid: i32,
    writer: Option<mpsc::UnboundedSender<String>>,
    #[cfg(unix)]
    _watch: GroupWatch,
    #[cfg(windows)]
    watch: GroupWatch,
    #[cfg(unix)]
    exited: Arc<AtomicBool>,
    stderr: Arc<Mutex<String>>,
    mode: PermissionMode,
    interaction: InteractionMode,
    options: Option<TurnOptions>,
    switch_ids: Vec<String>,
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
    context_stale: bool,
}

impl Process {
    fn kill(&self) {
        #[cfg(unix)]
        kill_group(self.pid);
        #[cfg(windows)]
        self.watch.kill();
    }

    fn stderr_tail(&self) -> String {
        self.stderr.lock().map(|t| t.clone()).unwrap_or_default()
    }

    fn close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.writer = None;
        #[cfg(unix)]
        schedule_close_escalation(self.pid, self.exited.clone());
        #[cfg(windows)]
        self.watch.kill_after(CLOSE_TERM_DELAY);
    }
}

fn take<T>(items: &mut Vec<T>, wanted: impl Fn(&T) -> bool) -> Option<T> {
    let index = items.iter().position(wanted)?;
    Some(items.remove(index))
}

fn owned(owner: Option<&str>, event: DriverEvent) -> DriverEvent {
    match owner {
        Some(key) => DriverEvent::subagent(key, event),
        None => event,
    }
}

fn changes_context(kind: &str, subtype: &str, frame: &Value) -> bool {
    let changed = match kind {
        "stream_event" => frame["event"]["type"] == "message_delta",
        "system" => subtype == "compact_boundary",
        _ => false,
    };
    changed && crate::normalize::is_top_level(frame)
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
    events: EventSink,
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
    detached: HashMap<String, ToolTrack>,
    idle_epoch: u64,
    attachment_budget: Budget,
    signed_out: String,
    task_root: PathBuf,
}

pub async fn start(config: SessionConfig) -> Result<DriverHandle, StartError> {
    let (handle, events, commands) = DriverHandle::channel();
    let mut session = Session::new(config, events, commands);
    if let Err(error) = session.boot().await {
        session.kill_all();
        return Err(error);
    }
    tokio::spawn(session.run());
    Ok(handle)
}

fn spawn_failure(error: &std::io::Error) -> String {
    format!("Failed to spawn Claude Code process: {error}")
}

impl Session {
    fn new(
        config: SessionConfig,
        events: EventSink,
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
        let tasks = fresh_tasks(&config, &session_id);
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
            subagents: crate::subagent::Subagents::new(&config.cwd, &config.env),
            pending: Vec::new(),
            questions: Vec::new(),
            tasks,
            tails: HashMap::new(),
            detached: HashMap::new(),
            idle_epoch: 0,
            attachment_budget: Budget::default(),
            signed_out,
            task_root,
            config,
        }
    }

    fn emit_all(&mut self, events: Vec<DriverEvent>) {
        let events = self.subagents.close_before_turn_end(events);
        let mut ended = false;
        for event in events {
            if let DriverEvent::Subagent {
                key,
                update: SubagentUpdate::Event(inner),
            } = &event
                && matches!(**inner, DriverEvent::TurnEnded { .. })
            {
                self.withdraw_pending(Some(key));
                self.arm_idle();
            }
            if matches!(event, DriverEvent::TurnEnded { .. }) {
                ended = true;
            }
            if matches!(event, DriverEvent::TurnCursor { .. }) {
                self.resume_at = None;
            }
            self.events.emit(event);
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

    fn stop_tails(&mut self) {
        self.detached.clear();
        for (_, tail) in self.tails.drain() {
            tail.stop();
        }
    }

    fn live_process(&self) -> Option<&Process> {
        self.process.as_ref().filter(|p| !p.closing)
    }

    fn cancel_subagents(&mut self) {
        let mut out = Vec::new();
        self.subagents.cancel_all(&mut out);
        self.emit_all(out);
    }

    fn spawn_process(&mut self, resume: bool) -> std::io::Result<()> {
        self.cancel_subagents();
        self.stop_tails();
        if self.background.clear() {
            self.events.emit(DriverEvent::BackgroundTasks(Vec::new()));
        }
        let (spec, append_system_prompt) = self.launch_spec(resume);
        let args = session_args(&spec);
        let active_mode = spec.permission_mode_flag().to_owned();
        let env = session_environment(
            &self.config.env,
            SessionEnv {
                resume,
                auto_compact: self.config.auto_compact,
            },
        );
        let spawned = spawn_group(&self.config.cwd, &self.program, &args, &env)?;
        self.next_generation += 1;
        let generation = self.next_generation;
        #[cfg(unix)]
        let pid = spawned.pid;
        #[cfg(unix)]
        let exited = Arc::new(AtomicBool::new(false));
        let stderr_tail = Arc::new(Mutex::new(String::new()));

        let writer_tx = Self::spawn_stdin_writer(spawned.pipes.stdin);
        let status_rx = Self::spawn_exit_waiter(
            spawned.child,
            #[cfg(unix)]
            pid,
            #[cfg(unix)]
            exited.clone(),
        );
        Self::spawn_stderr_tail(spawned.pipes.stderr, stderr_tail.clone());
        Self::spawn_stdout_reader(
            spawned.pipes.stdout,
            self.internal_tx.clone(),
            generation,
            status_rx,
        );

        let initialize_id = control_request_id();
        let _ = writer_tx.send(initialize_frame(
            &initialize_id,
            self.config.title.as_deref(),
            Some(append_system_prompt.as_str()).filter(|text| !text.is_empty()),
        ));
        self.process = Some(Process {
            generation,
            #[cfg(unix)]
            pid,
            writer: Some(writer_tx),
            #[cfg(unix)]
            _watch: spawned.watch,
            #[cfg(windows)]
            watch: spawned.watch,
            #[cfg(unix)]
            exited,
            stderr: stderr_tail,
            mode: self.desired_mode,
            interaction: self.desired_interaction,
            options: Some(self.desired.clone()),
            switch_ids: Vec::new(),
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
            context_stale: false,
        });
        Ok(())
    }

    fn launch_spec(&self, resume: bool) -> (LaunchSpec, String) {
        let launch = crate::launch::split_append_system_prompt(
            &self.config.args,
            &self.config.cwd,
            &self.config.env,
        );
        let runtime = s1_provider::RuntimeInfo {
            harness: "Claude Code",
            ..Default::default()
        };
        let append_system_prompt = std::iter::once(runtime.text())
            .chain(
                self.config
                    .instructions
                    .iter()
                    .map(|instruction| instruction.text.clone()),
            )
            .chain(launch.append_system_prompt)
            .collect::<Vec<_>>()
            .join("\n\n");
        let spec = LaunchSpec {
            program: self.program.clone(),
            cwd: self.config.cwd.clone(),
            extra_roots: self.config.extra_roots.clone(),
            session_id: self.session_id.clone(),
            resume,
            resume_at: self.resume_at.clone().filter(|_| resume),
            mode: self.desired_mode,
            interaction_mode: self.desired_interaction,
            model: self.desired.model.clone(),
            effort: self.desired.effort.clone(),
            fast: self.wants_fast(),
            auto_disabled: crate::launch::auto_mode_disabled(&self.config.env, &self.config.cwd),
            mcp_server: self.config.mcp.as_ref().map(|mcp| mcp.name.clone()),
            unasked_tools: self
                .config
                .mcp
                .as_ref()
                .map(|mcp| mcp.unasked_tools.clone())
                .unwrap_or_default(),
            leads: self.config.leads,
            renders_prompt_again: self.config.instructions_change
                && crate::launch::can_render_prompt_again(self.config.version.as_deref()),
            extra: launch.rest,
        };
        (spec, append_system_prompt)
    }

    fn wants_fast(&self) -> Option<bool> {
        let tier = self.desired.service_tier.as_deref()?;
        Some(tier == crate::provider::FAST_TIER)
    }

    fn switch_running_turn(&mut self) {
        let fast = self.wants_fast();
        let Some(process) = self.process.as_mut() else {
            return;
        };
        let Some(current) = process.options.as_ref().filter(|now| **now != self.desired) else {
            return;
        };
        let mut frames = Vec::new();
        if current.model != self.desired.model {
            let id = control_request_id();
            frames.push(set_model_frame(&id, self.desired.model.as_deref()));
            process.switch_ids.push(id);
        }
        let id = control_request_id();
        let effort = self.desired.effort.as_deref().filter(|e| !e.is_empty());
        frames.push(flag_settings_frame(&id, effort, fast));
        process.switch_ids.push(id);
        process.options = Some(self.desired.clone());
        for frame in frames {
            self.write(frame);
        }
    }

    fn spawn_stdin_writer(mut stdin: ChildStdin) -> mpsc::UnboundedSender<String> {
        let (writer_tx, mut writer_rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(frame) = writer_rx.recv().await {
                if stdin.write_all(frame.as_bytes()).await.is_err() {
                    break;
                }
                let _ = stdin.flush().await;
            }
            let _ = stdin.shutdown().await;
        });
        writer_tx
    }

    fn spawn_exit_waiter(
        mut child: AgentChild,
        #[cfg(unix)] pid: i32,
        #[cfg(unix)] exited: Arc<AtomicBool>,
    ) -> oneshot::Receiver<ExitInfo> {
        let (status_tx, status_rx) = oneshot::channel::<ExitInfo>();
        tokio::spawn(async move {
            let status = child.wait().await.ok();
            #[cfg(unix)]
            exited.store(true, Ordering::SeqCst);
            #[cfg(unix)]
            kill_group(pid);
            let _ = status_tx.send(ExitInfo::from_status(status));
        });
        status_rx
    }

    fn spawn_stderr_tail(mut stderr: ChildStderr, tail: Arc<Mutex<String>>) {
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
    }

    fn spawn_stdout_reader(
        stdout: ChildStdout,
        tx: mpsc::UnboundedSender<Internal>,
        generation: u64,
        status_rx: oneshot::Receiver<ExitInfo>,
    ) {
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
    }

    fn kill_all(&mut self) {
        for process in self.process.iter().chain(self.retired.iter()) {
            process.kill();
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
            self.spawn_process(resume).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    StartError::NotInstalled(format!("{} not found", self.program))
                } else {
                    StartError::Failed(spawn_failure(&error))
                }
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
                        let Some(process) = self.process.as_ref() else {
                            continue;
                        };
                        if let Some(error) = process.init_error.clone() {
                            return Err(StartError::Failed(error));
                        }
                        if process.initialized {
                            self.events.ready(self.session_id.clone());
                            self.arm_idle();
                            return Ok(());
                        }
                    }
                    Internal::Exited { generation, exit } if Some(generation) == current => {
                        let Some(process) = self.process.take() else {
                            continue;
                        };
                        match self.classify_exit(&process, exit) {
                            ExitClass::ResumeFailed(detail) => {
                                self.events.resume_failed(detail);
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
        self.subagents = crate::subagent::Subagents::new(&self.config.cwd, &self.config.env);
        self.session_id = uuid_v4();
        self.has_turns = false;
        self.attachment_budget = Budget::default();
        self.tasks = fresh_tasks(&self.config, &self.session_id);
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
        self.stop_tails();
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
            DriverCommand::Prompt(prompt) => return self.on_prompt(prompt),
            DriverCommand::Shutdown => return Flow::Stop,
            DriverCommand::Interrupt => self.on_interrupt(),
            DriverCommand::StopSubagent { key } => {
                self.subagents.request_stop(&key);
                self.send_subagent_stops();
            }
            DriverCommand::SetMode(mode) => self.desired_mode = mode,
            DriverCommand::SetInteractionMode(mode) => self.desired_interaction = mode,
            DriverCommand::Configure(options) => self.desired = options,
            DriverCommand::Answer {
                request_key,
                decision,
            } => self.on_answer(&request_key, decision),
            DriverCommand::AnswerQuestion {
                request_key,
                answers,
            } => self.on_answer_question(&request_key, &answers),
        }
        Flow::Continue
    }

    fn on_prompt(&mut self, prompt: Prompt) -> Flow {
        self.idle_epoch += 1;
        let live = self.live_process().is_some();
        if self
            .turn
            .as_ref()
            .is_some_and(|turn| turn.interrupted || !live)
        {
            self.events.steer_rejected(prompt);
            return Flow::Continue;
        }
        let content = attachments::content(
            &prompt.text,
            &prompt.attachments,
            &mut self.attachment_budget,
        );
        if self.turn.is_some() && content.is_ok() {
            self.switch_running_turn();
        }
        if let Some(turn) = self.turn.as_mut() {
            match content {
                Ok(content) => {
                    let uuid = uuid_v4();
                    turn.steered = true;
                    turn.pending_steers.push(Steer {
                        uuid: uuid.clone(),
                        prompt,
                    });
                    self.write(user_message_frame(&content, &uuid, Priority::Next));
                }
                Err(error) => {
                    tracing::warn!("steer rejected: {error}");
                    self.events.steer_rejected(prompt);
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
        self.turn = Some(Turn::new(content.clone(), &self.config.cwd));
        let needs_new = match &self.process {
            None => true,
            Some(process) => {
                process.closing
                    || process.mode != self.desired_mode
                    || process.interaction != self.desired_interaction
                    || (process.active_mode == "plan"
                        && self.desired_interaction == InteractionMode::Default)
                    || process.options.as_ref() != Some(&self.desired)
            }
        };
        if needs_new {
            if let Some(mut old) = self.process.take() {
                old.close();
                self.retired.push(old);
            }
            if let Err(error) = self.spawn_process(self.has_turns) {
                return self.fail_hard(spawn_failure(&error));
            }
        }
        self.write(user_message_frame(&content, &uuid_v4(), Priority::Normal));
        Flow::Continue
    }

    fn fail_hard(&mut self, detail: String) -> Flow {
        self.withdraw_pending(None);
        if let Some(mut turn) = self.turn.take() {
            for steer in std::mem::take(&mut turn.pending_steers) {
                self.events.steer_rejected(steer.prompt);
            }
            let mut out = Vec::new();
            turn.finish(
                StopReason::Failed,
                Some((SystemCode::AgentExited, detail.clone())),
                Usage::default(),
                &mut out,
            );
            for event in out {
                self.events.emit(event);
            }
        }
        self.events.exited(detail);
        self.cancel_subagents();
        Flow::Stop
    }

    fn on_interrupt(&mut self) {
        let Some(turn) = self.turn.as_mut() else {
            if self.holds_background() {
                if let Some(process) = self.process.as_mut() {
                    process.close();
                }
                self.cancel_subagents();
                self.stop_tails();
                if self.background.clear() {
                    self.events.emit(DriverEvent::BackgroundTasks(Vec::new()));
                }
            }
            return;
        };
        if turn.interrupted {
            return;
        }
        turn.interrupted = true;
        self.request_context();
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

    fn send_subagent_stops(&mut self) {
        for task in self.subagents.take_stops() {
            self.write(stop_task_frame(&control_request_id(), &task));
        }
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
        turn.finish(stop, failure, usage, &mut out);
        self.emit_all(out);
    }

    fn after_turn(&mut self) {
        self.turn = None;
        self.tails.retain(|key, _| self.detached.contains_key(key));
        self.withdraw_pending(None);
        self.request_context();
        self.arm_idle();
    }

    fn request_context(&mut self) {
        let Some(process) = self
            .process
            .as_mut()
            .filter(|p| p.initialized && !p.closing)
        else {
            return;
        };
        if process.context_id.is_some() {
            process.context_stale = true;
            return;
        }
        let id = control_request_id();
        process.context_id = Some(id.clone());
        self.write(context_usage_frame(&id));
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

    fn holds_background(&self) -> bool {
        !self.subagents.is_empty() || self.background.holds()
    }

    fn on_idle(&mut self, epoch: u64) {
        if epoch != self.idle_epoch || self.turn.is_some() || !self.pending.is_empty() {
            return;
        }
        if self.holds_background() {
            self.arm_idle();
            return;
        }
        if let Some(process) = self.process.as_mut() {
            process.close();
        }
    }

    fn open_wake(&mut self, kind: &str, frame: &Value) {
        if self.turn.is_some()
            || !matches!(kind, "stream_event" | "assistant")
            || !crate::normalize::is_top_level(frame)
            || self.live_process().is_none()
        {
            return;
        }
        self.idle_epoch += 1;
        self.turn = Some(Turn::new(Content::default(), &self.config.cwd));
        self.events.emit(DriverEvent::WakeStarted);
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
                            process.kill();
                        }
                    }
                    Timer::Idle(epoch) => self.on_idle(epoch),
                }
                Flow::Continue
            }
            Internal::TailChunk { tool_key, chunk } => {
                let mut out = Vec::new();
                if let Some(track) = self.detached.get_mut(&tool_key) {
                    track.append(&chunk);
                    out.push(track.event(
                        &tool_key,
                        &self.config.cwd,
                        ItemStatus::Running,
                        None,
                        false,
                    ));
                } else if let Some(turn) = self.turn.as_mut() {
                    turn.on_tail_chunk(&tool_key, &chunk, &mut out);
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
        self.stop_tails();
        if process.closing {
            self.cancel_subagents();
            if self.background.clear() {
                self.events.emit(DriverEvent::BackgroundTasks(Vec::new()));
            }
            self.withdraw_pending(None);
            if self.turn.is_some() {
                self.finish_turn(StopReason::Cancelled, None, Usage::default());
            }
            return Flow::Continue;
        }
        match self.classify_exit(&process, exit) {
            ExitClass::ResumeFailed(detail) => {
                self.withdraw_pending(None);
                self.events.resume_failed(detail);
                self.reset_session();
                if let Err(error) = self.spawn_process(false) {
                    return self.fail_hard(spawn_failure(&error));
                }
                self.events.ready(self.session_id.clone());
                match self.turn.as_ref().map(|t| t.prompt.clone()) {
                    Some(prompt) => {
                        self.turn = Some(Turn::new(prompt.clone(), &self.config.cwd));
                        self.write(user_message_frame(&prompt, &uuid_v4(), Priority::Normal));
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
        match str_of(&frame, "type") {
            Some("control_response") => self.on_control_response(&frame),
            Some("control_request") => self.on_control_request(&frame, line),
            Some("control_cancel_request") => {
                if let Some(id) = str_of(&frame, "request_id") {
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
        let id = str_of(response, "request_id").unwrap_or_default();
        let success = str_of(response, "subtype") == Some("success");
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
                    str_of(response, "error")
                        .unwrap_or("Claude Code control request failed (initialize)")
                        .to_owned(),
                );
            }
        } else if process.interrupt_id.as_deref() == Some(id) {
            self.close_after_interrupt();
        } else if take(&mut process.switch_ids, |sent| sent == id).is_some() {
            if !success {
                tracing::warn!(error = ?response.get("error"), "Claude model change refused");
                process.options = None;
            }
        } else if process.context_id.as_deref() == Some(id) {
            process.context_id = None;
            let stale = std::mem::take(&mut process.context_stale);
            if let Some(report) = response
                .get("response")
                .filter(|_| success)
                .and_then(crate::context::report)
            {
                self.events.emit(DriverEvent::Context(report));
            }
            if stale {
                self.request_context();
            }
        }
    }

    fn on_control_request(&mut self, frame: &Value, line: &str) {
        let Some(id) = str_of(frame, "request_id").map(str::to_owned) else {
            return;
        };
        let Some(request) = frame.get("request") else {
            return;
        };
        let subtype = str_of(request, "subtype").unwrap_or_default();
        match subtype {
            "can_use_tool" => self.on_can_use_tool(&id, request, line),
            "hook_callback" if str_of(request, "callback_id") == Some(crate::wire::STOP_HOOK) => {
                if request
                    .pointer("/input/hook_event_name")
                    .and_then(Value::as_str)
                    == Some("Stop")
                    && let Some(crons) = request
                        .pointer("/input/session_crons")
                        .and_then(Value::as_array)
                {
                    self.background.session_crons = !crons.is_empty();
                }
                self.write(crate::wire::success_response(&id, serde_json::json!({})));
            }
            "hook_callback" => self.write(error_response(
                &id,
                &format!(
                    "No hook callback found for ID: {}",
                    str_of(request, "callback_id").unwrap_or_default()
                ),
            )),
            "mcp_message" => self.write(error_response(
                &id,
                &format!(
                    "SDK MCP server not found: {}",
                    str_of(request, "server_name").unwrap_or_default()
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

    fn on_message(&mut self, frame: &Value) {
        if let Some(missing) = conversation_missing(frame) {
            if let Some(process) = self.process.as_mut() {
                process.conversation_missing = Some(missing);
            }
            return;
        }
        let kind = str_of(frame, "type").unwrap_or_default();
        let subtype = str_of(frame, "subtype").unwrap_or_default();
        if self.turn.is_none() && self.process.as_ref().is_some_and(|process| process.closing) {
            return;
        }
        if self.background.observe(
            kind,
            frame,
            self.turn.is_none(),
            s1_protocol::model::now_ms(),
        ) {
            self.sync_background(frame);
        }
        if kind == "rate_limit_event"
            && let Some(limits) = crate::limits::usage_limits(frame, s1_protocol::model::now_ms())
        {
            self.events.emit(DriverEvent::Limits(limits));
        }
        if kind == "system" {
            if let Some(mode) = str_of(frame, "permissionMode")
                && let Some(process) = self.process.as_mut()
            {
                process.active_mode = mode.to_owned();
            }
            if subtype == "init" {
                if self.turn.is_some() {
                    self.has_turns = true;
                }
                if let Some(id) = str_of(frame, "session_id")
                    && !id.is_empty()
                    && id != self.session_id
                {
                    self.session_id = id.to_owned();
                    self.tasks.store =
                        task_store_dir(&self.config.env, &self.config.cwd, &self.session_id);
                    self.events.ready(self.session_id.clone());
                }
            }
        }
        self.open_wake(kind, frame);
        let mut out = Vec::new();
        let mut stopped = Vec::new();
        let mut tail: Option<TailRequest> = None;
        let Some(turn) = self.turn.as_mut() else {
            self.subagents.observe(frame, None, &mut out);
            self.send_subagent_stops();
            self.emit_all(out);
            return;
        };
        turn.accept_steers(frame);
        let mut ctx = Ctx {
            tasks: &mut self.tasks,
            signed_out: &self.signed_out,
        };
        match kind {
            "system" if subtype == "task_started" => tail = turn.tail_target(frame),
            "system" if subtype == "compact_boundary" => turn.on_compact_boundary(frame, &mut out),
            "system" if subtype == "status" => turn.on_status(frame, &mut out),
            "rate_limit_event" => turn.on_rate_limit(frame),
            "stream_event" => turn.on_stream_event(frame, &mut out),
            "assistant" => turn.on_assistant(frame, &mut ctx, &mut out),
            "user" => stopped = turn.on_user(frame, &mut ctx, &mut out),
            "result" => {
                self.has_turns = true;
                turn.on_result(frame, &mut out);
            }
            _ => {}
        }
        self.subagents.observe(frame, Some(&*turn), &mut out);
        self.send_subagent_stops();
        for key in stopped {
            if let Some(handle) = self.tails.remove(&key) {
                handle.stop();
            }
        }
        if let Some(request) = tail {
            self.start_tail(request);
        }
        self.emit_all(out);
        if changes_context(kind, subtype, frame) {
            self.request_context();
        }
    }

    fn sync_background(&mut self, frame: &Value) {
        let tasks = self.background.published();
        let finished: Vec<_> = self
            .detached
            .keys()
            .filter(|key| !tasks.iter().any(|task| task.tool_key.as_ref() == Some(key)))
            .cloned()
            .collect();
        for key in finished {
            if let Some(mut track) = self.detached.remove(&key) {
                if let Some(tail) = self.tails.remove(&key) {
                    let offset = track
                        .live
                        .as_ref()
                        .map_or(0, s1_provider::HeadTail::total_bytes);
                    track.append(&tail.finish(offset));
                }
                let status = match str_of(frame, "status") {
                    Some("failed") => ItemStatus::Failed,
                    Some("stopped" | "cancelled") => ItemStatus::Cancelled,
                    Some(_) | None => ItemStatus::Completed,
                };
                self.events
                    .emit(track.event(&key, &self.config.cwd, status, None, true));
            }
        }
        for task in &tasks {
            let Some(key) = &task.tool_key else { continue };
            let confirmed =
                frame["is_backgrounded"] == true || frame["subtype"] == "background_tasks_changed";
            let Some(track) = self
                .turn
                .as_mut()
                .and_then(|turn| turn.detach_bash(key, confirmed))
            else {
                continue;
            };
            self.detached.insert(key.clone(), track);
            self.start_tail(TailRequest {
                tool_key: key.clone(),
                session_id: str_of(frame, "session_id")
                    .unwrap_or(&self.session_id)
                    .to_owned(),
                task_id: task.task_id.clone(),
            });
        }
        self.events.emit(DriverEvent::BackgroundTasks(tasks));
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
mod idle_tests;
