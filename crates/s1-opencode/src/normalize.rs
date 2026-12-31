use s1_protocol::item::{ActionCode, ItemBody};
use s1_protocol::model::ModelInfo;
use s1_provider::ApprovalRequest;
use s1_provider::json::{owned_text_of, text_of};
use s1_provider::tool::{ShellCall, ToolCall, ToolOutput, shell_action};
use serde_json::{Value, json};

use crate::policy::{MOUNT_DIGITS, MOUNT_PREFIX};

pub fn parse_model_ref(model: &str, effort: Option<&str>) -> Option<Value> {
    let (provider_id, id) = model.split_once('/')?;
    let mut obj = json!({
        "providerID": provider_id,
        "id": id,
    });
    if let Some(variant) = effort {
        obj["variant"] = json!(variant);
    }
    Some(obj)
}

pub fn parse_models(body: &Value) -> Vec<ModelInfo> {
    let Some(list) = body["data"].as_array().or_else(|| body.as_array()) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    list.iter()
        .filter_map(|entry| {
            let id = text_of(entry, "id")?;
            let provider = text_of(entry, "providerID")?;
            if !seen.insert((provider, id)) {
                return None;
            }
            let mut model = ModelInfo::new(
                &format!("{provider}/{id}"),
                text_of(entry, "name").unwrap_or(id),
            );
            model.legacy = older_model(entry, list);
            model.description = owned_text_of(entry, "description");
            for variant in entry["variants"].as_array().into_iter().flatten() {
                let name = text_of(variant, "name");
                if let Some(level) = variant["id"].as_str().or(name).or_else(|| variant.as_str()) {
                    model.add_effort(level, name, text_of(variant, "description"));
                }
            }
            Some(model)
        })
        .collect()
}

fn release_line(id: &str) -> String {
    let mut line = String::new();
    let id = id.to_ascii_lowercase();
    for token in id.split(['-', '_']) {
        let size = token
            .strip_suffix(['b', 'm'])
            .is_some_and(|prefix| prefix.parse::<f64>().is_ok());
        if size {
            line.push_str(token);
        } else {
            line.extend(token.chars().filter(|c| !c.is_ascii_digit() && *c != '.'));
        }
    }
    line
}

fn released_at(entry: &Value) -> Option<i64> {
    entry["time"]["released"]
        .as_i64()
        .or_else(|| entry["released"].as_i64())
}

fn base_price(entry: &Value) -> Option<(f64, f64)> {
    let cost = entry["cost"]
        .as_array()?
        .iter()
        .find(|cost| cost["tier"].is_null())?;
    Some((cost["input"].as_f64()?, cost["output"].as_f64()?))
}

fn deprecated(entry: &Value) -> bool {
    entry["deprecated"].as_bool() == Some(true) || entry["status"].as_str() == Some("deprecated")
}

fn older_model(entry: &Value, list: &[Value]) -> bool {
    if deprecated(entry) {
        return true;
    }
    let (Some(family), Some(released), Some(id)) = (
        entry["family"].as_str().filter(|family| !family.is_empty()),
        released_at(entry),
        entry["id"].as_str(),
    ) else {
        return false;
    };
    let line = release_line(id);
    let price = base_price(entry);
    list.iter().any(|other| {
        other["providerID"] == entry["providerID"]
            && other["family"].as_str() == Some(family)
            && !deprecated(other)
            && released_at(other).is_some_and(|date| date > released)
            && (other["id"]
                .as_str()
                .is_some_and(|id| release_line(id) == line)
                || price.is_some_and(|price| base_price(other) == Some(price)))
    })
}

pub fn classify_tool(name: &str, input: &Value) -> ActionCode {
    match name {
        "read" => ActionCode::Read,
        "glob" | "grep" | "search" => ActionCode::Search,
        "list" | "ls" => ActionCode::List,
        "edit" | "patch" => ActionCode::Edit,
        "write" => ActionCode::Create,
        "delete" | "remove" => ActionCode::Delete,
        "webfetch" | "websearch" => ActionCode::Fetch,
        "bash" | "shell" => input["command"]
            .as_str()
            .map_or(ActionCode::Execute, shell_action),
        _ => ActionCode::Call,
    }
}

