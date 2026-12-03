use crate::attachments::Content;
use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

pub const SDK_VERSION: &str = "0.3.321";
pub const CONVERSATION_NOT_FOUND: &str = "No conversation found with session ID:";

const BASE36: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = (nanos >> ((i % 16) * 8)) as u8 ^ (i as u8).wrapping_mul(31);
        }
    }
    bytes
}

pub fn uuid_v4() -> String {
    let mut bytes = random_bytes::<16>();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

pub fn control_request_id() -> String {
    random_bytes::<13>()
        .iter()
        .map(|b| BASE36[(*b as usize) % BASE36.len()] as char)
        .collect()
}

#[derive(Serialize)]
struct ControlRequest<'a, T: Serialize> {
    request_id: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    request: T,
}

fn control_request<T: Serialize>(request_id: &str, request: T) -> String {
    frame(&ControlRequest {
        request_id,
        kind: "control_request",
        request,
    })
}

fn frame<T: Serialize>(value: &T) -> String {
    let mut line = serde_json::to_string(value).unwrap_or_default();
    line.push('\n');
    line
}

#[derive(Serialize)]
struct SessionInitialize<'a> {
    subtype: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
    #[serde(rename = "promptSuggestions")]
    prompt_suggestions: bool,
    #[serde(rename = "appendSystemPrompt", skip_serializing_if = "Option::is_none")]
    append_system_prompt: Option<&'a str>,
}

pub fn initialize_frame(
    request_id: &str,
    title: Option<&str>,
    append_system_prompt: Option<&str>,
) -> String {
    control_request(
        request_id,
        SessionInitialize {
            subtype: "initialize",
            title,
            prompt_suggestions: false,
            append_system_prompt,
        },
    )
}

pub fn mcp_set_servers_frame(request_id: &str, mcp: &s1_provider::McpServerConfig) -> String {
    control_request(
        request_id,
        serde_json::json!({
            "subtype": "mcp_set_servers",
            "servers": {
                mcp.name.as_str(): {
                    "type": "http",
                    "url": mcp.url,
                    "headers": { "Authorization": mcp.authorization },
                    "timeout": mcp.timeout.as_millis(),
                }
            }
        }),
    )
}

#[derive(Serialize)]
struct ProbeInitialize {
    subtype: &'static str,
    #[serde(rename = "systemPrompt")]
    system_prompt: [&'static str; 1],
}

pub fn probe_initialize_frame(request_id: &str) -> String {
    control_request(
        request_id,
        ProbeInitialize {
            subtype: "initialize",
            system_prompt: [""],
        },
    )
}

#[derive(Serialize)]
struct Subtype {
    subtype: &'static str,
}

pub fn context_usage_frame(request_id: &str) -> String {
    control_request(
        request_id,
        Subtype {
            subtype: "get_context_usage",
        },
    )
}

pub fn interrupt_frame(request_id: &str) -> String {
    control_request(
        request_id,
        Subtype {
            subtype: "interrupt",
        },
    )
}

#[derive(Serialize)]
struct UserMessage<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    message: UserContent<'a>,
    parent_tool_use_id: Option<()>,
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<&'static str>,
    uuid: &'a str,
}

#[derive(Serialize)]
struct UserContent<'a> {
    role: &'static str,
    content: &'a Content,
}

pub fn user_message_frame(content: &Content, uuid: &str, steer: bool) -> String {
    frame(&UserMessage {
        kind: "user",
        message: UserContent {
            role: "user",
            content,
        },
        parent_tool_use_id: None,
        priority: steer.then_some("next"),
        uuid,
    })
}

#[derive(Serialize)]
struct ControlResponse<T: Serialize> {
    #[serde(rename = "type")]
    kind: &'static str,
    response: T,
}

#[derive(Serialize)]
struct Success<'a, T: Serialize> {
    subtype: &'static str,
    request_id: &'a str,
    response: T,
}

#[derive(Serialize)]
struct Failure<'a> {
    subtype: &'static str,
    request_id: &'a str,
    error: &'a str,
}

pub fn success_response<T: Serialize>(request_id: &str, body: T) -> String {
    frame(&ControlResponse {
        kind: "control_response",
        response: Success {
            subtype: "success",
            request_id,
            response: body,
        },
    })
}

pub fn error_response(request_id: &str, error: &str) -> String {
    frame(&ControlResponse {
        kind: "control_response",
        response: Failure {
            subtype: "error",
            request_id,
            error,
        },
    })
}

#[derive(Clone, Debug, Default)]
pub struct OrderedObject(pub Vec<(String, Box<RawValue>)>);

