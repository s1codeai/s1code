mod development;
mod display;
mod orchestration;
mod sandbox;
mod scenarios;

pub fn scenario_names() -> impl Iterator<Item = &'static str> {
    scenarios::SCENARIOS
        .iter()
        .map(|scenario| scenario.name)
        .chain(scenarios::VARIANTS.iter().map(|(id, _, _)| *id))
}

use s1_protocol::context::{ContextFile, ContextKind, ContextReport, ContextSlice, ContextTool};
use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{
    ActionCode, CommandOutput, ItemBody, ItemStatus, Location, PlanEntry, PlanEntryStatus, Question,
};
use s1_protocol::model::Capabilities;
use s1_protocol::permission::{Decision, PermissionMode};
use s1_protocol::task::InteractionMode;
use tokio::sync::mpsc;

use crate::diff::line_diff;
use crate::driver::{
    ApprovalRequest, BoxFuture, DriverCommand, DriverEvent, DriverHandle, LaunchCommand, Provider,
    ProviderStatus, SessionConfig, StartError,
};
use crate::output::from_text;

const PARSER_BEFORE: &str = "pub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('=')?;\n    Some((k, v))\n}\n";
const PARSER_AFTER: &str = "pub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('=')?;\n    Some((k.trim(), v.trim()))\n}\n";
const TEST_OUTPUT: &str = "running 3 tests\ntest parses_plain_pair ... ok\ntest trims_key_and_value ... ok\ntest rejects_missing_equals ... ok\n\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";

const FAKE_CONTEXT_WINDOW: u64 = 200_000;

fn is_compact_command(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("/compact")
}

fn context_tokens(turn: u32) -> u64 {
    (18_400 + u64::from(turn) * 23_600).min(FAKE_CONTEXT_WINDOW - 4_000)
}

