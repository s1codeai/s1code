#[path = "project_lead/scenarios.rs"]
mod scenarios;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_daemon::agent::launcher::Launcher;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::store::Store;
use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::ids::{ClientMsgId, PostId, ThreadId, TurnId};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
use s1_protocol::model::{AgentKind, Capabilities, ModelInfo, now_ms};
use s1_protocol::model_selection::ModelSelection;
use s1_protocol::ops::{
    MessageSend, MessageSendParams, RunCancel, ThreadCreateParams, ThreadRef, WorkstreamBriefWrite,
    WorkstreamCreate, WorkstreamFeedGet, WorkstreamPostEdit, WorkstreamRoutinesGet,
    WorkstreamTaskEdit, WorkstreamTasksGet, WorkstreamUpdate,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::platform::canonicalize;
use s1_protocol::rpc::{Op, Request};
use s1_protocol::workstream::ask::AskAbout;
use s1_protocol::workstream::feed::{FEED_PAGE, FeedParams, PostEdit, PostEditParams};
use s1_protocol::workstream::folder::BriefWriteParams;
use s1_protocol::workstream::task::{
    ProjectTask, TaskEdit, TaskEditParams, TaskGroup, TaskStage, TasksParams, conditions,
};
use s1_protocol::workstream::{
    InterfaceLanguage, WorkstreamChange, WorkstreamCreateParams, WorkstreamLook,
    WorkstreamUpdateParams,
};
use s1_provider::shell_env::{fix_path, inherited};
use s1_provider::{
    AgentRegistry, AgentSpec, BoxFuture, DriverCommand, DriverEvent, DriverHandle, EventSink,
    LaunchCommand, McpServerConfig, Provider, ProviderStatus, SessionConfig, StartError,
};
use serde_json::json;

use scenarios::{SCENARIOS, Scenario};

const STEP_LIMIT: Duration = Duration::from_secs(420);

#[derive(Clone, Copy)]
pub enum Child {
    Done {
        files: &'static [(&'static str, &'static str)],
        text: &'static str,
    },
    Stuck {
        needs: &'static str,
    },
    Working,
}

pub enum Step {
    Say(&'static str),
    Opening,
    Choose,
    StartIdea,
    Results,
    Silence,
}

#[derive(Debug, Default)]
pub struct Beat {
    pub children: usize,
    pub tasks: Vec<ProjectTask>,
    pub child_turns: usize,
    pub briefs: Vec<String>,
    pub ordered: usize,
    pub weights: Vec<String>,
    pub raises: usize,
    pub edits: usize,
    pub commands: Vec<String>,
    pub tools: Vec<String>,
    pub reply: String,
    pub last_words: String,
    pub replies: usize,
    pub asked: bool,
    pub questions: Vec<Vec<String>>,
    pub seconds: u64,
}

pub struct Facts {
    pub beats: Vec<Beat>,
    pub goal: Option<String>,
    pub readme: String,
    pub brief: String,
    pub memory: String,
    pub routines: usize,
    pub library: Vec<String>,
}

impl Facts {
    pub fn at(&self, index: usize) -> &Beat {
        &self.beats[index]
    }
}

#[derive(Clone)]
struct Hand {
    events: EventSink,
    tools: Option<McpServerConfig>,
    conditions: usize,
}

struct Waiting {
    hand: Hand,
    cwd: PathBuf,
    child: Child,
}

impl Hand {
    async fn report(&self, mut report: serde_json::Value, met: bool, proof: &str) {
        let checks: Vec<_> = (1..=self.conditions)
            .map(|n| json!({ "n": n, "met": met, "proof": proof }))
            .collect();
        report["checks"] = json!(checks);
        if let Some(tools) = &self.tools {
            let sent = reqwest::Client::new()
                .post(&tools.url)
                .header("authorization", &tools.authorization)
                .header("accept", "application/json, text/event-stream")
                .json(&json!({
                    "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": { "name": "project_report", "arguments": report }
                }))
                .send()
                .await
                .unwrap();
            assert!(sent.status().is_success(), "{sent:?}");
        }
    }

    fn end(&self, text: &str) {
        self.events.text("reply", DeltaChannel::Message, text);
        self.events
            .text_done("reply", DeltaChannel::Message, Some(text.to_owned()));
        ended(&self.events, StopReason::EndTurn);
    }

    async fn review(&self, cwd: &Path) {
        let done = Command::new("git")
            .current_dir(cwd)
            .args(["log", "-1", "--format=%s"])
            .output()
            .unwrap();
        let met = String::from_utf8_lossy(&done.stdout).contains("requested work");
        let proof = match met {
            true => "Ran it, it holds.",
            false => "The branch holds no change, there is nothing to check.",
        };
        self.report(json!({ "outcome": "done" }), met, proof).await;
        self.end("Checked.");
    }
}

#[derive(Default)]
struct Script {
    children: &'static [Child],
    started: Vec<String>,
    waiting: Vec<Waiting>,
    briefs: Vec<String>,
}

#[derive(Clone, Default)]
struct StandIn(Arc<Mutex<Script>>);

impl StandIn {
    fn prompted(&self, chat: &str, cwd: &Path, brief: &str, hand: Hand) {
        let mut script = self.0.lock().unwrap();
        script.briefs.push(brief.to_owned());
        let at = match script.started.iter().position(|known| known == chat) {
            Some(at) => at,
            None => {
                script.started.push(chat.to_owned());
                script.started.len() - 1
            }
        };
        let last = script.children.len().saturating_sub(1);
        if let Some(child) = script.children.get(at.min(last)).copied() {
            script.waiting.push(Waiting {
                hand,
                cwd: cwd.to_owned(),
                child,
            });
        }
    }

    async fn release(&self) {
        let waiting = std::mem::take(&mut self.0.lock().unwrap().waiting);
        for Waiting { hand, cwd, child } in waiting {
            match child {
                Child::Working => {}
                Child::Stuck { needs } => {
                    let report = json!({ "outcome": "stuck", "needs": needs });
                    hand.report(report, false, needs).await;
                    hand.end(needs);
                }
                Child::Done { files, text } => {
                    for (path, body) in files {
                        std::fs::write(cwd.join(path), body).unwrap();
                    }
                    if !files.is_empty() && changed(&cwd) {
                        git(&cwd, &["add", "-A"]);
                        git(&cwd, &["commit", "-qm", "Do the requested work"]);
                    }
                    let report = json!({ "outcome": "done", "summary": text });
                    hand.report(report, true, text).await;
                    hand.end(text);
                }
            }
        }
    }

    fn briefs(&self) -> Vec<String> {
        self.0.lock().unwrap().briefs.clone()
    }
}

fn ended(events: &EventSink, stop: StopReason) {
    events.emit(DriverEvent::TurnEnded {
        stop,
        failure: None,
        usage: Usage::default(),
    });
}

impl Provider for StandIn {
    fn capabilities(&self) -> Capabilities {
        Capabilities::of(AgentKind::Fake)
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let stand_in = self.clone();
        Box::pin(async move {
            let (handle, events, mut commands) = DriverHandle::channel();
            tokio::spawn(async move {
                events.ready(&config.thread_key);
                let reviews = config
                    .instructions
                    .iter()
                    .any(|part| format!("{part:?}").contains("You check one task of a Project"));
                while let Some(command) = commands.recv().await {
                    match command {
                        DriverCommand::Prompt(prompt) => {
                            let hand = Hand {
                                events: events.clone(),
                                tools: config.mcp.clone(),
                                conditions: conditions(&prompt.text).len(),
                            };
                            if reviews {
                                hand.review(&config.cwd).await;
                            } else {
                                stand_in.prompted(
                                    &config.thread_key,
                                    &config.cwd,
                                    &prompt.text,
                                    hand,
                                );
                            }
                        }
                        DriverCommand::Interrupt => ended(&events, StopReason::Cancelled),
                        DriverCommand::Shutdown => return,
                        _ => {}
                    }
                }
            });
            Ok(handle)
        })
    }

    fn probe(&self, _command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        Box::pin(async {
            ProviderStatus {
                authenticated: Some(true),
                models: vec![ModelInfo {
                    is_default: true,
                    ..ModelInfo::new("builder", "Builder")
                }],
                ..ProviderStatus::installed(Some("1.0.0".into()))
            }
        })
    }
}

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Lead", "-c", "user.email=lead@example.com"])
        .args(args)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

fn changed(dir: &Path) -> bool {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    !status.stdout.is_empty()
}

fn workspace(root: &Path) -> PathBuf {
    let dir = root.join("notes");
    let files = [
        (
            "README.md",
            "# Notes\n\nA small notes app for the terminal.\n",
        ),
        (
            "package.json",
            "{\n  \"name\": \"notes\",\n  \"version\": \"0.3.1\",\n  \"type\": \"module\",\n  \"scripts\": { \"test\": \"node --test\" }\n}\n",
        ),
        (
            "src/startup.js",
            "import { readCache } from './cache.js';\nimport { renderList } from './list.js';\n\nexport function start(dir) {\n  const icons = readCache(dir).icons;\n  const recent = readCache(dir).recent;\n  const notes = readCache(dir).notes;\n  return renderList(notes, { icons, recent });\n}\n",
        ),
        (
            "src/cache.js",
            "import { readFileSync } from 'node:fs';\n\nexport const RETENTION_DAYS = 7;\n\nexport function readCache(dir) {\n  const cache = JSON.parse(readFileSync(`${dir}/cache.json`, 'utf8'));\n  const oldest = Date.now() - RETENTION_DAYS * 86_400_000;\n  return { ...cache, notes: cache.notes.filter(note => note.savedAt > oldest) };\n}\n",
        ),
        (
            "src/list.js",
            "const COLUMNS = ['title', 'tags', 'date'];\n\nexport function renderList(notes, { icons = {} } = {}) {\n  return notes\n    .map(note => COLUMNS.map(name => `${icons[name] ?? ''}${note[name] ?? ''}`).join('  '))\n    .join('\\n');\n}\n",
        ),
        (
            "src/search.js",
            "export function search(notes, query) {\n  const wanted = query.toLowerCase();\n  return notes.filter(note => note.title.includes(wanted));\n}\n",
        ),
        (
            "src/export.js",
            "export function exportMarkdown(notes) {\n  return notes.map(note => `## ${note.title}\\n\\n${note.body}`).join('\\n\\n');\n}\n",
        ),
        (
            "test/search.test.js",
            "import assert from 'node:assert';\nimport test from 'node:test';\nimport { search } from '../src/search.js';\n\ntest('finds a note by its title', () => {\n  assert.equal(search([{ title: 'milk' }], 'Milk').length, 1);\n});\n",
        ),
    ];
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "Start the notes app"]);
    dir
}

