mod transcript;

use std::fmt;
use std::process::Stdio;
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::SystemCode;
use s1_provider::json::{non_blank, owned_text_of, str_of};
use s1_provider::process::agent_command;
use s1_provider::{DriverCommand, DriverEvent, DriverHandle, EventSink, Prompt, SessionConfig};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

use transcript::Transcript;

pub const POLL: Duration = Duration::from_secs(10);
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(180);
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_FAILED_READS: u32 = 30;

pub fn start(config: SessionConfig, poll: Duration) -> DriverHandle {
    let (handle, events, commands) = DriverHandle::channel();
    let position = config.resume.as_deref().and_then(Position::parse);
    let session = Cloud {
        cli: Cli { config },
        events,
        commands,
        position,
        poll,
    };
    tokio::spawn(session.run());
    handle
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Position {
    agent: String,
    rows: usize,
}

impl Position {
    fn parse(native: &str) -> Option<Self> {
        let (agent, rows) = native.rsplit_once('@')?;
        Some(Self {
            agent: agent.to_owned(),
            rows: rows.parse().ok()?,
        })
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.agent, self.rows)
    }
}

#[derive(Debug)]
enum Failure {
    SignedOut(String),
    Failed(String),
}

impl Failure {
    fn into_parts(self) -> (SystemCode, String) {
        match self {
            Self::SignedOut(detail) => (SystemCode::AgentAuthRequired, detail),
            Self::Failed(detail) => (SystemCode::AgentError, detail),
        }
    }
}

struct Cli {
    config: SessionConfig,
}

impl Cli {
    async fn cloud(&self, args: &[&str], limit: Duration) -> Result<String, Failure> {
        let mut command = agent_command(&self.config.program, &self.config.env);
        command
            .arg("cloud")
            .args(args)
            .env_clear()
            .envs(&self.config.env)
            .current_dir(&self.config.cwd)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = tokio::time::timeout(limit, command.output())
            .await
            .map_err(|_| Failure::Failed(format!("grok cloud {} timed out", args[0])))?
            .map_err(|error| Failure::Failed(error.to_string()))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find_map(non_blank)
            .map_or("grok cloud failed", |line| {
                line.trim().trim_start_matches("Error: ")
            })
            .to_owned();
        Err(if detail.starts_with("Not logged in") {
            Failure::SignedOut(detail)
        } else {
            Failure::Failed(detail)
        })
    }

    async fn launch(&self, text: &str) -> Result<(String, String), Failure> {
        let message = format!("--message={text}");
        let mut args = vec!["send", "--format", "json", &message];
        if let Some(model) = &self.config.model {
            args.extend(["--model", model]);
        }
        let printed = self.cloud(&args, LAUNCH_TIMEOUT).await?;
        let sent = json_line(&printed);
        match (owned_text_of(&sent, "bcId"), owned_text_of(&sent, "url")) {
            (Some(agent), Some(url)) => Ok((agent, url)),
            _ => Err(Failure::Failed(
                "grok cloud send did not name the cloud agent".into(),
            )),
        }
    }

    async fn state(&self, agent: &str) -> Result<Value, Failure> {
        let printed = self.cloud(&["get", agent], READ_TIMEOUT).await?;
        Ok(json_line(&printed))
    }

    async fn transcript(&self, agent: &str) -> Result<String, Failure> {
        self.cloud(&["transcript", "--stdout", agent], READ_TIMEOUT)
            .await
    }
}

fn json_line(printed: &str) -> Value {
    printed
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
        .unwrap_or_default()
}

enum Phase {
    Working,
    Ended(StopReason, Option<String>),
}