fn context_report(used: u64) -> ContextReport {
    let fixed = [
        (ContextKind::SystemPrompt, 6_000),
        (ContextKind::SystemTools, 5_100),
        (ContextKind::McpTools, 4_500),
        (ContextKind::Skills, 2_200),
        (ContextKind::MemoryFiles, 658),
        (ContextKind::McpInstructions, 584),
    ];
    let base: u64 = fixed.iter().map(|(_, tokens)| tokens).sum();
    let mut slices = vec![ContextSlice {
        kind: ContextKind::Messages,
        tokens: used.saturating_sub(base),
    }];
    slices.extend(fixed.map(|(kind, tokens)| ContextSlice { kind, tokens }));
    let buffer = 33_000.min(FAKE_CONTEXT_WINDOW.saturating_sub(used));
    slices.extend([
        ContextSlice {
            kind: ContextKind::AutocompactBuffer,
            tokens: buffer,
        },
        ContextSlice {
            kind: ContextKind::FreeSpace,
            tokens: FAKE_CONTEXT_WINDOW.saturating_sub(used + buffer),
        },
        ContextSlice {
            kind: ContextKind::McpToolsDeferred,
            tokens: 26_400,
        },
    ]);
    ContextReport {
        used: used.max(base),
        window: FAKE_CONTEXT_WINDOW,
        model: None,
        slices,
        mcp_tools: ["read_thread", "send_message", "list_threads"]
            .iter()
            .map(|name| ContextTool {
                name: format!("mcp__s1__{name}"),
                server: Some("s1".into()),
                tokens: 1_500,
                loaded: true,
            })
            .collect(),
        memory_files: vec![
            ContextFile {
                path: "~/.claude/CLAUDE.md".into(),
                tokens: 158,
            },
            ContextFile {
                path: "AGENTS.md".into(),
                tokens: 500,
            },
        ],
        updated_at: 0,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub enum Profile {
    #[default]
    Full,
    Claude,
    Codex,
    Acp,
    Agy,
    Dsh,
    Pi,
    Opencode,
}

impl Profile {
    pub const ALL: [Self; 8] = [
        Self::Full,
        Self::Claude,
        Self::Codex,
        Self::Acp,
        Self::Agy,
        Self::Dsh,
        Self::Pi,
        Self::Opencode,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Full => "fake",
            Self::Claude => "fake-claude",
            Self::Codex => "fake-codex",
            Self::Acp => "fake-acp",
            Self::Agy => "fake-agy",
            Self::Dsh => "fake-dsh",
            Self::Pi => "fake-pi",
            Self::Opencode => "fake-opencode",
        }
    }

    fn capabilities(self) -> Capabilities {
        use s1_protocol::attachment::AttachmentKind::Image;
        let mut caps = Capabilities::native();
        match self {
            Self::Full | Self::Claude => {}
            Self::Codex => caps.auto_compact = false,
            Self::Acp | Self::Dsh => {
                caps.plan = false;
                caps.steer = false;
                caps.questions = false;
                caps.permission_modes = vec![
                    PermissionMode::ApprovalRequired,
                    PermissionMode::AutoAcceptEdits,
                    PermissionMode::Auto,
                    PermissionMode::FullAccess,
                ];
                caps.attachments.clear();
                caps.reports_usage = false;
                caps.rollback = false;
                caps.compact = false;
                caps.auto_compact = false;
            }
            Self::Agy => {
                caps.plan = false;
                caps.steer = false;
                caps.questions = false;
                caps.permission_modes = vec![
                    PermissionMode::ApprovalRequired,
                    PermissionMode::AutoAcceptEdits,
                    PermissionMode::Auto,
                ];
                caps.attachments.clear();
                caps.reports_usage = false;
                caps.rollback = false;
                caps.auto_compact = false;
            }
            Self::Pi => {
                caps.plan = false;
                caps.questions = false;
                caps.permission_modes
                    .retain(|mode| *mode != PermissionMode::Auto);
                caps.attachments = vec![Image];
                caps.reports_usage = false;
                caps.rollback = false;
                caps.compact = false;
                caps.auto_compact = false;
            }
            Self::Opencode => {
                caps.questions = false;
                caps.rollback = false;
                caps.compact = false;
                caps.auto_compact = false;
            }
        }
        caps
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FakeProvider {
    profile: Profile,
    pace: Duration,
}

impl FakeProvider {
    pub fn with_profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }

    pub fn new(pace: Duration) -> Self {
        Self {
            pace,
            ..Self::default()
        }
    }
}

fn fake_catalog() -> s1_protocol::model::ProviderCatalog {
    use s1_protocol::model::{ProviderSkill, SkillScope, SlashCommand, SlashCommandInput};
    s1_protocol::model::ProviderCatalog {
        slash_commands: vec![SlashCommand {
            name: "compact".into(),
            description: Some("Summarize the conversation and reduce context usage".into()),
            input: Some(SlashCommandInput {
                hint: "<instructions>".into(),
            }),
        }],
        skills: vec![ProviderSkill {
            name: "review".into(),
            description: Some("Review the working tree".into()),
            scope: Some(SkillScope::Project),
            invoke: "/review".into(),
        }],
    }
}

impl Provider for FakeProvider {
    fn capabilities(&self) -> Capabilities {
        self.profile.capabilities()
    }
    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let pace = self.pace;
        let profile = self.profile;
        Box::pin(async move {
            if config
                .env
                .get("S1_FAKE_START_FAILURE")
                .is_some_and(|v| v == "1")
            {
                return Err(StartError::Failed("Simulated startup failure".into()));
            }
            Ok(spawn_session(config, pace, profile))
        })
    }

    fn text_model(&self) -> Option<&'static str> {
        Some("fake-text")
    }

    fn generate(
        &self,
        request: crate::TextRequest,
    ) -> BoxFuture<Result<serde_json::Value, crate::TextError>> {
        if request.schema["properties"]["branch"].is_object() {
            return Box::pin(async { Ok(serde_json::json!({ "branch": "fix-parser" })) });
        }
        if request.schema["properties"]["message"].is_object() {
            return Box::pin(async {
                Ok(serde_json::json!({ "message": "Update selected files" }))
            });
        }
        let title = if request.prompt.contains("The previous title was") {
            "Regenerated Title"
        } else {
            "Generated Title"
        };
        Box::pin(async move { Ok(serde_json::json!({ "title": title, "needsRefinement": false })) })
    }

    fn workspace_catalog(
        &self,
        _command: LaunchCommand,
        _cwd: PathBuf,
    ) -> BoxFuture<Option<s1_protocol::model::ProviderCatalog>> {
        Box::pin(async { Some(fake_catalog()) })
    }
    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async {
            ProviderStatus {
                version_unsupported: false,
                account: Default::default(),
                installed: true,
                version: None,
                authenticated: Some(true),
                models: scenario_names()
                    .map(|id| s1_protocol::model::ModelInfo {
                        is_default: id == "parser",
                        ..s1_protocol::model::ModelInfo::new(id, id)
                    })
                    .collect(),
                limits: Some(fake_limits(34, 62)),
            }
        })
    }
}

