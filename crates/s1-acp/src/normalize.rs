use std::collections::HashMap;
use std::path::Path;

use s1_protocol::ids::{ItemId, TaskId};
use s1_protocol::item::{
    ActionCode, CommandOutput, DelegationStatus, DiffHunk, ItemBody, ItemStatus, Location,
};
use s1_protocol::model::Timestamp;
use s1_protocol::shell::{effective_words, is_compound, split_words};
use serde_json::{Map, Value};

use crate::diff::{count_lines, line_diff};
use crate::output::{self, HeadTail};
use crate::schema::{
    ContentBlock, Diff, ToolCall, ToolCallContent, ToolCallStatus, ToolCallUpdate, ToolKind,
};
use crate::terminal::TerminalSnapshot;

pub trait NormalizeContext {
    fn cwd(&self) -> Option<&Path>;
    fn terminal(&self, terminal_id: &str) -> Option<TerminalSnapshot>;
}

pub struct NoContext;

impl NormalizeContext for NoContext {
    fn cwd(&self) -> Option<&Path> {
        None
    }

    fn terminal(&self, _terminal_id: &str) -> Option<TerminalSnapshot> {
        None
    }
}

pub const S1_MCP_SERVER: &str = "s1";
const PREVIEW_LIMIT: usize = 4096;
const ORCHESTRATION_TOOLS: [&str; 3] = ["s1_delegate", "s1_task", "s1_thread"];

#[derive(Clone, Debug, Default)]
pub struct MetaState {
    pub tool_name: Option<String>,
    pub terminal_id: Option<String>,
    pub cwd: Option<String>,
    pub output: Option<HeadTail>,
    pub exited: bool,
    pub exit_code: Option<i32>,
    pub signal: Option<String>,
    pub structured_patch: Option<Vec<DiffHunk>>,
    pub is_mcp: bool,
    pub non_execution: Option<String>,
}

impl MetaState {
    pub fn absorb(&mut self, meta: &Map<String, Value>) {
        if let Some(claude) = meta.get("claudeCode") {
            if let Some(name) = claude.get("toolName").and_then(Value::as_str) {
                self.tool_name = Some(name.to_owned());
            }
            if let Some(kind) = claude.get("nonExecutionKind").and_then(Value::as_str) {
                self.non_execution = Some(kind.to_owned());
            }
            if let Some(hunks) = claude
                .get("toolResponse")
                .and_then(|r| r.get("structuredPatch"))
                .and_then(parse_structured_patch)
            {
                self.structured_patch = Some(hunks);
            }
        }
        if let Some(info) = meta.get("terminal_info") {
            if let Some(cwd) = info.get("cwd").and_then(Value::as_str) {
                self.cwd = Some(cwd.to_owned());
            }
            if let Some(id) = info.get("terminal_id").and_then(Value::as_str) {
                self.terminal_id = Some(id.to_owned());
            }
        }
        for key in ["terminal_output_delta", "terminal_output"] {
            if let Some(data) = meta
                .get(key)
                .and_then(|o| o.get("data"))
                .and_then(Value::as_str)
            {
                self.output
                    .get_or_insert_with(HeadTail::default)
                    .push_str(data);
            }
        }
        if let Some(exit) = meta.get("terminal_exit") {
            self.exited = true;
            self.exit_code = exit
                .get("exit_code")
                .and_then(Value::as_i64)
                .map(|c| c as i32);
            self.signal = exit
                .get("signal")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        if meta.get("is_mcp_tool_call").and_then(Value::as_bool) == Some(true) {
            self.is_mcp = true;
        }
    }
}

fn parse_structured_patch(value: &Value) -> Option<Vec<DiffHunk>> {
    let hunks: Vec<DiffHunk> = value
        .as_array()?
        .iter()
        .filter_map(|h| {
            Some(DiffHunk {
                old_start: h.get("oldStart")?.as_u64()? as u32,
                old_lines: h.get("oldLines")?.as_u64()? as u32,
                new_start: h.get("newStart")?.as_u64()? as u32,
                new_lines: h.get("newLines")?.as_u64()? as u32,
                lines: h
                    .get("lines")?
                    .as_array()?
                    .iter()
                    .filter_map(|l| l.as_str().map(str::to_owned))
                    .collect(),
            })
        })
        .collect();
    (!hunks.is_empty()).then_some(hunks)
}

#[derive(Clone, Debug)]
pub struct Tracked {
    pub call: ToolCall,
    pub item_id: ItemId,
    pub meta: MetaState,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
}

impl Tracked {
    fn new(call: ToolCall, at: Timestamp) -> Self {
        Self {
            call,
            item_id: ItemId::new(),
            meta: MetaState::default(),
            first_seen: at,
            last_seen: at,
        }
    }
}

#[derive(Default)]
pub struct ToolCallTracker {
    calls: HashMap<String, Tracked>,
}

impl ToolCallTracker {
    pub fn on_call(&mut self, call: ToolCall, at: Timestamp) -> &Tracked {
        let key = call.tool_call_id.0.to_string();
        let meta = call.meta.clone();
        let entry = self
            .calls
            .entry(key)
            .or_insert_with(|| Tracked::new(call.clone(), at));
        entry.call = call;
        entry.last_seen = at;
        if let Some(meta) = meta {
            entry.meta.absorb(&meta);
        }
        entry
    }

    pub fn on_update(&mut self, update: ToolCallUpdate, at: Timestamp) -> &Tracked {
        let key = update.tool_call_id.0.to_string();
        let entry = self.calls.entry(key).or_insert_with(|| {
            Tracked::new(
                ToolCall::new(update.tool_call_id.clone(), String::new()),
                at,
            )
        });
        if let Some(meta) = &update.meta {
            entry.meta.absorb(meta);
        }
        entry.call.update(update.fields);
        entry.last_seen = at;
        entry
    }

