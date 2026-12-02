use std::path::Path;

use s1_protocol::item::ActionCode;
use s1_protocol::permission::{Decision, PermissionMode, command_is_delete};
use s1_protocol::shell::split_words;
use s1_provider::ApprovalRequest;
use serde_json::{Map, Value, json};

use crate::diff::{ChangeKind, kinds_action, move_path, relative};

pub const COMMAND: &str = "item/commandExecution/requestApproval";
pub const FILE_CHANGE: &str = "item/fileChange/requestApproval";
pub const PERMISSIONS: &str = "item/permissions/requestApproval";
pub const ELICITATION: &str = "mcpServer/elicitation/request";
pub const LEGACY_EXEC: &str = "execCommandApproval";
pub const LEGACY_PATCH: &str = "applyPatchApproval";
pub const USER_INPUT: &str = "item/tool/requestUserInput";
pub const HANDLED: [&str; 7] = [
    COMMAND,
    FILE_CHANGE,
    PERMISSIONS,
    ELICITATION,
    LEGACY_EXEC,
    LEGACY_PATCH,
    USER_INPUT,
];
pub const LEGACY_REJECTION: &str = "User declined the request.";
const ELICITATION_MODES: [&str; 4] = ["form", "openai/form", "openaiForm", "url"];
const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "dash", "ksh", "fish"];

pub fn is_handled(method: &str) -> bool {
    HANDLED.contains(&method)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    FileChange,
    Permissions,
    Elicitation,
    LegacyExec,
    LegacyPatch,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub id: Value,
    pub kind: Kind,
    pub params: Value,
    pub item_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    Reply(Value),
    Error {
        code: i64,
        message: String,
    },
    Ask(Box<Ask>),
    Question {
        request_key: String,
        questions: Vec<s1_protocol::item::Question>,
    },
}

pub fn questions_of(params: &Value) -> Vec<s1_protocol::item::Question> {
    let text = |value: &Value, key: &str| {
        str_field(value, key)
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    params
        .get("questions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, entry)| {
            let id = text(entry, "id");
            let question = text(entry, "question");
            if id.is_empty() || question.is_empty() {
                return None;
            }
            let options = entry
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|option| {
                    let label = text(option, "label");
                    (!label.is_empty()).then(|| s1_protocol::item::QuestionOption {
                        description: Some(text(option, "description"))
                            .filter(|description| !description.is_empty())
                            .unwrap_or_else(|| label.clone()),
                        label,
                    })
                })
                .collect();
            Some(s1_protocol::item::Question {
                id,
                header: Some(text(entry, "header"))
                    .filter(|header| !header.is_empty())
                    .unwrap_or_else(|| format!("Question {}", index + 1)),
                question,
                options,
                multi_select: false,
            })
        })
        .collect()
}

pub fn question_response(answers: &std::collections::BTreeMap<String, Vec<String>>) -> Value {
    let answers: serde_json::Map<String, Value> = answers
        .iter()
        .map(|(id, values)| (id.clone(), json!({ "answers": values })))
        .collect();
    json!({ "answers": answers })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub pending: Pending,
    pub request: ApprovalRequest,
}

fn ask(pending: Pending, request: ApprovalRequest) -> Plan {
    Plan::Ask(Box::new(Ask { pending, request }))
}

#[derive(Clone, Copy, Debug)]
pub struct ActiveTurn<'a> {
    pub mode: PermissionMode,
    pub native_id: Option<&'a str>,
}

pub trait Lookup {
    fn file_changes(&self, item_id: &str) -> Vec<(String, Value)>;
    fn tool_key(&self, item_id: &str) -> Option<String>;
}

struct NoItems;

impl Lookup for NoItems {
    fn file_changes(&self, _: &str) -> Vec<(String, Value)> {
        Vec::new()
    }

    fn tool_key(&self, _: &str) -> Option<String> {
        None
    }
}

pub struct Context<'a> {
    pub turn: Option<ActiveTurn<'a>>,
    pub cwd: &'a Path,
    pub items: &'a dyn Lookup,
}

pub fn id_key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub fn without_turn(method: &str, params: &Value) -> Plan {
    plan(
        &Value::Null,
        method,
        params,
        &Context {
            turn: None,
            cwd: Path::new(""),
            items: &NoItems,
        },
    )
}

fn invalid(method: &str) -> Plan {
    Plan::Error {
        code: -32602,
        message: format!("Invalid payload for method '{method}' during 'decode-payload'"),
    }
}

fn internal() -> Plan {
    Plan::Error {
        code: -32603,
        message: "Internal error".into(),
    }
}

fn str_field<'a>(params: &'a Value, key: &str) -> Option<&'a str> {
    params.get(key).and_then(Value::as_str)
}

fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn join_lines(lines: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let lines: Vec<String> = lines.into_iter().flatten().collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn turn_matches(turn: &ActiveTurn<'_>, turn_id: &str) -> bool {
    turn.native_id.is_none_or(|id| id == turn_id)
}

pub fn plan(id: &Value, method: &str, params: &Value, ctx: &Context<'_>) -> Plan {
    match method {
        COMMAND => command(id, params, ctx),
        FILE_CHANGE => file_change(id, params, ctx),
        PERMISSIONS => permissions(id, params, ctx),
        ELICITATION => elicitation(id, params, ctx),
        LEGACY_EXEC => legacy_exec(id, params, ctx),
        LEGACY_PATCH => legacy_patch(id, params, ctx),
        USER_INPUT => user_input(id, params, ctx),
        _ => Plan::Error {
            code: -32601,
            message: format!("Method not found: {method}"),
        },
    }
}

fn modern_ids(params: &Value) -> Option<(&str, &str)> {
    str_field(params, "threadId")?;
    Some((str_field(params, "turnId")?, str_field(params, "itemId")?))
}

fn modern_turn<'a>(ctx: &'a Context<'_>, turn_id: &str) -> Option<ActiveTurn<'a>> {
    ctx.turn.filter(|turn| turn_matches(turn, turn_id))
}

fn shell_script(words: &[String]) -> Option<&str> {
    let program = words.first()?.rsplit('/').next()?;
    (words.len() == 3
        && SHELLS.contains(&program)
        && matches!(words[1].as_str(), "-c" | "-lc" | "-ic"))
    .then(|| words[2].as_str())
}

pub fn display_command(command: &str) -> String {
    let words = split_words(command).unwrap_or_default();
    shell_script(&words)
        .map(str::to_owned)
        .unwrap_or_else(|| command.to_owned())
}

pub fn command_action(command: &str) -> ActionCode {
    let words = split_words(command).unwrap_or_default();
    let inner = shell_script(&words).unwrap_or(command);
    if command_is_delete(inner) {
        ActionCode::Delete
    } else {
        ActionCode::Execute
    }
}

fn argv_action(argv: &[String]) -> ActionCode {
    match shell_script(argv) {
        Some(script) => command_action(script),
        None => command_action(&argv.join(" ")),
    }
}

fn command(id: &Value, params: &Value, ctx: &Context<'_>) -> Plan {
    let Some((turn_id, item_id)) = modern_ids(params) else {
        return invalid(COMMAND);
    };
    let Some(turn) = modern_turn(ctx, turn_id) else {
        return internal();
    };
    let network = params
        .get("networkApprovalContext")
        .filter(|v| !v.is_null());
    let amendments = params
        .get("proposedNetworkPolicyAmendments")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    if turn.mode == PermissionMode::FullAccess && network.is_none() && !amendments {
        return Plan::Reply(json!({ "decision": "accept" }));
    }
    let command = trimmed(str_field(params, "command"));
    let network_line = network.map(|n| {
        format!(
            "network {} {}",
            n.get("protocol")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            n.get("host").and_then(Value::as_str).unwrap_or_default()
        )
    });
    let request = ApprovalRequest {
        request_key: id_key(id),
        tool_key: Some(item_id.to_owned()),
        action: command
            .as_deref()
            .map_or(ActionCode::Execute, command_action),
        title: join_lines([network_line, trimmed(str_field(params, "reason"))]),
        command: str_field(params, "command")
            .filter(|c| !c.trim().is_empty())
            .map(display_command),
        path: None,
        cwd: trimmed(str_field(params, "cwd")),
        offers_session: params
            .get("availableDecisions")
            .and_then(Value::as_array)
            .is_none_or(|options| options.iter().any(|v| v == "acceptForSession")),
        session_covers_kind: true,
        always_ask: network.is_some() || amendments,
    };
    ask(pending(id, Kind::Command, params, Some(item_id)), request)
}

fn pending(id: &Value, kind: Kind, params: &Value, item_id: Option<&str>) -> Pending {
    Pending {
        id: id.clone(),
        kind,
        params: params.clone(),
        item_id: item_id.map(str::to_owned),
    }
}

fn file_change_prompt(changes: &[(String, Value)], grant_root: Option<&str>) -> Option<String> {
    let mut sorted: Vec<&(String, Value)> = changes.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut lines: Vec<String> = sorted
        .iter()
        .map(|(path, kind)| {
            let label = kind.get("type").and_then(Value::as_str).unwrap_or("update");
            match move_path(kind) {
                Some(to) => format!("{label} {path} -> {to}"),
                None => format!("{label} {path}"),
            }
        })
        .collect();
    if let Some(root) = trimmed(grant_root) {
        lines.push(format!("write {root}"));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn file_request(
    id: &Value,
    tool_key: Option<String>,
    changes: &[(String, Value)],
    params: &Value,
    cwd: &Path,
) -> ApprovalRequest {
    let kinds: Vec<ChangeKind> = changes
        .iter()
        .map(|(_, kind)| ChangeKind::from_kind(kind))
        .collect();
    let grant_root = str_field(params, "grantRoot");
    let first = changes
        .iter()
        .map(|(path, _)| path.as_str())
        .min()
        .or(grant_root.filter(|r| !r.trim().is_empty()));
    ApprovalRequest {
        request_key: id_key(id),
        tool_key,
        action: kinds_action(&kinds),
        title: join_lines([
            file_change_prompt(changes, grant_root),
            trimmed(str_field(params, "reason")),
        ]),
        command: None,
        path: first.map(|p| relative(p, cwd)),
        cwd: None,
        offers_session: true,
        session_covers_kind: true,
        always_ask: true,
    }
}

fn file_change(id: &Value, params: &Value, ctx: &Context<'_>) -> Plan {
    let Some((turn_id, item_id)) = modern_ids(params) else {
        return invalid(FILE_CHANGE);
    };
    if modern_turn(ctx, turn_id).is_none() {
        return internal();
    }
    let changes = ctx.items.file_changes(item_id);
    let tool_key = ctx
        .items
        .tool_key(item_id)
        .or_else(|| Some(item_id.to_owned()));
    let request = file_request(id, tool_key, &changes, params, ctx.cwd);
    ask(
        pending(id, Kind::FileChange, params, Some(item_id)),
        request,
    )
}

fn fs_label(path: &Value) -> String {
    match path.get("type").and_then(Value::as_str) {
        Some("path") => str_field(path, "path").unwrap_or_default().to_owned(),
        Some("glob_pattern") => str_field(path, "pattern").unwrap_or_default().to_owned(),
        _ => {
            let special = path.get("value").cloned().unwrap_or(Value::Null);
            let subpath = str_field(&special, "subpath").filter(|s| !s.is_empty());
            match str_field(&special, "kind") {
                Some("root") => "/ (entire filesystem)".into(),
                Some("slash_tmp") => "/tmp".into(),
                Some("tmpdir") => "temporary directory".into(),
                Some("minimal") => "minimal system paths".into(),
                Some("project_roots") => match subpath {
                    Some(sub) => format!("project roots/{sub}"),
                    None => "project roots".into(),
                },
                _ => {
                    let parts: Vec<&str> = [str_field(&special, "path"), subpath]
                        .into_iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .collect();
                    if parts.is_empty() {
                        "unknown path".into()
                    } else {
                        parts.join("/")
                    }
                }
            }
        }
    }
}

fn permissions_prompt(permissions: &Value) -> Option<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut add = |line: String| {
        if !lines.contains(&line) {
            lines.push(line);
        }
    };
    let fs = permissions
        .get("fileSystem")
        .cloned()
        .unwrap_or(Value::Null);
    for access in ["read", "write"] {
        for path in fs
            .get(access)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(path) = path.as_str() {
                add(format!("{access} {path}"));
            }
        }
    }
    for entry in fs
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let access = str_field(entry, "access").unwrap_or_default();
        let path = entry.get("path").cloned().unwrap_or(Value::Null);
        add(format!("{access} {}", fs_label(&path)));
    }
    if permissions
        .get("network")
        .and_then(|n| n.get("enabled"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        add("network".into());
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn permissions_action(permissions: &Value) -> ActionCode {
    let fs = permissions
        .get("fileSystem")
        .cloned()
        .unwrap_or(Value::Null);
    let has_fs = ["read", "write", "entries"].iter().any(|k| {
        fs.get(*k)
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    });
    let network = permissions
        .get("network")
        .and_then(|n| n.get("enabled"))
        .and_then(Value::as_bool)
        == Some(true);
    if network && !has_fs {
        ActionCode::Fetch
    } else {
        ActionCode::Call
    }
}

fn permissions(id: &Value, params: &Value, ctx: &Context<'_>) -> Plan {
    let Some((turn_id, item_id)) = modern_ids(params) else {
        return invalid(PERMISSIONS);
    };
    let Some(permissions) = params.get("permissions").filter(|p| p.is_object()) else {
        return invalid(PERMISSIONS);
    };
    if modern_turn(ctx, turn_id).is_none() {
        return internal();
    }
    let request = ApprovalRequest {
        request_key: id_key(id),
        tool_key: Some(item_id.to_owned()),
        action: permissions_action(permissions),
        title: join_lines([
            permissions_prompt(permissions),
            trimmed(str_field(params, "reason")),
        ]),
        command: None,
        path: None,
        cwd: trimmed(str_field(params, "cwd")),
        offers_session: true,
        session_covers_kind: false,
        always_ask: true,
    };
    ask(
        pending(id, Kind::Permissions, params, Some(item_id)),
        request,
    )
}

fn elicitation(id: &Value, params: &Value, ctx: &Context<'_>) -> Plan {
    let mode = str_field(params, "mode");
    if str_field(params, "threadId").is_none()
        || str_field(params, "serverName").is_none()
        || !mode.is_some_and(|m| ELICITATION_MODES.contains(&m))
        || str_field(params, "message").is_none()
    {
        return invalid(ELICITATION);
    }
    let acceptance = elicitation_response(params, Elicit::Accept);
    if acceptance.get("action").and_then(Value::as_str) != Some("accept") {
        return Plan::Reply(json!({ "action": "cancel" }));
    }
    let turn = match str_field(params, "turnId") {
        Some(turn_id) => modern_turn(ctx, turn_id),
        None => ctx.turn,
    };
    let Some(turn) = turn else {
        return Plan::Reply(json!({ "action": "cancel" }));
    };
    if turn.mode == PermissionMode::FullAccess {
        return Plan::Reply(acceptance);
    }
    let request = ApprovalRequest {
        request_key: id_key(id),
        tool_key: None,
        action: ActionCode::Call,
        title: trimmed(str_field(params, "message")),
        command: None,
        path: None,
        cwd: None,
        offers_session: elicitation_offers_session(params),
        session_covers_kind: false,
        always_ask: false,
    };
    ask(pending(id, Kind::Elicitation, params, None), request)
}

fn legacy_exec(id: &Value, params: &Value, ctx: &Context<'_>) -> Plan {
    let argv: Option<Vec<String>> = params.get("command").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    });
    let (Some(_), Some(call_id), Some(argv)) = (
        str_field(params, "conversationId"),
        str_field(params, "callId"),
        argv,
    ) else {
        return invalid(LEGACY_EXEC);
    };
    if ctx.turn.is_none() {
        return internal();
    }
    let joined = argv.join(" ");
    let request = ApprovalRequest {
        request_key: id_key(id),
        tool_key: Some(call_id.to_owned()),
        action: argv_action(&argv),
        title: trimmed(str_field(params, "reason")),
        command: (!joined.trim().is_empty()).then_some(joined),
        path: None,
        cwd: trimmed(str_field(params, "cwd")),
        offers_session: true,
        session_covers_kind: true,
        always_ask: true,
    };
    ask(
        pending(id, Kind::LegacyExec, params, Some(call_id)),
        request,
    )
}

fn legacy_patch(id: &Value, params: &Value, ctx: &Context<'_>) -> Plan {
    let (Some(_), Some(call_id), Some(file_changes)) = (
        str_field(params, "conversationId"),
        str_field(params, "callId"),
        params.get("fileChanges").and_then(Value::as_object),
    ) else {
        return invalid(LEGACY_PATCH);
    };
    if ctx.turn.is_none() {
        return internal();
    }
    let changes: Vec<(String, Value)> = file_changes
        .iter()
        .map(|(path, change)| (path.clone(), change.clone()))
        .collect();
    let request = file_request(id, Some(call_id.to_owned()), &changes, params, ctx.cwd);
    ask(
        pending(id, Kind::LegacyPatch, params, Some(call_id)),
        request,
    )
}

fn user_input(id: &Value, params: &Value, ctx: &Context<'_>) -> Plan {
    let valid =
        modern_ids(params).is_some() && params.get("questions").is_some_and(Value::is_array);
    if !valid {
        return invalid(USER_INPUT);
    }
    let turn_id = str_field(params, "turnId").unwrap_or_default();
    if modern_turn(ctx, turn_id).is_none() {
        return internal();
    }
    let questions = questions_of(params);
    if questions.is_empty() {
        return Plan::Reply(json!({ "answers": {} }));
    }
    Plan::Question {
        request_key: id_key(id),
        questions,
    }
}

pub fn response(pending: &Pending, decision: Decision) -> Value {
    match pending.kind {
        Kind::Command | Kind::FileChange => json!({
            "decision": match decision {
                Decision::AllowOnce => "accept",
                Decision::AllowSession => "acceptForSession",
                Decision::Deny => "decline",
            }
        }),
        Kind::Permissions => {
            let requested = pending
                .params
                .get("permissions")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match decision {
                Decision::AllowOnce => json!({ "permissions": requested, "scope": "turn" }),
                Decision::AllowSession => json!({ "permissions": requested, "scope": "session" }),
                Decision::Deny => json!({ "permissions": {}, "scope": "turn" }),
            }
        }
        Kind::Elicitation => elicitation_response(
            &pending.params,
            match decision {
                Decision::AllowOnce => Elicit::Accept,
                Decision::AllowSession => Elicit::AcceptForSession,
                Decision::Deny => Elicit::Decline,
            },
        ),
        Kind::LegacyExec | Kind::LegacyPatch => json!({
            "decision": match decision {
                Decision::AllowOnce => json!("approved"),
                Decision::AllowSession => json!("approved_for_session"),
                Decision::Deny => json!({ "denied": { "rejection": LEGACY_REJECTION } }),
            }
        }),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elicit {
    Accept,
    AcceptForSession,
    AcceptAlways,
    Decline,
}

fn persistence(value: &str) -> Option<Elicit> {
    let lower = value.to_lowercase();
    if lower.contains("session") {
        Some(Elicit::AcceptForSession)
    } else if ["always", "permanent", "forever", "persistent"]
        .iter()
        .any(|w| lower.contains(w))
    {
        Some(Elicit::AcceptAlways)
    } else {
        None
    }
}

fn is_nullable_str(value: Option<&Value>) -> bool {
    value.is_none_or(|v| v.is_null() || v.is_string())
}

fn is_nullable_str_array(value: Option<&Value>) -> bool {
    value.is_none_or(|v| {
        v.is_null()
            || v.as_array()
                .is_some_and(|items| items.iter().all(Value::is_string))
    })
}

fn is_form_field(field: &Value) -> bool {
    let Some(map) = field.as_object() else {
        return false;
    };
    ["type", "title", "description"]
        .iter()
        .all(|k| is_nullable_str(map.get(*k)))
        && is_nullable_str_array(map.get("enum"))
        && is_nullable_str_array(map.get("enumNames"))
        && map.get("oneOf").is_none_or(|one_of| {
            one_of.is_null()
                || one_of.as_array().is_some_and(|options| {
                    options.iter().all(|o| {
                        o.get("const").is_some_and(Value::is_string)
                            && is_nullable_str(o.get("title"))
                    })
                })
        })
}

fn form(params: &Value) -> Option<&Map<String, Value>> {
    if str_field(params, "mode") == Some("url") {
        return None;
    }
    let schema = params.get("requestedSchema")?.as_object()?;
    let properties_ok = schema.get("properties").is_none_or(|p| {
        p.as_object()
            .is_some_and(|fields| fields.values().all(is_form_field))
    });
    (properties_ok && is_nullable_str_array(schema.get("required"))).then_some(schema)
}

fn field_options(field: &Value) -> Vec<(String, Option<String>)> {
    if let Some(one_of) = field.get("oneOf").and_then(Value::as_array) {
        return one_of
            .iter()
            .filter_map(|o| {
                Some((
                    o.get("const")?.as_str()?.to_owned(),
                    str_field(o, "title").map(str::to_owned),
                ))
            })
            .collect();
    }
    let names = field.get("enumNames").and_then(Value::as_array);
    field
        .get("enum")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, v)| {
            Some((
                v.as_str()?.to_owned(),
                names
                    .and_then(|n| n.get(i))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            ))
        })
        .collect()
}

fn is_persistence_field(key: &str, field: &Value) -> bool {
    persistence(key).is_some()
        || key.to_lowercase() == "persist"
        || persistence(str_field(field, "title").unwrap_or_default()).is_some()
        || persistence(str_field(field, "description").unwrap_or_default()).is_some()
}

fn strip_separators(text: &str) -> &str {
    text.trim_start_matches(|c: char| c == '_' || c == '-' || c.is_whitespace())
}

fn is_once_option(value: &str) -> bool {
    let lower = value.trim().to_lowercase();
    ["once", "accept", "approve", "allow"].iter().any(|head| {
        let Some(rest) = lower.strip_prefix(head) else {
            return false;
        };
        if rest.is_empty() {
            return true;
        }
        let rest = strip_separators(rest);
        if let Some(after) = rest.strip_prefix("once") {
            return after.is_empty() || strip_separators(after) == "only";
        }
        rest.strip_prefix("this")
            .is_some_and(|after| strip_separators(after) == "time")
    })
}

fn properties(form: Option<&Map<String, Value>>) -> Vec<(&String, &Value)> {
    form.and_then(|f| f.get("properties"))
        .and_then(Value::as_object)
        .map(|p| p.iter().collect())
        .unwrap_or_default()
}

pub fn elicitation_response(params: &Value, decision: Elicit) -> Value {
    if decision == Elicit::Decline {
        return json!({ "action": "decline" });
    }
    if str_field(params, "mode") == Some("url") {
        return json!({ "action": "cancel" });
    }
    let persist = match decision {
        Elicit::AcceptForSession => Some("session"),
        Elicit::AcceptAlways => Some("always"),
        _ => None,
    };
    let form = form(params);
    let mut content = Map::new();
    for (key, field) in properties(form) {
        let chosen = field_options(field)
            .into_iter()
            .find(|(value, _)| match persist {
                Some(_) => persistence(value) == Some(decision),
                None => is_once_option(value) && persistence(value).is_none(),
            });
        if let Some((value, _)) = chosen {
            content.insert(key.clone(), json!(value));
        } else if str_field(field, "type") == Some("boolean") && is_persistence_field(key, field) {
            content.insert(key.clone(), json!(decision == Elicit::AcceptAlways));
        } else if let Some(default) = field.get("default").filter(|d| !d.is_null()) {
            content.insert(key.clone(), default.clone());
        }
    }
    let required_missing = form
        .and_then(|f| f.get("required"))
        .and_then(Value::as_array)
        .is_some_and(|required| {
            required
                .iter()
                .filter_map(Value::as_str)
                .any(|key| !content.contains_key(key))
        });
    if required_missing {
        return json!({ "action": "cancel" });
    }
    let mut response = Map::new();
    response.insert("action".into(), json!("accept"));
    if let Some(persist) = persist {
        response.insert("_meta".into(), json!({ "persist": persist }));
    }
    if form.is_some() {
        response.insert("content".into(), Value::Object(content));
    }
    Value::Object(response)
}

fn valid_meta(meta: &Value) -> Option<&Map<String, Value>> {
    let map = meta.as_object()?;
    let strings = [
        "app",
        "app_name",
        "appName",
        "connector_name",
        "connectorName",
    ];
    let ok = strings.iter().all(|k| is_nullable_str(map.get(*k)))
        && map
            .get("allowPersistentApproval")
            .is_none_or(|v| v.is_null() || v.is_boolean())
        && map.get("persist").is_none_or(|v| {
            v.is_null()
                || v.is_string()
                || v.as_array()
                    .is_some_and(|items| items.iter().all(Value::is_string))
        })
        && ["target", "tool_params"].iter().all(|k| {
            map.get(*k).is_none_or(|v| {
                v.is_null()
                    || v.as_object()
                        .is_some_and(|inner| inner.values().all(|x| x.is_null() || x.is_string()))
            })
        });
    ok.then_some(map)
}

pub fn elicitation_offers_session(params: &Value) -> bool {
    let mut session = false;
    if let Some(meta) = params.get("_meta").and_then(valid_meta) {
        let values: Vec<&str> = match meta.get("persist") {
            Some(Value::String(s)) => vec![s.as_str()],
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        session |= values
            .iter()
            .any(|v| persistence(v) == Some(Elicit::AcceptForSession));
    }
    for (_, field) in properties(form(params)) {
        session |= field_options(field)
            .iter()
            .any(|(value, _)| persistence(value) == Some(Elicit::AcceptForSession));
    }
    session
        && elicitation_response(params, Elicit::AcceptForSession)
            .get("action")
            .and_then(Value::as_str)
            == Some("accept")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Items(HashMap<String, Vec<(String, Value)>>);

    impl Lookup for Items {
        fn file_changes(&self, item_id: &str) -> Vec<(String, Value)> {
            self.0.get(item_id).cloned().unwrap_or_default()
        }

        fn tool_key(&self, item_id: &str) -> Option<String> {
            self.0.get(item_id).map(|_| item_id.to_owned())
        }
    }

    fn ctx<'a>(mode: Option<PermissionMode>, items: &'a dyn Lookup) -> Context<'a> {
        Context {
            turn: mode.map(|mode| ActiveTurn {
                mode,
                native_id: Some("trn"),
            }),
            cwd: Path::new("/work/repo"),
            items,
        }
    }

    fn command_params() -> Value {
        json!({
            "kind": "command",
            "threadId": "thr",
            "turnId": "trn",
            "itemId": "exec-1",
            "startedAtMs": 1790297002138u64,
            "environmentId": "local",
            "reason": "May I create the file?",
            "command": "/bin/bash -lc \"printf 'x' > out.txt\"",
            "cwd": "/work/repo",
            "commandActions": [{ "type": "unknown", "command": "printf 'x' > out.txt" }]
        })
    }

    #[test]
    fn command_approval_is_forwarded_outside_full_access() {
        let items = Items(HashMap::new());
        let plan = plan(
            &json!(0),
            COMMAND,
            &command_params(),
            &ctx(Some(PermissionMode::ApprovalRequired), &items),
        );
        let Plan::Ask(ask) = plan else {
            panic!("expected ask");
        };
        let Ask { pending, request } = *ask;
        assert_eq!(
            request,
            ApprovalRequest {
                request_key: "0".into(),
                tool_key: Some("exec-1".into()),
                action: ActionCode::Execute,
                title: Some("May I create the file?".into()),
                command: Some("printf 'x' > out.txt".into()),
                path: None,
                cwd: Some("/work/repo".into()),
                offers_session: true,
                session_covers_kind: true,
                always_ask: false,
            }
        );
        assert_eq!(
            response(&pending, Decision::AllowOnce),
            json!({ "decision": "accept" })
        );
        assert_eq!(
            response(&pending, Decision::AllowSession),
            json!({ "decision": "acceptForSession" })
        );
        assert_eq!(
            response(&pending, Decision::Deny),
            json!({ "decision": "decline" })
        );
    }

    #[test]
    fn command_without_a_session_decision_offers_once_only() {
        let items = Items(HashMap::new());
        let mut params = command_params();
        params["availableDecisions"] = json!(["accept", "decline"]);
        let Plan::Ask(ask) = plan(
            &json!(1),
            COMMAND,
            &params,
            &ctx(Some(PermissionMode::ApprovalRequired), &items),
        ) else {
            panic!("expected approval");
        };
        assert!(!ask.request.offers_session);
    }

    #[test]
    fn full_access_auto_accepts_commands_unless_network_is_involved() {
        let items = Items(HashMap::new());
        let full = ctx(Some(PermissionMode::FullAccess), &items);
        assert_eq!(
            plan(&json!(3), COMMAND, &command_params(), &full),
            Plan::Reply(json!({ "decision": "accept" }))
        );
        let mut network = command_params();
        network["networkApprovalContext"] = json!({ "host": "example.com", "protocol": "https" });
        let Plan::Ask(ask) = plan(&json!(4), COMMAND, &network, &full) else {
            panic!("expected ask");
        };
        let Ask {
            pending: _,
            request,
        } = *ask;
        assert!(request.always_ask);
        assert_eq!(
            request.title.as_deref(),
            Some("network https example.com\nMay I create the file?")
        );
        let mut amendments = command_params();
        amendments["proposedNetworkPolicyAmendments"] = json!([{ "host": "x", "action": "allow" }]);
        assert!(matches!(
            plan(&json!(5), COMMAND, &amendments, &full),
            Plan::Ask(..)
        ));
    }

    #[test]
    fn delete_commands_are_classified_through_shell_wrappers() {
        assert_eq!(
            command_action("/bin/zsh -lc 'rm -rf build'"),
            ActionCode::Delete
        );
        assert_eq!(command_action("rtk run rm x"), ActionCode::Delete);
        assert_eq!(
            command_action("/bin/bash -lc 'cargo test'"),
            ActionCode::Execute
        );
    }

    #[test]
    fn requests_without_turn_get_t3_errors() {
        assert_eq!(
            without_turn(COMMAND, &command_params()),
            Plan::Error {
                code: -32603,
                message: "Internal error".into()
            }
        );
        assert_eq!(
            without_turn(COMMAND, &json!({ "threadId": "thr" })),
            Plan::Error {
                code: -32602,
                message: "Invalid payload for method 'item/commandExecution/requestApproval' during 'decode-payload'".into()
            }
        );
        assert_eq!(
            plan(
                &json!(1),
                "item/tool/call",
                &json!({}),
                &ctx(None, &NoItems)
            ),
            Plan::Error {
                code: -32601,
                message: "Method not found: item/tool/call".into()
            }
        );
        let elicit = json!({
            "threadId": "thr", "turnId": null, "serverName": "s", "mode": "form",
            "_meta": null, "message": "ok?", "requestedSchema": { "type": "object", "properties": {} }
        });
        assert_eq!(
            without_turn(ELICITATION, &elicit),
            Plan::Reply(json!({ "action": "cancel" }))
        );
    }

    #[test]
    fn file_change_approval_lists_paths_and_kinds() {
        let mut map = HashMap::new();
        map.insert(
            "exec-2".to_owned(),
            vec![
                (
                    "/work/repo/b.txt".to_owned(),
                    json!({ "type": "update", "move_path": null }),
                ),
                ("/work/repo/a.txt".to_owned(), json!({ "type": "add" })),
            ],
        );
        let items = Items(map);
        let params = json!({
            "threadId": "thr", "turnId": "trn", "itemId": "exec-2",
            "startedAtMs": 1, "reason": null, "grantRoot": null
        });
        let Plan::Ask(ask) = plan(
            &json!(0),
            FILE_CHANGE,
            &params,
            &ctx(Some(PermissionMode::FullAccess), &items),
        ) else {
            panic!("expected ask");
        };
        let Ask { pending, request } = *ask;
        assert_eq!(request.action, ActionCode::Edit);
        assert_eq!(
            request.title.as_deref(),
            Some("add /work/repo/a.txt\nupdate /work/repo/b.txt")
        );
        assert_eq!(request.path.as_deref(), Some("a.txt"));
        assert_eq!(request.tool_key.as_deref(), Some("exec-2"));
        assert!(request.always_ask && request.session_covers_kind);
        assert_eq!(
            response(&pending, Decision::AllowOnce),
            json!({ "decision": "accept" })
        );
        assert_eq!(
            response(&pending, Decision::AllowSession),
            json!({ "decision": "acceptForSession" })
        );
        assert_eq!(
            response(&pending, Decision::Deny),
            json!({ "decision": "decline" })
        );
    }

    #[test]
    fn permissions_responses_echo_or_clear_the_profile() {
        let items = Items(HashMap::new());
        let params = json!({
            "threadId": "thr", "turnId": "trn", "itemId": "call-1", "environmentId": null,
            "startedAtMs": 1, "cwd": "/work/repo", "reason": "needs network",
            "permissions": {
                "network": { "enabled": true },
                "fileSystem": {
                    "read": ["/etc/hosts"], "write": null,
                    "entries": [
                        { "path": { "type": "special", "value": { "kind": "tmpdir" } }, "access": "write" },
                        { "path": { "type": "path", "path": "/etc/hosts" }, "access": "read" }
                    ]
                }
            }
        });
        let Plan::Ask(ask) = plan(
            &json!("r1"),
            PERMISSIONS,
            &params,
            &ctx(Some(PermissionMode::FullAccess), &items),
        ) else {
            panic!("expected ask");
        };
        let Ask { pending, request } = *ask;
        assert_eq!(request.request_key, "r1");
        assert_eq!(request.action, ActionCode::Call);
        assert!(request.always_ask);
        assert!(!request.session_covers_kind);
        assert_eq!(
            request.title.as_deref(),
            Some("read /etc/hosts\nwrite temporary directory\nnetwork\nneeds network")
        );
        let requested = params["permissions"].clone();
        assert_eq!(
            response(&pending, Decision::AllowOnce),
            json!({ "permissions": requested, "scope": "turn" })
        );
        assert_eq!(
            response(&pending, Decision::AllowSession),
            json!({ "permissions": requested, "scope": "session" })
        );
        assert_eq!(
            response(&pending, Decision::Deny),
            json!({ "permissions": {}, "scope": "turn" })
        );
        let network_only = json!({ "network": { "enabled": true }, "fileSystem": null });
        assert_eq!(permissions_action(&network_only), ActionCode::Fetch);
    }

    fn elicit_params(schema: Value, meta: Value) -> Value {
        json!({
            "threadId": "thr", "turnId": "trn", "serverName": "github", "environmentId": null,
            "mode": "form", "_meta": meta, "message": "Allow ChatGPT to use GitHub?",
            "requestedSchema": schema
        })
    }

    #[test]
    fn elicitation_responses_follow_t3() {
        let schema = json!({
            "type": "object",
            "properties": {
                "decision": { "type": "string", "enum": ["allow_once", "allow_session", "deny"] }
            },
            "required": ["decision"]
        });
        let params = elicit_params(schema, json!({ "persist": ["session"] }));
        assert_eq!(
            elicitation_response(&params, Elicit::Accept),
            json!({ "action": "accept", "content": { "decision": "allow_once" } })
        );
        assert_eq!(
            elicitation_response(&params, Elicit::AcceptForSession),
            json!({ "action": "accept", "_meta": { "persist": "session" }, "content": { "decision": "allow_session" } })
        );
        assert_eq!(
            elicitation_response(&params, Elicit::AcceptAlways),
            json!({ "action": "cancel" })
        );
        assert_eq!(
            elicitation_response(&params, Elicit::Decline),
            json!({ "action": "decline" })
        );
        assert!(elicitation_offers_session(&params));
        let items = Items(HashMap::new());
        let Plan::Ask(ask) = plan(
            &json!(9),
            ELICITATION,
            &params,
            &ctx(Some(PermissionMode::ApprovalRequired), &items),
        ) else {
            panic!("expected ask");
        };
        let Ask { pending, request } = *ask;
        assert_eq!(request.action, ActionCode::Call);
        assert_eq!(request.tool_key, None);
        assert!(request.offers_session && !request.always_ask && !request.session_covers_kind);
        assert_eq!(
            response(&pending, Decision::Deny),
            json!({ "action": "decline" })
        );
        assert_eq!(
            plan(
                &json!(9),
                ELICITATION,
                &params,
                &ctx(Some(PermissionMode::FullAccess), &items)
            ),
            Plan::Reply(json!({ "action": "accept", "content": { "decision": "allow_once" } }))
        );
    }

    #[test]
    fn unsupported_elicitations_are_cancelled() {
        let url = json!({
            "threadId": "thr", "turnId": "trn", "serverName": "browser", "environmentId": null,
            "mode": "url", "_meta": null, "message": "Open", "url": "https://x", "elicitationId": "e1"
        });
        let items = Items(HashMap::new());
        let context = ctx(Some(PermissionMode::ApprovalRequired), &items);
        assert_eq!(
            plan(&json!(1), ELICITATION, &url, &context),
            Plan::Reply(json!({ "action": "cancel" }))
        );
        let required = elicit_params(
            json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] }),
            Value::Null,
        );
        assert_eq!(
            plan(&json!(2), ELICITATION, &required, &context),
            Plan::Reply(json!({ "action": "cancel" }))
        );
        let verification = json!({
            "threadId": "thr", "turnId": "trn", "serverName": "s", "environmentId": null,
            "mode": "openai/userVerification", "_meta": null, "title": "t", "description": "d", "challenge": "c"
        });
        assert!(matches!(
            plan(&json!(3), ELICITATION, &verification, &context),
            Plan::Error { code: -32602, .. }
        ));
        let simple = elicit_params(json!({ "type": "object", "properties": {} }), Value::Null);
        assert_eq!(
            elicitation_response(&simple, Elicit::Accept),
            json!({ "action": "accept", "content": {} })
        );
        assert!(!elicitation_offers_session(&simple));
        let boolean = elicit_params(
            json!({ "type": "object", "properties": { "remember": { "type": "boolean", "title": "Always allow" } } }),
            json!({ "allowPersistentApproval": true }),
        );
        assert_eq!(
            elicitation_response(&boolean, Elicit::Accept),
            json!({ "action": "accept", "content": { "remember": false } })
        );
        assert!(is_once_option("Allow this time"));
        assert!(is_once_option("approve_once_only"));
        assert!(!is_once_option("allow forever"));
    }

    #[test]
    fn legacy_requests_use_review_decisions() {
        let items = Items(HashMap::new());
        let context = ctx(Some(PermissionMode::FullAccess), &items);
        let exec = json!({
            "conversationId": "thr", "callId": "call-1", "approvalId": null,
            "command": ["bash", "-lc", "rm -rf build"], "cwd": "/work/repo", "reason": null, "parsedCmd": []
        });
        let Plan::Ask(ask) = plan(&json!(7), LEGACY_EXEC, &exec, &context) else {
            panic!("expected ask");
        };
        let Ask { pending, request } = *ask;
        assert_eq!(request.action, ActionCode::Delete);
        assert_eq!(request.command.as_deref(), Some("bash -lc rm -rf build"));
        assert!(request.always_ask);
        assert_eq!(
            response(&pending, Decision::AllowOnce),
            json!({ "decision": "approved" })
        );
        assert_eq!(
            response(&pending, Decision::AllowSession),
            json!({ "decision": "approved_for_session" })
        );
        assert_eq!(
            response(&pending, Decision::Deny),
            json!({ "decision": { "denied": { "rejection": "User declined the request." } } })
        );
        let patch = json!({
            "conversationId": "thr", "callId": "call-2", "reason": null, "grantRoot": null,
            "fileChanges": { "/work/repo/gone.txt": { "type": "delete", "content": "x" } }
        });
        let Plan::Ask(ask) = plan(&json!(8), LEGACY_PATCH, &patch, &context) else {
            panic!("expected ask");
        };
        let Ask { pending, request } = *ask;
        assert_eq!(request.action, ActionCode::Delete);
        assert_eq!(request.title.as_deref(), Some("delete /work/repo/gone.txt"));
        assert_eq!(
            response(&pending, Decision::AllowOnce),
            json!({ "decision": "approved" })
        );
    }

    #[test]
    fn user_input_requests_become_questions() {
        let items = Items(HashMap::new());
        let params = json!({
            "threadId": "thr", "turnId": "trn", "itemId": "q1", "isBlocking": true,
            "questions": [{ "id": "env", "header": "Target", "question": "Which environment?", "options": [{ "label": "staging", "description": "Safe" }] }]
        });
        let Plan::Question {
            request_key,
            questions,
        } = plan(
            &json!(7),
            USER_INPUT,
            &params,
            &ctx(Some(PermissionMode::ApprovalRequired), &items),
        )
        else {
            panic!("expected a question");
        };
        assert_eq!(request_key, "7");
        assert_eq!(questions[0].id, "env");
        assert_eq!(questions[0].options[0].label, "staging");
        let answers = [("env".to_owned(), vec!["staging".to_owned()])]
            .into_iter()
            .collect();
        assert_eq!(
            question_response(&answers),
            json!({ "answers": { "env": { "answers": ["staging"] } } })
        );
    }

    #[test]
    fn user_input_requests_get_empty_answers() {
        let items = Items(HashMap::new());
        let params = json!({
            "threadId": "thr", "turnId": "trn", "itemId": "q1", "questions": [], "isBlocking": true,
            "autoResolutionMs": null
        });
        assert_eq!(
            plan(
                &json!(1),
                USER_INPUT,
                &params,
                &ctx(Some(PermissionMode::ApprovalRequired), &items)
            ),
            Plan::Reply(json!({ "answers": {} }))
        );
        assert!(matches!(
            without_turn(USER_INPUT, &params),
            Plan::Error { code: -32603, .. }
        ));
    }
}