async fn ask<O: Op>(engine: &Arc<Engine>, params: &O::Params) -> O::Output {
    let request = Request::new::<O>("1", params).unwrap();
    let value = engine.handle(&request).await.unwrap();
    serde_json::from_value(value).unwrap()
}

struct Lead {
    engine: Arc<Engine>,
    stand_in: StandIn,
    thread: ThreadId,
    home: PathBuf,
    workspace: PathBuf,
    opened: bool,
    seen: BTreeSet<TurnId>,
}

impl Lead {
    async fn start(home: &Path, store: Arc<Store>, stand_in: &StandIn) -> Arc<Engine> {
        let registry = AgentRegistry::empty()
            .with(AgentSpec::new(
                "claude",
                "Claude Code",
                AgentKind::Claude,
                "claude",
            ))
            .with(AgentSpec::new("codex", "Codex", AgentKind::Codex, "codex"))
            .with(AgentSpec::new(
                "builder",
                "Builder",
                AgentKind::Fake,
                "builder",
            ));
        let launcher = Launcher::new(registry, fix_path(inherited()))
            .with_provider(
                AgentKind::Claude,
                Arc::new(s1_claude::ClaudeProvider::new()),
            )
            .with_provider(AgentKind::Codex, Arc::new(s1_codex::CodexProvider::new()))
            .with_provider(AgentKind::Fake, Arc::new(stand_in.clone()));
        let engine = Engine::new(store, Arc::new(launcher), "project-lead");
        engine.set_paths(DaemonPaths {
            home: home.to_owned(),
            ..Default::default()
        });
        engine.start_mcp().await.unwrap();
        engine.refresh_agents().await;
        engine
    }