    pub fn get(&self, tool_call_id: &str) -> Option<&Tracked> {
        self.calls.get(tool_call_id)
    }

    pub fn find_by_terminal(&self, terminal_id: &str) -> Option<&Tracked> {
        self.calls.values().find(|t| {
            t.meta.terminal_id.as_deref() == Some(terminal_id)
                || t.call.content.iter().any(|c| match c {
                    ToolCallContent::Terminal(term) => term.terminal_id.0.as_ref() == terminal_id,
                    _ => false,
                })
        })
    }

    pub fn clear(&mut self) {
        self.calls.clear();
    }
}

pub fn normalize_tool_call(call: &ToolCall, ctx: &dyn NormalizeContext) -> (ItemStatus, ItemBody) {
    let mut tracked = Tracked::new(call.clone(), 0);
    if let Some(meta) = &call.meta {
        tracked.meta.absorb(meta);
    }
    normalize(&tracked, ctx)
}

pub fn normalize(tracked: &Tracked, ctx: &dyn NormalizeContext) -> (ItemStatus, ItemBody) {
    let view = View {
        call: &tracked.call,
        meta: &tracked.meta,
        span: tracked.last_seen.saturating_sub(tracked.first_seen).max(0) as u64,
        ctx,
    };
    let status = match tracked.meta.non_execution.as_deref() {
        Some("user-rejected") => ItemStatus::Cancelled,
        _ => map_status(tracked.call.status),
    };
    (status, view.body())
}

pub fn normalize_items(
    tracked: &Tracked,
    ctx: &dyn NormalizeContext,
) -> Vec<(ItemId, ItemStatus, ItemBody)> {
    let (status, first) = normalize(tracked, ctx);
    let view = View {
        call: &tracked.call,
        meta: &tracked.meta,
        span: 0,
        ctx,
    };
    let diffs = view.diffs();
    let split = matches!(first, ItemBody::EditDiff { .. })
        && diffs.len() > 1
        && tracked.meta.structured_patch.is_none();
    if !split {
        return vec![(tracked.item_id.clone(), status, first)];
    }
    diffs
        .iter()
        .enumerate()
        .map(|(i, diff)| {
            let id = if i == 0 {
                tracked.item_id.clone()
            } else {
                ItemId::from_raw(format!("{}_{i}", tracked.item_id))
            };
            (id, status, view.single_diff(diff))
        })
        .collect()
}

pub fn map_status(status: ToolCallStatus) -> ItemStatus {
    match status {
        ToolCallStatus::Pending => ItemStatus::Pending,
        ToolCallStatus::InProgress => ItemStatus::Running,
        ToolCallStatus::Completed => ItemStatus::Completed,
        ToolCallStatus::Failed => ItemStatus::Failed,
        _ => ItemStatus::Running,
    }
}

struct View<'a> {
    call: &'a ToolCall,
    meta: &'a MetaState,
    span: u64,
    ctx: &'a dyn NormalizeContext,
}

struct McpTool {
    server: String,
    tool: String,
}

