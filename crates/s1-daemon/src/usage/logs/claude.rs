use super::*;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ClaudeRow {
    #[serde(rename = "type")]
    kind: String,
    timestamp: String,
    #[serde(default)]
    request_id: Value,
    #[serde(default)]
    session_id: Value,
    #[serde(default, rename = "costUSD")]
    cost_usd: Value,
    message: ClaudeMessage,
}

#[derive(serde::Deserialize)]
struct ClaudeMessage {
    #[serde(default)]
    id: Value,
    model: String,
    usage: Value,
}

pub(super) fn claude(row: ClaudeRow) -> Vec<Record> {
    let ClaudeMessage {
        id,
        model,
        usage: data,
    } = row.message;
    let Some(at) = parse_timestamp(&row.timestamp) else {
        return Vec::new();
    };
    if row.kind != "assistant" || !data.is_object() || model == "<synthetic>" || model.is_empty() {
        return Vec::new();
    }
    let message_id = id.as_str().filter(|id| !id.is_empty());
    let request = row.request_id.as_str().filter(|id| !id.is_empty());
    let key = (message_id.is_some() || request.is_some()).then(|| {
        format!(
            "{}:{}",
            message_id.unwrap_or_default(),
            request.unwrap_or_default()
        )
    });
    let tier = if data["speed"] == "fast" {
        Tier::Fast
    } else {
        Tier::Standard
    };
    let session = row
        .session_id
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let make = |model, data: &Value, cost, key: Option<String>| Record {
        session: session.clone(),
        at,
        model: Some(model),
        tier,
        usage: Tokens {
            fresh: tokens(data, "input_tokens"),
            read: tokens(data, "cache_read_input_tokens"),
            write: tokens(data, "cache_creation_input_tokens"),
            output: tokens(data, "output_tokens"),
            write_1h: tokens(&data["cache_creation"], "ephemeral_1h_input_tokens"),
        }
        .usage(cost),
        keys: key.into_iter().collect(),
        ..Record::default()
    };
    let mut records = vec![make(
        model,
        &data,
        row.cost_usd.as_f64().and_then(usd_nanos),
        key.clone(),
    )];
    if let Some(iterations) = data["iterations"].as_array() {
        for (index, entry) in iterations
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry["type"] == "advisor_message")
        {
            if let Some(model) = text(entry, "model").filter(|model| model != "<synthetic>") {
                records.push(make(
                    model,
                    entry,
                    None,
                    key.as_ref().map(|key| format!("{key}:advisor:{index}")),
                ));
            }
        }
    }
    records
}
