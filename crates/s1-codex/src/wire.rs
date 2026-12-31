use std::collections::BTreeMap;
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use s1_provider::attachment::{image_mime_from_bytes, prompt_text};
use s1_provider::audio::audio_bytes;
use s1_provider::{Instruction, McpServerConfig, Prompt, SavedAttachment};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::catalog::default_reasoning_effort;

const MAX_AUDIO_BYTES: u64 = 50 * 1024 * 1024;
pub const CLIENT_NAME: &str = "s1code";
pub const ORIGINATOR_ENV: &str = "CODEX_INTERNAL_ORIGINATOR_OVERRIDE";
pub const APP_SERVER_ARGS: [&str; 3] = ["app-server", "-c", "thread_unload_delay_secs=0"];
pub const OPT_OUT_NOTIFICATION_METHODS: [&str; 1] = ["turn/diff/updated"];
pub const THREAD_IN_USE_MESSAGE: &str = "This conversation is open in another Codex client, such as the Codex app, the Codex CLI, or an IDE extension. Codex lets one client write to a conversation at a time. Quit that client, then send your message again.";
pub const EMPTY_TURN_MESSAGE: &str = "Turn requires non-empty text or attachments.";
pub const DEFAULT_FAILURE_MESSAGE: &str = "Provider turn failed.";
pub const REASONING_SUMMARIES: [&str; 4] = ["auto", "concise", "detailed", "none"];

pub fn initialize_params(version: &str) -> Value {
    json!({
        "clientInfo": client_info(version),
        "capabilities": {
            "experimentalApi": true,
            "optOutNotificationMethods": OPT_OUT_NOTIFICATION_METHODS,
        },
    })
}

pub fn probe_initialize_params(version: &str) -> Value {
    json!({
        "clientInfo": client_info(version),
        "capabilities": { "experimentalApi": true },
    })
}

fn client_info(version: &str) -> Value {
    json!({ "name": CLIENT_NAME, "title": CLIENT_NAME, "version": version })
}

#[derive(Clone, Copy, Serialize)]
struct McpHeaders<'a> {
    #[serde(rename = "Authorization")]
    authorization: &'a str,
}

#[derive(Clone, Copy, Serialize)]
struct McpServerEntry<'a> {
    url: &'a str,
    tool_timeout_sec: u64,
    http_headers: McpHeaders<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disabled_tools: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled_tools: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    omit_tools_from: Option<&'static [&'static str]>,
    tools: &'a BTreeMap<&'a str, ToolEntry>,
}

#[derive(Clone, Copy, Serialize)]
struct ToolEntry {
    approval_mode: &'static str,
}

pub fn thread_config(mcp: Option<&McpServerConfig>, leads: bool) -> Value {
    let mut config = Map::new();
    config.insert("tools.update_plan.enabled".into(), json!(true));
    config.insert("mcp_optional_startup_grace_ms".into(), json!(10_000));
    config.insert(
        "features.concurrent_reasoning_summaries".into(),
        json!(true),
    );
    config.insert(
        "features.default_mode_request_user_input".into(),
        json!(true),
    );
    if leads {
        config.insert("features.multi_agent".into(), json!(false));
        config.insert("features.multi_agent_v2".into(), json!(false));
    }
    if let Some(mcp) = mcp {
        let unasked = ToolEntry {
            approval_mode: "approve",
        };
        let tools = mcp
            .unasked_tools
            .iter()
            .map(|tool| (tool.as_str(), unasked))
            .collect();
        let server = McpServerEntry {
            url: &mcp.url,
            tool_timeout_sec: mcp.timeout.as_secs(),
            http_headers: McpHeaders {
                authorization: &mcp.authorization,
            },
            disabled_tools: None,
            enabled_tools: None,
            omit_tools_from: None,
            tools: &tools,
        };
        let shared = McpServerEntry {
            disabled_tools: Some(&mcp.direct_tools),
            ..server
        };
        let direct = McpServerEntry {
            enabled_tools: Some(&mcp.direct_tools),
            omit_tools_from: Some(&["code_mode", "deferred"]),
            ..server
        };
        config.insert(format!("mcp_servers.{}", mcp.name), json!(shared));
        config.insert(format!("mcp_servers.{}", mcp.direct_name), json!(direct));
    }
    Value::Object(config)
}