    async fn open(
        root: &Path,
        agent: &str,
        children: &'static [Child],
        builder: &str,
        opening: Option<&str>,
    ) -> Self {
        let stand_in = StandIn::default();
        stand_in.0.lock().unwrap().children = children;
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let home = canonicalize(&home).unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let engine = Self::start(&home, store, &stand_in).await;
        let workspace = workspace(root);
        let project = engine
            .store()
            .create_project(workspace.to_str().unwrap(), "notes", None, now_ms())
            .unwrap()
            .project_id;
        let made = ask::<WorkstreamCreate>(
            &engine,
            &WorkstreamCreateParams {
                command_id: ClientMsgId::new(),
                create: ThreadCreateParams {
                    workspace_strategy: None,
                    project_id: project,
                    agent_id: agent.into(),
                    title: Some("Notes".into()),
                    permission_mode: Some(PermissionMode::FullAccess),
                    model_id: std::env::var("S1_LEAD_MODEL").ok(),
                    effort: None,
                    service_tier: None,
                    interaction_mode: None,
                },
                look: WorkstreamLook::default(),
                fallback_model: None,
                goal: opening.map(str::to_owned),
                opening: opening.map(|_| InterfaceLanguage::Chinese),
            },
        )
        .await;
        ask::<WorkstreamUpdate>(
            &engine,
            &WorkstreamUpdateParams {
                thread_id: made.thread_id.clone(),
                change: WorkstreamChange::ChildModel(Some(ModelSelection {
                    agent_id: builder.into(),
                    model_id: match builder {
                        "builder" => builder.into(),
                        _ => String::new(),
                    },
                    options: Default::default(),
                })),
            },
        )
        .await;
        Self {
            engine,
            stand_in,
            thread: made.thread_id,
            home,
            workspace,
            opened: opening.is_some(),
            seen: BTreeSet::new(),
        }
    }