fn own_tool(name: &str) -> Option<&str> {
    let (mount, tool) = name.strip_prefix(MOUNT_PREFIX)?.split_once('_')?;
    (mount.len() == MOUNT_DIGITS && mount.bytes().all(|b| b.is_ascii_hexdigit())).then_some(tool)
}

pub fn tool_body(name: &str, input: &Value, output: ToolOutput<'_>) -> ItemBody {
    let own = own_tool(name).map(|tool| format!("mcp__s1code__{tool}"));
    let name = own.as_deref().unwrap_or(name);
    let shell = matches!(name, "bash" | "shell").then(|| ShellCall {
        command: input["command"].as_str().unwrap_or_default(),
        cwd: input["workdir"].as_str().or_else(|| input["cwd"].as_str()),
    });
    s1_provider::tool::tool_body(ToolCall {
        name,
        action: classify_tool(name, input),
        shell,
        target: input["filePath"]
            .as_str()
            .or_else(|| input["path"].as_str())
            .or_else(|| input["pattern"].as_str())
            .or_else(|| input["url"].as_str()),
        input,
        output,
        text: output.value().and_then(extract_content_text),
    })
}

pub fn extract_content_text(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return Some(s.to_owned());
    }
    if let Some(arr) = value.as_array() {
        let parts: Vec<&str> = arr
            .iter()
            .filter_map(|part| part["text"].as_str().or_else(|| part["content"].as_str()))
            .collect();
        if !parts.is_empty() {
            return Some(parts.join("\n"));
        }
    }
    value["message"]
        .as_str()
        .or_else(|| value["text"].as_str())
        .map(str::to_owned)
}

pub fn parse_permission(data: &Value) -> Option<ApprovalRequest> {
    let id = data["id"].as_str()?.to_owned();
    let act_name = data["action"].as_str().unwrap_or("call");
    let shell = matches!(act_name, "bash" | "shell");
    let resources = texts(&data["resources"]);
    let save = texts(&data["save"]);
    let action = match act_name {
        "bash" | "shell" => shell_actions(&resources),
        "edit" | "patch" => ActionCode::Edit,
        "write" => ActionCode::Create,
        "delete" | "remove" => ActionCode::Delete,
        "read" => ActionCode::Read,
        "glob" | "grep" => ActionCode::Search,
        "list" => ActionCode::List,
        "webfetch" | "websearch" => ActionCode::Fetch,
        _ => ActionCode::Call,
    };
    let subject = (!resources.is_empty()).then(|| resources.join("\n"));
    let (command, path) = if shell {
        (subject, None)
    } else {
        (None, subject)
    };
    let granted: Vec<&str> = save
        .iter()
        .map(|pattern| pattern.strip_suffix(" *").unwrap_or(pattern))
        .filter(|pattern| *pattern != "*")
        .collect();
    Some(ApprovalRequest {
        tool_key: data["source"]["id"].as_str().map(str::to_owned),
        title: data["message"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| Some(act_name.to_owned())),
        command,
        path,
        offers_session: action != ActionCode::Delete && !save.is_empty(),
        session_label: (!granted.is_empty()).then(|| granted.join(", ")),
        always_ask: true,
        ..ApprovalRequest::new(id, action)
    })
}