fn phase(state: &Value) -> Phase {
    if state["isKilled"] == true {
        return Phase::Ended(StopReason::Cancelled, None);
    }
    match str_of(state, "status") {
        Some("CREATING" | "RUNNING") => Phase::Working,
        Some("FINISHED") => Phase::Ended(StopReason::EndTurn, None),
        Some(status) => Phase::Ended(
            StopReason::Failed,
            Some(format!("The cloud agent ended with status {status}")),
        ),
        None => Phase::Ended(
            StopReason::Failed,
            Some("The cloud agent reported no status".into()),
        ),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Signal {
    #[default]
    Go,
    Stop,
    Close,
}

struct Cloud {
    cli: Cli,
    events: EventSink,
    commands: UnboundedReceiver<DriverCommand>,
    position: Option<Position>,
    poll: Duration,
}

impl Cloud {
    async fn run(mut self) {
        while let Some(command) = self.commands.recv().await {
            let signal = match command {
                DriverCommand::Prompt(prompt) => self.turn(prompt).await,
                other => self.handle(other),
            };
            if signal == Signal::Close {
                return;
            }
        }
    }

    fn handle(&self, command: DriverCommand) -> Signal {
        match command {
            DriverCommand::Interrupt => Signal::Stop,
            DriverCommand::Shutdown => Signal::Close,
            DriverCommand::Prompt(prompt) => {
                self.events.steer_rejected(prompt);
                Signal::Go
            }
            DriverCommand::StopSubagent { .. }
            | DriverCommand::SetMode(_)
            | DriverCommand::SetInteractionMode(_)
            | DriverCommand::Configure(_)
            | DriverCommand::Answer { .. }
            | DriverCommand::AnswerQuestion { .. } => Signal::Go,
        }
    }

    async fn turn(&mut self, prompt: Prompt) -> Signal {
        let mut position = match self.position.take().filter(|_| prompt.wake) {
            Some(position) => position,
            None => match self.launch(&prompt).await {
                Ok((position, Signal::Go)) => position,
                Ok((_, Signal::Stop)) => return self.end(StopReason::Cancelled, None),
                Ok((_, Signal::Close)) => return Signal::Close,
                Err(failure) => return self.end(StopReason::Failed, Some(failure)),
            },
        };
        let mut transcript = Transcript::default();
        let mut read_at = None;
        let mut failed_reads = 0;
        loop {
            match self
                .read(&mut position, &mut transcript, &mut read_at)
                .await
            {
                Ok(Phase::Working) => failed_reads = 0,
                Ok(Phase::Ended(stop, detail)) => {
                    return self.end(stop, detail.map(Failure::Failed));
                }
                Err(Failure::Failed(detail)) if failed_reads < MAX_FAILED_READS => {
                    failed_reads += 1;
                    tracing::warn!(agent = %position.agent, "cloud agent read failed: {detail}");
                }
                Err(failure) => return self.end(StopReason::Failed, Some(failure)),
            }
            match self.pause().await {
                Signal::Go => {}
                Signal::Stop => return self.end(StopReason::Cancelled, None),
                Signal::Close => return Signal::Close,
            }
        }
    }

    async fn launch(&mut self, prompt: &Prompt) -> Result<(Position, Signal), Failure> {
        if !prompt.attachments.is_empty() {
            return Err(Failure::Failed(
                "Cloud agents take text only. Remove the attachments and send again.".into(),
            ));
        }
        let mut signal = Signal::Go;
        let (agent, url) = {
            let sending = self.cli.launch(&prompt.text);
            tokio::pin!(sending);
            let mut open = true;
            loop {
                tokio::select! {
                    sent = &mut sending => break sent?,
                    command = self.commands.recv(), if open => match command {
                        Some(DriverCommand::Prompt(prompt)) => self.events.steer_rejected(prompt),
                        Some(DriverCommand::Interrupt) => signal = Signal::Stop,
                        Some(DriverCommand::Shutdown) => signal = Signal::Close,
                        Some(_) => {}
                        None => {
                            open = false;
                            signal = Signal::Close;
                        }
                    },
                }
            }
        };
        let position = Position { agent, rows: 0 };
        self.events.emit(DriverEvent::CloudAgent { url });
        self.events.ready(position.to_string());
        Ok((position, signal))
    }

    async fn read(
        &self,
        position: &mut Position,
        transcript: &mut Transcript,
        read_at: &mut Option<Value>,
    ) -> Result<Phase, Failure> {
        let state = self.cli.state(&position.agent).await?;
        let phase = phase(&state);
        let changed = state["updatedAtMs"].clone();
        if matches!(phase, Phase::Working) && read_at.as_ref() == Some(&changed) {
            return Ok(phase);
        }
        let printed = self.cli.transcript(&position.agent).await?;
        for event in transcript.advance(&printed, position.rows) {
            self.events.emit(event);
        }
        if transcript.rows() > position.rows {
            position.rows = transcript.rows();
            self.events.ready(position.to_string());
        }
        if matches!(phase, Phase::Ended(StopReason::EndTurn, _)) {
            for event in transcript.settle() {
                self.events.emit(event);
            }
        }
        *read_at = Some(changed);
        Ok(phase)
    }

    async fn pause(&mut self) -> Signal {
        let wait = tokio::time::sleep(self.poll);
        tokio::pin!(wait);
        loop {
            tokio::select! {
                () = &mut wait => return Signal::Go,
                command = self.commands.recv() => {
                    let signal = command.map_or(Signal::Close, |command| self.handle(command));
                    if signal != Signal::Go {
                        return signal;
                    }
                }
            }
        }
    }

    fn end(&self, stop: StopReason, failure: Option<Failure>) -> Signal {
        self.events.emit(DriverEvent::TurnEnded {
            stop,
            failure: failure.map(Failure::into_parts),
            usage: Usage::default(),
        });
        Signal::Go
    }
}