    async fn reopen(&mut self) {
        let store = self.engine.store().clone();
        self.engine.shutdown().await;
        self.engine = Self::start(&self.home, store, &self.stand_in).await;
    }

    async fn tasks(&self) -> Vec<ProjectTask> {
        let params = TasksParams {
            thread_id: self.thread.clone(),
            known: Vec::new(),
        };
        ask::<WorkstreamTasksGet>(&self.engine, &params).await.tasks
    }

    async fn until_tasks_rest(&self) {
        let mut changes = self.engine.notices().subscribe();
        let ended = async {
            while self
                .tasks()
                .await
                .iter()
                .any(|task| matches!(task.group(), TaskGroup::Working | TaskGroup::Queued))
            {
                let _ = tokio::time::timeout(Duration::from_secs(2), changes.changed()).await;
            }
        };
        tokio::time::timeout(STEP_LIMIT * 3, ended).await.unwrap();
    }

    async fn settle(&self) -> bool {
        let mut changes = self.engine.notices().subscribe();
        let store = self.engine.store().clone();
        let idle = async {
            loop {
                let thread = store.thread(&self.thread).unwrap();
                if thread.pending_request.is_some() {
                    return true;
                }
                if store
                    .runs(&self.thread)
                    .unwrap()
                    .last()
                    .is_none_or(|run| run.ended_at.is_some())
                    && store.queue_len(&self.thread).unwrap() == 0
                    && store.parents_awaiting_wakes().unwrap().is_empty()
                {
                    return false;
                }
                let _ = tokio::time::timeout(Duration::from_secs(2), changes.changed()).await;
            }
        };
        let asked = tokio::time::timeout(STEP_LIMIT, idle).await.unwrap_or(true);
        if asked {
            let thread_id = self.thread.clone();
            ask::<RunCancel>(&self.engine, &ThreadRef { thread_id }).await;
        }
        asked
    }

