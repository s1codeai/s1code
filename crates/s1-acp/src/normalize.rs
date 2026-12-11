use s1_protocol::context::ContextReport;
use s1_protocol::event::Usage;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, PlanEntry, PlanEntryStatus};
use s1_provider::DriverEvent;
use serde_json::Value;

pub fn compaction_row(session: &str, request: u64) -> DriverEvent {
    DriverEvent::Tool {
        key: format!("compact:{session}:{request}"),
        status: ItemStatus::Completed,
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
}

impl Meter {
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
    let tool = update["title"].as_str().unwrap_or(id);
    let mut target = update["locations"][0]["path"].as_str();
    if target.is_none() && s1_protocol::item::is_web_search_tool(tool) {
        target = update["rawInput"]["query"].as_str();
    }
    let action = action(update);
    ItemBody::Generic {
        viewed_image_path: ItemBody::viewed_image(action, target),
        action,
        tool: tool.into(),
        target: target.map(str::to_owned),
        result: update.get("content").cloned(),
    }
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