#[derive(Serialize)]
struct RuntimeParams<'a> {
    cwd: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<&'a str>,
    config: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResumeParams<'a> {
    thread_id: &'a str,
    exclude_turns: bool,
    #[serde(flatten)]
    runtime: RuntimeParams<'a>,
}

fn runtime_params<'a>(
    cwd: &'a str,
    model: Option<&'a str>,
    mcp: Option<&McpServerConfig>,
    leads: bool,
) -> RuntimeParams<'a> {
    RuntimeParams {
        cwd,
        model,
        config: thread_config(mcp, leads),
    }
}

pub fn thread_start_params(
    cwd: &str,
    model: Option<&str>,
    mcp: Option<&McpServerConfig>,
    leads: bool,
) -> Value {
    json!(runtime_params(cwd, model, mcp, leads))
}

pub fn thread_resume_params(
    thread_id: &str,
    cwd: &str,
    model: Option<&str>,
    mcp: Option<&McpServerConfig>,
    leads: bool,
) -> Value {
    json!(ResumeParams {
        thread_id,
        exclude_turns: true,
        runtime: runtime_params(cwd, model, mcp, leads),
    })
}

pub fn additional_context(instructions: &[Instruction]) -> Option<Value> {
    if instructions.is_empty() {
        return None;
    }
    Some(Value::Object(
        instructions
            .iter()
            .map(|i| {
                (
                    i.key.clone(),
                    json!({ "kind": "application", "value": i.text }),
                )
            })
            .collect(),
    ))
}

pub fn id_in<'a>(value: &'a Value, object: &str) -> Option<&'a str> {
    value.get(object)?.get("id")?.as_str()
}

pub fn thread_id_params(thread_id: &str) -> Value {
    json!({ "threadId": thread_id })
}

pub fn config_read_params(cwd: &str) -> Value {
    json!({ "cwd": cwd, "includeLayers": false })
}

pub fn configured_reasoning_summary(config_read: &Value) -> Option<&'static str> {
    let value = config_read
        .get("config")?
        .get("model_reasoning_summary")?
        .as_str()?;
    REASONING_SUMMARIES.iter().copied().find(|s| *s == value)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnPolicy {
    pub approval_policy: Value,
    pub approvals_reviewer: &'static str,
    pub sandbox_policy: Value,
}

pub fn turn_policy(mode: PermissionMode, extra_roots: &[PathBuf]) -> TurnPolicy {
    let workspace_write = || {
        if extra_roots.is_empty() {
            json!({ "type": "workspaceWrite" })
        } else {
            json!({ "type": "workspaceWrite", "writableRoots": extra_roots })
        }
    };
    match mode {
        PermissionMode::ApprovalRequired => TurnPolicy {
            approval_policy: json!("untrusted"),
            approvals_reviewer: "user",
            sandbox_policy: json!({ "type": "readOnly" }),
        },
        PermissionMode::AutoAcceptEdits => TurnPolicy {
            approval_policy: json!("on-request"),
            approvals_reviewer: "user",
            sandbox_policy: workspace_write(),
        },
        PermissionMode::Auto => TurnPolicy {
            approval_policy: json!("on-request"),
            approvals_reviewer: "auto_review",
            sandbox_policy: workspace_write(),
        },
        PermissionMode::FullAccess => TurnPolicy {
            approval_policy: json!({
                "granular": {
                    "mcp_elicitations": true,
                    "request_permissions": false,
                    "rules": false,
                    "sandbox_approval": false,
                    "skill_approval": false,
                }
            }),
            approvals_reviewer: "user",
            sandbox_policy: json!({ "type": "dangerFullAccess" }),
        },
    }
}