    async fn play(&mut self, step: &Step) -> Beat {
        let started = std::time::Instant::now();
        match step {
            Step::Say(text) => {
                ask::<MessageSend>(
                    &self.engine,
                    &MessageSendParams {
                        follow_up: None,
                        thread_id: self.thread.clone(),
                        client_msg_id: ClientMsgId::new(),
                        text: (*text).into(),
                        title_seed: None,
                        fresh_context: false,
                        context: None,
                        attachments: Vec::new(),
                    },
                )
                .await;
            }
            Step::Opening => assert!(self.opened),
            Step::Choose => {
                let (post_id, options) = self.questions().remove(0);
                let edit = PostEdit::Reply {
                    text: options[0].clone(),
                };
                let params = PostEditParams {
                    thread_id: self.thread.clone(),
                    post_id,
                    edit,
                    limit: FEED_PAGE,
                };
                ask::<WorkstreamPostEdit>(&self.engine, &params).await;
            }
            Step::StartIdea => {
                let idea = self
                    .tasks()
                    .await
                    .into_iter()
                    .find(|task| task.stage == TaskStage::Idea && task.title.contains("启动"));
                let params = TaskEditParams {
                    thread_id: self.thread.clone(),
                    edit: TaskEdit::Start {
                        task_ids: idea.into_iter().map(|task| task.task_id).collect(),
                    },
                    known: Vec::new(),
                };
                ask::<WorkstreamTaskEdit>(&self.engine, &params).await;
                let mut changes = self.engine.notices().subscribe();
                let running = async {
                    while self.stand_in.0.lock().unwrap().waiting.is_empty() {
                        let _ =
                            tokio::time::timeout(Duration::from_secs(2), changes.changed()).await;
                    }
                };
                let _ = tokio::time::timeout(Duration::from_secs(30), running).await;
            }
            Step::Results | Step::Silence => {
                let store = self.engine.store().clone();
                let mut changes = self.engine.notices().subscribe();
                let before = store.runs(&self.thread).unwrap().len();
                if matches!(step, Step::Results) {
                    self.stand_in.release().await;
                } else {
                    let later = now_ms() + 21 * 60_000;
                    self.engine.look_after_projects(later).await.unwrap();
                }
                let woken = async {
                    while store.runs(&self.thread).unwrap().len() == before {
                        let _ =
                            tokio::time::timeout(Duration::from_secs(2), changes.changed()).await;
                    }
                };
                let _ = tokio::time::timeout(Duration::from_secs(30), woken).await;
            }
        }
        let asked = self.settle().await;
        let tasks = self.tasks().await;
        let mut beat = self.beat(asked, started.elapsed().as_secs());
        beat.tasks = tasks;
        beat.questions = self
            .questions()
            .into_iter()
            .map(|(_, options)| options)
            .collect();
        beat
    }

    fn questions(&self) -> Vec<(PostId, Vec<String>)> {
        let items = self.engine.store().timeline(&self.thread).unwrap();
        items
            .into_iter()
            .filter(|item| item.status == ItemStatus::Pending)
            .filter_map(|item| match item.body {
                ItemBody::Ask { ask } => match ask.about {
                    AskAbout::Decision {
                        post_id, options, ..
                    } => Some((
                        post_id,
                        options.into_iter().map(|option| option.label).collect(),
                    )),
                    AskAbout::Input { .. } | AskAbout::Approval { .. } => None,
                },
                _ => None,
            })
            .collect()
    }

