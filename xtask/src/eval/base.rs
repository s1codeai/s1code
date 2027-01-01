use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};
use flate2::read::GzDecoder;
use rmcp::model::Tool;
use s1_daemon::mcp::exposure::META_TOOLS;
use s1_daemon::mcp::tools::ToolName;
use s1_daemon::mcp::{self, Capability, Role, Scope, catalog, instructions};
use s1_protocol::ids::ThreadId;
use s1_provider::{AgentKind, RuntimeInfo};
use serde::Deserialize;
use serde_json::{Value, json};

use super::case::{Arm, Case, Harness, SetupRole};
use super::error::EvalError;
use super::model::Model;
use super::wire::{ApiTool, open_schema};

pub const TEMPLATES_DIR: &str = "evals/mcp-tool-use/templates";
pub const NEUTRAL_IDENTITY: &str = "You are an AI coding agent running in the user's terminal.";
const RUNTIME_MARKER: &str = "<runtime_info>";
const BILLING_HEADER: &str = "x-anthropic-billing-header:";
const USER_INSTRUCTIONS: &str = "Codebase and user instructions are";

static DEFERRED_LIST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(The following deferred tools are now available via ToolSearch\.[^\n]*\n)((?:[^\n]+\n)*)",
    )
    .expect("deferred list pattern")
});
static MODEL_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"You are powered by the model named .+?\. The exact model ID is [\w.-]+\.")
        .expect("model line pattern")
});
static IDENTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"You are Claude Code, Anthropic's official CLI for Claude(?:, running within the Claude Agent SDK)?\.")
        .expect("identity pattern")
});
static HOME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/(?:home|Users)/[^/]+").expect("home pattern"));

pub fn agent_kind(harness: Harness) -> AgentKind {
    match harness {
        Harness::Claude => AgentKind::Claude,
        Harness::Codex => AgentKind::Codex,
    }
}

fn prefixes() -> [String; 3] {
    [
        format!("mcp__{}__", mcp::SERVER_NAME),
        format!("mcp__{}__", mcp::DIRECT_SERVER_NAME),
        format!("mcp__{}__", mcp::DIRECT_SERVER_NAME.replace('-', "_")),
    ]
}

pub fn advertised_name(tool: &str) -> String {
    format!("mcp__{}__{tool}", mcp::SERVER_NAME)
}

pub fn is_s1_name(name: &str) -> bool {
    prefixes()
        .iter()
        .any(|prefix| name.starts_with(prefix.as_str()))
}

pub fn normalize_tool_name(name: &str) -> String {
    let bare = name.rsplit('.').next().unwrap_or(name);
    if let Some(tool) = prefixes()
        .iter()
        .find_map(|prefix| bare.strip_prefix(prefix.as_str()))
    {
        return tool.to_owned();
    }
    bare.rsplit('_').next().unwrap_or(bare).to_owned()
}

const PULL_REQUEST_LINKING_KEY: &str = "pull_request_linking";