impl OrderedObject {
    pub fn set(&mut self, key: &str, value: Box<RawValue>) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((key.to_owned(), value)),
        }
    }
}

impl Serialize for OrderedObject {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for OrderedObject {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OrderedVisitor;
        impl<'de> Visitor<'de> for OrderedVisitor {
            type Value = OrderedObject;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some((key, value)) = access.next_entry::<String, Box<RawValue>>()? {
                    entries.push((key, value));
                }
                Ok(OrderedObject(entries))
            }
        }
        deserializer.deserialize_map(OrderedVisitor)
    }
}

fn raw(json: String) -> Box<RawValue> {
    RawValue::from_string(json)
        .unwrap_or_else(|_| RawValue::from_string("null".to_owned()).expect("null is valid JSON"))
}

fn raw_string(text: &str) -> Box<RawValue> {
    raw(serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned()))
}

#[derive(Debug, Deserialize)]
pub struct CanUseToolEnvelope {
    pub request_id: String,
    pub request: CanUseToolPayload,
}

#[derive(Debug, Deserialize)]
pub struct CanUseToolPayload {
    #[serde(default)]
    pub input: Option<Box<RawValue>>,
    #[serde(default)]
    pub permission_suggestions: Option<Vec<OrderedObject>>,
}

pub fn minify_json(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_string = false;
    let mut escaped = false;
    for c in raw.chars() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            ' ' | '\t' | '\n' | '\r' => {}
            '"' => {
                in_string = true;
                out.push(c);
            }
            other => out.push(other),
        }
    }
    out
}

pub fn parse_can_use_tool(line: &str) -> Option<CanUseToolEnvelope> {
    serde_json::from_str(&minify_json(line)).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserChoice {
    Accept,
    AcceptForSession,
    Decline,
    Cancel,
}

pub const DECLINED_MESSAGE: &str = "User declined tool execution.";
pub const CANCELLED_MESSAGE: &str = "User cancelled tool execution.";
pub const NO_ACTIVE_TURN_MESSAGE: &str =
    "Claude V2 adapter has no active turn for this tool request.";
pub const PLAN_CAPTURED_MESSAGE: &str = "The client captured your proposed plan. Stop here and wait for the user's feedback or implementation request in a later turn.";

#[derive(Serialize)]
struct AllowResult<'a> {
    behavior: &'static str,
    #[serde(rename = "updatedInput", skip_serializing_if = "Option::is_none")]
    updated_input: Option<&'a RawValue>,
    #[serde(rename = "toolUseID")]
    tool_use_id: &'a str,
    #[serde(rename = "decisionClassification")]
    decision_classification: &'static str,
    #[serde(rename = "updatedPermissions", skip_serializing_if = "Option::is_none")]
    updated_permissions: Option<Vec<OrderedObject>>,
}

#[derive(Serialize)]
struct QuestionAnswerResult<'a> {
    behavior: &'static str,
    #[serde(rename = "updatedInput")]
    updated_input: &'a serde_json::Value,
    #[serde(rename = "toolUseID")]
    tool_use_id: &'a str,
}

pub fn question_answer(
    request_id: &str,
    tool_use_id: &str,
    updated_input: &serde_json::Value,
) -> String {
    success_response(
        request_id,
        QuestionAnswerResult {
            behavior: "allow",
            updated_input,
            tool_use_id,
        },
    )
}

pub fn questions_of(input: &serde_json::Value) -> Vec<s1_protocol::item::Question> {
    let text = |value: &serde_json::Value, key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    input
        .get("questions")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, entry)| {
            let question = text(entry, "question");
            if question.is_empty() {
                return None;
            }
            let header = Some(text(entry, "header"))
                .filter(|header| !header.is_empty())
                .unwrap_or_else(|| format!("Question {}", index + 1));
            let options = entry
                .get("options")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|option| {
                    let label = text(option, "label");
                    if label.is_empty() {
                        return None;
                    }
                    let description = Some(text(option, "description"))
                        .filter(|description| !description.is_empty())
                        .unwrap_or_else(|| label.clone());
                    Some(s1_protocol::item::QuestionOption { label, description })
                })
                .collect();
            Some(s1_protocol::item::Question {
                id: question.clone(),
                header,
                question,
                options,
                multi_select: entry
                    .get("multiSelect")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect()
}

pub fn question_input(
    input: &serde_json::Value,
    answers: &std::collections::BTreeMap<String, Vec<String>>,
) -> serde_json::Value {
    let joined: serde_json::Map<String, serde_json::Value> = answers
        .iter()
        .map(|(question, values)| {
            (
                question.clone(),
                serde_json::Value::String(values.join(", ")),
            )
        })
        .collect();
    serde_json::json!({
        "questions": input.get("questions").cloned().unwrap_or(serde_json::Value::Array(Vec::new())),
        "answers": joined,
    })
}

#[derive(Serialize)]
struct DenyResult<'a> {
    behavior: &'static str,
    message: &'a str,
    #[serde(rename = "toolUseID")]
    tool_use_id: &'a str,
    #[serde(
        rename = "decisionClassification",
        skip_serializing_if = "Option::is_none"
    )]
    decision_classification: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    interrupt: Option<bool>,
}