impl View<'_> {
    fn body(&self) -> ItemBody {
        if let Some(mcp) = self.mcp_tool() {
            return self.mcp(mcp);
        }
        match self.name().as_deref() {
            Some("ToolSearch") => return self.generic(ActionCode::Call),
            Some("ExitPlanMode") => return self.plan_proposal(),
            Some("Read") => return self.read(ActionCode::Read),
            Some("Edit" | "MultiEdit" | "Write" | "NotebookEdit") => return self.edit(),
            Some("Bash" | "exec_command") if self.call.kind != ToolKind::Read => {
                return self.execute();
            }
            _ => {}
        }
        match self.call.kind {
            ToolKind::Read => self.read(ActionCode::Read),
            ToolKind::Search => self.search(self.raw_str(&["pattern", "query", "glob", "regex"])),
            ToolKind::Edit => self.edit(),
            ToolKind::Delete => self.simple_path(ActionCode::Delete, self.primary_path()),
            ToolKind::Move => self.moved(None),
            ToolKind::Execute => self.execute(),
            ToolKind::Think => self.thought(),
            ToolKind::Fetch => self.fetch(),
            ToolKind::SwitchMode => self.plan_proposal(),
            _ => self.infer(),
        }
    }

    fn name(&self) -> Option<String> {
        self.call
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .or_else(|| self.meta.tool_name.clone())
    }

    fn display_tool(&self) -> String {
        self.name().unwrap_or_else(|| self.call.title.clone())
    }

    fn raw(&self, keys: &[&str]) -> Option<&Value> {
        let input = self.call.raw_input.as_ref()?;
        keys.iter()
            .find_map(|k| input.get(*k).filter(|v| !v.is_null()))
    }

    fn raw_str(&self, keys: &[&str]) -> Option<String> {
        self.raw(keys).and_then(value_text)
    }

    fn raw_out(&self, keys: &[&str]) -> Option<&Value> {
        let output = self.call.raw_output.as_ref()?;
        keys.iter()
            .find_map(|k| output.get(*k).filter(|v| !v.is_null()))
    }

    fn rel(&self, path: &Path) -> String {
        match self.ctx.cwd().and_then(|cwd| path.strip_prefix(cwd).ok()) {
            Some(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
            _ => path.display().to_string(),
        }
    }

    fn rel_str(&self, path: &str) -> String {
        self.rel(Path::new(path))
    }

    fn locations(&self) -> Vec<Location> {
        self.call
            .locations
            .iter()
            .map(|l| Location {
                path: self.rel(&l.path),
                line: l.line,
            })
            .collect()
    }

    fn primary_path(&self) -> Option<String> {
        self.call
            .locations
            .first()
            .map(|l| self.rel(&l.path))
            .or_else(|| {
                self.raw_str(&["file_path", "filePath", "path", "file", "notebook_path"])
                    .map(|p| self.rel_str(&p))
            })
    }

    fn text_content(&self) -> Option<String> {
        let texts: Vec<&str> = self
            .call
            .content
            .iter()
            .filter_map(|c| match c {
                ToolCallContent::Content(content) => match &content.content {
                    ContentBlock::Text(text) => Some(text.text.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        (!texts.is_empty()).then(|| texts.join("\n"))
    }

    fn diffs(&self) -> Vec<&Diff> {
        self.call
            .content
            .iter()
            .filter_map(|c| match c {
                ToolCallContent::Diff(d) => Some(d),
                _ => None,
            })
            .collect()
    }

    fn content_terminal_id(&self) -> Option<String> {
        self.call.content.iter().find_map(|c| match c {
            ToolCallContent::Terminal(t) => Some(t.terminal_id.0.to_string()),
            _ => None,
        })
    }

    fn finished(&self) -> bool {
        matches!(
            self.call.status,
            ToolCallStatus::Completed | ToolCallStatus::Failed
        )
    }

    fn mcp_tool(&self) -> Option<McpTool> {
        if let Some(name) = self.name()
            && let Some(rest) = name.strip_prefix("mcp__")
            && let Some((server, tool)) = rest.split_once("__")
        {
            return Some(McpTool {
                server: server.to_owned(),
                tool: tool.to_owned(),
            });
        }
        if let (Some(server), Some(tool)) = (self.raw_str(&["server"]), self.raw_str(&["tool"]))
            && (self.meta.is_mcp || self.call.title.starts_with("mcp."))
        {
            return Some(McpTool { server, tool });
        }
        let rest = self.call.title.strip_prefix("mcp.")?;
        let (server, tool) = rest.split_once('.')?;
        Some(McpTool {
            server: server.to_owned(),
            tool: tool.to_owned(),
        })
    }

    fn mcp_args(&self) -> Option<&Value> {
        let input = self.call.raw_input.as_ref()?;
        match input.get("arguments") {
            Some(args) if input.get("server").is_some() => Some(args),
            _ => Some(input),
        }
    }

    fn mcp(&self, mcp: McpTool) -> ItemBody {
        let args = self.mcp_args();
        let arg = |key: &str| args.and_then(|a| a.get(key)).and_then(value_text);
        if mcp.server == S1_MCP_SERVER && ORCHESTRATION_TOOLS.contains(&mcp.tool.as_str()) {
            if mcp.tool == "s1_delegate" {
                let task_id = self
                    .raw_out(&["task_id"])
                    .and_then(value_text)
                    .map(TaskId::from_raw)
                    .unwrap_or_else(|| {
                        TaskId::from_raw(format!("pending:{}", self.call.tool_call_id.0))
                    });
                let task_status = match self.call.status {
                    ToolCallStatus::Failed => DelegationStatus::Failed,
                    ToolCallStatus::Pending => DelegationStatus::Queued,
                    _ => DelegationStatus::Running,
                };
                return ItemBody::Delegation {
                    task_id,
                    child_thread_id: None,
                    agent_id: arg("agent").unwrap_or_default(),
                    task: arg("task").unwrap_or_default(),
                    task_status,
                    conclusion: None,
                };
            }
            return ItemBody::Generic {
                action: ActionCode::Call,
                tool: mcp.tool,
                target: arg("action"),
                result: self.call.raw_output.clone(),
            };
        }
        ItemBody::Generic {
            action: ActionCode::Call,
            tool: mcp.tool,
            target: Some(mcp.server),
            result: self.call.raw_output.clone(),
        }
    }

    fn read(&self, action: ActionCode) -> ItemBody {
        let text = self.output_text();
        ItemBody::ReadSearch {
            action,
            target: self
                .primary_path()
                .unwrap_or_else(|| self.call.title.clone()),
            locations: self.locations(),
            lines: text.as_deref().map(count_lines),
            matches: None,
            files: None,
            preview: text.map(|t| truncate(&t, PREVIEW_LIMIT)),
        }
    }

    fn search(&self, pattern: Option<String>) -> ItemBody {
        let text = self.output_text();
        let locations = self.locations();
        let mut files: Vec<&str> = locations.iter().map(|l| l.path.as_str()).collect();
        files.sort_unstable();
        files.dedup();
        let matches = text
            .as_deref()
            .map(|t| t.lines().filter(|l| !l.trim().is_empty()).count() as u32);
        ItemBody::ReadSearch {
            action: ActionCode::Search,
            target: pattern.unwrap_or_else(|| self.call.title.clone()),
            files: (!files.is_empty()).then_some(files.len() as u32),
            locations,
            lines: None,
            matches,
            preview: text.map(|t| truncate(&t, PREVIEW_LIMIT)),
        }
    }

    fn edit(&self) -> ItemBody {
        let diffs = self.diffs();
        if let Some(first) = diffs.first() {
            let mut added = 0;
            let mut removed = 0;
            let mut hunks = Vec::new();
            for (i, diff) in diffs.iter().enumerate() {
                let summary = line_diff(diff.old_text.as_deref().unwrap_or(""), &diff.new_text);
                added += summary.added;
                removed += summary.removed;
                if i == 0 {
                    hunks = summary.hunks;
                }
            }
            if let Some(patch) = &self.meta.structured_patch {
                let (a, r) = count_patch(patch);
                added = a;
                removed = r;
                hunks = patch.clone();
            }
            let action = match diff_kind(first).as_deref() {
                Some("delete") => ActionCode::Delete,
                Some("add") => ActionCode::Create,
                Some("update") => ActionCode::Edit,
                _ if first.old_text.is_none() => ActionCode::Create,
                _ => ActionCode::Edit,
            };
            if action == ActionCode::Delete {
                return self.simple_path(ActionCode::Delete, Some(self.rel(&first.path)));
            }
            return ItemBody::EditDiff {
                action,
                path: self.rel(&first.path),
                new_path: None,
                added,
                removed,
                hunks,
            };
        }
        let path = self
            .primary_path()
            .unwrap_or_else(|| self.call.title.clone());
        if let Some(patch) = &self.meta.structured_patch {
            let (added, removed) = count_patch(patch);
            return ItemBody::EditDiff {
                action: ActionCode::Edit,
                path,
                new_path: None,
                added,
                removed,
                hunks: patch.clone(),
            };
        }
        if let (Some(old), Some(new)) = (
            self.raw_str(&["old_string", "oldString", "old_text"]),
            self.raw_str(&["new_string", "newString", "new_text"]),
        ) {
            let summary = line_diff(&old, &new);
            return ItemBody::EditDiff {
                action: ActionCode::Edit,
                path,
                new_path: None,
                added: summary.added,
                removed: summary.removed,
                hunks: summary.hunks,
            };
        }
        if let Some(content) = self.raw_str(&["content", "contents", "text"]) {
            let summary = line_diff("", &content);
            let hint = self.display_tool().to_lowercase();
            let creating = hint.contains("write") || hint.contains("create");
            return ItemBody::EditDiff {
                action: if creating {
                    ActionCode::Create
                } else {
                    ActionCode::Edit
                },
                path,
                new_path: None,
                added: summary.added,
                removed: 0,
                hunks: summary.hunks,
            };
        }
        self.simple_path(ActionCode::Edit, Some(path))
    }

    fn single_diff(&self, diff: &Diff) -> ItemBody {
        let summary = line_diff(diff.old_text.as_deref().unwrap_or(""), &diff.new_text);
        let action = match diff_kind(diff).as_deref() {
            Some("delete") => {
                return self.simple_path(ActionCode::Delete, Some(self.rel(&diff.path)));
            }
            Some("add") => ActionCode::Create,
            Some("update") => ActionCode::Edit,
            _ if diff.old_text.is_none() => ActionCode::Create,
            _ => ActionCode::Edit,
        };
        ItemBody::EditDiff {
            action,
            path: self.rel(&diff.path),
            new_path: None,
            added: summary.added,
            removed: summary.removed,
            hunks: summary.hunks,
        }
    }

    fn simple_path(&self, action: ActionCode, path: Option<String>) -> ItemBody {
        ItemBody::EditDiff {
            action,
            path: path.unwrap_or_else(|| self.call.title.clone()),
            new_path: None,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
        }
    }

    fn moved(&self, words: Option<(&str, &str)>) -> ItemBody {
        let (from, to) = match words {
            Some((from, to)) => (Some(self.rel_str(from)), Some(self.rel_str(to))),
            None => (
                self.raw_str(&["source", "from", "old_path", "src"])
                    .map(|p| self.rel_str(&p))
                    .or_else(|| self.call.locations.first().map(|l| self.rel(&l.path))),
                self.raw_str(&["destination", "to", "new_path", "dest", "dst"])
                    .map(|p| self.rel_str(&p))
                    .or_else(|| self.call.locations.get(1).map(|l| self.rel(&l.path))),
            ),
        };
        ItemBody::EditDiff {
            action: ActionCode::Move,
            path: from.unwrap_or_else(|| self.call.title.clone()),
            new_path: to,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
        }
    }

    fn command(&self) -> Option<String> {
        self.raw(&["command", "cmd"]).and_then(command_text)
    }

    fn execute(&self) -> ItemBody {
        if let Some(command) = self.command()
            && let Some(body) = self.reclassify(&command)
        {
            return body;
        }
        let terminal = self
            .content_terminal_id()
            .or_else(|| self.meta.terminal_id.clone())
            .and_then(|id| self.ctx.terminal(&id));
        let command = self
            .command()
            .or_else(|| terminal.as_ref().map(|t| t.command.clone()))
            .unwrap_or_else(|| self.call.title.clone());
        let cwd = self
            .raw_str(&["cwd", "workdir", "working_directory", "directory"])
            .or_else(|| self.meta.cwd.clone())
            .or_else(|| terminal.as_ref().and_then(|t| t.cwd.clone()))
            .map(|c| self.rel_str(&c));
        if let Some(t) = terminal {
            return ItemBody::ExecCommand {
                command,
                cwd,
                exit_code: t.exit_code.or(self.meta.exit_code),
                duration_ms: t.duration_ms,
                output: t.output,
            };
        }
        let (output, parsed_exit) = self.command_output();
        ItemBody::ExecCommand {
            command,
            cwd,
            exit_code: self
                .meta
                .exit_code
                .or_else(|| self.raw_exit_code())
                .or(parsed_exit),
            duration_ms: self
                .raw_out(&["duration_ms", "durationMs"])
                .and_then(Value::as_u64)
                .or_else(|| (self.meta.exited || self.finished()).then_some(self.span)),
            output,
        }
    }

    fn reclassify(&self, command: &str) -> Option<ItemBody> {
        if is_compound(command) {
            return None;
        }
        let words = effective_words(command)?;
        let program = words.first()?.rsplit('/').next()?.to_owned();
        let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
        let operands: Vec<&str> = args
            .iter()
            .copied()
            .filter(|a| !a.starts_with('-'))
            .collect();
        match program.as_str() {
            "grep" | "rg" | "ag" | "egrep" | "fgrep" => {
                Some(self.search(operands.first().map(|p| (*p).to_owned())))
            }
            "cat" | "head" | "tail" | "less" | "bat" | "nl" => {
                let target = operands.last().map(|p| self.rel_str(p));
                Some(self.read_target(ActionCode::Read, target))
            }
            "sed" if args.first() == Some(&"-n") => {
                let target = operands.last().map(|p| self.rel_str(p));
                Some(self.read_target(ActionCode::Read, target))
            }
            "ls" | "tree" | "find" | "fd" => {
                let target = operands.first().map(|p| self.rel_str(p));
                Some(self.read_target(ActionCode::List, target.or(Some(".".into()))))
            }
            "git" if args.first() == Some(&"ls-files") => {
                Some(self.read_target(ActionCode::List, Some(".".into())))
            }
            "rm" | "unlink" if !operands.is_empty() => {
                let paths: Vec<String> = operands.iter().map(|p| self.rel_str(p)).collect();
                Some(self.simple_path(ActionCode::Delete, Some(paths.join(" "))))
            }
            "mv" if operands.len() == 2 => Some(self.moved(Some((operands[0], operands[1])))),
            _ => None,
        }
    }

    fn read_target(&self, action: ActionCode, target: Option<String>) -> ItemBody {
        let text = self.output_text();
        ItemBody::ReadSearch {
            action,
            target: target.unwrap_or_else(|| self.call.title.clone()),
            locations: self.locations(),
            lines: text.as_deref().map(count_lines),
            matches: None,
            files: None,
            preview: text.map(|t| truncate(&t, PREVIEW_LIMIT)),
        }
    }

    fn output_text(&self) -> Option<String> {
        if let Some(buffer) = &self.meta.output {
            let out = buffer.to_output();
            return Some(format!("{}{}", out.head, out.tail));
        }
        if let Some(raw) = self.raw_output_text() {
            return Some(strip_exit_line(&raw).1.to_owned());
        }
        let content = self.text_content()?;
        (self.finished() || self.call.kind == ToolKind::Read || self.call.kind == ToolKind::Search)
            .then_some(content)
    }

    fn command_output(&self) -> (CommandOutput, Option<i32>) {
        if let Some(buffer) = &self.meta.output {
            return (buffer.to_output(), None);
        }
        if let Some(raw) = self.raw_output_text() {
            let (code, rest) = strip_exit_line(&raw);
            return (output::from_text(rest), code);
        }
        match self.text_content() {
            Some(text) if self.finished() => (output::from_text(&text), None),
            _ => (CommandOutput::default(), None),
        }
    }

    fn raw_exit_code(&self) -> Option<i32> {
        self.raw_out(&["exit_code", "exitCode", "code", "returncode"])
            .and_then(Value::as_i64)
            .map(|c| c as i32)
            .or_else(|| {
                self.raw_out(&["metadata"])
                    .and_then(|m| m.get("exit_code").or_else(|| m.get("exitCode")))
                    .and_then(Value::as_i64)
                    .map(|c| c as i32)
            })
    }

    fn raw_output_text(&self) -> Option<String> {
        let output = self.call.raw_output.as_ref()?;
        if let Some(text) = output.as_str() {
            return Some(text.to_owned());
        }
        for key in ["formatted_output", "aggregated_output"] {
            if let Some(text) = output.get(key).and_then(Value::as_str) {
                return Some(text.to_owned());
            }
        }
        let parts: Vec<&str> = ["output", "stdout", "stderr"]
            .iter()
            .filter_map(|k| output.get(*k).and_then(Value::as_str))
            .filter(|s| !s.is_empty())
            .collect();
        (!parts.is_empty()).then(|| parts.join("\n"))
    }

    fn thought(&self) -> ItemBody {
        ItemBody::Thought {
            text: self
                .text_content()
                .unwrap_or_else(|| self.call.title.clone()),
            duration_ms: None,
        }
    }

    fn fetch(&self) -> ItemBody {
        ItemBody::Generic {
            action: ActionCode::Fetch,
            tool: self.display_tool(),
            target: self.raw_str(&["url", "uri", "query", "q"]),
            result: self.call.raw_output.clone(),
        }
    }

    fn plan_proposal(&self) -> ItemBody {
        ItemBody::Generic {
            action: ActionCode::Call,
            tool: "plan".into(),
            target: None,
            result: self
                .raw(&["plan"])
                .cloned()
                .or_else(|| self.text_content().map(Value::String)),
        }
    }

    fn generic(&self, action: ActionCode) -> ItemBody {
        ItemBody::Generic {
            action,
            tool: self.display_tool(),
            target: None,
            result: self.call.raw_output.clone(),
        }
    }

    fn infer(&self) -> ItemBody {
        if self.content_terminal_id().is_some() || self.command().is_some() {
            return self.execute();
        }
        if !self.diffs().is_empty() || self.meta.structured_patch.is_some() {
            return self.edit();
        }
        let has_path = self
            .raw(&["file_path", "filePath", "path", "notebook_path"])
            .is_some();
        let has_edit_payload = self
            .raw(&[
                "old_string",
                "new_string",
                "oldString",
                "newString",
                "content",
                "edits",
                "patch",
            ])
            .is_some();
        if has_path && has_edit_payload {
            return self.edit();
        }
        let hint =
            format!("{} {}", self.name().unwrap_or_default(), self.call.title).to_lowercase();
        let hint = hint.trim_start();
        if starts_with_any(hint, &["read", "view", "cat ", "open"]) {
            return self.read(ActionCode::Read);
        }
        if self.raw(&["pattern", "query", "glob", "regex"]).is_some()
            || starts_with_any(hint, &["grep", "glob", "search", "find", "rg "])
        {
            return self.search(self.raw_str(&["pattern", "query", "glob", "regex"]));
        }
        if starts_with_any(hint, &["ls", "list"]) {
            return self.read(ActionCode::List);
        }
        if self.raw(&["url", "uri"]).is_some() {
            return self.fetch();
        }
        self.generic(ActionCode::Call)
    }
}

fn diff_kind(diff: &Diff) -> Option<String> {
    diff.meta.as_ref()?.get("kind")?.as_str().map(str::to_owned)
}

fn count_patch(hunks: &[DiffHunk]) -> (u32, u32) {
    hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .fold((0, 0), |(a, r), line| match line.as_bytes().first() {
            Some(b'+') => (a + 1, r),
            Some(b'-') => (a, r + 1),
            _ => (a, r),
        })
}

fn strip_exit_line(text: &str) -> (Option<i32>, &str) {
    if let Some(rest) = text.strip_prefix("Exit code ") {
        let (code, remainder) = rest.split_once('\n').unwrap_or((rest, ""));
        if let Ok(code) = code.trim().parse::<i32>() {
            return (Some(code), remainder.trim_start_matches('\n'));
        }
    }
    (None, text)
}

fn starts_with_any(hint: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| hint.starts_with(p))
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn unwrap_shell(command: &str) -> String {
    if let Some(words) = split_words(command)
        && let [shell, flag, script] = words.as_slice()
        && ["bash", "sh", "zsh"].contains(&shell.rsplit('/').next().unwrap_or(shell))
        && flag.starts_with('-')
        && flag.contains('c')
    {
        return script.clone();
    }
    command.to_owned()
}

fn command_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(unwrap_shell(s)),
        Value::Array(items) => {
            let words: Vec<String> = items.iter().filter_map(value_text).collect();
            match words.as_slice() {
                [shell, flag, script, ..]
                    if ["bash", "sh", "zsh"]
                        .contains(&shell.rsplit('/').next().unwrap_or(shell))
                        && flag.starts_with('-')
                        && flag.contains('c') =>
                {
                    Some(script.clone())
                }
                [] => None,
                _ => Some(words.join(" ")),
            }
        }
        _ => None,
    }
}

fn truncate(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    struct Ctx {
        cwd: PathBuf,
        terminal: Option<TerminalSnapshot>,
    }

    impl NormalizeContext for Ctx {
        fn cwd(&self) -> Option<&Path> {
            Some(&self.cwd)
        }

        fn terminal(&self, _id: &str) -> Option<TerminalSnapshot> {
            self.terminal.clone()
        }
    }

    fn ctx() -> Ctx {
        Ctx {
            cwd: PathBuf::from("/work/sandbox"),
            terminal: None,
        }
    }

    fn call(value: Value) -> ToolCall {
        serde_json::from_value(value).unwrap()
    }

    fn update(value: Value) -> ToolCallUpdate {
        serde_json::from_value(value).unwrap()
    }

    fn body(value: Value) -> ItemBody {
        normalize_tool_call(&call(value), &ctx()).1
    }

    #[test]
    fn read_uses_location_relative_to_cwd() {
        let c = call(json!({
            "toolCallId": "t1", "title": "Read lib.rs", "kind": "read", "status": "completed",
            "locations": [{ "path": "/work/sandbox/src/lib.rs", "line": 3 }],
            "content": [{ "type": "content", "content": { "type": "text", "text": "a\nb\nc" } }]
        }));
        let (status, body) = normalize_tool_call(&c, &ctx());
        assert_eq!(status, ItemStatus::Completed);
        match body {
            ItemBody::ReadSearch {
                action,
                target,
                lines,
                locations,
                ..
            } => {
                assert_eq!(action, ActionCode::Read);
                assert_eq!(target, "src/lib.rs");
                assert_eq!(lines, Some(3));
                assert_eq!(locations[0].line, Some(3));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn edit_with_diff_content_counts_lines() {
        let b = body(json!({
            "toolCallId": "t2", "title": "Edit", "kind": "edit", "status": "in_progress",
            "content": [{ "type": "diff", "path": "/work/sandbox/a.txt", "oldText": "x\ny\n", "newText": "x\nz\nw\n" }]
        }));
        match b {
            ItemBody::EditDiff {
                action,
                path,
                added,
                removed,
                hunks,
                ..
            } => {
                assert_eq!(action, ActionCode::Edit);
                assert_eq!(path, "a.txt");
                assert_eq!((added, removed), (2, 1));
                assert!(!hunks.is_empty());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn diff_without_old_text_is_create_and_codex_kinds_win() {
        assert!(matches!(
            body(json!({
                "toolCallId": "t3", "title": "Write", "kind": "edit",
                "content": [{ "type": "diff", "path": "/work/sandbox/new.rs", "newText": "fn main() {}\n" }]
            })),
            ItemBody::EditDiff {
                action: ActionCode::Create,
                added: 1,
                ..
            }
        ));
        assert!(matches!(
            body(json!({
                "toolCallId": "t3b", "title": "Edit files", "kind": "edit",
                "content": [{ "type": "diff", "path": "/work/sandbox/old.txt", "oldText": "gone\n", "newText": "", "_meta": { "kind": "delete" } }]
            })),
            ItemBody::EditDiff { action: ActionCode::Delete, ref path, .. } if path == "old.txt"
        ));
    }

    #[test]
    fn claude_structured_patch_overrides_fragment_diff() {
        let mut tracker = ToolCallTracker::default();
        tracker.on_call(
            call(json!({ "toolCallId": "e1", "title": "Edit", "kind": "edit", "status": "pending", "rawInput": {} })),
            10,
        );
        let tracked = tracker.on_update(
            update(json!({
                "toolCallId": "e1", "status": "completed",
                "content": [{ "type": "diff", "path": "/work/sandbox/src/math.js", "oldText": "a + b;", "newText": "a * b;" }],
                "_meta": { "claudeCode": { "toolName": "Edit", "toolResponse": { "structuredPatch": [
                    { "oldStart": 3, "oldLines": 5, "newStart": 3, "newLines": 5,
                      "lines": [" }", " ", " export function mul(a, b) {", "-  return a + b;", "+  return a * b;", " }"] }
                ] } } }
            })),
            50,
        );
        match normalize(tracked, &ctx()).1 {
            ItemBody::EditDiff {
                path,
                added,
                removed,
                hunks,
                ..
            } => {
                assert_eq!(path, "src/math.js");
                assert_eq!((added, removed), (1, 1));
                assert_eq!(hunks[0].old_start, 3);
                assert_eq!(hunks[0].lines.len(), 6);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn codex_terminal_meta_streams_output_and_exit() {
        let mut tracker = ToolCallTracker::default();
        tracker.on_call(
            call(json!({
                "toolCallId": "exec-1", "name": "exec_command", "kind": "execute", "title": "npm test",
                "status": "in_progress",
                "content": [{ "type": "terminal", "terminalId": "exec-1" }],
                "rawInput": { "command": "npm test", "cwd": "/work/sandbox" },
                "_meta": { "terminal_info": { "cwd": "/work/sandbox", "terminal_id": "exec-1" } }
            })),
            1_000,
        );
        for data in ["> node --test\n", "✔ add\n", "✖ mul\n"] {
            tracker.on_update(
                update(json!({ "toolCallId": "exec-1", "_meta": { "terminal_output_delta": { "data": data, "terminal_id": "exec-1" } } })),
                1_100,
            );
        }
        let tracked = tracker.on_update(
            update(json!({ "toolCallId": "exec-1", "status": "failed", "_meta": { "terminal_exit": { "exit_code": 1, "signal": null, "terminal_id": "exec-1" } } })),
            2_500,
        );
        let (status, b) = normalize(tracked, &ctx());
        assert_eq!(status, ItemStatus::Failed);
        match b {
            ItemBody::ExecCommand {
                command,
                exit_code,
                duration_ms,
                output,
                ..
            } => {
                assert_eq!(command, "npm test");
                assert_eq!(exit_code, Some(1));
                assert_eq!(duration_ms, Some(1_500));
                assert_eq!(output.head, "> node --test\n✔ add\n✖ mul\n");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(tracker.find_by_terminal("exec-1").is_some());
    }

    #[test]
    fn claude_bash_raw_output_exit_code_is_parsed() {
        let mut tracker = ToolCallTracker::default();
        tracker.on_call(
            call(json!({ "toolCallId": "b1", "title": "Terminal", "kind": "execute", "status": "pending", "rawInput": {},
                "_meta": { "claudeCode": { "toolName": "Bash" } } })),
            0,
        );
        tracker.on_update(
            update(json!({ "toolCallId": "b1", "title": "npm test", "rawInput": { "command": "npm test", "description": "Run tests" },
                "content": [{ "type": "content", "content": { "type": "text", "text": "Run tests" } }] })),
            5,
        );
        let running = normalize(tracker.get("b1").unwrap(), &ctx()).1;
        assert!(
            matches!(running, ItemBody::ExecCommand { ref output, .. } if output.head.is_empty())
        );
        let tracked = tracker.on_update(
            update(json!({ "toolCallId": "b1", "status": "failed", "rawOutput": "Exit code 1\n\n> node --test\nfail\n" })),
            900,
        );
        match normalize(tracked, &ctx()).1 {
            ItemBody::ExecCommand {
                exit_code, output, ..
            } => {
                assert_eq!(exit_code, Some(1));
                assert_eq!(output.head, "> node --test\nfail\n");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn simple_shell_commands_are_reclassified() {
        let shell = |cmd: &str| {
            body(
                json!({ "toolCallId": "s", "title": cmd, "name": "Bash", "kind": "execute", "status": "completed",
                "rawInput": { "command": cmd }, "rawOutput": "a.rs:1\nb.rs:2\n" }),
            )
        };
        assert!(
            matches!(shell("grep -rn TODO src"), ItemBody::ReadSearch { action: ActionCode::Search, ref target, matches: Some(2), .. } if target == "TODO")
        );
        assert!(
            matches!(shell("cat /work/sandbox/src/a.rs"), ItemBody::ReadSearch { action: ActionCode::Read, ref target, .. } if target == "src/a.rs")
        );
        assert!(matches!(
            shell("sed -n 1,20p src/a.rs"),
            ItemBody::ReadSearch {
                action: ActionCode::Read,
                ..
            }
        ));
        assert!(
            matches!(shell("ls -la src"), ItemBody::ReadSearch { action: ActionCode::List, ref target, .. } if target == "src")
        );
        assert!(matches!(
            shell("git ls-files"),
            ItemBody::ReadSearch {
                action: ActionCode::List,
                ..
            }
        ));
        assert!(
            matches!(shell("rm scratch.txt"), ItemBody::EditDiff { action: ActionCode::Delete, ref path, .. } if path == "scratch.txt")
        );
        assert!(
            matches!(shell("mv a.txt b.txt"), ItemBody::EditDiff { action: ActionCode::Move, ref new_path, .. } if new_path.as_deref() == Some("b.txt"))
        );
        assert!(matches!(
            shell("rm -- scratch.txt && ls"),
            ItemBody::ExecCommand { .. }
        ));
        assert!(
            matches!(shell("rtk read src/a.rs"), ItemBody::ReadSearch { action: ActionCode::Read, ref target, .. } if target == "src/a.rs")
        );
        assert!(matches!(
            shell("rtk ls -la"),
            ItemBody::ReadSearch {
                action: ActionCode::List,
                ..
            }
        ));
        assert!(matches!(
            shell("time cargo build"),
            ItemBody::ExecCommand { .. }
        ));
        assert!(matches!(shell("npm test"), ItemBody::ExecCommand { .. }));
    }

    #[test]
    fn execute_prefers_client_terminal_snapshot() {
        let mut context = ctx();
        context.terminal = Some(TerminalSnapshot {
            command: "cargo test".into(),
            cwd: Some("/work/sandbox".into()),
            output: output::from_text("ok"),
            exit_code: Some(0),
            duration_ms: Some(1200),
            running: false,
        });
        let c = call(json!({
            "toolCallId": "t4", "title": "Run tests", "kind": "execute", "status": "completed",
            "content": [{ "type": "terminal", "terminalId": "term_1" }]
        }));
        match normalize_tool_call(&c, &context).1 {
            ItemBody::ExecCommand {
                command,
                exit_code,
                duration_ms,
                output,
                ..
            } => {
                assert_eq!(command, "cargo test");
                assert_eq!(exit_code, Some(0));
                assert_eq!(duration_ms, Some(1200));
                assert_eq!(output.head, "ok");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn mcp_tools_from_both_agents_are_recognised() {
        let claude = body(json!({
            "toolCallId": "m1", "title": "s1_delegate", "name": "mcp__s1__s1_delegate", "kind": "other", "status": "in_progress",
            "rawInput": { "agent": "codex", "task": "audit the parser", "access": "read" }
        }));
        assert!(
            matches!(claude, ItemBody::Delegation { ref agent_id, ref task, task_status: DelegationStatus::Running, .. }
            if agent_id == "codex" && task == "audit the parser")
        );
        let codex = body(json!({
            "toolCallId": "m2", "title": "mcp.s1.s1_delegate", "kind": "execute", "status": "in_progress",
            "rawInput": { "server": "s1", "tool": "s1_delegate", "arguments": { "agent": "claude", "task": "write docs" } },
            "_meta": { "is_mcp_tool_call": true }
        }));
        assert!(matches!(codex, ItemBody::Delegation { ref agent_id, .. } if agent_id == "claude"));
        let other_server = body(json!({
            "toolCallId": "m3", "title": "mcp.linear.list_issues", "kind": "execute",
            "rawInput": { "server": "linear", "tool": "list_issues", "arguments": {} },
            "_meta": { "is_mcp_tool_call": true }
        }));
        assert!(
            matches!(other_server, ItemBody::Generic { ref tool, ref target, .. }
            if tool == "list_issues" && target.as_deref() == Some("linear"))
        );
        let task = body(json!({
            "toolCallId": "m4", "title": "s1_task", "name": "mcp__s1__s1_task", "kind": "other",
            "rawInput": { "action": "status", "task_id": "tsk_1" }
        }));
        assert!(matches!(task, ItemBody::Generic { ref tool, .. } if tool == "s1_task"));
    }

    #[test]
    fn other_kind_is_inferred_from_raw_input() {
        assert!(matches!(
            body(json!({
                "toolCallId": "t6", "title": "Edit", "kind": "other",
                "rawInput": { "file_path": "/work/sandbox/src/a.rs", "old_string": "a\n", "new_string": "b\n" }
            })),
            ItemBody::EditDiff {
                action: ActionCode::Edit,
                added: 1,
                removed: 1,
                ..
            }
        ));
        assert!(matches!(
            body(
                json!({ "toolCallId": "t7", "title": "grep TODO", "kind": "other", "rawInput": { "pattern": "TODO" } })
            ),
            ItemBody::ReadSearch {
                action: ActionCode::Search,
                ..
            }
        ));
        assert!(matches!(
            body(json!({ "toolCallId": "t8", "title": "Find tools", "name": "ToolSearch", "kind": "other" })),
            ItemBody::Generic { ref tool, .. } if tool == "ToolSearch"
        ));
    }

    #[test]
    fn user_rejected_maps_to_cancelled() {
        let c = call(json!({
            "toolCallId": "r1", "title": "rm x", "kind": "execute", "status": "failed",
            "_meta": { "claudeCode": { "nonExecutionKind": "user-rejected" } }
        }));
        assert_eq!(normalize_tool_call(&c, &ctx()).0, ItemStatus::Cancelled);
    }

    #[test]
    fn tracker_merges_updates_and_keeps_item_id() {
        let mut tracker = ToolCallTracker::default();
        let first = tracker
            .on_call(
                call(json!({ "toolCallId": "t1", "title": "Run", "kind": "execute" })),
                0,
            )
            .item_id
            .clone();
        let tracked = tracker.on_update(
            update(json!({ "toolCallId": "t1", "status": "completed", "content": [{ "type": "terminal", "terminalId": "term_9" }] })),
            1,
        );
        assert_eq!(tracked.item_id, first);
        assert_eq!(tracked.call.status, ToolCallStatus::Completed);
        assert_eq!(tracked.call.title, "Run");
        assert!(tracker.find_by_terminal("term_9").is_some());
        let orphan = update(json!({ "toolCallId": "t2", "title": "Late" }));
        assert_eq!(tracker.on_update(orphan, 2).call.title, "Late");
    }
}
