use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::model::{Effort, Price};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        content: ToolResultContent,
        #[serde(default, skip_serializing_if = "is_false")]
        is_error: bool,
    },
    #[serde(untagged)]
    Other(Value),
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Block {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    pub fn reminder(text: &str) -> Self {
        Self::text(format!("<system-reminder>\n{text}\n</system-reminder>"))
    }

    pub fn tool_result(tool_use_id: &str, content: ToolResultContent, is_error: bool) -> Self {
        Self::ToolResult {
            tool_use_id: tool_use_id.to_owned(),
            content,
            is_error,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            _ => None,
        }
    }

    pub fn as_tool_use(&self) -> Option<ToolUse<'_>> {
        match self {
            Self::ToolUse { id, name, input } => Some(ToolUse { id, name, input }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ToolUse<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub input: &'a Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolResultContent {
    Text(String),
    References(Vec<ToolReference>),
}

impl ToolResultContent {
    pub fn text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::References(references) => serde_json::to_string(references).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "tool_reference")]
pub struct ToolReference {
    pub tool_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CacheControl {
    Ephemeral,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename = "text")]
pub struct SystemBlock {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<CacheControl>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "open_schema")]
    pub input_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defer_loading: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub fn open_schema() -> Value {
    serde_json::json!({ "type": "object", "additionalProperties": true })
}

impl ApiTool {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        Self {
            name: name.into(),
            description: Some(description.into()),
            input_schema,
            defer_loading: None,
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingDisplay {
    Summarized,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Thinking {
    Adaptive { display: ThinkingDisplay },
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutputFormat {
    JsonSchema { schema: Value },
}

#[derive(Clone, Debug, Serialize)]
pub struct OutputConfig {
    pub effort: Effort,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<OutputFormat>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentRequest<'a> {
    pub model: &'static str,
    pub max_tokens: u32,
    pub thinking: Thinking,
    pub output_config: OutputConfig,
    pub cache_control: CacheControl,
    pub system: Vec<SystemBlock>,
    pub tools: &'a [ApiTool],
    pub messages: &'a [Message],
}

#[derive(Clone, Debug, Serialize)]
pub struct ShellRequest {
    pub model: &'static str,
    pub max_tokens: u32,
    pub output_config: OutputConfig,
    pub system: String,
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    StopSequence,
    PauseTurn,
    Refusal,
    MaxSteps,
    FailedEarly,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Response {
    pub content: Vec<Block>,
    pub stop_reason: Option<StopReason>,
    pub usage: ApiUsage,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ApiUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    pub cache_read_input_tokens: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

impl Usage {
    pub fn add(&mut self, usage: &ApiUsage) {
        self.input += usage.input_tokens;
        self.output += usage.output_tokens;
        self.cache_write += usage.cache_creation_input_tokens.unwrap_or(0);
        self.cache_read += usage.cache_read_input_tokens.unwrap_or(0);
    }

    pub fn merge(&mut self, other: &Usage) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
    }

    pub fn cost(&self, price: Option<Price>) -> f64 {
        let Some(price) = price else {
            return 0.0;
        };
        let tokens = [
            (self.input, price.input),
            (self.output, price.output),
            (self.cache_write, price.cache_write),
            (self.cache_read, price.cache_read),
        ];
        tokens
            .iter()
            .map(|(count, rate)| *count as f64 * rate)
            .sum::<f64>()
            / 1e6
    }

    pub fn describe(&self) -> String {
        format!(
            "input {}, output {}, cacheWrite {}, cacheRead {}",
            self.input, self.output, self.cache_write, self.cache_read
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn unknown_blocks_round_trip_untouched() {
        let thinking = json!({ "type": "thinking", "thinking": "…", "signature": "sig" });
        let block: Block = serde_json::from_value(thinking.clone()).unwrap();
        assert_eq!(block, Block::Other(thinking.clone()));
        assert_eq!(serde_json::to_value(&block).unwrap(), thinking);
    }

    #[test]
    fn tool_results_carry_references_or_text() {
        let loaded = Block::tool_result(
            "toolu_1",
            ToolResultContent::References(vec![ToolReference {
                tool_name: "mcp__s1code__delegate_task".into(),
            }]),
            false,
        );
        assert_eq!(
            serde_json::to_value(&loaded).unwrap(),
            json!({
                "type": "tool_result",
                "tool_use_id": "toolu_1",
                "content": [{ "type": "tool_reference", "tool_name": "mcp__s1code__delegate_task" }],
            })
        );
        let failed = Block::tool_result("toolu_2", ToolResultContent::Text("no".into()), true);
        assert_eq!(
            serde_json::to_value(&failed).unwrap(),
            json!({ "type": "tool_result", "tool_use_id": "toolu_2", "content": "no", "is_error": true })
        );
    }

    #[test]
    fn response_stop_reasons_decode() {
        let response: Response = serde_json::from_value(json!({
            "content": [{ "type": "text", "text": "hi", "citations": null }],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 3, "output_tokens": 4, "cache_read_input_tokens": null },
        }))
        .unwrap();
        assert_eq!(response.stop_reason, Some(StopReason::EndTurn));
        assert_eq!(response.content[0].as_text(), Some("hi"));
    }
}
