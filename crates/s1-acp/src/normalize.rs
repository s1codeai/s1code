use std::time::Instant;

use s1_protocol::context::ContextReport;
use s1_protocol::event::Usage;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, PlanEntry, PlanEntryStatus};
use s1_protocol::tool_result::mcp_name;
use s1_provider::tool::mcp_body;
use s1_provider::{DriverEvent, Generated, OutputPace};
use serde_json::{Map, Value};

use crate::client_policy::wrapped_call;

pub fn compaction_row(session: &str, serial: u64, status: ItemStatus) -> DriverEvent {
    DriverEvent::Tool {
        key: format!("compact:{session}:{serial}"),
        status,
        body: ItemBody::compaction(),
        urgent: false,
    }
}

pub fn item_status(update: &Value) -> ItemStatus {
    match update["status"].as_str() {
        Some("cancelled") => ItemStatus::Cancelled,
        Some("completed") => ItemStatus::Completed,
        Some("failed") => ItemStatus::Failed,
        Some("pending") => ItemStatus::Pending,
        _ => ItemStatus::Running,
    }
}

#[derive(Debug, Default)]
pub struct Meter {
    gauge: Option<(u64, u64)>,
    breakdown: Option<[u64; 4]>,
    pace: OutputPace,
    thought: bool,
    called_tools: bool,
}

impl Meter {
    pub fn begin_turn(&mut self) {
        self.pace.reset();
        self.thought = false;
        self.called_tools = false;
    }

    pub fn observe(&mut self, update: &Value, at: Instant) {
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => self.pace.touch(at),
            Some("agent_thought_chunk") => {
                self.thought = true;
                self.pace.touch(at);
            }
            Some("tool_call") => self.called_tools = true,
            _ => {}
        }
    }

    pub fn generated(&mut self, model: Option<String>, usage: &Value) -> Option<Generated> {
        if self.called_tools {
            return None;
        }
        let output = usage["outputTokens"].as_u64()?;
        let hidden = if self.thought {
            0
        } else {
            usage["thoughtTokens"].as_u64().unwrap_or(0)
        };
        self.pace.finish(model, output.saturating_sub(hidden))
    }

    pub fn gauge(&mut self, update: &Value) -> Option<ContextReport> {
        let used = update["used"].as_u64()?;
        let size = update["size"].as_u64()?;
        self.gauge = Some((used, size));
        self.report()
    }

    pub fn turn(&mut self, usage: &Value) -> Usage {
        let field = |key: &str| usage[key].as_u64();
        let input = field("inputTokens");
        let output = field("outputTokens");
        if let (Some(input), Some(output)) = (input, output) {
            self.breakdown = Some([
                field("cachedReadTokens").unwrap_or(0),
                input,
                output,
                field("thoughtTokens").unwrap_or(0),
            ]);
        }
        Usage {
            input_tokens: input,
            output_tokens: output,
            context_tokens: self.gauge.map(|(used, _)| used).filter(|used| *used > 0),
            context_window: self.gauge.map(|(_, size)| size).filter(|size| *size > 0),
            cache_read_tokens: field("cachedReadTokens"),
            cache_write_tokens: field("cachedWriteTokens"),
            reported_cost_nanos: field("costNanos"),
            ..Usage::default()
        }
    }

    pub fn report(&self) -> Option<ContextReport> {
        let (used, size) = self.gauge?;
        let [cached, input, output, thought] = self.breakdown.unwrap_or_default();
        ContextReport::from_turn_tokens(used, size, cached, input, output, thought)
    }
}

pub fn action(tool: &Value) -> ActionCode {
    let action = serde_json::from_value(tool["kind"].clone()).unwrap_or(ActionCode::Call);
    if matches!(
        action,
        ActionCode::Search | ActionCode::Fetch | ActionCode::Call
    ) && tool["title"]
        .as_str()
        .is_some_and(s1_protocol::item::is_web_search_tool)
    {
        ActionCode::Search
    } else {
        action
    }
}

fn command_arg(args: &Map<String, Value>) -> Option<&str> {
    ["CommandLine", "command", "Command"]
        .iter()
        .find_map(|key| {
            args.get(*key)?
                .as_str()
                .and_then(s1_provider::json::non_blank)
        })
}

pub(crate) fn command(tool: &Map<String, Value>) -> Option<&str> {
    let input = tool
        .get("rawInput")
        .and_then(Value::as_object)
        .and_then(command_arg);
    let kind = tool.get("kind").and_then(Value::as_str);
    if kind == Some("execute") {
        input.or_else(|| tool.get("title")?.as_str())
    } else {
        input.filter(|_| kind.is_none())
    }
}

