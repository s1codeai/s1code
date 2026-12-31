pub(in crate::grok) mod files;
pub(crate) mod history;
mod watch;

use std::io;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::SystemCode;
use s1_provider::json::{non_blank, owned_text_of, text_of};
use s1_provider::process::agent_command;
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, EventSink, Prompt, SessionConfig, StartError,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::Instant;

use super::extension::{self, Extension};
use crate::peer::{Framing, Peer};
use crate::profile::AcpProfile;
use crate::protocol::error_message;
use crate::session::{self, Exit, HANDSHAKE_TIMEOUT, Launched, Opened, Session};
use history::{History, Place};
pub(crate) use watch::{Verdict, Watch};

const LAUNCH_TIMEOUT: Duration = Duration::from_secs(180);
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const LONGEST_RETRY: Duration = Duration::from_secs(60);
const MAX_LOST: u32 = 30;
const NOT_FOUND: i64 = -32002;
const LAUNCH: &str = "send";
const CREATING: &str = "Creating cloud agent";
const FOLDER_TRUST: &str = "GROK_FOLDER_TRUST";

#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub check: Duration,
    pub retry: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            check: Duration::from_secs(30),
            retry: Duration::from_secs(3),
        }
    }
}

pub fn start(profile: AcpProfile, config: SessionConfig) -> Result<DriverHandle, StartError> {
    let agent = profile.clone();
    start_with(profile, config, Pace::default(), move |config| {
        session::launch(&agent, config)
    })
}

pub fn start_with<W, R>(
    profile: AcpProfile,
    config: SessionConfig,
    pace: Pace,
    connect: impl FnMut(&SessionConfig) -> Launched<W, R> + Send + 'static,
) -> Result<DriverHandle, StartError>
where
    W: AsyncWrite + Unpin + Send + 'static,
    R: AsyncBufRead + Unpin + Send + 'static,
{
    let place = config
        .resume
        .as_deref()
        .map(Place::parse)
        .transpose()
        .map_err(StartError::Failed)?;
    let (handle, events, commands) = DriverHandle::channel();
    let driver = Driver {
        profile,
        cli: Cli {
            config: Arc::new(config.clone()),
        },
        config,
        pace,
        connect,
        events,
        commands,
        held: Vec::new(),
        stopping: false,
    };
    tokio::spawn(driver.run(place.map(CloudAgent::at)));
    Ok(handle)
}

#[derive(Debug)]
enum Failure {
    SignedOut(String),
    NotStarted(String),
    Gone(String),
    Failed(String),
}

impl Failure {
    fn into_parts(self) -> (SystemCode, String) {
        match self {
            Self::SignedOut(detail) => (SystemCode::AgentAuthRequired, detail),
            Self::NotStarted(detail) => (SystemCode::CloudAgentNotStarted, detail),
            Self::Gone(detail) | Self::Failed(detail) => (SystemCode::AgentError, detail),
        }
    }
}