fn texts(list: &Value) -> Vec<&str> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn shell_actions(commands: &[&str]) -> ActionCode {
    let mut actions = commands.iter().map(|command| shell_action(command));
    let Some(first) = actions.next() else {
        return ActionCode::Execute;
    };
    actions.fold(first, |known, next| {
        if known == ActionCode::Delete || next == ActionCode::Delete {
            ActionCode::Delete
        } else if known == next {
            known
        } else {
            ActionCode::Execute
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(action: &str, resources: &[&str], save: &[&str]) -> ApprovalRequest {
        parse_permission(&json!({
            "id": "perm", "sessionID": "s", "action": action,
            "resources": resources, "save": save,
        }))
        .unwrap()
    }

    #[test]
    fn a_mounted_s1code_tool_reads_as_itself() {
        let input = json!({"query": "parser"});
        let body = |name| tool_body(name, &input, ToolOutput::Pending);
        assert_eq!(
            body("s1code-0123456789abcdef_s1_thread_search"),
            ItemBody::mcp("s1code", "s1_thread_search", &input, None)
        );
        assert!(matches!(
            body("s1code-tools_search"),
            ItemBody::Generic { server: None, tool, .. } if tool == "s1code-tools_search"
        ));
    }

    #[test]
    fn approvals_show_every_part_of_a_compound_command_and_what_the_session_grants() {
        let listing = asked(
            "shell",
            &["ls -la a.js b.js", "wc -l a.js"],
            &["ls *", "wc *"],
        );
        assert_eq!(listing.action, ActionCode::List);
        assert_eq!(
            listing.command.as_deref(),
            Some("ls -la a.js b.js\nwc -l a.js")
        );
        assert!(listing.offers_session);
        assert_eq!(listing.session_label.as_deref(), Some("ls, wc"));

        let removal = asked("shell", &["ls build", "rm -rf build"], &["ls *", "rm *"]);
        assert_eq!(removal.action, ActionCode::Delete);
        assert_eq!(removal.command.as_deref(), Some("ls build\nrm -rf build"));
        assert!(!removal.offers_session);

        let build = asked(
            "shell",
            &["ls build", "cargo build"],
            &["ls *", "cargo build *"],
        );
        assert_eq!(build.action, ActionCode::Execute);

        let edit = asked("edit", &["a.rs", "b.rs"], &["*"]);
        assert_eq!((edit.action, edit.command), (ActionCode::Edit, None));
        assert_eq!(edit.path.as_deref(), Some("a.rs\nb.rs"));
        assert!(edit.offers_session && edit.session_label.is_none());
    }

    #[test]
    fn catalog_preserves_variant_names_and_sends_the_original_id() {
        let models = parse_models(&json!({"data":[{
            "providerID":"local", "id":"next", "name":"Next",
            "variants":[{"id":"v2","name":"Think longer"},{"id":"v2"},{"id":""},"instant"]
        }]}));
        assert_eq!(models[0].efforts, ["v2", "instant"]);
        assert_eq!(models[0].effort_names["v2"], "Think longer");
        assert_eq!(
            parse_model_ref(&models[0].model_id, Some(&models[0].efforts[0])).unwrap()["variant"],
            "v2"
        );
    }

    #[test]
    fn release_line_deprecation_and_base_price_mark_legacy_models() {
        let release = |provider, id, released, price, status| {
            json!({
                "providerID": provider,
                "id": id,
                "family": "gemini",
                "time": { "released": released },
                "cost": [{ "input": price, "output": price * 2 }],
                "status": status,
            })
        };
        let models = parse_models(&json!([
            release("google", "gemini-3-flash", 1, 4, "active"),
            release("google", "gemini-4-carbon", 2, 5, "active"),
            release("google", "gemini-4-hydrogen", 3, 8, "active"),
            release("google", "gemini-4-flash", 4, 5, "active"),
            release("other", "gemini-3-flash", 1, 4, "active"),
            release("other", "gemini-2-pro", 1, 4, "deprecated"),
            release("other", "local-8B", 2, 5, "active"),
            release("other", "local-70B", 3, 6, "active"),
        ]));
        let legacy = models
            .iter()
            .filter(|model| model.legacy)
            .map(|model| model.model_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            legacy,
            [
                "google/gemini-3-flash",
                "google/gemini-4-carbon",
                "other/gemini-2-pro"
            ]
        );
    }
}