pub struct DecisionInput<'a> {
    pub tool_name: &'a str,
    pub tool_input: Option<&'a RawValue>,
    pub tool_use_id: &'a str,
    pub suggestions: Option<&'a [OrderedObject]>,
}

pub fn permission_result(request_id: &str, choice: UserChoice, input: &DecisionInput) -> String {
    match choice {
        UserChoice::Accept | UserChoice::AcceptForSession => {
            let for_session = choice == UserChoice::AcceptForSession;
            success_response(
                request_id,
                AllowResult {
                    behavior: "allow",
                    updated_input: input.tool_input,
                    tool_use_id: input.tool_use_id,
                    decision_classification: if for_session {
                        "user_permanent"
                    } else {
                        "user_temporary"
                    },
                    updated_permissions: for_session
                        .then(|| session_permission_updates(input.tool_name, input.suggestions)),
                },
            )
        }
        UserChoice::Decline | UserChoice::Cancel => {
            let cancel = choice == UserChoice::Cancel;
            success_response(
                request_id,
                DenyResult {
                    behavior: "deny",
                    message: if cancel {
                        CANCELLED_MESSAGE
                    } else {
                        DECLINED_MESSAGE
                    },
                    tool_use_id: input.tool_use_id,
                    decision_classification: Some("user_reject"),
                    interrupt: cancel.then_some(true),
                },
            )
        }
    }
}

pub fn plain_deny(request_id: &str, message: &str, tool_use_id: &str) -> String {
    success_response(
        request_id,
        DenyResult {
            behavior: "deny",
            message,
            tool_use_id,
            decision_classification: None,
            interrupt: None,
        },
    )
}

pub fn session_permission_updates(
    tool_name: &str,
    suggestions: Option<&[OrderedObject]>,
) -> Vec<OrderedObject> {
    let updates: Vec<OrderedObject> = suggestions
        .unwrap_or_default()
        .iter()
        .map(|suggestion| {
            let mut update = suggestion.clone();
            update.set("destination", raw_string("session"));
            update
        })
        .collect();
    if !updates.is_empty() {
        return updates;
    }
    let rules = serde_json::json!([{ "toolName": tool_name }]).to_string();
    vec![OrderedObject(vec![
        ("type".to_owned(), raw_string("addRules")),
        ("rules".to_owned(), raw(rules)),
        ("behavior".to_owned(), raw_string("allow")),
        ("destination".to_owned(), raw_string("session")),
    ])]
}

#[derive(Serialize)]
struct ElicitationDecline {
    action: &'static str,
}