fn fake_limits(five_hour: u8, weekly: u8) -> s1_protocol::model::UsageLimits {
    use s1_protocol::model::{LimitWindow, LimitWindowKind, now_ms};
    let now = now_ms();
    s1_protocol::model::UsageLimits {
        plan: Some("max".into()),
        windows: vec![
            LimitWindow {
                kind: LimitWindowKind::FiveHour,
                used_percent: five_hour,
                resets_at: Some(now + 2 * 3_600_000 + 10 * 60_000),
            },
            LimitWindow {
                kind: LimitWindowKind::Weekly,
                used_percent: weekly,
                resets_at: Some(now + 4 * 86_400_000),
            },
        ],
        updated_at: now,
    }
}

enum Stop {
    End(StopReason),
    Failure(s1_protocol::item::SystemCode, &'static str),
    Exit,
    Interrupted,
    Shutdown,
}

struct Turn<'a> {
    profile: Profile,
    capabilities: &'a Capabilities,
    prompt: &'a str,
    variant: Option<&'static str>,
    next_model: &'a mut Option<String>,
    attachments: &'a [crate::SavedAttachment],
    n: u32,
    interaction: &'a mut InteractionMode,
    serial: u32,
    active_tool: Option<(String, ItemBody)>,
    subagent: Option<String>,
    context: u64,
    cwd: &'a Path,
    mcp: Option<&'a crate::driver::McpServerConfig>,
    pace: Duration,
    tx: &'a mpsc::UnboundedSender<DriverEvent>,
    rx: &'a mut mpsc::UnboundedReceiver<DriverCommand>,
}

