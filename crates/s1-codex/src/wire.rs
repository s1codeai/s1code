use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use s1_protocol::model::{
    LimitWindow, LimitWindowKind, ModelInfo, ProviderSkill, ServiceTier, SkillScope, Timestamp,
    UsageLimits,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use s1_provider::attachment::{image_mime_from_bytes, prompt_text};
use s1_provider::{Instruction, McpServerConfig, SavedAttachment};
use serde::Serialize;
use serde_json::{Map, Value, json};

pub const CLIENT_NAME: &str = "s1code";
pub const ORIGINATOR_ENV: &str = "CODEX_INTERNAL_ORIGINATOR_OVERRIDE";
pub const APP_SERVER_ARGS: [&str; 3] = ["app-server", "-c", "thread_unload_delay_secs=0"];
pub const OPT_OUT_NOTIFICATION_METHODS: [&str; 1] = ["turn/diff/updated"];
pub const PREFERRED_DEFAULT_MODELS: [&str; 3] = ["gpt-6-astra", "gpt-5.6-sol", "gpt-5.6-terra"];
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
}

pub fn thread_config(mcp: Option<&McpServerConfig>) -> Value {
    let mut config = Map::new();
    config.insert("tools.update_plan.enabled".into(), json!(true));
    config.insert("mcp_optional_startup_grace_ms".into(), json!(10_000));
    config.insert(
        "features.concurrent_reasoning_summaries".into(),
        json!(true),
    );
    if let Some(mcp) = mcp {
        let server = McpServerEntry {
            url: &mcp.url,
            tool_timeout_sec: mcp.timeout.as_secs(),
            http_headers: McpHeaders {
                authorization: &mcp.authorization,
            },
            disabled_tools: None,
            enabled_tools: None,
            omit_tools_from: None,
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

fn runtime_params(
    cwd: &str,
    model: Option<&str>,
    mcp: Option<&McpServerConfig>,
) -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("cwd".into(), json!(cwd));
    if let Some(model) = model {
        params.insert("model".into(), json!(model));
    }
    params.insert("config".into(), thread_config(mcp));
    params
}

pub fn thread_start_params(cwd: &str, model: Option<&str>, mcp: Option<&McpServerConfig>) -> Value {
    Value::Object(runtime_params(cwd, model, mcp))
}

pub fn thread_resume_params(
    thread_id: &str,
    cwd: &str,
    model: Option<&str>,
    mcp: Option<&McpServerConfig>,
) -> Value {
    let mut params = Map::new();
    params.insert("threadId".into(), json!(thread_id));
    params.insert("excludeTurns".into(), json!(true));
    params.extend(runtime_params(cwd, model, mcp));
    Value::Object(params)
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

#[derive(Clone, Debug, PartialEq)]
pub struct TurnPolicy {
    pub approval_policy: Value,
    pub approvals_reviewer: &'static str,
    pub sandbox_policy: Value,
}

pub fn turn_policy(mode: PermissionMode) -> TurnPolicy {
    match mode {
        PermissionMode::ApprovalRequired => TurnPolicy {
            approval_policy: json!("untrusted"),
            approvals_reviewer: "user",
            sandbox_policy: json!({ "type": "readOnly" }),
        },
        PermissionMode::AutoAcceptEdits => TurnPolicy {
            approval_policy: json!("on-request"),
            approvals_reviewer: "user",
            sandbox_policy: json!({ "type": "workspaceWrite" }),
        },
        PermissionMode::Auto => TurnPolicy {
            approval_policy: json!("on-request"),
            approvals_reviewer: "auto_review",
            sandbox_policy: json!({ "type": "workspaceWrite" }),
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

pub fn model_family(slug: &str) -> &str {
    if slug.starts_with("openai.gpt-") {
        &slug["openai.".len()..]
    } else {
        slug
    }
}

pub fn default_reasoning_effort(model: &str) -> Option<&'static str> {
    (model_family(model) == "gpt-6-astra").then_some("medium")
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

pub fn user_input(text: &str, attachments: &[SavedAttachment]) -> Result<Vec<Value>, InputError> {
    let mut input = text_input(&prompt_text(text, attachments));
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
    Ok(input)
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
    pub interaction_mode: InteractionMode,
    pub additional_context: Option<Value>,
}

pub fn turn_start_params(turn: TurnStart<'_>) -> Value {
    let policy = turn_policy(turn.mode);
    let effort = turn
        .effort
        .filter(|e| !e.is_empty())
        .or_else(|| turn.model.and_then(default_reasoning_effort));
    let mut params = Map::new();
    params.insert("threadId".into(), json!(turn.thread_id));
    params.insert("input".into(), Value::Array(turn.input));
    if let Some(context) = turn.additional_context {
        params.insert("additionalContext".into(), context);
    }
    params.insert("cwd".into(), json!(turn.cwd));
    if let Some(model) = turn.model {
        params.insert("model".into(), json!(model));
    }
    params.insert("summary".into(), json!(turn.summary));
    params.insert("approvalsReviewer".into(), json!(policy.approvals_reviewer));
    params.insert("approvalPolicy".into(), policy.approval_policy);
    params.insert("sandboxPolicy".into(), policy.sandbox_policy);
    if let Some(effort) = effort {
        params.insert("effort".into(), json!(effort));
    }
    if let Some(tier) = turn.service_tier.filter(|t| !t.is_empty()) {
        params.insert("serviceTier".into(), json!(tier));
    }
    if let Some(model) = turn.model {
        let mut settings = Map::new();
        settings.insert("model".into(), json!(model));
        if let Some(effort) = effort {
            settings.insert("reasoning_effort".into(), json!(effort));
        }
        params.insert(
            "collaborationMode".into(),
            json!({ "mode": turn.interaction_mode.as_str(), "settings": settings }),
        );
    }
    Value::Object(params)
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

pub fn pick_default_model(models: &[Value]) -> Option<String> {
    let slug = |model: &Value| {
        model
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    PREFERRED_DEFAULT_MODELS
        .iter()
        .find_map(|preferred| {
            models.iter().find(|model| {
                model
                    .get("model")
                    .and_then(Value::as_str)
                    .is_some_and(|s| model_family(s) == *preferred)
            })
        })
        .or_else(|| {
            models
                .iter()
                .find(|model| model.get("isDefault").and_then(Value::as_bool) == Some(true))
        })
        .and_then(slug)
}

pub fn skills_list_params(cwd: &str) -> Value {
    json!({ "cwds": [cwd], "forceReload": true })
}

fn non_empty_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

pub fn skill_infos(response: &Value, cwd: &str) -> Vec<ProviderSkill> {
    let entries = response
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let Some(entry) = entries
        .iter()
        .find(|entry| entry.get("cwd").and_then(Value::as_str) == Some(cwd))
        .or_else(|| entries.first())
    else {
        return Vec::new();
    };
    entry
        .get("skills")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|skill| skill.get("enabled").and_then(Value::as_bool) != Some(false))
        .filter_map(|skill| {
            let name = non_empty_str(skill, "name")?;
            let interface = skill.get("interface").unwrap_or(&Value::Null);
            let description = non_empty_str(skill, "shortDescription")
                .or_else(|| non_empty_str(interface, "shortDescription"))
                .or_else(|| non_empty_str(skill, "description"))
                .map(str::to_owned);
            let scope = match non_empty_str(skill, "scope") {
                Some("user") => Some(SkillScope::User),
                Some("repo") => Some(SkillScope::Project),
                Some("system" | "admin") => Some(SkillScope::System),
                _ => None,
            };
            Some(ProviderSkill {
                name: name.to_owned(),
                description,
                scope,
                invoke: format!("${name}"),
            })
        })
        .collect()
}

pub fn model_infos(models: &[Value]) -> Vec<ModelInfo> {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    models
        .iter()
        .filter_map(|model| {
            let model_id = text(model, "model").or_else(|| text(model, "id"))?;
            let name = text(model, "displayName")
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| model_id.clone());
            let efforts = model
                .get("supportedReasoningEfforts")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|e| text(e, "reasoningEffort"))
                        .collect()
                })
                .unwrap_or_default();
            let mut service_tiers: Vec<ServiceTier> = model
                .get("serviceTiers")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|tier| {
                            let id = text(tier, "id")?;
                            let name = text(tier, "name").unwrap_or_else(|| id.clone());
                            Some(ServiceTier { id, name })
                        })
                        .collect()
                })
                .unwrap_or_default();
            if service_tiers.is_empty()
                && let Some(tiers) = model.get("additionalSpeedTiers").and_then(Value::as_array)
            {
                service_tiers.extend(tiers.iter().filter_map(Value::as_str).map(|id| {
                    ServiceTier {
                        id: id.to_owned(),
                        name: id.to_owned(),
                    }
                }));
            }
            Some(ModelInfo {
                default_effort: text(model, "defaultReasoningEffort"),
                is_default: model.get("isDefault").and_then(Value::as_bool) == Some(true),
                hidden: model.get("hidden").and_then(Value::as_bool) == Some(true),
                efforts,
                service_tiers,
                default_service_tier: text(model, "defaultServiceTier"),
                ..ModelInfo::new(&model_id, &name)
            })
        })
        .collect()
}

