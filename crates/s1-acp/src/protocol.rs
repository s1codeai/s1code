use std::collections::{BTreeMap, HashSet};

use s1_protocol::context::ContextReport;
use s1_protocol::event::Usage;
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, PlanEntry, PlanEntryStatus};
use s1_protocol::model::ModelInfo;
use s1_protocol::permission::Decision;
use s1_provider::DriverEvent;
use serde_json::{Value, json};

pub(crate) fn initialize(name: &str, version: &str) -> Value {
    let info = json!({"name": name, "version": version});
    json!({
        "protocolVersion": 2,
        "info": info,
        "capabilities": {},
        "clientInfo": info,
        "clientCapabilities": {}
    })
}

pub(crate) fn is_v2(hello: &Value) -> bool {
    hello["info"].is_object()
}

pub(crate) fn session_capability(hello: &Value, capability: &str) -> bool {
    hello["agentCapabilities"]["sessionCapabilities"][capability].is_object()
        || hello["agentCapabilities"]["session_capabilities"][capability].is_object()
        || hello["capabilities"]["session"][capability].is_object()
        || (is_v2(hello)
            && hello["capabilities"]["session"].is_object()
            && matches!(capability, "resume" | "close"))
}

pub(crate) fn error_message(error: &Value) -> Option<&str> {
    error["message"].as_str().or_else(|| error.as_str())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionMeta {
    pub current_model: Option<String>,
    pub model_config_id: Option<String>,
    pub effort_config_id: Option<String>,
    pub mode_config_id: Option<String>,
    pub has_legacy_modes: bool,
    pub has_legacy_models: bool,
    pub models: Vec<ModelInfo>,
    pub efforts: Vec<String>,
    pub commands: HashSet<String>,
}

pub fn is_compact_command(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("/compact")
}

pub fn command_names(update: &Value) -> HashSet<String> {
    update["availableCommands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| command["name"].as_str())
        .map(str::to_owned)
        .collect()
}

pub fn compaction_row(session: &str, request: u64) -> DriverEvent {
    DriverEvent::Tool {
        key: format!("compact:{session}:{request}"),
        status: ItemStatus::Completed,
        body: ItemBody::Generic {
            viewed_image_path: None,
            action: ActionCode::Call,
            tool: "context_compaction".into(),
            target: None,
            result: None,
        },
        urgent: false,
    }
}

pub fn parse_session_meta(result: &Value) -> SessionMeta {
    let mut meta = SessionMeta {
        current_model: result["models"]["currentModelId"]
            .as_str()
            .map(str::to_owned),
        has_legacy_modes: result["modes"]["availableModes"].is_array(),
        has_legacy_models: result["models"]["availableModels"].is_array(),
        ..SessionMeta::default()
    };

    let mut efforts = Vec::new();
    let mut effort_names = BTreeMap::new();
    let mut default_effort = None;
    let mut config_models = Vec::new();

    if let Some(options) = result["configOptions"].as_array() {
        let has_canonical_effort = options
            .iter()
            .any(|option| option["category"] == "thought_level");
        for option in options {
            let Some(id) = option["id"]
                .as_str()
                .or_else(|| option["configId"].as_str())
            else {
                continue;
            };
            let category = option["category"].as_str().unwrap_or_default();
            let category =
                if !has_canonical_effort && category == "thinking" && option["type"] == "select" {
                    "thought_level"
                } else {
                    category
                };
            match category {
                "thought_level" => {
                    meta.effort_config_id = Some(id.to_owned());
                    default_effort = option["currentValue"].as_str().map(str::to_owned);
                    for (value, name) in collect_select_options(&option["options"]) {
                        if !efforts.contains(&value) {
                            efforts.push(value.clone());
                            if name != value {
                                effort_names.insert(value, name);
                            }
                        }
                    }
                }
                "model" => {
                    meta.model_config_id = Some(id.to_owned());
                    let current = option["currentValue"].as_str();
                    if meta.current_model.is_none() {
                        meta.current_model = current.map(str::to_owned);
                    }
                    for (value, name) in collect_select_options(&option["options"]) {
                        let is_default = current == Some(value.as_str());
                        config_models.push((value, name, is_default));
                    }
                }
                "mode" => {
                    meta.mode_config_id = Some(id.to_owned());
                }
                _ => {}
            }
        }
    }

    if let Some(available) = result["models"]["availableModels"].as_array() {
        let current = result["models"]["currentModelId"].as_str();
        for entry in available {
            let Some(id) = entry["modelId"].as_str() else {
                continue;
            };
            let name = entry["name"].as_str().unwrap_or(id);
            meta.models.push(ModelInfo {
                is_default: current == Some(id),
                efforts: efforts.clone(),
                effort_names: effort_names.clone(),
                default_effort: default_effort.clone(),
                ..ModelInfo::new(id, name)
            });
        }
    } else if !config_models.is_empty() {
        for (value, name, is_default) in config_models {
            meta.models.push(ModelInfo {
                is_default,
                efforts: efforts.clone(),
                effort_names: effort_names.clone(),
                default_effort: default_effort.clone(),
                ..ModelInfo::new(&value, &name)
            });
        }
    }

    if meta.models.is_empty() && !efforts.is_empty() {
        meta.models.push(ModelInfo {
            is_default: true,
            efforts: efforts.clone(),
            effort_names,
            default_effort,
            ..ModelInfo::new("default", "Default")
        });
    }

    meta.efforts = efforts;
    meta
}

fn collect_select_options(value: &Value) -> Vec<(String, String)> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        if let Some(nested) = item["options"].as_array() {
            for child in nested {
                if let Some(val) = child["value"].as_str() {
                    let name = child["name"].as_str().unwrap_or(val);
                    out.push((val.to_owned(), name.to_owned()));
                }
            }
        } else if let Some(val) = item["value"].as_str() {
            let name = item["name"].as_str().unwrap_or(val);
            out.push((val.to_owned(), name.to_owned()));
        }
    }
    out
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

pub fn outcome(options: &Value, decision: Decision) -> Value {
    let preferred: &[&str] = match decision {
        Decision::Deny => &["reject_once"],
        Decision::AllowOnce => &["allow_once"],
        Decision::AllowSession => &["allow_always", "allow_once"],
    };
    let Some(list) = options.as_array() else {
        return json!({"outcome": "cancelled"});
    };
    for kind in preferred {
        if let Some(id) = list
            .iter()
            .find(|o| o["kind"] == *kind)
            .and_then(|o| o["optionId"].as_str())
        {
            return json!({"outcome": "selected", "optionId": id});
        }
    }
    json!({"outcome": "cancelled"})
}

pub(crate) fn auto_outcome(options: &Value) -> Value {
    let once = outcome(options, Decision::AllowOnce);
    if once["outcome"] == "selected" {
        once
    } else {
        outcome(options, Decision::AllowSession)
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
    let viewed_image_path = target
        .filter(|path| {
            update["kind"] == "read"
                && s1_protocol::attachment::workspace_image_mime(path).is_some()
        })
        .map(str::to_owned);
    ItemBody::Generic {
        viewed_image_path,
        action: action(update),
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
mod permission_tests {
    use super::*;

    #[test]
    fn declining_without_a_one_time_option_cancels() {
        assert_eq!(
            outcome(
                &json!([{"kind":"reject_always","optionId":"forever"}]),
                Decision::Deny
            ),
            json!({"outcome":"cancelled"})
        );
    }
}