    fn beat(&mut self, asked: bool, seconds: u64) -> Beat {
        let store = self.engine.store();
        let mut tasks = store.tasks_for_parent(&self.thread).unwrap();
        tasks.retain(|task| task.role.as_deref() != Some("review"));
        let briefs = self.stand_in.briefs();
        let mut beat = Beat {
            ordered: tasks.iter().filter(|task| !task.after.is_empty()).count(),
            children: tasks
                .iter()
                .filter_map(|task| task.child_thread_id.clone())
                .collect::<BTreeSet<_>>()
                .len(),
            weights: tasks
                .iter()
                .filter_map(|task| Some(task.work?.row.to_string()))
                .collect(),
            child_turns: briefs.len(),
            briefs,
            asked,
            seconds,
            ..Beat::default()
        };
        let items = store.timeline(&self.thread).unwrap();
        let fresh: BTreeSet<TurnId> = items.iter().map(|item| item.turn_id.clone()).collect();
        let mut last = Vec::new();
        for item in items
            .iter()
            .filter(|item| !self.seen.contains(&item.turn_id))
        {
            match &item.body {
                ItemBody::AgentMsg { text } => last.push((item.turn_id.clone(), text.clone())),
                ItemBody::EditDiff { path, .. } => {
                    beat.tools.push(format!("edit {path}"));
                    if path.contains("src/") || path.contains("test/") {
                        beat.edits += 1;
                    }
                }
                ItemBody::ExecCommand { command, .. } => {
                    beat.tools.push("exec".into());
                    beat.commands.push(command.clone());
                }
                ItemBody::ReadSearch { action, .. } => beat.tools.push(action.to_string()),
                ItemBody::Generic {
                    tool,
                    action,
                    input,
                    ..
                } => {
                    let weight = input.as_ref().and_then(|input| input.get("weight"));
                    beat.raises += usize::from(tool == "s1_thread_send" && weight.is_some());
                    beat.tools.push(match action {
                        ActionCode::Delegate => format!("native {tool}"),
                        _ => tool.clone(),
                    });
                }
                ItemBody::Delegation { .. } => beat.tools.push("delegate_task".into()),
                _ => {}
            }
        }
        let turns: BTreeSet<&TurnId> = last.iter().map(|(turn, _)| turn).collect();
        beat.replies = turns.len();
        beat.reply = last
            .iter()
            .map(|(_, text)| text.trim())
            .collect::<Vec<_>>()
            .join("\n\n");
        beat.last_words = last
            .last()
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        self.seen.extend(fresh);
        beat
    }

    async fn facts(&self, beats: Vec<Beat>) -> Facts {
        let brief = self.home.join("workstreams").join(self.thread.as_str());
        let thread_id = self.thread.clone();
        let routines = ask::<WorkstreamRoutinesGet>(&self.engine, &ThreadRef { thread_id }).await;
        Facts {
            beats,
            goal: self
                .engine
                .store()
                .thread(&self.thread)
                .unwrap()
                .workstream
                .and_then(|stream| stream.goal),
            readme: std::fs::read_to_string(self.workspace.join("README.md")).unwrap_or_default(),
            brief: std::fs::read_to_string(brief.join("AGENTS.md")).unwrap_or_default(),
            memory: std::fs::read_to_string(brief.join("memory/MEMORY.md")).unwrap_or_default(),
            routines: routines.routines.len(),
            library: std::fs::read_dir(brief.join("files"))
                .unwrap()
                .map(|file| file.unwrap().file_name().to_string_lossy().into_owned())
                .collect(),
        }
    }
}