pub fn version_from_user_agent(user_agent: &str) -> Option<String> {
    let (_, rest) = user_agent.split_once('/')?;
    let version: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    (!version.is_empty()).then_some(version)
}

pub fn cli_version(stdout: &str) -> Option<String> {
    stdout.split_whitespace().find_map(|token| {
        let token = token.strip_prefix('v').unwrap_or(token);
        is_cli_version(token).then(|| token.to_owned())
    })
}

fn is_cli_version(token: &str) -> bool {
    let (core, pre) = match token.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (token, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && pre.is_none_or(|pre| {
            !pre.is_empty()
                && pre
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        })
}

pub fn error_info_code(info: &Value) -> Option<String> {
    match info {
        Value::String(code) => Some(code.clone()),
        Value::Object(map) => map.keys().next().cloned(),
        _ => None,
    }
}

pub fn error_info_is_auth(info: &Value) -> bool {
    if info.as_str() == Some("unauthorized") {
        return true;
    }
    info.as_object()
        .and_then(|map| map.values().next())
        .and_then(|detail| detail.get("httpStatusCode"))
        .and_then(Value::as_i64)
        == Some(401)
}

pub fn is_archived_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    contains_word(&lower, "codex unarchive")
        || phrase_with_token(&lower, "session ", " is archived")
}