impl Turn<'_> {
    async fn command_input(&mut self) -> Option<DriverCommand> {
        loop {
            match self.rx.recv().await {
                Some(DriverCommand::SetInteractionMode(mode)) => *self.interaction = mode,
                Some(DriverCommand::Configure(options)) => *self.next_model = options.model,
                other => return other,
            }
        }
    }

    fn key(&mut self, prefix: &str) -> String {
        self.serial += 1;
        format!("{prefix}-{}-{}", self.n, self.serial)
    }

    fn emit(&self, event: DriverEvent) {
        let event = match &self.subagent {
            Some(key) => DriverEvent::subagent(key, event),
            None => event,
        };
        let _ = self.tx.send(event);
    }

    async fn pause(&mut self) -> Result<(), Stop> {
        self.pause_for(self.pace).await
    }

    async fn pause_for(&mut self, duration: Duration) -> Result<(), Stop> {
        let pace = if self.pace.is_zero() {
            Duration::ZERO
        } else {
            duration
        };
        let delay = async move {
            if pace.is_zero() {
                tokio::task::yield_now().await;
            } else {
                tokio::time::sleep(pace).await;
            }
        };
        tokio::pin!(delay);
        loop {
            tokio::select! {
                biased;
                _ = &mut delay => return Ok(()),
                command = self.command_input() => match command {
                    None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                    Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                    Some(DriverCommand::Prompt { text, attachments, .. }) => {
                        self.emit(DriverEvent::SteerRejected { text, attachments });
                    }
                    Some(_) => {}
                },
            }
        }
    }

    async fn text(&mut self, key: &str, channel: DeltaChannel, parts: &[&str]) -> Result<(), Stop> {
        for part in parts {
            self.emit(DriverEvent::Text {
                key: key.to_owned(),
                channel,
                delta: (*part).to_owned(),
            });
            self.pause().await?;
        }
        self.emit(DriverEvent::TextDone {
            key: key.to_owned(),
            channel,
            text: Some(parts.concat()),
        });
        Ok(())
    }

    fn plan(&self, done: usize) {
        self.progress(
            &["Read the parser", "Fix parse_line", "Run the tests"],
            done,
        );
    }

    fn progress(&self, tasks: &[&str], done: usize) {
        let entries = tasks
            .iter()
            .enumerate()
            .map(|(i, content)| PlanEntry {
                content: (*content).to_owned(),
                status: if i < done {
                    PlanEntryStatus::Completed
                } else if i == done {
                    PlanEntryStatus::InProgress
                } else {
                    PlanEntryStatus::Pending
                },
            })
            .collect();
        self.emit(DriverEvent::Plan { entries });
    }

    async fn compact(&mut self) -> Result<(), Stop> {
        self.pause().await?;
        self.context = (self.context / 4).max(context_tokens(0) / 2);
        let key = self.key("compact");
        self.tool(
            &key,
            ItemStatus::Completed,
            ItemBody::Generic {
                viewed_image_path: None,
                action: ActionCode::Call,
                tool: "context_compaction".into(),
                target: None,
                result: None,
            },
            true,
        );
        Ok(())
    }

    fn tool(&mut self, key: &str, status: ItemStatus, body: ItemBody, urgent: bool) {
        self.active_tool = (!status.is_terminal()).then(|| (key.to_owned(), body.clone()));
        self.emit(DriverEvent::Tool {
            key: key.to_owned(),
            status,
            body,
            urgent,
        });
    }

    fn path(&self, relative: &str) -> String {
        self.cwd.join(relative).display().to_string()
    }

    fn exec(
        &self,
        output: CommandOutput,
        exit_code: Option<i32>,
        duration_ms: Option<u64>,
    ) -> ItemBody {
        ItemBody::ExecCommand {
            command: "cargo test".into(),
            cwd: Some(self.cwd.display().to_string()),
            exit_code,
            duration_ms,
            output,
        }
    }

    async fn approval(
        &mut self,
        key: &str,
        action: ActionCode,
        title: &str,
        path: Option<String>,
        always_ask: bool,
    ) -> Result<Decision, Stop> {
        let request_key = self.key("approval");
        self.emit(DriverEvent::Approval(ApprovalRequest {
            request_key: request_key.clone(),
            tool_key: Some(key.into()),
            action,
            title: Some(title.into()),
            command: (action == ActionCode::Execute).then(|| title.into()),
            path,
            cwd: Some(self.cwd.display().to_string()),
            offers_session: s1_protocol::permission::SessionScope::for_request(action, Some(title))
                .is_some(),
            session_covers_kind: false,
            always_ask,
        }));
        loop {
            match self.command_input().await {
                None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                Some(DriverCommand::Answer {
                    request_key: key,
                    decision,
                }) if key == request_key => return Ok(decision),
                Some(DriverCommand::Prompt {
                    text, attachments, ..
                }) => {
                    self.emit(DriverEvent::SteerRejected { text, attachments });
                }
                Some(_) => {}
            }
        }
    }

    async fn ask(&mut self, question: &str) -> Result<(), Stop> {
        self.questions(vec![Question {
            id: question.into(),
            header: "Question".into(),
            question: question.into(),
            options: Vec::new(),
            multi_select: false,
        }])
        .await
    }

    async fn questions(&mut self, questions: Vec<Question>) -> Result<(), Stop> {
        if !self.capabilities.questions {
            return Ok(());
        }
        let request_key = self.key("question");
        self.emit(DriverEvent::Question {
            request_key: request_key.clone(),
            tool_key: None,
            questions,
        });
        let answer = loop {
            match self.command_input().await {
                None | Some(DriverCommand::Shutdown) => return Err(Stop::Shutdown),
                Some(DriverCommand::Interrupt) => return Err(Stop::Interrupted),
                Some(DriverCommand::AnswerQuestion {
                    request_key: key,
                    answers,
                }) if key == request_key => {
                    break answers
                        .into_values()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(", ");
                }
                Some(DriverCommand::Prompt {
                    text, attachments, ..
                }) => self.emit(DriverEvent::SteerRejected { text, attachments }),
                Some(_) => {}
            }
        };
        let reply = format!("Answer: {answer}");
        self.text(
            &format!("answer-{}", self.n),
            DeltaChannel::Message,
            &[&reply],
        )
        .await
    }

    async fn run(&mut self) -> Result<(), Stop> {
        let n = self.n;
        self.text(
            &format!("think-{n}"),
            DeltaChannel::Thought,
            &["Let me look at ", "the parser and its tests first."],
        )
        .await?;
        self.plan(0);
        let read_key = format!("read-{n}");
        let read = ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::Read,
            target: self.path("src/parser.rs"),
            locations: vec![Location {
                path: self.path("src/parser.rs"),
                line: None,
            }],
            lines: Some(4),
            matches: None,
            files: None,
            preview: Some(PARSER_BEFORE.into()),
        };
        self.tool(&read_key, ItemStatus::Running, read.clone(), true);
        self.pause().await?;
        self.tool(&read_key, ItemStatus::Completed, read, true);
        let search_key = format!("search-{n}");
        let search = ItemBody::ReadSearch {
            viewed_image_path: None,
            action: ActionCode::Search,
            target: "parse_line".into(),
            locations: vec![
                Location {
                    path: self.path("src/parser.rs"),
                    line: Some(1),
                },
                Location {
                    path: self.path("tests/parser.rs"),
                    line: Some(4),
                },
            ],
            lines: None,
            matches: Some(2),
            files: Some(2),
            preview: Some("src/parser.rs:1\ntests/parser.rs:4".into()),
        };
        self.tool(&search_key, ItemStatus::Running, search.clone(), true);
        self.pause().await?;
        self.tool(&search_key, ItemStatus::Completed, search, true);
        self.plan(1);
        self.text(
            &format!("explain-{n}"),
            DeltaChannel::Message,
            &[
                "The test expects ",
                "keys and values to be trimmed, ",
                "but `parse_line` returns them raw. ",
            ],
        )
        .await?;
        let diff = line_diff(PARSER_BEFORE, PARSER_AFTER);
        let edit_key = format!("edit-{n}");
        let edit = ItemBody::EditDiff {
            action: ActionCode::Edit,
            path: self.path("src/parser.rs"),
            new_path: None,
            added: diff.added,
            removed: diff.removed,
            hunks: diff.hunks,
        };
        self.tool(&edit_key, ItemStatus::Running, edit.clone(), true);
        self.pause().await?;
        self.tool(&edit_key, ItemStatus::Completed, edit, true);
        self.plan(2);
        let exec_key = format!("exec-{n}");
        self.tool(
            &exec_key,
            ItemStatus::Pending,
            self.exec(CommandOutput::default(), None, None),
            true,
        );
        match self
            .approval(&exec_key, ActionCode::Execute, "cargo test", None, false)
            .await?
        {
            Decision::Deny => {
                self.tool(
                    &exec_key,
                    ItemStatus::Cancelled,
                    self.exec(CommandOutput::default(), None, None),
                    true,
                );
                self.text(
                    &format!("final-{n}"),
                    DeltaChannel::Message,
                    &["I left the tests unrun because the command was denied."],
                )
                .await?;
            }
            _ => {
                self.tool(
                    &exec_key,
                    ItemStatus::Running,
                    self.exec(from_text("running 3 tests\n"), None, None),
                    false,
                );
                self.pause().await?;
                self.tool(
                    &exec_key,
                    ItemStatus::Completed,
                    self.exec(from_text(TEST_OUTPUT), Some(0), Some(840)),
                    true,
                );
                self.plan(3);
                self.text(
                    &format!("final-{n}"),
                    DeltaChannel::Message,
                    &[
                        "Fixed. `parse_line` now trims ",
                        "both sides of the `=`, and all ",
                        "3 parser tests pass.\n\n",
                        "- `src/parser.rs`: trim key and value\n",
                    ],
                )
                .await?;
            }
        }
        Ok(())
    }
}

