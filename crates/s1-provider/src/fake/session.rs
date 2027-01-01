use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};

use s1_protocol::shell::is_compact_command;

use super::*;
use crate::Prompt;

const CURSOR: &str = "fake-turn-";
const TURN_TOKENS: u64 = 23_600;

static SESSIONS: AtomicU64 = AtomicU64::new(1);

pub(super) fn spawn(config: SessionConfig, pace: Duration, profile: Profile) -> DriverHandle {
    let (handle, events, commands) = DriverHandle::channel();
    let native_id = config.resume.clone().unwrap_or_else(|| {
        let session = SESSIONS.fetch_add(1, Ordering::Relaxed);
        format!("fake-{}-{session}", config.thread_key)
    });
    tokio::spawn(async move {
        events.ready(&native_id);
        let cloud = (config.cloud && config.resume.is_none()).then_some(native_id);
        Session::new(config, pace, profile, cloud, events)
            .run(commands)
            .await;
    });
    handle
}

enum Script {
    Wake,
    Opening,
    Compact,
    Parser,
    RevisedPlan,
    GitHubCommand(github::Action),
    Scenario(&'static Scenario),
}

struct Ended {
    background_command: Option<String>,
    stop: StopReason,
    failure: Option<(SystemCode, String)>,
    context: u64,
}

async fn play(mut turn: Turn<'_>, script: Script) -> Option<Ended> {
    let outcome = match script {
        Script::Wake => turn.wake().await,
        Script::Opening => turn.open_project().await,
        Script::Compact => turn.compact().await,
        Script::Parser => turn.repair_parser().await,
        Script::RevisedPlan => turn.revised_plan().await,
        Script::GitHubCommand(action) => turn.github(action, false).await,
        Script::Scenario(scenario) => turn.play(scenario).await,
    };
    let (stop, failure) = match outcome {
        Ok(()) => (StopReason::EndTurn, None),
        Err(Stop::End(stop)) => (stop, None),
        Err(Stop::Failure(code, detail)) => (StopReason::Failed, Some((code, detail.into()))),
        Err(Stop::Exit) => {
            turn.emit(DriverEvent::Exited {
                detail: "Simulated process exit".into(),
            });
            return None;
        }
        Err(Stop::Interrupted) => {
            if let Some((key, body)) = turn.active_tool.take() {
                turn.tool(&key, ItemStatus::Cancelled, body);
            }
            (StopReason::Cancelled, None)
        }
        Err(Stop::Shutdown) => return None,
    };
    Some(Ended {
        background_command: turn.background_command,
        stop,
        failure,
        context: turn.context,
    })
}

pub(super) fn stop_detached(detached: &mut Vec<String>, events: &EventSink, key: &str) {
    let running = detached.len();
    detached.retain(|kept| kept != key);
    if detached.len() < running {
        events.subagent(
            key,
            DriverEvent::TurnEnded {
                stop: StopReason::Cancelled,
                failure: None,
                usage: Usage::default(),
            },
        );
    }
}

struct Session {
    profile: Profile,
    capabilities: Capabilities,
    pace: Duration,
    cwd: PathBuf,
    mcp: Option<McpServerConfig>,
    github_fixture: Option<SocketAddr>,
    model: Option<String>,
    interaction: InteractionMode,
    proposed: bool,
    turns: u32,
    context: u64,
    detached: Vec<String>,
    cloud: Option<String>,
    events: EventSink,
}

impl Session {
    fn new(
        config: SessionConfig,
        pace: Duration,
        profile: Profile,
        cloud: Option<String>,
        events: EventSink,
    ) -> Self {
        let turns = config
            .resume
            .as_ref()
            .and(config.resume_at.as_deref())
            .and_then(|cursor| cursor.strip_prefix(CURSOR))
            .and_then(|turn| turn.parse().ok())
            .unwrap_or(0);
        Self {
            profile,
            capabilities: profile.capabilities(),
            pace,
            cwd: config.cwd,
            mcp: config.mcp,
            github_fixture: config
                .env
                .get("S1_FAKE_GITHUB_URL")
                .and_then(|url| github::origin(url)),
            model: config.model,
            interaction: config.interaction_mode,
            proposed: false,
            turns,
            context: context_tokens(0),
            detached: Vec::new(),
            cloud,
            events,
        }
    }

    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<DriverCommand>) {
        while let Some(command) = commands.recv().await {
            match command {
                DriverCommand::Prompt(Prompt {
                    text,
                    attachments,
                    wake,
                    ..
                }) => {
                    let opens = text.contains("This is your opening turn.");
                    self.turns += u32::from(!opens);
                    let selected = self.model.as_deref().and_then(scenarios::select);
                    if !selected.is_some_and(|(scenario, _)| scenario.refuses_cloud())
                        && let Some(agent) = self.cloud.take()
                    {
                        self.events.emit(DriverEvent::CloudAgent {
                            url: format!("https://example.com/agents/{agent}"),
                        });
                    }
                    let compacting = is_compact_command(&text);
                    if !compacting {
                        self.context =
                            (self.context + TURN_TOKENS).min(FAKE_CONTEXT_WINDOW - 4_000);
                    }
                    let script = if opens {
                        Script::Opening
                    } else if wake {
                        Script::Wake
                    } else if compacting {
                        Script::Compact
                    } else if let Some(action) = github::Action::from_prompt(&text) {
                        Script::GitHubCommand(action)
                    } else {
                        self.script(selected.map(|(scenario, _)| scenario))
                    };
                    let variant = selected.and_then(|(_, variant)| variant);
                    let turn = self.turn(&mut commands, variant, &text, &attachments);
                    match play(turn, script).await {
                        Some(ended) => self.finish(ended),
                        None => break,
                    }
                }
                DriverCommand::Configure(options) => {
                    if self.model != options.model {
                        self.proposed = false;
                    }
                    self.model = options.model;
                }
                DriverCommand::SetInteractionMode(mode) => self.interaction = mode,
                DriverCommand::Interrupt => self.stop_background(),
                DriverCommand::StopSubagent { key } => {
                    stop_detached(&mut self.detached, &self.events, &key);
                }
                DriverCommand::Shutdown => break,
                _ => {}
            }
        }
    }