pub fn is_closing_error(message: &str) -> bool {
    phrase_with_token(&message.to_lowercase(), "thread ", " is closing")
}

pub fn is_active_writer_error(code: i64, message: &str) -> bool {
    code == -32600 && message.contains("already has an active writer")
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn boundary_before(text: &str, index: usize) -> bool {
    text[..index]
        .chars()
        .next_back()
        .is_none_or(|c| !is_word_char(c))
}

fn boundary_after(text: &str, index: usize) -> bool {
    text[index..]
        .chars()
        .next()
        .is_none_or(|c| !is_word_char(c))
}

fn contains_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle)
        .any(|(i, _)| boundary_before(text, i) && boundary_after(text, i + needle.len()))
}

fn phrase_with_token(text: &str, head: &str, tail: &str) -> bool {
    text.match_indices(head).any(|(i, _)| {
        if !boundary_before(text, i) {
            return false;
        }
        let rest = &text[i + head.len()..];
        let token_len = rest
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(rest.len(), |(n, _)| n);
        token_len > 0
            && rest[token_len..].starts_with(tail)
            && boundary_after(rest, token_len + tail.len())
    })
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

fn limit_window(window: &Value, fallback: LimitWindowKind) -> Option<LimitWindow> {
    let used = window.get("usedPercent")?.as_f64()?;
    let kind = match window.get("windowDurationMins").and_then(Value::as_u64) {
        Some(minutes) if minutes <= 24 * 60 => LimitWindowKind::FiveHour,
        Some(_) => LimitWindowKind::Weekly,
        None => fallback,
    };
    let resets_at = window
        .get("resetsAt")
        .and_then(Value::as_i64)
        .map(|at| if at < 100_000_000_000 { at * 1000 } else { at });
    Some(LimitWindow {
        kind,
        used_percent: used.round().clamp(0.0, 100.0) as u8,
        resets_at,
    })
}

pub fn usage_limits(snapshot: &Value, now: Timestamp) -> Option<UsageLimits> {
    let windows: Vec<LimitWindow> = [
        ("primary", LimitWindowKind::FiveHour),
        ("secondary", LimitWindowKind::Weekly),
    ]
    .into_iter()
    .filter_map(|(field, fallback)| limit_window(snapshot.get(field)?, fallback))
    .collect();
    let plan = snapshot
        .get("planType")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if windows.is_empty() && plan.is_none() {
        return None;
    }
    let mut limits = UsageLimits {
        plan,
        windows: Vec::new(),
        updated_at: now,
    };
    limits.merge(UsageLimits {
        plan: None,
        windows,
        updated_at: now,
    });
    Some(limits)
}

#[cfg(test)]
mod tests {
    #[test]
    fn rate_limit_snapshot_maps_windows_by_duration() {
        let snapshot = json!({
            "limitId": "codex", "planType": "plus",
            "primary": { "usedPercent": 12.4, "windowDurationMins": 300, "resetsAt": 1_796_490_000 },
            "secondary": { "usedPercent": 41.0, "windowDurationMins": 10080, "resetsAt": null },
            "credits": null
        });
        let limits = usage_limits(&snapshot, 5).unwrap();
        assert_eq!(limits.plan.as_deref(), Some("plus"));
        assert_eq!(limits.updated_at, 5);
        assert_eq!(
            limits.windows,
            vec![
                LimitWindow {
                    kind: LimitWindowKind::FiveHour,
                    used_percent: 12,
                    resets_at: Some(1_796_490_000_000)
                },
                LimitWindow {
                    kind: LimitWindowKind::Weekly,
                    used_percent: 41,
                    resets_at: None
                },
            ]
        );
        assert!(
            usage_limits(
                &json!({ "primary": null, "secondary": null, "planType": null }),
                5
            )
            .is_none()
        );
    }

    use super::*;

    #[test]
    fn skills_pick_the_requested_cwd_and_skip_disabled_ones() {
        let response = json!({"data": [
            {"cwd": "/other", "skills": [{"name": "elsewhere", "enabled": true}]},
            {"cwd": "/repo", "skills": [
                {"name": "review", "description": "Long text", "scope": "repo", "enabled": true,
                 "interface": {"shortDescription": "Review changes"}},
                {"name": "off", "enabled": false},
                {"name": "plain", "description": "Plain skill", "scope": "user"},
                {"name": " ", "enabled": true}
            ]}
        ]});
        let skills = skill_infos(&response, "/repo");
        assert_eq!(
            skills,
            [
                ProviderSkill {
                    name: "review".into(),
                    description: Some("Review changes".into()),
                    scope: Some(SkillScope::Project),
                    invoke: "$review".into(),
                },
                ProviderSkill {
                    name: "plain".into(),
                    description: Some("Plain skill".into()),
                    scope: Some(SkillScope::User),
                    invoke: "$plain".into(),
                },
            ]
        );
        assert_eq!(skill_infos(&response, "/missing")[0].name, "elsewhere");
        assert!(skill_infos(&json!({}), "/repo").is_empty());
    }

    #[test]
    fn initialize_matches_t3_shape_without_mcp_app_extension() {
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
            "features.concurrent_reasoning_summaries": true
        });
        assert_eq!(
            thread_start_params("/w", Some("gpt-6-luna"), None),
            json!({ "cwd": "/w", "model": "gpt-6-luna", "config": config })
        );
        assert_eq!(
            thread_start_params("/w", None, None),
            json!({ "cwd": "/w", "config": config })
        );
        assert_eq!(
            thread_resume_params("thr", "/w", Some("gpt-6-luna"), None),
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
            interaction_mode,
            additional_context: None,
        })
    }

    #[test]
    fn plan_mode_rides_every_turn_like_t3() {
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
    fn mcp_servers_and_context_are_injected_like_t3() {
        let mcp = McpServerConfig {
            name: "s1code".into(),
            direct_name: "s1code-direct".into(),
            url: "http://127.0.0.1:4100/mcp".into(),
            authorization: "Bearer abc".into(),
            direct_tools: vec!["s1_thread_wait".into(), "delegate_task".into()],
            timeout: std::time::Duration::from_secs(3900),
        };
        let config = thread_config(Some(&mcp));
        let main = &config["mcp_servers.s1code"];
        assert_eq!(main["url"], "http://127.0.0.1:4100/mcp");
        assert_eq!(main["http_headers"]["Authorization"], "Bearer abc");
        assert_eq!(main["tool_timeout_sec"], 3900);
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
    fn model_catalog_maps_efforts_and_tiers() {
        let models = model_infos(&[
            json!({
                "id": "gpt-6.2-sol", "model": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol",
                "isDefault": true, "hidden": false, "defaultReasoningEffort": "low",
                "supportedReasoningEfforts": [
                    { "reasoningEffort": "low", "description": "" },
                    { "reasoningEffort": "max", "description": "" }
                ],
                "serviceTiers": [{ "id": "priority", "name": "Fast", "description": "" }]
            }),
            json!({ "model": "bare", "displayName": " " }),
            json!({ "displayName": "no id" }),
        ]);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "GPT-6.2-Sol");
        assert!(models[0].is_default);
        assert_eq!(models[0].efforts, vec!["low", "max"]);
        assert_eq!(models[0].default_effort.as_deref(), Some("low"));
        assert_eq!(models[0].service_tiers[0].name, "Fast");
        assert_eq!(models[1].name, "bare");
        assert!(models[1].efforts.is_empty());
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
    fn auto_mode_uses_codex_auto_review_like_t3() {
        let policy = turn_policy(PermissionMode::Auto);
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
        };
        let input = user_input("Look", std::slice::from_ref(&saved)).unwrap();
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
            user_input("", &[missing]),
            Err(InputError::Unresolved("thr-1".into()))
        );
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

    #[test]
    fn default_model_prefers_t3_families_then_is_default() {
        let models = vec![
            json!({ "model": "gpt-5.6-terra", "isDefault": false }),
            json!({ "model": "gpt-6-luna", "isDefault": true }),
            json!({ "model": "openai.gpt-5.6-sol", "isDefault": false }),
        ];
        assert_eq!(
            pick_default_model(&models).as_deref(),
            Some("openai.gpt-5.6-sol")
        );
        let plain = vec![
            json!({ "model": "o9", "isDefault": false }),
            json!({ "model": "gpt-6-luna", "isDefault": true }),
        ];
        assert_eq!(pick_default_model(&plain).as_deref(), Some("gpt-6-luna"));
        assert_eq!(pick_default_model(&[json!({ "model": "x" })]), None);
        assert_eq!(
            default_reasoning_effort("openai.gpt-6-astra"),
            Some("medium")
        );
        assert_eq!(default_reasoning_effort("gpt-6-luna"), None);
    }

    #[test]
    fn versions_are_parsed_like_t3() {
        assert_eq!(
            version_from_user_agent(
                "t3code_desktop/0.156.1 (Debian 13.0.0; x86_64) unknown (t3code_desktop; 0.1.0)"
            )
            .as_deref(),
            Some("0.156.1")
        );
        assert_eq!(
            cli_version("codex-cli 0.172.0\n").as_deref(),
            Some("0.172.0")
        );
        assert_eq!(
            cli_version("codex-cli 0.160.0-alpha.1").as_deref(),
            Some("0.160.0-alpha.1")
        );
        assert_eq!(cli_version("0.1.4161006").as_deref(), Some("0.1.4161006"));
        assert_eq!(cli_version("nothing here"), None);
    }

    #[test]
    fn resume_error_patterns() {
        assert!(is_archived_error(
            "session 019f-abc is archived; run `codex unarchive`"
        ));
        assert!(is_archived_error("Please run codex unarchive first"));
        assert!(!is_archived_error("session is archived"));
        assert!(is_closing_error("thread 019f is closing"));
        assert!(!is_closing_error("thread 019f is closingly"));
        assert!(is_active_writer_error(
            -32600,
            "thread 019f already has an active writer"
        ));
        assert!(!is_active_writer_error(
            -32603,
            "already has an active writer"
        ));
    }

    #[test]
    fn error_info_codes() {
        assert_eq!(
            error_info_code(&json!("serverOverloaded")).as_deref(),
            Some("serverOverloaded")
        );
        assert_eq!(
            error_info_code(&json!({ "responseTooManyFailedAttempts": { "httpStatusCode": 429 } }))
                .as_deref(),
            Some("responseTooManyFailedAttempts")
        );
        assert_eq!(error_info_code(&Value::Null), None);
        assert!(error_info_is_auth(&json!("unauthorized")));
        assert!(error_info_is_auth(
            &json!({ "httpConnectionFailed": { "httpStatusCode": 401 } })
        ));
        assert!(!error_info_is_auth(&json!("serverOverloaded")));
    }
}