pub fn text_input(text: &str) -> Vec<Value> {
    if text.is_empty() {
        Vec::new()
    } else {
        vec![json!({ "type": "text", "text": text })]
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InputError {
    #[error("Invalid attachment id '{0}'")]
    Unresolved(String),
    #[error("Failed to read attachment '{0}'.")]
    Unreadable(String),
}

pub fn user_input(prompt: &Prompt) -> Result<Vec<Value>, InputError> {
    let attachments = &prompt.attachments;
    let mut input = text_input(&prompt_text(&prompt.text, attachments));
    for saved in attachments
        .iter()
        .filter(|saved| saved.attachment.is_native_image())
    {
        let id = &saved.attachment.id;
        let path = saved
            .path
            .as_deref()
            .ok_or_else(|| InputError::Unresolved(id.clone()))?;
        let bytes = std::fs::read(path).map_err(|_| InputError::Unreadable(id.clone()))?;
        let mime = image_mime_from_bytes(&bytes).unwrap_or(&saved.attachment.mime_type);
        input.push(json!({
            "type": "image",
            "url": format!("data:{mime};base64,{}", STANDARD.encode(&bytes)),
        }));
    }
    if prompt.audio_input {
        input.extend(local_audio(attachments));
    }
    Ok(input)
}

fn local_audio(attachments: &[SavedAttachment]) -> Vec<Value> {
    let mut total = 0;
    let mut input = Vec::new();
    for saved in attachments {
        if let (Some(size), Some(path)) = (audio_bytes(saved), &saved.path) {
            total += size;
            input.push(json!({"type": "localAudio", "path": path}));
        }
    }
    if total > MAX_AUDIO_BYTES {
        input.clear();
    }
    input
}

pub struct TurnStart<'a> {
    pub thread_id: &'a str,
    pub input: Vec<Value>,
    pub cwd: &'a str,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub service_tier: Option<&'a str>,
    pub summary: &'a str,
    pub mode: PermissionMode,
    pub extra_roots: &'a [PathBuf],
    pub interaction_mode: InteractionMode,
    pub additional_context: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TurnStartParams<'a> {
    thread_id: &'a str,
    input: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    additional_context: Option<Value>,
    cwd: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<&'a str>,
    summary: &'a str,
    #[serde(flatten)]
    policy: TurnPolicy,
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_tier: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    collaboration_mode: Option<CollaborationMode<'a>>,
}

#[derive(Serialize)]
struct CollaborationMode<'a> {
    mode: &'a str,
    settings: CollaborationSettings<'a>,
}

#[derive(Serialize)]
struct CollaborationSettings<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
}

pub fn turn_start_params(turn: TurnStart<'_>) -> Value {
    let effort = turn
        .effort
        .filter(|e| !e.is_empty())
        .or_else(|| turn.model.and_then(default_reasoning_effort));
    let collaboration_mode = turn.model.map(|model| CollaborationMode {
        mode: turn.interaction_mode.as_str(),
        settings: CollaborationSettings {
            model,
            reasoning_effort: effort,
        },
    });
    json!(TurnStartParams {
        thread_id: turn.thread_id,
        input: turn.input,
        additional_context: turn.additional_context,
        cwd: turn.cwd,
        model: turn.model,
        summary: turn.summary,
        policy: turn_policy(turn.mode, turn.extra_roots),
        effort,
        service_tier: turn.service_tier.filter(|t| !t.is_empty()),
        collaboration_mode,
    })
}

pub fn turn_interrupt_params(thread_id: &str, turn_id: &str) -> Value {
    json!({ "threadId": thread_id, "turnId": turn_id })
}

pub fn turn_steer_params(thread_id: &str, turn_id: &str, input: &[Value]) -> Value {
    json!({ "expectedTurnId": turn_id, "input": input, "threadId": thread_id })
}

pub fn terminate_terminal_params(thread_id: &str, process_id: &str) -> Value {
    json!({ "threadId": thread_id, "processId": process_id })
}

pub fn model_list_params(cursor: Option<&str>) -> Value {
    match cursor {
        Some(cursor) => json!({ "cursor": cursor }),
        None => json!({}),
    }
}

pub fn skills_list_params(cwd: &str) -> Value {
    json!({ "cwds": [cwd], "forceReload": true })
}

pub fn thread_turns_page_params(thread_id: &str, cursor: Option<&str>) -> Value {
    json!({
        "threadId": thread_id,
        "cursor": cursor,
        "limit": 100,
        "sortDirection": "desc",
        "itemsView": "summary",
    })
}