const FAKE_CURSOR: &str = "fake-turn-";

static FAKE_SESSIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn spawn_session(config: SessionConfig, pace: Duration, profile: Profile) -> DriverHandle {
    let (commands, mut rx) = mpsc::unbounded_channel();
    let (tx, events) = mpsc::unbounded_channel();
    let cwd: PathBuf = config.cwd.clone();
    let native_id = config.resume.clone().unwrap_or_else(|| {
        let session = FAKE_SESSIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("fake-{}-{session}", config.thread_key)
    });
    tokio::spawn(async move {
        let _ = tx.send(DriverEvent::Ready { native_id });
        let capabilities = profile.capabilities();
        let mut model = config.model;
        let mut proposed = false;
        let mut n = config
            .resume
            .as_ref()
            .and(config.resume_at.as_deref())
            .and_then(|cursor| cursor.strip_prefix(FAKE_CURSOR))
            .and_then(|turn| turn.parse().ok())
            .unwrap_or(0u32);
        let mut context = context_tokens(0);
        let mut interaction = config.interaction_mode;
        while let Some(command) = rx.recv().await {
            match command {
                DriverCommand::Prompt {
                    text,
                    attachments,
                    wake,
                } => {
                    n += 1;
                    let compacting = is_compact_command(&text);
                    if !compacting {
                        context = (context + 23_600).min(FAKE_CONTEXT_WINDOW - 4_000);
                    }
                    let selected = model.as_deref().and_then(scenarios::select);
                    let mut turn = Turn {
                        next_model: &mut model,
                        variant: selected.and_then(|(_, variant)| variant),
                        profile,
                        capabilities: &capabilities,
                        n,
                        serial: 0,
                        active_tool: None,
                        subagent: None,
                        interaction: &mut interaction,
                        context,
                        prompt: &text,
                        attachments: &attachments,
                        cwd: &cwd,
                        mcp: config.mcp.as_ref(),
                        pace,
                        tx: &tx,
                        rx: &mut rx,
                    };
                    let outcome = match selected {
                        _ if wake => turn.wake().await,
                        _ if compacting => turn.compact().await,
                        Some((scene, _))
                            if scene.name == "plan"
                                && proposed
                                && *turn.interaction == InteractionMode::Default =>
                        {
                            proposed = false;
                            turn.run().await
                        }
                        Some((scene, _)) => {
                            proposed = scene.name == "plan";
                            turn.play(scene).await
                        }
                        None if *turn.interaction == InteractionMode::Plan => {
                            turn.revised_plan().await
                        }
                        None => turn.run().await,
                    };
                    let (stop, failure) = match outcome {
                        Ok(()) => (StopReason::EndTurn, None),
                        Err(Stop::End(stop)) => (stop, None),
                        Err(Stop::Failure(code, detail)) => {
                            (StopReason::Failed, Some((code, detail.into())))
                        }
                        Err(Stop::Exit) => {
                            turn.emit(DriverEvent::Exited {
                                detail: "Simulated process exit".into(),
                            });
                            break;
                        }
                        Err(Stop::Interrupted) => {
                            if let Some((key, body)) = turn.active_tool.take() {
                                turn.tool(&key, ItemStatus::Cancelled, body, true);
                            }
                            (StopReason::Cancelled, None)
                        }
                        Err(Stop::Shutdown) => break,
                    };
                    context = turn.context;
                    if capabilities.reports_usage {
                        let _ = tx.send(DriverEvent::Context(context_report(turn.context)));
                        let weekly = (62 + n).min(99) as u8;
                        let _ = tx.send(DriverEvent::Limits(fake_limits(34, weekly)));
                    }
                    if capabilities.rollback {
                        let _ = tx.send(DriverEvent::TurnCursor {
                            native_id: format!("{FAKE_CURSOR}{n}"),
                        });
                    }
                    let _ = tx.send(DriverEvent::TurnEnded {
                        stop,
                        failure,
                        usage: if !capabilities.reports_usage {
                            Usage::default()
                        } else {
                            Usage {
                                input_tokens: Some(1200),
                                output_tokens: Some(180),
                                context_tokens: Some(turn.context),
                                context_window: Some(FAKE_CONTEXT_WINDOW),
                                ..Usage::default()
                            }
                        },
                    });
                }
                DriverCommand::Configure(options) => {
                    if model != options.model {
                        proposed = false;
                    }
                    model = options.model;
                }
                DriverCommand::SetInteractionMode(mode) => interaction = mode,
                DriverCommand::Shutdown => break,
                _ => {}
            }
        }
    });
    DriverHandle { commands, events }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_env::Env;

    #[tokio::test]
    async fn selected_model_drives_an_arbitrary_message() {
        let provider = FakeProvider::default();
        let models = provider.probe(LaunchCommand::default()).await.models;
        assert!(models.iter().any(|model| model.model_id == "profile"));
        let mut cfg = config();
        cfg.model = Some("profile".into());
        let mut session = provider.start(cfg).await.unwrap();
        session.send(DriverCommand::prompt("/exit is ordinary user text"));
        while let Some(event) = session.events.recv().await {
            if let DriverEvent::TextDone {
                text: Some(text), ..
            } = event
            {
                assert!(text.contains("capabilities"));
                return;
            }
        }
        panic!("profile response missing");
    }

    #[tokio::test]
    async fn profiles_report_their_active_declaration() {
        for profile in Profile::ALL {
            let provider = FakeProvider::default().with_profile(profile);
            let mut handle = provider.start(for_model("profile")).await.unwrap();
            handle.send(DriverCommand::prompt("Run this example"));
            let mut reported = None;
            while let Some(event) = handle.events.recv().await {
                match event {
                    DriverEvent::TextDone {
                        text: Some(text), ..
                    } => reported = Some(serde_json::from_str::<serde_json::Value>(&text).unwrap()),
                    DriverEvent::TurnEnded { usage, .. } => {
                        assert_eq!(
                            usage.input_tokens.is_some(),
                            provider.capabilities().reports_usage
                        );
                        break;
                    }
                    _ => {}
                }
            }
            assert_eq!(
                reported,
                Some(
                    serde_json::json!({ "profile": profile.id(), "capabilities": provider.capabilities() })
                )
            );
        }
    }

    fn for_model(id: &str) -> SessionConfig {
        SessionConfig {
            model: Some(id.into()),
            ..config()
        }
    }

    fn config() -> SessionConfig {
        SessionConfig {
            thread_key: "thr_1".into(),
            cwd: PathBuf::from("/work/sandbox"),
            env: Env::new(),
            program: String::new(),
            args: Vec::new(),
            effort: None,
            service_tier: None,
            mode: s1_protocol::permission::PermissionMode::ApprovalRequired,
            resume: None,
            resume_at: None,
            model: None,
            title: None,
            client_name: "test".into(),
            client_version: "0".into(),
            mcp: None,
            instructions: Vec::new(),
            interaction_mode: Default::default(),
            auto_compact: true,
        }
    }

    #[tokio::test]
    async fn startup_fault_precedes_ready() {
        let mut config = config();
        config
            .env
            .insert("S1_FAKE_START_FAILURE".into(), "1".into());
        assert!(matches!(
            FakeProvider::default().start(config).await,
            Err(StartError::Failed(_))
        ));
    }

    #[tokio::test]
    async fn catalog_scripts_settle_each_item_and_end_as_advertised() {
        use std::collections::{HashMap, HashSet};
        for model in scenario_names() {
            let (scenario, _) = scenarios::select(model).unwrap();
            let mut handle = FakeProvider::default()
                .start(for_model(model))
                .await
                .unwrap();
            assert!(matches!(
                handle.events.recv().await,
                Some(DriverEvent::Ready { .. })
            ));
            handle.send(DriverCommand::prompt("Test this model"));
            let mut items = HashMap::new();
            let mut streams = HashMap::<String, String>::new();
            let mut actions = HashSet::new();
            let mut awaiting = HashSet::new();
            let mut rejected = false;
            loop {
                let event = tokio::time::timeout(Duration::from_secs(5), handle.events.recv())
                    .await
                    .unwrap_or_else(|_| panic!("{} stalled", scenario.name))
                    .unwrap();
                let event = match event {
                    DriverEvent::Subagent {
                        update: crate::SubagentUpdate::Event(inner),
                        ..
                    } if !matches!(*inner, DriverEvent::TurnEnded { .. }) => *inner,
                    DriverEvent::Subagent { .. } => continue,
                    other => other,
                };
                match event {
                    DriverEvent::Tool { key, status, .. } => {
                        let last: Option<ItemStatus> = items.insert(key, status);
                        assert!(!last.is_some_and(|s| s.is_terminal()), "{}", scenario.name);
                    }
                    DriverEvent::Text { key, delta, .. } => {
                        streams.entry(key).or_default().push_str(&delta)
                    }
                    DriverEvent::TextDone { key, text, .. } => {
                        if let Some(streamed) = streams.remove(&key) {
                            assert_eq!(Some(streamed), text);
                        } else if scenario.name == "steer" {
                            handle.send(DriverCommand::prompt("Check the tests"));
                        }
                    }
                    DriverEvent::Question {
                        request_key,
                        questions,
                        ..
                    } => {
                        if scenario.name == "withdraw" {
                            awaiting.insert(request_key);
                        } else {
                            handle.send(DriverCommand::prompt("Save for later"));
                            handle.send(DriverCommand::AnswerQuestion {
                                request_key,
                                answers: questions
                                    .into_iter()
                                    .map(|q| (q.id, vec!["Whitespace".into()]))
                                    .collect(),
                            });
                        }
                    }
                    DriverEvent::Approval(req) => {
                        assert_eq!(
                            items.get(req.tool_key.as_ref().unwrap()),
                            Some(&ItemStatus::Pending)
                        );
                        assert!(actions.insert(req.action));
                        if scenario.name == "withdraw" {
                            awaiting.insert(req.request_key);
                        } else {
                            let decision = match req.action {
                                ActionCode::Delete => Decision::Deny,
                                ActionCode::Call => Decision::AllowSession,
                                _ => Decision::AllowOnce,
                            };
                            handle.send(DriverCommand::Answer {
                                request_key: req.request_key,
                                decision,
                            });
                        }
                    }
                    DriverEvent::QuestionWithdrawn { request_key }
                    | DriverEvent::ApprovalWithdrawn { request_key } => {
                        assert!(awaiting.remove(&request_key))
                    }
                    DriverEvent::SteerRejected { text, .. } => {
                        assert_eq!(text, "Save for later");
                        rejected = true;
                    }
                    DriverEvent::TurnEnded {
                        stop,
                        failure,
                        usage,
                    } => {
                        let expected = match scenario.name {
                            "error" | "rate-limit" | "auth" => StopReason::Failed,
                            "max-requests" => StopReason::MaxTurnRequests,
                            "max-tokens" => StopReason::MaxTokens,
                            "refusal" => StopReason::Refusal,
                            "exit" => panic!("exit must terminate the session"),
                            _ => StopReason::EndTurn,
                        };
                        assert_eq!(stop, expected, "{}", scenario.name);
                        assert_eq!(failure.is_some(), stop == StopReason::Failed);
                        if scenario.name == "stress" {
                            assert!(items.len() >= 120);
                            assert_eq!(usage.context_tokens, Some(FAKE_CONTEXT_WINDOW - 512));
                        }
                        break;
                    }
                    DriverEvent::Exited { .. } => {
                        assert_eq!(scenario.name, "exit");
                        break;
                    }
                    _ => {}
                }
            }
            assert!(streams.is_empty() && awaiting.is_empty());
            assert!(items.values().all(|s| s.is_terminal()), "{}", scenario.name);
            if scenario.name == "approvals" {
                assert_eq!(actions.len(), 11);
                assert!(items.values().any(|s| *s == ItemStatus::Cancelled));
            }
            if matches!(scenario.name, "question" | "tour") {
                assert!(rejected);
            }
        }
    }

    #[tokio::test]
    async fn changing_interaction_mode_changes_the_next_ordinary_turn() {
        let mut config = config();
        config.interaction_mode = InteractionMode::Plan;
        let mut handle = FakeProvider::default().start(config).await.unwrap();
        handle.events.recv().await.unwrap();
        handle.send(DriverCommand::prompt("Fix the parser"));
        let mut proposed = false;
        loop {
            match handle.events.recv().await.unwrap() {
                DriverEvent::Tool {
                    body: ItemBody::ProposedPlan { .. },
                    ..
                } => proposed = true,
                DriverEvent::TurnEnded { .. } => break,
                DriverEvent::Approval(_) => panic!("unexpected approval in plan mode"),
                _ => {}
            }
        }
        assert!(proposed);
        handle.send(DriverCommand::SetInteractionMode(InteractionMode::Default));
        handle.send(DriverCommand::prompt("Fix the parser"));
        assert!(matches!(
            handle.events.recv().await,
            Some(DriverEvent::Text {
                channel: DeltaChannel::Thought,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn scripted_turn_asks_once_and_finishes() {
        let mut handle = FakeProvider::default().start(config()).await.unwrap();
        let Some(DriverEvent::Ready { native_id }) = handle.events.recv().await else {
            panic!("the session reports ready first");
        };
        assert!(native_id.starts_with("fake-thr_1-"));
        handle.send(DriverCommand::prompt("go"));
        let mut kinds = Vec::new();
        loop {
            let event = handle.events.recv().await.unwrap();
            if let DriverEvent::Approval(request) = &event {
                assert_eq!(request.command.as_deref(), Some("cargo test"));
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: Decision::AllowOnce,
                });
            }
            if let DriverEvent::TurnEnded { usage, .. } = &event {
                assert_eq!(usage.context_window, Some(FAKE_CONTEXT_WINDOW));
                assert_eq!(usage.context_tokens, Some(context_tokens(1)));
            }
            let done = matches!(event, DriverEvent::TurnEnded { .. });
            if let DriverEvent::Tool { body, status, .. } = &event {
                kinds.push((body.kind(), *status));
            }
            if done {
                break;
            }
        }
        assert!(kinds.contains(&("exec_command".to_owned(), ItemStatus::Completed)));
        assert!(kinds.contains(&("edit_diff".to_owned(), ItemStatus::Completed)));
    }

    #[tokio::test]
    async fn interrupt_settles_the_tool_waiting_for_approval() {
        let mut handle = FakeProvider::default()
            .start(for_model("approvals"))
            .await
            .unwrap();
        handle.send(DriverCommand::prompt("approvals"));
        let key = loop {
            if let DriverEvent::Approval(request) = handle.events.recv().await.unwrap() {
                break request.tool_key.unwrap();
            }
        };
        handle.send(DriverCommand::Interrupt);
        assert!(
            matches!(handle.events.recv().await, Some(DriverEvent::Tool { key: cancelled, status: ItemStatus::Cancelled, .. }) if cancelled == key)
        );
        assert!(matches!(
            handle.events.recv().await,
            Some(DriverEvent::Context(_))
        ));
        assert!(matches!(
            handle.events.recv().await,
            Some(DriverEvent::Limits(_))
        ));
        assert!(matches!(
            handle.events.recv().await,
            Some(DriverEvent::TurnCursor { native_id }) if native_id == "fake-turn-1"
        ));
        assert!(matches!(
            handle.events.recv().await,
            Some(DriverEvent::TurnEnded {
                stop: StopReason::Cancelled,
                ..
            })
        ));
    }
}