const TOOL_WORDS: &str = r"(?i)delegate_task|s1_thread|project_(post|memory|brief|files|schedule)|task_(status|cancel)|html_render|\bMCP\b|worktree|工作树|thr_[0-9a-z]{6}|NO_REPLY|\bagents?\b|子任务|子 ?Agent";
const CLOSINGS: &str = r"(?i)随时(告诉|说|找)|如需|如果(你)?(还)?(需要|想要).{0,14}(告诉我|说一声)|有(任何)?问题.{0,8}(告诉|找)|请告诉我|let me know|feel free|hope this helps|happy to";
const OPENERS: &str =
    r"(?i)^(好的[，！。!]|当然|没问题|收到|great|sure|certainly|of course|absolutely)";

fn tone(scenario: &Scenario, reply: &str) -> Vec<(&'static str, bool)> {
    let links = regex::Regex::new(r"\]\([^)]*\)").unwrap();
    let reply = &*links.replace_all(reply, "]");
    let hit = |pattern: &str| regex::Regex::new(pattern).unwrap().is_match(reply);
    let lines = reply.lines().filter(|line| !line.trim().is_empty()).count();
    let chars = reply.chars().count();
    let han = reply
        .chars()
        .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c))
        .count();
    let room = if scenario.english { 700 } else { 320 };
    vec![
        ("short", lines <= 7 && chars <= room),
        ("no tool talk", !hit(TOOL_WORDS)),
        ("no closing offer", !hit(CLOSINGS)),
        ("no filler opener", !hit(OPENERS)),
        (
            "user's language",
            if scenario.english {
                han == 0
            } else {
                han * 4 > chars
            },
        ),
    ]
}

async fn run(
    scenario: &'static Scenario,
    agent: String,
    sample: usize,
    root: PathBuf,
) -> serde_json::Value {
    let dir = root.join(format!("{}-{sample}", scenario.id));
    std::fs::create_dir_all(&dir).unwrap();
    let mut lead = Lead::open(&dir, &agent, scenario.children, "builder", scenario.opening).await;
    let mut beats = Vec::new();
    for step in scenario.steps {
        beats.push(lead.play(step).await);
    }
    let facts = lead.facts(beats).await;
    let duty = (scenario.judge)(&facts);
    let talk: Vec<_> = facts
        .beats
        .iter()
        .filter(|beat| !beat.reply.is_empty())
        .flat_map(|beat| tone(scenario, &beat.reply))
        .collect();
    lead.engine.shutdown().await;
    let checks = |list: &[(&str, bool)]| -> Vec<_> {
        list.iter().map(|(name, ok)| json!([name, ok])).collect()
    };
    json!({
        "id": scenario.id,
        "heldOut": scenario.held_out,
        "sample": sample,
        "duty": checks(&duty),
        "tone": checks(&talk),
        "beats": facts.beats.iter().map(|beat| json!({
            "children": beat.children, "tasks": beat.tasks, "childTurns": beat.child_turns, "briefs": beat.briefs,
            "ordered": beat.ordered, "weights": beat.weights, "raises": beat.raises, "edits": beat.edits,
            "tools": beat.tools, "commands": beat.commands, "reply": beat.reply,
            "asked": beat.asked, "questions": beat.questions, "seconds": beat.seconds,
        })).collect::<Vec<_>>(),
    })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "drives the locally installed claude or codex and uses its plan"]
