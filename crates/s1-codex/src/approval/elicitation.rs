use s1_provider::json::str_of;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elicit {
    Accept,
    AcceptForSession,
    AcceptAlways,
    Decline,
}

pub(super) fn persistence(value: &str) -> Option<Elicit> {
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

pub(super) fn is_nullable_str(value: Option<&Value>) -> bool {
    value.is_none_or(|v| v.is_null() || v.is_string())
}

pub(super) fn is_nullable_str_array(value: Option<&Value>) -> bool {
    value.is_none_or(|v| {
        v.is_null()
            || v.as_array()
                .is_some_and(|items| items.iter().all(Value::is_string))
    })
}

pub(super) fn is_form_field(field: &Value) -> bool {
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

pub(super) fn form(params: &Value) -> Option<&Map<String, Value>> {
    if str_of(params, "mode") == Some("url") {
        return None;
    }
    let schema = params.get("requestedSchema")?.as_object()?;
    let properties_ok = schema.get("properties").is_none_or(|p| {
        p.as_object()
            .is_some_and(|fields| fields.values().all(is_form_field))
    });
    (properties_ok && is_nullable_str_array(schema.get("required"))).then_some(schema)
}

pub(super) fn field_options(field: &Value) -> Vec<(String, Option<String>)> {
    if let Some(one_of) = field.get("oneOf").and_then(Value::as_array) {
        return one_of
            .iter()
            .filter_map(|o| {
                Some((
                    o.get("const")?.as_str()?.to_owned(),
                    str_of(o, "title").map(str::to_owned),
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

pub(super) fn is_persistence_field(key: &str, field: &Value) -> bool {
    persistence(key).is_some()
        || key.to_lowercase() == "persist"
        || persistence(str_of(field, "title").unwrap_or_default()).is_some()
        || persistence(str_of(field, "description").unwrap_or_default()).is_some()
}

pub(super) fn strip_separators(text: &str) -> &str {
    text.trim_start_matches(|c: char| c == '_' || c == '-' || c.is_whitespace())
}

pub(super) fn is_once_option(value: &str) -> bool {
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

pub(super) fn properties(form: Option<&Map<String, Value>>) -> Vec<(&String, &Value)> {
    form.and_then(|f| f.get("properties"))
        .and_then(Value::as_object)
        .map(|p| p.iter().collect())
        .unwrap_or_default()
}

pub fn elicitation_response(params: &Value, decision: Elicit) -> Value {
    if decision == Elicit::Decline {
        return json!({ "action": "decline" });
    }
    if str_of(params, "mode") == Some("url") {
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
        } else if str_of(field, "type") == Some("boolean") && is_persistence_field(key, field) {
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

pub(super) fn valid_meta(meta: &Value) -> Option<&Map<String, Value>> {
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
