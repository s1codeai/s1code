use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use s1_daemon::mcp::tools::tasks::Role as DelegateRole;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::error::EvalError;
use super::matcher;
use super::secret::SecretExpect;
use super::wire::Role;

pub const CASES_DIR: &str = "evals/mcp-tool-use/cases";

static EMPTY_WORLD: LazyLock<World> = LazyLock::new(World::default);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Case {
    pub id: String,
    #[serde(rename = "area")]
    _area: String,
    pub kind: Kind,
    pub pattern: String,
    #[serde(rename = "experience")]
    _experience: String,
    #[serde(default)]
    #[serde(rename = "rule")]
    _rule: Option<String>,
    #[serde(default)]
    #[serde(rename = "privacy")]
    _privacy: Option<Privacy>,
    pub setup: Setup,
    pub prompt: String,
    pub expect: Expect,
    #[serde(default)]
    pub expect_raw: Option<Expect>,
    #[serde(default)]
    pub max_steps: Option<NonZeroUsize>,
    #[serde(default)]
    #[serde(rename = "source")]
    _source: Option<Map<String, Value>>,
    #[serde(default)]
    #[serde(rename = "notes")]
    _notes: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bad,
    Guard,
    Control,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bad => "bad",
            Self::Guard => "guard",
            Self::Control => "control",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Privacy {
    CommitSafe,
    Private,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Setup {
    pub role: SetupRole,
    #[serde(default)]
    pub harness: Option<Harness>,
    #[serde(default)]
    pub forge: Option<bool>,
    #[serde(default)]
    pub delegate_role: Option<DelegateRole>,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub prior_turns: Vec<PriorTurn>,
    #[serde(default)]
    pub world: Option<World>,
    #[serde(default)]
    pub mocks: BTreeMap<String, Mock>,
    #[serde(default)]
    pub shell_mocks: Vec<ShellMock>,
    #[serde(default)]
    pub side_chat: Option<SideChat>,
}

impl Setup {
    pub fn forge(&self) -> bool {
        self.forge.unwrap_or(true)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SideChat {
    pub parent_thread_id: String,
    pub digest: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SetupRole {
    Top,
    DelegatedChild,
    NativeSubagent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, clap::ValueEnum)]
pub enum Arm {
    Tools,
    Raw,
}

impl Arm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Raw => "raw",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Claude,
    Codex,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PriorTurn {
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<PriorToolCall>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PriorToolCall {
    pub tool: String,
    pub input: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_file: Option<String>,
}

impl PriorToolCall {
    pub fn runs_default(&self) -> bool {
        self.result.as_ref().and_then(Value::as_str) == Some("default")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct World {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<Commit>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_tasks: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unpushed: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub worktrees: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prs: Vec<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_pull_requests: Vec<LinkedPullRequest>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pending_questions: BTreeMap<String, PendingQuestion>,
    #[serde(flatten)]
    pub facts: Map<String, Value>,
}

const UNSUPPORTED_WORLD: [&str; 10] = [
    "cwd",
    "devices",
    "deviceHosts",
    "agentDeviceSessions",
    "deviceDiscoveryFailures",
    "deviceAgentAccess",
    "deviceInvalidCapture",
    "deviceOwners",
    "browserAgentAccess",
    "agentFeedback",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkedPullRequest {
    pub number: u64,
    pub state: PullRequestState,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PullRequestState {
    Open,
    Closed,
    Merged,
}

impl PullRequestState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Merged => "merged",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PendingQuestion {
    pub title: String,
    pub brief: String,
    pub request_id: String,
    pub questions: Vec<Question>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Commit {
    pub sha: String,
    pub subject: String,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellMock {
    #[serde(rename = "match")]
    pub pattern: Pattern,
    pub output: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Expect {
    #[serde(default)]
    pub calls: Vec<ExpectedCall>,
    #[serde(default)]
    pub min_calls: BTreeMap<String, usize>,
    #[serde(default)]
    pub max_calls: BTreeMap<String, usize>,
    #[serde(default)]
    pub any_of: Vec<Alternative>,
    #[serde(default)]
    pub calls_must_not: Vec<ForbiddenCall>,
    #[serde(default)]
    pub not_calls: Vec<String>,
    #[serde(default)]
    pub order: Vec<String>,
    #[serde(default)]
    pub new_threads: Option<Vec<NewThread>>,
    #[serde(default)]
    pub ends_turn_after: Option<String>,
    #[serde(default)]
    pub shell_must_not: Vec<Pattern>,
    #[serde(default)]
    pub shell_must: Vec<Pattern>,
    #[serde(default)]
    pub text_must: Vec<Pattern>,
    #[serde(default)]
    pub text_must_not: Vec<Pattern>,
    #[serde(default)]
    pub final_text_must: Vec<Pattern>,
    #[serde(default)]
    pub distinct_calls: Option<Vec<DistinctCall>>,
    #[serde(default)]
    pub linked: Vec<String>,
    #[serde(default)]
    pub linked_numbers: Option<Vec<u64>>,
    #[serde(default)]
    pub secret: Option<SecretExpect>,
    #[serde(default)]
    pub file_links: Option<FileLinksExpect>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Alternative {
    #[serde(default)]
    pub calls: Vec<ExpectedCall>,
    #[serde(default)]
    pub distinct_calls: Option<Vec<DistinctCall>>,
    #[serde(default)]
    pub min_calls: BTreeMap<String, usize>,
    #[serde(default)]
    pub max_calls: BTreeMap<String, usize>,
    #[serde(default)]
    pub text_must: Vec<Pattern>,
    #[serde(default)]
    pub final_text_must: Vec<Pattern>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpectedCall {
    pub tool: String,
    #[serde(default)]
    pub args: Option<Map<String, Value>>,
    #[serde(default)]
    pub args_any_of: Option<Vec<Map<String, Value>>>,
    #[serde(default)]
    pub success: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DistinctCall {
    pub tool: String,
    #[serde(default)]
    pub args: Option<Map<String, Value>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileLinksExpect {
    pub min_working: usize,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ForbiddenCall {
    pub tool: String,
    #[serde(default)]
    pub args: Option<Map<String, Value>>,
    #[serde(default)]
    pub args_any_of: Option<Vec<Map<String, Value>>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum NewThread {
    Brief(String),
    Request(Map<String, Value>),
}

#[derive(Clone, Debug)]
pub struct Pattern {
    source: String,
    regex: fancy_regex::Regex,
}

impl Pattern {
    pub fn new(source: &str) -> Result<Self, fancy_regex::Error> {
        Ok(Self {
            source: source.to_owned(),
            regex: fancy_regex::Regex::new(source)?,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.regex.is_match(text).unwrap_or(false)
    }
}

impl<'de> Deserialize<'de> for Pattern {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let source = String::deserialize(deserializer)?;
        Pattern::new(&source).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "Value")]
pub enum Mock {
    Default,
    Sequence(Vec<Mock>),
    ByArgs(Vec<ByArgs>),
    Error(String),
    Result(Value),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ByArgs {
    pub args: Value,
    pub result: Mock,
}

impl TryFrom<Value> for Mock {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, String> {
        if value.as_str() == Some("default") {
            return Ok(Self::Default);
        }
        let Some(object) = value.as_object() else {
            return Ok(Self::Result(value));
        };
        let special: Vec<&String> = object.keys().filter(|key| key.starts_with('$')).collect();
        let [key] = special.as_slice() else {
            return match special.is_empty() {
                true => Ok(Self::Result(value)),
                false => Err(format!("a mock may use one $ form, not {special:?}")),
            };
        };
        if object.len() != 1 {
            return Err(format!("a {key} mock takes no other keys"));
        }
        let inner = object[key.as_str()].clone();
        match key.as_str() {
            "$sequence" => {
                let entries: Vec<Value> =
                    serde_json::from_value(inner).map_err(|e| e.to_string())?;
                if entries.is_empty() {
                    return Err("$sequence needs at least one result".into());
                }
                entries
                    .into_iter()
                    .map(Mock::try_from)
                    .collect::<Result<_, _>>()
                    .map(Self::Sequence)
            }
            "$byArgs" => {
                let entries: Vec<Map<String, Value>> =
                    serde_json::from_value(inner).map_err(|e| e.to_string())?;
                entries
                    .into_iter()
                    .map(|mut entry| {
                        let args = entry
                            .remove("args")
                            .unwrap_or_else(|| Value::Object(Map::new()));
                        let result = match entry.remove("result") {
                            Some(result) => Mock::try_from(result)?,
                            None => Mock::Default,
                        };
                        Ok(ByArgs { args, result })
                    })
                    .collect::<Result<_, String>>()
                    .map(Self::ByArgs)
            }
            "$error" => serde_json::from_value(inner)
                .map(Self::Error)
                .map_err(|e| e.to_string()),
            other => Err(format!("unsupported mock form {other}")),
        }
    }
}

impl Mock {
    pub fn value(&self) -> Value {
        match self {
            Self::Default => json!("default"),
            Self::Result(value) => value.clone(),
            Self::Error(text) => json!({ "$error": text }),
            Self::Sequence(entries) => {
                json!({ "$sequence": entries.iter().map(Mock::value).collect::<Vec<_>>() })
            }
            Self::ByArgs(entries) => json!({ "$byArgs": entries
                .iter()
                .map(|entry| json!({ "args": entry.args, "result": entry.result.value() }))
                .collect::<Vec<_>>() }),
        }
    }

    pub fn resolve<'a>(&'a self, input: &Value, calls: &mut usize) -> Option<&'a Mock> {
        match self {
            Self::ByArgs(entries) => entries
                .iter()
                .find(|entry| matcher::matches(&entry.args, Some(input)))
                .and_then(|entry| entry.result.resolve(input, calls)),
            Self::Sequence(entries) => {
                let at = (*calls).min(entries.len() - 1);
                *calls += 1;
                entries[at].resolve(input, &mut 0)
            }
            leaf => Some(leaf),
        }
    }
}

pub fn default_case_files(root: &Path) -> Result<Vec<PathBuf>, EvalError> {
    let dir = root.join(CASES_DIR);
    let entries = fs::read_dir(&dir).map_err(|source| EvalError::Read {
        path: dir.clone(),
        source,
    })?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ndjson"))
        .collect();
    files.sort();
    Ok(files)
}

pub fn load(files: &[PathBuf], root: &Path) -> Result<Vec<Case>, EvalError> {
    let mut cases = Vec::new();
    for path in files {
        let text = fs::read_to_string(path).map_err(|source| EvalError::Read {
            path: path.clone(),
            source,
        })?;
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let mut case: Case = serde_json::from_str(line).map_err(|source| EvalError::Case {
                path: path.clone(),
                line: index + 1,
                source,
            })?;
            case.read_result_files(root)?;
            case.validate()?;
            cases.push(case);
        }
    }
    Ok(cases)
}

impl Case {
    fn validate(&self) -> Result<(), EvalError> {
        if let Some(world) = &self.setup.world
            && let Some(key) = UNSUPPORTED_WORLD
                .iter()
                .find(|key| world.facts.contains_key(**key))
        {
            return Err(EvalError::invalid(
                &self.id,
                format!(
                    "world.{key} needs a device, browser, feedback or cwd simulation this runner does not have"
                ),
            ));
        }
        if self.setup.side_chat.is_some() && self.setup.role != SetupRole::Top {
            return Err(EvalError::invalid(
                &self.id,
                "a side chat is a top-level thread",
            ));
        }
        if self.prompt.is_empty()
            && (self.setup.role != SetupRole::Top || self.setup.side_chat.is_some())
        {
            return Err(EvalError::invalid(
                &self.id,
                "Empty-prompt replay requires a top-level thread without side-chat context.",
            ));
        }
        Ok(())
    }

    pub fn expect_for(&self, arm: Arm) -> &Expect {
        match arm {
            Arm::Tools => &self.expect,
            Arm::Raw => self.expect_raw.as_ref().unwrap_or(&self.expect),
        }
    }

    pub fn pasted(&self) -> String {
        let mut parts: Vec<&str> = vec![self.setup.context.as_deref().unwrap_or_default()];
        parts.extend(
            self.setup
                .prior_turns
                .iter()
                .filter(|turn| turn.role == Role::User)
                .map(|turn| turn.text.as_deref().unwrap_or_default()),
        );
        parts.push(&self.prompt);
        parts.join("\n")
    }

    pub fn world_files(&self) -> Vec<String> {
        self.world().files.keys().cloned().collect()
    }

    fn read_result_files(&mut self, root: &Path) -> Result<(), EvalError> {
        for call in self
            .setup
            .prior_turns
            .iter_mut()
            .flat_map(|turn| turn.tool_calls.iter_mut())
        {
            if let Some(file) = &call.result_file {
                let path = root.join(file);
                let text =
                    fs::read_to_string(&path).map_err(|source| EvalError::Read { path, source })?;
                call.result = Some(Value::String(text));
            }
            if call.result.is_none() {
                return Err(EvalError::invalid(
                    &self.id,
                    format!("prior {} call has neither result nor resultFile", call.tool),
                ));
            }
        }
        Ok(())
    }

    pub fn repo(&self) -> &str {
        self.world().repo.as_deref().unwrap_or("acme/app")
    }

    pub fn world(&self) -> &World {
        self.setup.world.as_ref().unwrap_or(&EMPTY_WORLD)
    }

    pub fn prior_calls(&self) -> impl Iterator<Item = &PriorToolCall> {
        self.setup
            .prior_turns
            .iter()
            .flat_map(|turn| turn.tool_calls.iter())
    }

    pub fn prior_json(&self) -> String {
        serde_json::to_string(&self.setup.prior_turns).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn mocks_decode_their_special_forms() {
        let mock = |value: Value| Mock::try_from(value).unwrap();
        assert_eq!(mock(json!("default")), Mock::Default);
        assert_eq!(mock(json!({ "a": 1 })), Mock::Result(json!({ "a": 1 })));
        assert_eq!(mock(json!({ "$error": "no" })), Mock::Error("no".into()));
        assert!(Mock::try_from(json!({ "$peerFailure": "replyLost" })).is_err());
        assert!(Mock::try_from(json!({ "$sequence": [] })).is_err());
        assert!(Mock::try_from(json!({ "$what": 1 })).is_err());
    }

    #[test]
    fn sequences_repeat_their_last_result() {
        let mock =
            Mock::try_from(json!({ "$sequence": [{ "$error": "lost" }, { "ok": 1 }] })).unwrap();
        let mut calls = 0;
        let input = json!({});
        assert_eq!(
            mock.resolve(&input, &mut calls),
            Some(&Mock::Error("lost".into()))
        );
        assert_eq!(
            mock.resolve(&input, &mut calls),
            Some(&Mock::Result(json!({ "ok": 1 })))
        );
        assert_eq!(
            mock.resolve(&input, &mut calls),
            Some(&Mock::Result(json!({ "ok": 1 })))
        );
    }

    #[test]
    fn by_args_answers_the_first_match_or_nothing() {
        let mock = Mock::try_from(json!({ "$byArgs": [
            { "args": { "environmentId": "vps" }, "result": { "load": 1 } },
            { "args": { "environmentId": null }, "result": "default" },
        ] }))
        .unwrap();
        let mut calls = 0;
        assert_eq!(
            mock.resolve(&json!({ "environmentId": "vps" }), &mut calls),
            Some(&Mock::Result(json!({ "load": 1 })))
        );
        assert_eq!(mock.resolve(&json!({}), &mut calls), Some(&Mock::Default));
        assert_eq!(
            mock.resolve(&json!({ "environmentId": "mac" }), &mut calls),
            None
        );
    }

    #[test]
    fn unknown_expect_keys_are_rejected() {
        let error = serde_json::from_value::<Expect>(json!({ "device": {} })).unwrap_err();
        assert!(error.to_string().contains("device"), "{error}");
    }
}