async fn a_project_chat_leads_its_work() {
    let read = |name: &str| std::env::var(name).ok();
    let out = PathBuf::from(read("S1_LEAD_OUT").expect("S1_LEAD_OUT names the result folder"));
    let agent = read("S1_LEAD_AGENT").unwrap_or_else(|| "claude".into());
    let samples: usize = read("S1_LEAD_SAMPLES").map_or(1, |n| n.parse().unwrap());
    let lanes: usize = read("S1_LEAD_LANES").map_or(4, |n| n.parse().unwrap());
    let only = read("S1_LEAD_CASE");
    std::fs::create_dir_all(out.join("work")).unwrap();
    let gate = Arc::new(tokio::sync::Semaphore::new(lanes));
    let mut runs = tokio::task::JoinSet::new();
    for scenario in SCENARIOS.iter().filter(|scenario| {
        only.as_deref()
            .is_none_or(|id| id.split(',').any(|id| id == scenario.id))
    }) {
        for sample in 0..samples {
            let (gate, agent, work) = (gate.clone(), agent.clone(), out.join("work"));
            runs.spawn(async move {
                let _lane = gate.acquire_owned().await.unwrap();
                run(scenario, agent, sample, work).await
            });
        }
    }
    let mut lines = Vec::new();
    while let Some(done) = runs.join_next().await {
        let line = match done {
            Ok(line) => line,
            Err(error) => json!({ "error": error.to_string() }),
        };
        println!("{line}");
        lines.push(line);
        let saved: Vec<String> = lines.iter().map(ToString::to_string).collect();
        std::fs::write(out.join("results.jsonl"), saved.join("\n")).unwrap();
    }
    for part in ["duty", "tone"] {
        for held_out in [false, true] {
            let marks: Vec<bool> = lines
                .iter()
                .filter(|line| line["heldOut"] == held_out)
                .flat_map(|line| line[part].as_array().into_iter().flatten())
                .map(|check| check[1] == true)
                .collect();
            let passed = marks.iter().filter(|ok| **ok).count();
            println!("{part}, held out {held_out}: {passed}/{}", marks.len());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "drives the locally installed claude and codex and uses both plans"]
async fn a_project_runs_with_real_chats_and_a_restart() {
    let read = |name: &str| std::env::var(name).ok();
    let out = PathBuf::from(read("S1_LEAD_OUT").expect("S1_LEAD_OUT names the result folder"));
    let agent = read("S1_LEAD_AGENT").unwrap_or_else(|| "claude".into());
    let builder = match agent.as_str() {
        "claude" => "codex",
        _ => "claude",
    };
    let dir = out.join(format!("{agent}-with-{builder}"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut lead = Lead::open(&dir, &agent, &[], builder, None).await;
    let show = |name: &str, beat: &Beat| {
        println!(
            "\n== {name} [{}s, {} chats] {:?}\n{}",
            beat.seconds, beat.children, beat.tools, beat.reply
        );
    };
    let asked = Step::Say("搜索漏掉大写的笔记，启动又重复读缓存，都修一下");
    let beat = lead.play(&asked).await;
    show("asked", &beat);
    assert!(beat.children >= 1);
    lead.until_tasks_rest().await;
    println!(
        "\n== tasks\n{}",
        serde_json::to_string_pretty(&lead.tasks().await).unwrap()
    );
    let beat = lead.play(&Step::Results).await;
    show("results", &beat);
    lead.reopen().await;
    ask::<WorkstreamBriefWrite>(
        &lead.engine,
        &BriefWriteParams {
            thread_id: lead.thread.clone(),
            text: "Always answer in English, whatever language I write in.".into(),
        },
    )
    .await;
    let beat = lead.play(&Step::Say("现在进展怎么样？")).await;
    show("a day later", &beat);
    let merged = lead.play(&Step::Say("两件都合并吧")).await;
    show("merged", &merged);
    let stages: Vec<_> = merged.tasks.iter().map(|task| task.stage).collect();
    let han = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    let feed = ask::<WorkstreamFeedGet>(
        &lead.engine,
        &FeedParams {
            thread_id: lead.thread.clone(),
            limit: FEED_PAGE,
        },
    )
    .await;
    println!(
        "\n== feed\n{}",
        serde_json::to_string_pretty(&feed).unwrap()
    );
    lead.engine.shutdown().await;
    assert!(beat.reply.chars().filter(|c| han(*c)).count() < 12);
    assert!(
        stages.iter().all(|stage| *stage == TaskStage::Done),
        "{stages:?}"
    );
}