pub(crate) fn exec_body(args: &Map<String, Value>, output: Option<&str>) -> ItemBody {
    let mut exit_code = None;
    let mut text = output.unwrap_or_default();
    if let Some(rest) = text.strip_prefix("Command exited with code ") {
        let digits: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '-')
            .collect();
        exit_code = digits.parse().ok();
    }
    if (exit_code.is_some() || text.starts_with("Command output:"))
        && let Some(at) = text.find("Command output:")
    {
        text = text[at + "Command output:".len()..].trim_start_matches(['\r', '\n']);
    }
    ItemBody::ExecCommand {
        command: command_arg(args).unwrap_or_default().to_owned(),
        cwd: ["Cwd", "cwd"]
            .iter()
            .find_map(|key| args.get(*key)?.as_str())
            .map(str::to_owned),
        exit_code,
        duration_ms: None,
        output: s1_provider::output::from_text(text),
    }
}

fn command_body(update: &Value, command: &str) -> ItemBody {
    let raw = &update["rawOutput"];
    let content = update["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            part["content"]["text"]
                .as_str()
                .or_else(|| part["text"].as_str())
        })
        .collect::<Vec<_>>()
        .join("\n");
    let streams = [raw["stdout"].as_str(), raw["stderr"].as_str()]
        .into_iter()
        .flatten()
        .collect::<String>();
    let output = raw
        .as_str()
        .or_else(|| raw["output"].as_str())
        .unwrap_or(if streams.is_empty() {
            &content
        } else {
            &streams
        });
    let mut args = update["rawInput"].as_object().cloned().unwrap_or_default();
    args.insert("command".into(), Value::String(command.into()));
    let mut body = exec_body(&args, Some(output));
    if let ItemBody::ExecCommand {
        output, exit_code, ..
    } = &mut body
    {
        if let Some(omitted) = raw["omittedBytes"].as_u64()
            && omitted > 0
        {
            output.omitted_bytes = output.omitted_bytes.saturating_add(omitted);
            if output.tail.is_empty() {
                output.tail = std::mem::take(&mut output.head);
            }
        }
        *exit_code = raw["exitStatus"]["exitCode"]
            .as_i64()
            .or_else(|| raw["exitCode"].as_i64())
            .and_then(|code| i32::try_from(code).ok())
            .or(*exit_code);
    }
    body
}

pub fn tool_body(update: &Value, id: &str) -> ItemBody {
    if let Some(diff) = update["content"]
        .as_array()
        .and_then(|content| content.iter().find(|part| part["type"] == "diff"))
        && let Some(path) = diff["path"].as_str()
    {
        let summary = s1_provider::diff::line_diff(
            diff["oldText"].as_str().unwrap_or_default(),
            diff["newText"].as_str().unwrap_or_default(),
        );
        return ItemBody::EditDiff {
            action: action(update),
            path: path.into(),
            new_path: None,
            added: summary.added,
            removed: summary.removed,
            hunks: summary.hunks,
        };
    }
    let result = update
        .get("content")
        .filter(|content| content.as_array().is_none_or(|blocks| !blocks.is_empty()))
        .or_else(|| update.get("rawOutput"))
        .filter(|result| !result.is_null())
        .cloned();
    if let Some(call) = wrapped_call(update) {
        return mcp_body(call.server, call.tool, call.input, result);
    }
    if let Some(command) = update.as_object().and_then(command) {
        return command_body(update, command);
    }
    let input = &update["rawInput"];
    let tool = update["title"].as_str().unwrap_or(id);
    if let Some((server, tool)) = mcp_name(tool) {
        return mcp_body(server, tool, input, result);
    }
    let mut target = update["locations"][0]["path"].as_str();
    if target.is_none() && s1_protocol::item::is_web_search_tool(tool) {
        target = update["rawInput"]["query"].as_str();
    }
    let action = action(update);
    let mut body =
        ItemBody::generic(action, tool, target.map(str::to_owned), result).with_input(input);
    if let ItemBody::Generic {
        viewed_image_path, ..
    } = &mut body
    {
        *viewed_image_path = ItemBody::viewed_image(action, target);
    }
    body
}

pub fn plan_entries(update: &Value) -> Option<Vec<PlanEntry>> {
    let items = update["entries"].as_array()?;
    let entries = items
        .iter()
        .filter_map(|entry| {
            let content = entry["content"].as_str()?.to_owned();
            let status = match entry["status"].as_str() {
                Some("in_progress") => PlanEntryStatus::InProgress,
                Some("completed") => PlanEntryStatus::Completed,
                _ => PlanEntryStatus::Pending,
            };
            Some(PlanEntry { content, status })
        })
        .collect();
    Some(entries)
}