impl From<StartError> for Failure {
    fn from(error: StartError) -> Self {
        match error {
            StartError::AuthRequired(detail) => Self::SignedOut(detail),
            StartError::NotInstalled(detail) | StartError::Failed(detail) => Self::Failed(detail),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

#[derive(Clone)]
struct Cli {
    config: Arc<SessionConfig>,
}

impl Cli {
    async fn cloud(&self, args: &[&str], limit: Duration) -> Result<Value, Failure> {
        let launches = args[0] == LAUNCH;
        let mut command = agent_command(&self.config.program, &self.config.env);
        command
            .arg("cloud")
            .args(args)
            .env_clear()
            .envs(&self.config.env)
            .envs(launches.then_some((FOLDER_TRUST, "0")))
            .current_dir(&self.config.cwd)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = tokio::time::timeout(limit, command.output())
            .await
            .map_err(|_| Failure::Failed(format!("grok cloud {} timed out", args[0])))??;
        if output.status.success() {
            return Ok(json_line(&String::from_utf8_lossy(&output.stdout)));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = complaint(&stderr);
        let created = [&stdout, &stderr]
            .iter()
            .any(|text| text.contains(CREATING));
        Err(if detail.starts_with("Not logged in") {
            Failure::SignedOut(detail)
        } else if launches && !created {
            Failure::NotStarted(detail)
        } else {
            Failure::Failed(detail)
        })
    }

    async fn launch(&self, text: &str, model: Option<&str>) -> Result<(String, String), Failure> {
        let message = format!("--message={text}");
        let mut args = vec![LAUNCH, "--format", "json", &message];
        if let Some(model) = model {
            args.extend(["--model", model]);
        }
        let sent = self.cloud(&args, LAUNCH_TIMEOUT).await?;
        match (owned_text_of(&sent, "bcId"), owned_text_of(&sent, "url")) {
            (Some(agent), Some(url)) => Ok((agent, url)),
            _ => Err(Failure::Failed(
                "grok cloud send did not name the cloud agent".into(),
            )),
        }
    }

    async fn state(&self, agent: &str) -> Result<Value, Failure> {
        self.cloud(&["get", agent], READ_TIMEOUT).await
    }
}

fn complaint(stderr: &str) -> String {
    let start = stderr.rfind("Error: ").unwrap_or_default();
    let told = stderr[start..].trim_start_matches("Error: ");
    non_blank(told).map_or_else(|| "grok cloud failed".into(), |text| text.trim().to_owned())
}

fn json_line(printed: &str) -> Value {
    printed
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
        .unwrap_or_default()
}

struct CloudAgent {
    id: String,
    extension: Option<Extension>,
}

impl CloudAgent {
    fn at(place: Place) -> Self {
        let id = place.agent.clone();
        Self {
            extension: Some(Extension::of_cloud_agent(&id, History::new(place))),
            id,
        }
    }
}

enum Entry {
    Follow,
    Prompt(Prompt),
}

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    Close,
}

enum Attached {
    TurnOver,
    HandOver,
    Lost,
    Closed,
}

struct Driver<C> {
    profile: AcpProfile,
    cli: Cli,
    config: SessionConfig,
    pace: Pace,
    connect: C,
    events: EventSink,
    commands: UnboundedReceiver<DriverCommand>,
    held: Vec<Prompt>,
    stopping: bool,
}

impl<C> Driver<C> {
    async fn run<W, R>(mut self, mut agent: Option<CloudAgent>)
    where
        W: AsyncWrite + Unpin + Send,
        R: AsyncBufRead + Unpin + Send,
        C: FnMut(&SessionConfig) -> Launched<W, R> + Send,
    {
        while let Some(command) = self.commands.recv().await {
            let flow = match command {
                DriverCommand::Prompt(prompt) => self.turn(&mut agent, prompt).await,
                DriverCommand::Shutdown => Flow::Close,
                other => self.set_aside(other),
            };
            if flow == Flow::Close {
                return;
            }
            self.stopping = false;
            for prompt in self.held.drain(..) {
                self.events.steer_rejected(prompt);
            }
        }
    }

    fn set_aside(&mut self, command: DriverCommand) -> Flow {
        match command {
            DriverCommand::Prompt(prompt) => self.held.push(prompt),
            DriverCommand::Interrupt => self.stopping = true,
            DriverCommand::Shutdown => return Flow::Close,
            DriverCommand::Configure(options) => {
                self.config.model = options.model;
                self.config.effort = options.effort;
            }
            DriverCommand::SetInteractionMode(mode) => self.config.interaction_mode = mode,
            DriverCommand::SetMode(mode) => self.config.mode = mode,
            DriverCommand::StopSubagent { .. }
            | DriverCommand::Answer { .. }
            | DriverCommand::AnswerQuestion { .. } => {}
        }
        Flow::Go
    }

    async fn turn<W, R>(&mut self, agent: &mut Option<CloudAgent>, prompt: Prompt) -> Flow
    where
        W: AsyncWrite + Unpin + Send,
        R: AsyncBufRead + Unpin + Send,
        C: FnMut(&SessionConfig) -> Launched<W, R> + Send,
    {
        let (current, mut entry, launched) = match agent {
            Some(current) if prompt.wake && prompt.text.is_empty() => {
                (current, Entry::Follow, Flow::Go)
            }
            Some(current) => (current, Entry::Prompt(prompt), Flow::Go),
            None => match self.launch(&prompt).await {
                Ok((launched, flow)) => (agent.insert(launched), Entry::Follow, flow),
                Err(failure) => return self.end(failure),
            },
        };
        if launched == Flow::Close {
            if self.stopping
                && let Ok((mut peer, _)) = self.attach(&current.id).await
            {
                session::close(&mut peer, &current.id).await;
            }
            return Flow::Close;
        }
        let mut lost = 0;
        loop {
            let since = Instant::now();
            let failure = match self.attend(current, entry).await {
                Ok(Attached::TurnOver) => return Flow::Go,
                Ok(Attached::Closed) => return Flow::Close,
                Ok(Attached::HandOver) => {
                    entry = Entry::Follow;
                    continue;
                }
                Ok(Attached::Lost) => None,
                Err((
                    failure @ (Failure::SignedOut(_) | Failure::NotStarted(_) | Failure::Gone(_)),
                    _,
                )) => {
                    return self.end(failure);
                }
                Err((failure, Entry::Prompt(_))) => return self.end(failure),
                Err((failure, Entry::Follow)) => Some(failure),
            };
            entry = Entry::Follow;
            lost = if since.elapsed() > self.pace.check {
                1
            } else {
                lost + 1
            };
            tracing::warn!(agent = %current.id, lost, ?failure, "lost contact with the cloud agent");
            if lost > MAX_LOST || (self.stopping && lost > 1) {
                return self.end(failure.unwrap_or_else(|| {
                    Failure::Failed("Lost contact with the cloud agent".into())
                }));
            }
            let wait = (self.pace.retry * lost).min(LONGEST_RETRY);
            if self.pause(wait).await == Flow::Close {
                return Flow::Close;
            }
        }
    }

    async fn launch(&mut self, prompt: &Prompt) -> Result<(CloudAgent, Flow), Failure> {
        if !prompt.attachments.is_empty() {
            return Err(Failure::NotStarted(
                "A cloud agent starts from text only. Send the attachments once it runs.".into(),
            ));
        }
        let mut flow = Flow::Go;
        let cli = self.cli.clone();
        let model = self.config.model.clone();
        let sending = cli.launch(&prompt.text, model.as_deref());
        tokio::pin!(sending);
        let (id, url) = loop {
            tokio::select! {
                sent = &mut sending => break sent?,
                command = self.commands.recv(), if flow == Flow::Go => {
                    flow = command.map_or(Flow::Close, |command| self.set_aside(command));
                }
            }
        };
        let place = Place::new(id);
        self.events.emit(DriverEvent::CloudAgent { url });
        self.events.ready(place.to_string());
        Ok((CloudAgent::at(place), flow))
    }

    async fn attach<W, R>(&mut self, id: &str) -> Result<(Peer<W, R>, Opened), Failure>
    where
        W: AsyncWrite + Unpin + Send,
        R: AsyncBufRead + Unpin + Send,
        C: FnMut(&SessionConfig) -> Launched<W, R> + Send,
    {
        let (io, child) = (self.connect)(&self.config)?;
        let mut peer = Peer::new(io, child, Framing::Strict);
        let opening = async {
            let hello = session::greet(&mut peer, &self.config, &self.profile).await?;
            let params = json!({"sessionId": id, "cwd": self.config.cwd, "mcpServers": []});
            let loaded = peer.exchange("session/load", params).await?;
            let result = loaded.map_err(|error| refusal(&error))?;
            Ok::<_, Failure>(Opened::of_history(&hello, id, &result))
        };
        let opened = tokio::time::timeout(HANDSHAKE_TIMEOUT, opening)
            .await
            .map_err(|_| Failure::Failed("The cloud agent did not answer in time".into()))??;
        Ok((peer, opened))
    }

    async fn attend<W, R>(
        &mut self,
        agent: &mut CloudAgent,
        entry: Entry,
    ) -> Result<Attached, (Failure, Entry)>
    where
        W: AsyncWrite + Unpin + Send,
        R: AsyncBufRead + Unpin + Send,
        C: FnMut(&SessionConfig) -> Launched<W, R> + Send,
    {
        let (mut peer, opened) = match self.attach(&agent.id).await {
            Ok(attached) => attached,
            Err(failure) => return Err((failure, entry)),
        };
        let Some(mut extension) = agent.extension.take() else {
            return Err((Failure::Failed("The cloud agent is in use".into()), entry));
        };
        extension.begin_replay();
        let watch = Watch::new(self.cli.clone(), &agent.id, self.pace);
        let mut session = Session::of_cloud_agent(
            &mut peer,
            &self.events,
            self.profile.clone(),
            opened,
            self.config.clone(),
            (extension, watch),
        );
        let entered = match entry {
            Entry::Follow => {
                let held = std::mem::take(&mut self.held);
                session.follow(self.stopping, held).await
            }
            Entry::Prompt(prompt) => session.take_up(prompt).await,
        };
        let exit = match entered {
            Ok(()) => session.run(&mut self.commands).await,
            Err(error) => Err(error),
        };
        self.stopping |= session.stopping();
        let working = session.working();
        if !working && !matches!(exit, Ok(Exit::Closed)) {
            session.end_background().await;
        }
        let unanswered;
        (self.config, agent.extension, unanswered) = session.release();
        self.held.extend(unanswered);
        peer.kill_process().await;
        Ok(match exit {
            Ok(Exit::Closed) => Attached::Closed,
            Err(error) if working => {
                tracing::warn!(agent = %agent.id, %error, "cloud agent connection closed");
                Attached::Lost
            }
            Ok(Exit::Lost) => Attached::Lost,
            Ok(Exit::HandOver) => Attached::HandOver,
            Ok(Exit::Relaunch(_)) | Err(_) => Attached::TurnOver,
        })
    }

    async fn pause(&mut self, wait: Duration) -> Flow {
        let wait = tokio::time::sleep(wait);
        tokio::pin!(wait);
        loop {
            tokio::select! {
                () = &mut wait => return Flow::Go,
                command = self.commands.recv() => {
                    let flow = command.map_or(Flow::Close, |command| self.set_aside(command));
                    if flow == Flow::Close {
                        return flow;
                    }
                }
            }
        }
    }

    fn end(&self, failure: Failure) -> Flow {
        self.events.emit(DriverEvent::TurnEnded {
            stop: StopReason::Failed,
            failure: Some(failure.into_parts()),
            usage: Usage::default(),
        });
        Flow::Go
    }
}

fn refusal(error: &Value) -> Failure {
    let detail = text_of(error, "data")
        .or_else(|| error_message(error))
        .unwrap_or("The cloud agent could not be opened")
        .to_owned();
    if error["code"].as_i64() == Some(NOT_FOUND) {
        return Failure::Gone(detail);
    }
    match extension::failure(error).0 {
        SystemCode::AgentAuthRequired => Failure::SignedOut(detail),
        _ => Failure::Failed(detail),
    }
}