pub fn system_append(harness: Harness, forge: bool) -> String {
    let runtime = RuntimeInfo {
        harness: match harness {
            Harness::Claude => "Claude Code",
            Harness::Codex => "Codex",
        },
        ..RuntimeInfo::default()
    };
    std::iter::once(runtime.text())
        .chain(
            instructions::for_agent(agent_kind(harness))
                .into_iter()
                .filter(|instruction| forge || instruction.key != PULL_REQUEST_LINKING_KEY)
                .map(|instruction| instruction.text),
        )
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn codex_additional_context() -> Value {
    Value::Object(
        instructions::for_agent(AgentKind::Codex)
            .into_iter()
            .map(|i| (i.key, json!({ "kind": "application", "value": i.text })))
            .collect(),
    )
}

fn api_tool(tool: &Tool) -> ApiTool {
    let mut api_tool = ApiTool::new(
        advertised_name(&tool.name),
        tool.description.as_deref().unwrap_or_default(),
        Value::Object((*tool.input_schema).clone()),
    );
    if tool
        .meta
        .as_ref()
        .and_then(|meta| meta.0.get("anthropic/alwaysLoad"))
        == Some(&Value::Bool(true))
    {
        api_tool.defer_loading = Some(false);
    }
    api_tool
}

pub fn s1_tools(harness: Harness, key: BaseKey) -> Vec<ApiTool> {
    let mut capabilities = BTreeSet::from([Capability::Orchestration, Capability::Worktree]);
    if harness == Harness::Claude {
        capabilities.insert(Capability::BackgroundWait);
    }
    if key.forge_tools() {
        capabilities.insert(Capability::PullRequests);
        capabilities.insert(Capability::Issues);
    }
    if key.peer_links {
        capabilities.insert(Capability::PeerLinks);
    }
    let scope = Scope {
        thread_id: ThreadId::from_raw("mcp-tool-use-eval"),
        provider_session_id: "mcp-tool-use-eval".into(),
        agent_id: match harness {
            Harness::Claude => "claude".into(),
            Harness::Codex => "codex".into(),
        },
        subagent: key.subagent,
        role: Role::Chat,
        capabilities,
    };
    catalog::visible(&scope).iter().map(api_tool).collect()
}

pub fn is_forge_tool(name: &str) -> bool {
    let full = BTreeSet::from([Capability::PullRequests, Capability::Issues]);
    let scope = |capabilities| Scope {
        thread_id: ThreadId::from_raw("mcp-tool-use-eval"),
        provider_session_id: "mcp-tool-use-eval".into(),
        agent_id: "claude".into(),
        subagent: false,
        role: Role::Chat,
        capabilities,
    };
    catalog::resolve(name, &scope(full)).is_some()
        && catalog::resolve(name, &scope(BTreeSet::new())).is_none()
}

pub fn all_s1_tools() -> Vec<ApiTool> {
    catalog::definitions()
        .iter()
        .filter(|tool| !META_TOOLS.contains(&tool.name.as_ref()))
        .map(api_tool)
        .collect()
}

#[derive(Deserialize)]
struct Capture {
    request: CaptureRequest,
}

#[derive(Deserialize)]
struct CaptureRequest {
    provider_native: TemplateRequest,
}

#[derive(Deserialize)]
struct TemplateRequest {
    #[serde(default)]
    system: Option<TemplateContent>,
    messages: Vec<TemplateMessage>,
    tools: Vec<ApiTool>,
}

#[derive(Deserialize)]
struct TemplateMessage {
    role: TemplateRole,
    content: TemplateContent,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum TemplateRole {
    User,
    Assistant,
    System,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TemplateContent {
    Text(String),
    Blocks(Vec<TemplateBlock>),
}

#[derive(Deserialize)]
struct TemplateBlock {
    #[serde(default)]
    text: Option<String>,
}

impl TemplateContent {
    fn texts(&self) -> Vec<String> {
        match self {
            Self::Text(text) => vec![text.clone()],
            Self::Blocks(blocks) => blocks.iter().filter_map(|b| b.text.clone()).collect(),
        }
    }
}

pub struct Template {
    path: PathBuf,
    request: TemplateRequest,
}

impl Template {
    pub fn load(root: &Path, harness: Harness) -> Result<Self, EvalError> {
        let name = match harness {
            Harness::Claude => "claude.json.gz",
            Harness::Codex => "codex.json.gz",
        };
        let path = root.join(TEMPLATES_DIR).join(name);
        let bytes = fs::read(&path).map_err(|source| EvalError::Read {
            path: path.clone(),
            source,
        })?;
        let mut text = String::new();
        GzDecoder::new(bytes.as_slice())
            .read_to_string(&mut text)
            .map_err(|source| EvalError::Read {
                path: path.clone(),
                source,
            })?;
        let capture: Capture =
            serde_json::from_str(&text).map_err(|error| EvalError::Template {
                path: path.clone(),
                message: error.to_string(),
            })?;
        Ok(Self {
            path,
            request: capture.request.provider_native,
        })
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn invalid(&self, message: impl Into<String>) -> EvalError {
        EvalError::Template {
            path: self.path.clone(),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Environment {
    pub cwd: String,
    pub platform: String,
    pub date: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BaseKey {
    pub native_subagent: bool,
    pub subagent: bool,
    pub forge: bool,
    pub peer_links: bool,
    pub arm: Arm,
}

impl BaseKey {
    pub fn of(case: &Case, arm: Arm) -> Self {
        Self {
            native_subagent: case.setup.role == SetupRole::NativeSubagent,
            subagent: case.setup.role == SetupRole::DelegatedChild,
            forge: case.setup.forge(),
            peer_links: case
                .setup
                .mocks
                .keys()
                .any(|name| ToolName::parse(name).is_some_and(ToolName::linked_environment)),
            arm,
        }
    }

    pub fn forge_tools(self) -> bool {
        self.forge && self.arm == Arm::Tools
    }
}

#[derive(Clone, Debug)]
pub struct Base {
    pub model: Model,
    pub system: Vec<String>,
    pub reminders: Vec<String>,
    pub git_status_at: usize,
    pub environment: Environment,
    pub native_tools: Vec<ApiTool>,
    pub deferred: Vec<ApiTool>,
}

fn capture(regex: &Regex, text: &str, group: usize) -> Option<String> {
    regex
        .captures(text)
        .ok()
        .flatten()
        .and_then(|caps| caps.get(group).map(|m| m.as_str().to_owned()))
}

fn first_group(pattern: &str, text: &str) -> Option<String> {
    Regex::new(pattern)
        .ok()
        .and_then(|regex| capture(&regex, text, 1))
}

fn native_schema(name: &str) -> ApiTool {
    let string = |description: &str| json!({ "type": "string", "description": description });
    match name {
        "WebFetch" => ApiTool::new(
            name,
            "Fetches content from a URL and answers the prompt about it.",
            json!({
                "type": "object",
                "properties": { "url": string("The URL to fetch"), "prompt": string("What to extract") },
                "required": ["url", "prompt"],
            }),
        ),
        "WebSearch" => ApiTool::new(
            name,
            "Searches the web and returns result titles, links, and snippets.",
            json!({
                "type": "object",
                "properties": { "query": string("The search query") },
                "required": ["query"],
            }),
        ),
        _ => ApiTool::new(name, name, open_schema()),
    }
}

impl Base {
    pub fn build(template: &Template, model: Model, key: BaseKey) -> Result<Self, EvalError> {
        let request = &template.request;
        let system_texts = Self::system_texts(request);
        let joined = system_texts.join("\n");
        let markers = system_texts
            .iter()
            .filter(|text| text.contains(RUNTIME_MARKER))
            .count();
        let deferred_list = capture(&DEFERRED_LIST, &joined, 2);
        let Some(deferred_list) = deferred_list.filter(|_| markers == 1) else {
            return Err(template.invalid(format!(
                "it needs one {RUNTIME_MARKER} block and a deferred tool list"
            )));
        };
        let native_deferred: Vec<&str> = deferred_list
            .split('\n')
            .filter(|name| !name.is_empty() && !is_s1_name(name))
            .collect();
        let (eager, deferred_s1): (Vec<_>, Vec<_>) = s1_tools(model.harness(), key)
            .into_iter()
            .partition(|tool| tool.defer_loading == Some(false));
        let names = Self::deferred_names(&native_deferred, &deferred_s1);
        let append = if key.native_subagent {
            String::new()
        } else {
            system_append(model.harness(), key.forge_tools())
        };
        let model_line = format!(
            "You are powered by the model named {}. The exact model ID is {}.",
            model.display_name(),
            model.id()
        );
        let cwd = first_group(r"Primary working directory: (\S+)", &joined)
            .unwrap_or_else(|| "/home/user/app".to_owned());
        let home = HOME
            .find(&cwd)
            .ok()
            .flatten()
            .map(|m| m.as_str().to_owned());
        let home = home.as_deref();
        let system = Self::rewritten_system(&system_texts, &append, &names, &model_line, home);
        let reminders = Self::first_user_reminders(request);
        let git_status_at = reminders
            .iter()
            .position(|text| text.contains("# gitStatus"));
        let date = first_group(r"Today's date is ([\d-]+)", &reminders.join("\n"));
        let kept = reminders
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != git_status_at)
            .map(|(_, text)| Self::anonymize(home, text))
            .collect::<Vec<_>>();
        let native_tools = request
            .tools
            .iter()
            .filter(|tool| !is_s1_name(&tool.name))
            .cloned()
            .chain(eager)
            .collect();
        let deferred = deferred_s1
            .into_iter()
            .chain(native_deferred.iter().map(|name| native_schema(name)))
            .collect();
        Ok(Self {
            model,
            system,
            git_status_at: git_status_at.unwrap_or(kept.len()),
            reminders: kept,
            environment: Environment {
                cwd: Self::anonymize(home, &cwd),
                platform: first_group(r"Platform: (\w+)", &joined)
                    .unwrap_or_else(|| "linux".to_owned()),
                date,
            },
            native_tools,
            deferred,
        })
    }

    fn system_texts(request: &TemplateRequest) -> Vec<String> {
        let first_assistant = request
            .messages
            .iter()
            .position(|message| message.role == TemplateRole::Assistant)
            .unwrap_or(request.messages.len());
        let head = &request.messages[..first_assistant];
        request
            .system
            .iter()
            .flat_map(TemplateContent::texts)
            .chain(
                head.iter()
                    .filter(|message| message.role == TemplateRole::System)
                    .flat_map(|message| message.content.texts()),
            )
            .filter(|text| !text.starts_with(BILLING_HEADER))
            .collect()
    }

    fn deferred_names(native_deferred: &[&str], s1: &[ApiTool]) -> String {
        let mut names: Vec<&str> = native_deferred
            .iter()
            .copied()
            .chain(s1.iter().map(|tool| tool.name.as_str()))
            .collect();
        names.sort_unstable();
        names.join("\n")
    }

    fn anonymize(home: Option<&str>, value: &str) -> String {
        match home {
            Some(home) => {
                let parent = home.rsplit_once('/').map_or("", |(parent, _)| parent);
                value.replace(home, &format!("{parent}/user"))
            }
            None => value.to_owned(),
        }
    }

    fn rewritten_system(
        system_texts: &[String],
        append: &str,
        names: &str,
        model_line: &str,
        home: Option<&str>,
    ) -> Vec<String> {
        system_texts
            .iter()
            .map(|value| {
                let cut = match value.find(RUNTIME_MARKER) {
                    Some(at) => format!("{}{append}", &value[..at]),
                    None => value.clone(),
                };
                let text = Self::anonymize(home, &cut);
                let text = DEFERRED_LIST
                    .replace(&text, |caps: &Captures<'_, str>| {
                        format!("{}{names}\n", &caps[1])
                    })
                    .into_owned();
                let text = MODEL_LINE
                    .replace(&text, |_: &Captures<'_, str>| model_line.to_owned())
                    .into_owned();
                IDENTITY
                    .replace_all(&text, |_: &Captures<'_, str>| NEUTRAL_IDENTITY.to_owned())
                    .into_owned()
            })
            .collect()
    }

    fn first_user_reminders(request: &TemplateRequest) -> Vec<String> {
        match request.messages.first() {
            Some(first) if first.role == TemplateRole::User => {
                let mut texts = first.content.texts();
                texts.pop();
                texts
                    .into_iter()
                    .filter(|text| !text.contains(USER_INSTRUCTIONS))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn find_tool(&self, bare: &str) -> Option<&ApiTool> {
        self.native_tools
            .iter()
            .chain(self.deferred.iter())
            .find(|tool| normalize_tool_name(&tool.name) == bare)
    }
}