#[cfg(test)]
mod tests {
    use s1_protocol::item::ActionCode;
    use serde_json::json;

    use super::*;

    #[test]
    fn mcp_calls_name_their_server_whichever_way_the_agent_wraps_them() {
        let content = json!([{"type": "content", "content": {"type": "text", "text": "Done"}}]);
        let input = json!({"title": "Parser"});
        let expected = ItemBody::mcp("tracker", "create_issue", &input, Some(content.clone()));
        for call in [
            json!({"title": "mcp__tracker__create_issue", "kind": "other", "rawInput": input}),
            json!({"name": "call_mcp_tool", "title": "Run call_mcp_tool", "kind": "execute", "rawInput": {
                "ServerName": "tracker", "ToolName": "create_issue", "Arguments": input
            }}),
            json!({"title": "mcp__tracker__create_issue", "_meta": {"x.ai/tool": {"name": "use_tool"}}, "rawInput": {
                "tool_name": "tracker__create_issue", "tool_input": input
            }}),
        ] {
            let mut call = call;
            call["content"] = content.clone();
            assert_eq!(tool_body(&call, "tool"), expected, "{call}");
        }
        let raw = json!({"title": "lookup", "rawOutput": {"rows": 3}, "content": []});
        assert!(matches!(
            tool_body(&raw, "tool"),
            ItemBody::Generic { result: Some(result), .. } if result["rows"] == 3
        ));
    }

    #[test]
    fn web_search_uses_search_and_keeps_fetch_and_local_search_distinct() {
        let search = tool_body(
            &json!({"kind": "fetch", "title": "Web Search", "rawInput": {"query": "rust tokio"}}),
            "search",
        );
        assert!(matches!(
            search,
            ItemBody::Generic { action: ActionCode::Search, target: Some(query), .. } if query == "rust tokio"
        ));
        for (kind, title, expected) in [
            ("fetch", "Web Fetch", ActionCode::Fetch),
            ("search", "Find in files", ActionCode::Search),
        ] {
            assert_eq!(
                tool_body(&json!({"kind": kind, "title": title}), "tool").action(),
                Some(expected)
            );
        }
    }

    #[test]
    fn acp_read_uses_only_image_locations() {
        for (kind, path, expected) in [
            ("read", "/workspace/mockup.PNG", true),
            ("read", "note.txt", false),
            ("edit", "mockup.png", false),
        ] {
            let body = tool_body(
                &json!({"kind": kind, "locations": [{"path": path}]}),
                "tool",
            );
            assert_eq!(
                serde_json::to_value(body).unwrap()["viewed_image_path"].as_str(),
                expected.then_some(path)
            );
        }
    }

    #[test]
    fn only_a_turn_without_tools_has_a_measurable_output_pace() {
        let start = Instant::now();
        let later = start + std::time::Duration::from_secs(2);
        let usage = json!({"outputTokens": 300, "thoughtTokens": 100});
        let pace = |kinds: [&str; 2], extra: Option<&str>| {
            let mut meter = Meter::default();
            meter.observe(&json!({"sessionUpdate": "tool_call"}), start);
            meter.begin_turn();
            meter.observe(&json!({"sessionUpdate": kinds[0]}), start);
            if let Some(kind) = extra {
                meter.observe(&json!({"sessionUpdate": kind}), start);
            }
            meter.observe(&json!({"sessionUpdate": kinds[1]}), later);
            meter
                .generated(None, &usage)
                .map(|generated| (generated.tokens, generated.ms))
        };
        let message = "agent_message_chunk";
        assert_eq!(pace([message, message], None), Some((200, 2_000)));
        assert_eq!(
            pace(["agent_thought_chunk", message], None),
            Some((300, 2_000))
        );
        assert_eq!(pace([message, message], Some("tool_call")), None);
    }

    #[test]
    fn usage_updates_and_turn_usage_build_one_context_report() {
        let mut meter = Meter::default();
        assert_eq!(meter.gauge(&json!({"used": 0, "size": 1048576})), None);
        let gauge = meter
            .gauge(&json!({"used": 9655, "size": 1048576}))
            .unwrap();
        assert!(gauge.slices.is_empty());
        let usage = meter.turn(&json!({"inputTokens": 9632, "outputTokens": 23, "cachedReadTokens": 0, "thoughtTokens": 21, "totalTokens": 9655}));
        assert_eq!(usage.context_tokens, Some(9655));
        assert_eq!(usage.context_window, Some(1048576));
        assert_eq!(usage.input_tokens, Some(9632));
        let report = meter.report().unwrap();
        assert_eq!(report.used, 9655);
        assert!(!report.slices.is_empty());
    }
}