pub fn thread_revert_params(thread_id: &str, before_turn_id: &str) -> Value {
    json!({ "threadId": thread_id, "beforeTurnId": before_turn_id })
}

pub const RATE_LIMITS_UPDATED: &str = "account/rateLimits/updated";

pub fn rate_limits_read_params() -> Value {
    json!({ "excludeResetCreditDetails": true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_leaves_out_the_mcp_app_extension() {
        assert_eq!(
            initialize_params("0.1.0"),
            json!({
                "clientInfo": { "name": "s1code", "title": "s1code", "version": "0.1.0" },
                "capabilities": {
                    "experimentalApi": true,
                    "optOutNotificationMethods": ["turn/diff/updated"]
                }
            })
        );
        assert_eq!(
            probe_initialize_params("0.1.0"),
            json!({
                "clientInfo": { "name": "s1code", "title": "s1code", "version": "0.1.0" },
                "capabilities": { "experimentalApi": true }
            })
        );
    }

    #[test]
    fn thread_start_and_resume_params() {
        let config = json!({
            "tools.update_plan.enabled": true,
            "mcp_optional_startup_grace_ms": 10000,
            "features.concurrent_reasoning_summaries": true,
                "features.default_mode_request_user_input": true
        });
        assert_eq!(
            thread_start_params("/w", Some("gpt-6-luna"), None, false),
            json!({ "cwd": "/w", "model": "gpt-6-luna", "config": config })
        );
        assert_eq!(
            thread_start_params("/w", None, None, false),
            json!({ "cwd": "/w", "config": config })
        );
        assert_eq!(
            thread_resume_params("thr", "/w", Some("gpt-6-luna"), None, false),
            json!({
                "threadId": "thr",
                "excludeTurns": true,
                "cwd": "/w",
                "model": "gpt-6-luna",
                "config": config
            })
        );
    }

    fn turn(mode: PermissionMode, model: Option<&str>) -> Value {
        turn_in(mode, InteractionMode::Default, model)
    }

    fn turn_in(
        mode: PermissionMode,
        interaction_mode: InteractionMode,
        model: Option<&str>,
    ) -> Value {
        turn_start_params(TurnStart {
            thread_id: "thr",
            input: text_input("hi"),
            cwd: "/w",
            model,
            effort: None,
            service_tier: None,
            summary: "auto",
            mode,
            extra_roots: &[],
            interaction_mode,
            additional_context: None,
        })
    }

    #[test]
    fn plan_mode_rides_every_turn() {
        let plan = turn_in(
            PermissionMode::FullAccess,
            InteractionMode::Plan,
            Some("gpt-6-luna"),
        );
        assert_eq!(plan["collaborationMode"]["mode"], "plan");
        assert_eq!(plan["collaborationMode"]["settings"]["model"], "gpt-6-luna");
        let default = turn(PermissionMode::FullAccess, Some("gpt-6-luna"));
        assert_eq!(default["collaborationMode"]["mode"], "default");
    }

    #[test]
    fn mcp_servers_and_context_are_injected() {
        let mcp = McpServerConfig {
            name: "s1code".into(),
            direct_name: "s1code-direct".into(),
            url: "http://127.0.0.1:4100/mcp".into(),
            authorization: "Bearer abc".into(),
            direct_tools: vec!["s1_thread_wait".into(), "delegate_task".into()],
            unasked_tools: vec!["project_memory".into()],
            timeout: std::time::Duration::from_secs(3900),
        };
        let config = thread_config(Some(&mcp), false);
        let main = &config["mcp_servers.s1code"];
        assert_eq!(main["url"], "http://127.0.0.1:4100/mcp");
        assert_eq!(main["http_headers"]["Authorization"], "Bearer abc");
        assert_eq!(main["tool_timeout_sec"], 3900);
        assert_eq!(
            main["tools"],
            json!({"project_memory": {"approval_mode": "approve"}})
        );
        assert_eq!(
            main["disabled_tools"],
            json!(["s1_thread_wait", "delegate_task"])
        );
        let direct = &config["mcp_servers.s1code-direct"];
        assert_eq!(
            direct["enabled_tools"],
            json!(["s1_thread_wait", "delegate_task"])
        );
        assert_eq!(direct["omit_tools_from"], json!(["code_mode", "deferred"]));
        let context = additional_context(&[Instruction {
            key: "s1code_orchestration_01".into(),
            text: "## s1code orchestration".into(),
        }])
        .unwrap();
        assert_eq!(
            context,
            json!({ "s1code_orchestration_01": { "kind": "application", "value": "## s1code orchestration" } })
        );
        assert!(additional_context(&[]).is_none());
    }

    #[test]
    fn a_lead_starts_without_codex_subagents() {
        let lead = thread_resume_params("thr", "/w", None, None, true);
        assert_eq!(lead["config"]["features.multi_agent"], false);
        assert_eq!(lead["config"]["features.multi_agent_v2"], false);
        let chat = thread_start_params("/w", None, None, false);
        assert!(chat["config"].get("features.multi_agent").is_none());
    }

    #[test]
    fn explicit_effort_and_tier_override_defaults() {
        let params = turn_start_params(TurnStart {
            thread_id: "thr",
            input: text_input("hi"),
            cwd: "/w",
            model: Some("gpt-6-astra"),
            effort: Some("xhigh"),
            service_tier: Some("priority"),
            summary: "auto",
            mode: PermissionMode::ApprovalRequired,
            extra_roots: &[],
            interaction_mode: InteractionMode::Default,
            additional_context: None,
        });
        assert_eq!(params["effort"], "xhigh");
        assert_eq!(params["serviceTier"], "priority");
        assert_eq!(
            params["collaborationMode"]["settings"]["reasoning_effort"],
            "xhigh"
        );
        let fallback = turn(PermissionMode::ApprovalRequired, Some("gpt-6-astra"));
        assert_eq!(fallback["effort"], "medium");
        assert!(fallback.get("serviceTier").is_none());
    }

    #[test]
    fn turn_start_approval_required() {
        assert_eq!(
            turn(PermissionMode::ApprovalRequired, Some("gpt-6-luna")),
            json!({
                "threadId": "thr",
                "input": [{ "type": "text", "text": "hi" }],
                "cwd": "/w",
                "model": "gpt-6-luna",
                "summary": "auto",
                "approvalsReviewer": "user",
                "approvalPolicy": "untrusted",
                "sandboxPolicy": { "type": "readOnly" },
                "collaborationMode": { "mode": "default", "settings": { "model": "gpt-6-luna" } }
            })
        );
    }

    #[test]
    fn auto_mode_uses_codex_auto_review() {
        let policy = turn_policy(PermissionMode::Auto, &[]);
        assert_eq!(policy.approval_policy, json!("on-request"));
        assert_eq!(policy.approvals_reviewer, "auto_review");
        assert_eq!(policy.sandbox_policy, json!({ "type": "workspaceWrite" }));
    }

    #[test]
    fn turn_start_auto_accept_edits() {
        assert_eq!(
            turn(PermissionMode::AutoAcceptEdits, Some("gpt-6-luna")),
            json!({
                "threadId": "thr",
                "input": [{ "type": "text", "text": "hi" }],
                "cwd": "/w",
                "model": "gpt-6-luna",
                "summary": "auto",
                "approvalsReviewer": "user",
                "approvalPolicy": "on-request",
                "sandboxPolicy": { "type": "workspaceWrite" },
                "collaborationMode": { "mode": "default", "settings": { "model": "gpt-6-luna" } }
            })
        );
    }

    #[test]
    fn turn_start_full_access_with_astra_effort() {
        assert_eq!(
            turn(PermissionMode::FullAccess, Some("gpt-6-astra")),
            json!({
                "threadId": "thr",
                "input": [{ "type": "text", "text": "hi" }],
                "cwd": "/w",
                "model": "gpt-6-astra",
                "summary": "auto",
                "approvalsReviewer": "user",
                "approvalPolicy": {
                    "granular": {
                        "mcp_elicitations": true,
                        "request_permissions": false,
                        "rules": false,
                        "sandbox_approval": false,
                        "skill_approval": false
                    }
                },
                "sandboxPolicy": { "type": "dangerFullAccess" },
                "effort": "medium",
                "collaborationMode": {
                    "mode": "default",
                    "settings": { "model": "gpt-6-astra", "reasoning_effort": "medium" }
                }
            })
        );
    }

    #[test]
    fn turn_start_without_model_omits_model_fields() {
        let params = turn(PermissionMode::ApprovalRequired, None);
        assert!(params.get("model").is_none());
        assert!(params.get("collaborationMode").is_none());
        assert!(params.get("effort").is_none());
        assert_eq!(params["summary"], "auto");
    }

    #[test]
    fn image_attachments_follow_the_text_as_data_urls() {
        use s1_protocol::attachment::{Attachment, AttachmentKind};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.png");
        std::fs::write(&path, b"GIF89a").unwrap();
        let saved = SavedAttachment {
            attachment: Attachment {
                kind: AttachmentKind::Image,
                id: "thr-1".into(),
                name: "shot.png".into(),
                mime_type: "image/png".into(),
                size_bytes: 6,
                source: None,
            },
            path: Some(path.clone()),
            text: None,
        };
        let prompt = |text: &str, attachments: &[SavedAttachment]| Prompt {
            text: text.into(),
            attachments: attachments.to_vec(),
            ..Prompt::default()
        };
        let input = user_input(&prompt("Look", std::slice::from_ref(&saved))).unwrap();
        assert_eq!(
            input,
            vec![
                json!({ "type": "text", "text": format!("Look\n\n[Attached image \"shot.png\" is saved at: {}]", path.display()) }),
                json!({ "type": "image", "url": "data:image/gif;base64,R0lGODlh" }),
            ]
        );
        let missing = SavedAttachment {
            path: None,
            ..saved
        };
        assert_eq!(
            user_input(&prompt("", &[missing])),
            Err(InputError::Unresolved("thr-1".into()))
        );
    }

    #[test]
    fn audio_files_go_to_models_that_hear_and_stay_paths_for_the_rest() {
        use s1_protocol::attachment::{Attachment, AttachmentKind};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memo.mp3");
        std::fs::write(&path, [0xff, 0xfb, 0x90, 0]).unwrap();
        let memo = SavedAttachment {
            attachment: Attachment {
                kind: AttachmentKind::File,
                id: "thr-1".into(),
                name: "memo.mp3".into(),
                mime_type: "audio/mpeg".into(),
                size_bytes: 4,
                source: None,
            },
            path: Some(path.clone()),
            text: None,
        };
        let mut prompt = Prompt {
            attachments: vec![memo],
            ..Prompt::default()
        };
        let text = json!({ "type": "text", "text": format!("[Attached file \"memo.mp3\" is saved at: {}]", path.display()) });
        assert_eq!(user_input(&prompt).unwrap(), std::slice::from_ref(&text));
        prompt.audio_input = true;
        assert_eq!(
            user_input(&prompt).unwrap(),
            [text, json!({ "type": "localAudio", "path": path })]
        );
        std::fs::write(&path, "not audio").unwrap();
        assert_eq!(user_input(&prompt).unwrap().len(), 1);
    }

    #[test]
    fn interrupt_steer_and_terminal_params() {
        assert_eq!(
            turn_interrupt_params("thr", "trn"),
            json!({ "threadId": "thr", "turnId": "trn" })
        );
        assert_eq!(
            turn_steer_params("thr", "trn", &text_input("more")),
            json!({
                "expectedTurnId": "trn",
                "input": [{ "type": "text", "text": "more" }],
                "threadId": "thr"
            })
        );
        assert_eq!(
            terminate_terminal_params("thr", "87302"),
            json!({ "threadId": "thr", "processId": "87302" })
        );
        assert_eq!(
            config_read_params("/w"),
            json!({ "cwd": "/w", "includeLayers": false })
        );
    }

    #[test]
    fn reasoning_summary_comes_from_config_or_defaults() {
        assert_eq!(
            configured_reasoning_summary(
                &json!({ "config": { "model_reasoning_summary": "concise" } })
            ),
            Some("concise")
        );
        assert_eq!(
            configured_reasoning_summary(&json!({ "config": {}, "origins": {} })),
            None
        );
        assert_eq!(
            configured_reasoning_summary(
                &json!({ "config": { "model_reasoning_summary": "bogus" } })
            ),
            None
        );
    }
}