    fn stop_background(&mut self) {
        for key in self.detached.clone() {
            stop_detached(&mut self.detached, &self.events, &key);
        }
        self.events.emit(DriverEvent::BackgroundTasks(Vec::new()));
    }

    fn script(&mut self, scenario: Option<&'static Scenario>) -> Script {
        match scenario {
            Some(scenario)
                if scenario.proposes_plan()
                    && self.proposed
                    && self.interaction == InteractionMode::Default =>
            {
                self.proposed = false;
                Script::Parser
            }
            Some(scenario) => {
                self.proposed = scenario.proposes_plan();
                Script::Scenario(scenario)
            }
            None if self.interaction == InteractionMode::Plan => Script::RevisedPlan,
            None => Script::Parser,
        }
    }

    fn turn<'a>(
        &'a mut self,
        commands: &'a mut mpsc::UnboundedReceiver<DriverCommand>,
        variant: Option<Variant>,
        prompt: &'a str,
        attachments: &'a [SavedAttachment],
    ) -> Turn<'a> {
        Turn {
            profile: self.profile,
            capabilities: &self.capabilities,
            prompt,
            variant,
            next_model: &mut self.model,
            attachments,
            n: self.turns,
            interaction: &mut self.interaction,
            serial: 0,
            background_command: None,
            active_tool: None,
            subagent: None,
            detached: &mut self.detached,
            context: self.context,
            cwd: &self.cwd,
            mcp: self.mcp.as_ref(),
            github_fixture: self.github_fixture,
            pace: self.pace,
            events: &self.events,
            commands,
        }
    }

    fn finish(&mut self, ended: Ended) {
        self.context = ended.context;
        let reports_usage = self.capabilities.reports_usage;
        if reports_usage {
            self.events
                .emit(DriverEvent::Context(context_report(self.context)));
            let weekly = (62 + self.turns).min(99) as u8;
            self.events
                .emit(DriverEvent::Limits(fake_limits(34, weekly)));
        }
        if self.capabilities.rollback {
            self.events.emit(DriverEvent::TurnCursor {
                native_id: format!("{CURSOR}{}", self.turns),
            });
        }
        let usage = if reports_usage {
            Usage {
                input_tokens: Some(1200),
                output_tokens: Some(180),
                context_tokens: Some(self.context),
                context_window: Some(FAKE_CONTEXT_WINDOW),
                ..Usage::default()
            }
        } else {
            Usage::default()
        };
        self.events.emit(DriverEvent::TurnEnded {
            stop: ended.stop,
            failure: ended.failure,
            usage,
        });
        if let Some(key) = ended.background_command {
            if ended.stop == StopReason::EndTurn {
                self.events.tool_progress(
                    key,
                    exec_body(
                        &self.cwd.to_string_lossy(),
                        scenarios::SERVER_COMMAND,
                        None,
                        from_text("\u{1b}[32mServer ready\u{1b}[0m\n"),
                    ),
                );
            } else {
                self.stop_background();
            }
        }
    }
}