pub fn elicitation_decline(request_id: &str) -> String {
    success_response(request_id, ElicitationDecline { action: "decline" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn can_use_tool(line: &str) -> CanUseToolEnvelope {
        parse_can_use_tool(line).expect("valid can_use_tool")
    }

    fn decision<'a>(
        envelope: &'a CanUseToolEnvelope,
        tool_name: &'a str,
        tool_use_id: &'a str,
    ) -> DecisionInput<'a> {
        DecisionInput {
            tool_name,
            tool_input: envelope.request.input.as_deref(),
            tool_use_id,
            suggestions: envelope.request.permission_suggestions.as_deref(),
        }
    }

    const WRITE_REQUEST: &str = r#"{"type":"control_request","request_id":"cli-1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"/tmp/x/.claude-denied-write.txt","content":"approval fixture"},"permission_suggestions":[{"type":"setMode","mode":"acceptEdits","destination":"session"}],"display_name":"Write","description":".claude-denied-write.txt","tool_use_id":"toolu_016StH6rgvnkDxU2MWt46gYE"}}"#;

    const BASH_REQUEST: &str = r#"{"type":"control_request","request_id":"cli-2","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"printf 'codex app-server approval fixture' > .codex-probe-write-action.txt","description":"Write exact text to .codex-probe-write-action.txt"},"permission_suggestions":[{"type":"addDirectories","directories":["/private/var/folders/T/fixture"],"destination":"localSettings"}],"blocked_path":"/private/var/folders/T/fixture/.codex-probe-write-action.txt","display_name":"Bash","tool_use_id":"toolu_01CUcXE2dtk9uUvh3LpAWzhK"}}"#;

    #[test]
    fn mcp_set_servers_registers_an_http_server_like_t3() {
        let mcp = s1_provider::McpServerConfig {
            name: "s1code".into(),
            direct_name: "s1code-direct".into(),
            url: "http://127.0.0.1:4100/mcp".into(),
            authorization: "Bearer abc".into(),
            direct_tools: Vec::new(),
            timeout: std::time::Duration::from_secs(3900),
        };
        let frame: serde_json::Value =
            serde_json::from_str(&mcp_set_servers_frame("r1", &mcp)).unwrap();
        assert_eq!(frame["type"], "control_request");
        assert_eq!(frame["request"]["subtype"], "mcp_set_servers");
        let server = &frame["request"]["servers"]["s1code"];
        assert_eq!(server["type"], "http");
        assert_eq!(server["url"], "http://127.0.0.1:4100/mcp");
        assert_eq!(server["headers"]["Authorization"], "Bearer abc");
        assert_eq!(server["timeout"], 3_900_000);
    }

    #[test]
    fn initialize_frame_matches_sdk_serialization() {
        assert_eq!(
            initialize_frame("k3j9x0a1b2c", Some("Fix the build"), None),
            "{\"request_id\":\"k3j9x0a1b2c\",\"type\":\"control_request\",\"request\":{\"subtype\":\"initialize\",\"title\":\"Fix the build\",\"promptSuggestions\":false}}\n"
        );
        assert_eq!(
            initialize_frame("abc", None, None),
            "{\"request_id\":\"abc\",\"type\":\"control_request\",\"request\":{\"subtype\":\"initialize\",\"promptSuggestions\":false}}\n"
        );
        assert_eq!(
            initialize_frame("abc", None, Some("## s1code orchestration")),
            "{\"request_id\":\"abc\",\"type\":\"control_request\",\"request\":{\"subtype\":\"initialize\",\"promptSuggestions\":false,\"appendSystemPrompt\":\"## s1code orchestration\"}}\n"
        );
        assert_eq!(
            probe_initialize_frame("abc"),
            "{\"request_id\":\"abc\",\"type\":\"control_request\",\"request\":{\"subtype\":\"initialize\",\"systemPrompt\":[\"\"]}}\n"
        );
    }

    #[test]
    fn user_message_frame_matches_recorded_prompt() {
        assert_eq!(
            user_message_frame(
                &Content::Text("Run this exact shell command".into()),
                "99a8b580-5528-4f14-b057-e5bf7b2769d5",
                false
            ),
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Run this exact shell command\"},\"parent_tool_use_id\":null,\"uuid\":\"99a8b580-5528-4f14-b057-e5bf7b2769d5\"}\n"
        );
        assert_eq!(
            user_message_frame(&Content::Text("also this".into()), "u-2", true),
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"also this\"},\"parent_tool_use_id\":null,\"priority\":\"next\",\"uuid\":\"u-2\"}\n"
        );
    }

    #[test]
    fn interrupt_frame_has_no_cancel_queued() {
        assert_eq!(
            interrupt_frame("r1"),
            "{\"request_id\":\"r1\",\"type\":\"control_request\",\"request\":{\"subtype\":\"interrupt\"}}\n"
        );
    }

    #[test]
    fn allow_once_echoes_input_and_tool_use_id() {
        let envelope = can_use_tool(BASH_REQUEST);
        let line = permission_result(
            &envelope.request_id,
            UserChoice::Accept,
            &decision(&envelope, "Bash", "toolu_01CUcXE2dtk9uUvh3LpAWzhK"),
        );
        assert_eq!(
            line,
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"cli-2\",\"response\":{\"behavior\":\"allow\",\"updatedInput\":{\"command\":\"printf 'codex app-server approval fixture' > .codex-probe-write-action.txt\",\"description\":\"Write exact text to .codex-probe-write-action.txt\"},\"toolUseID\":\"toolu_01CUcXE2dtk9uUvh3LpAWzhK\",\"decisionClassification\":\"user_temporary\"}}}\n"
        );
    }

    #[test]
    fn allow_for_session_rewrites_suggestion_destinations() {
        let envelope = can_use_tool(BASH_REQUEST);
        let line = permission_result(
            &envelope.request_id,
            UserChoice::AcceptForSession,
            &decision(&envelope, "Bash", "toolu_01CUcXE2dtk9uUvh3LpAWzhK"),
        );
        assert_eq!(
            line,
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"cli-2\",\"response\":{\"behavior\":\"allow\",\"updatedInput\":{\"command\":\"printf 'codex app-server approval fixture' > .codex-probe-write-action.txt\",\"description\":\"Write exact text to .codex-probe-write-action.txt\"},\"toolUseID\":\"toolu_01CUcXE2dtk9uUvh3LpAWzhK\",\"decisionClassification\":\"user_permanent\",\"updatedPermissions\":[{\"type\":\"addDirectories\",\"directories\":[\"/private/var/folders/T/fixture\"],\"destination\":\"session\"}]}}}\n"
        );
    }

    #[test]
    fn allow_for_session_without_suggestions_adds_a_tool_rule() {
        let line = r#"{"type":"control_request","request_id":"cli-3","request":{"subtype":"can_use_tool","tool_name":"WebFetch","input":{"url":"https://example.com"},"tool_use_id":"toolu_3"}}"#;
        let envelope = can_use_tool(line);
        let response = permission_result(
            &envelope.request_id,
            UserChoice::AcceptForSession,
            &decision(&envelope, "WebFetch", "toolu_3"),
        );
        assert_eq!(
            response,
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"cli-3\",\"response\":{\"behavior\":\"allow\",\"updatedInput\":{\"url\":\"https://example.com\"},\"toolUseID\":\"toolu_3\",\"decisionClassification\":\"user_permanent\",\"updatedPermissions\":[{\"type\":\"addRules\",\"rules\":[{\"toolName\":\"WebFetch\"}],\"behavior\":\"allow\",\"destination\":\"session\"}]}}}\n"
        );
    }

    #[test]
    fn decline_matches_recorded_fixture() {
        let envelope = can_use_tool(WRITE_REQUEST);
        let line = permission_result(
            &envelope.request_id,
            UserChoice::Decline,
            &decision(&envelope, "Write", "toolu_016StH6rgvnkDxU2MWt46gYE"),
        );
        assert_eq!(
            line,
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"cli-1\",\"response\":{\"behavior\":\"deny\",\"message\":\"User declined tool execution.\",\"toolUseID\":\"toolu_016StH6rgvnkDxU2MWt46gYE\",\"decisionClassification\":\"user_reject\"}}}\n"
        );
    }

    #[test]
    fn cancel_sets_interrupt() {
        let envelope = can_use_tool(WRITE_REQUEST);
        let line = permission_result(
            &envelope.request_id,
            UserChoice::Cancel,
            &decision(&envelope, "Write", "toolu_016StH6rgvnkDxU2MWt46gYE"),
        );
        assert_eq!(
            line,
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"cli-1\",\"response\":{\"behavior\":\"deny\",\"message\":\"User cancelled tool execution.\",\"toolUseID\":\"toolu_016StH6rgvnkDxU2MWt46gYE\",\"decisionClassification\":\"user_reject\",\"interrupt\":true}}}\n"
        );
    }

    #[test]
    fn plain_deny_and_error_and_hook_shapes() {
        assert_eq!(
            plain_deny("r", NO_ACTIVE_TURN_MESSAGE, "toolu_9"),
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"r\",\"response\":{\"behavior\":\"deny\",\"message\":\"Claude V2 adapter has no active turn for this tool request.\",\"toolUseID\":\"toolu_9\"}}}\n"
        );
        assert_eq!(
            error_response("r", "Unsupported control request subtype: x"),
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"error\",\"request_id\":\"r\",\"error\":\"Unsupported control request subtype: x\"}}\n"
        );
        assert_eq!(
            elicitation_decline("r"),
            "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"r\",\"response\":{\"action\":\"decline\"}}}\n"
        );
    }

    #[test]
    fn echoed_input_is_compact_like_json_stringify() {
        let line = "{\"type\": \"control_request\", \"request_id\": \"r\", \"request\": {\"subtype\": \"can_use_tool\", \"input\": {\"command\": \"echo  a b\", \"n\": [1, 2]}, \"tool_use_id\": \"t\"}}";
        let envelope = can_use_tool(line);
        assert_eq!(
            envelope.request.input.as_deref().map(RawValue::get),
            Some("{\"command\":\"echo  a b\",\"n\":[1,2]}")
        );
        assert_eq!(minify_json("{\"a\\\" b\": 1}"), "{\"a\\\" b\":1}");
    }

    #[test]
    fn ids_have_expected_shapes() {
        let id = uuid_v4();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        let request = control_request_id();
        assert_eq!(request.len(), 13);
        assert!(request.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(uuid_v4(), uuid_v4());
    }
}
