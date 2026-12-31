use super::*;

pub(super) const LOG: &str = "usage.json";
const TICKS_PER_NANO: u64 = 10;

pub(super) fn read(path: &Path) -> io::Result<Vec<Record>> {
    if spawned(&path.with_file_name("summary.json")) {
        return Ok(Vec::new());
    }
    let report: Value = serde_json::from_slice(&fs::read(path)?)?;
    let session = text(&report, "sessionId");
    let turns = report["turns"].as_array().into_iter().flatten();
    Ok(turns.flat_map(|turn| records(turn, &session)).collect())
}

fn spawned(summary: &Path) -> bool {
    fs::read(summary)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|summary| text(&summary, "session_kind"))
        .is_some_and(|kind| kind.starts_with("subagent"))
}

fn records(turn: &Value, session: &Option<String>) -> Vec<Record> {
    let Some(ended) = text(turn, "endedAt") else {
        return Vec::new();
    };
    let Some(at) = parse_timestamp(&ended) else {
        return Vec::new();
    };
    let turn_key = text(turn, "turnId").unwrap_or(ended);
    let make = |model: Option<&String>, data: &Value, cost: &Value| Record {
        at,
        model: model.cloned(),
        session: session.clone(),
        usage: Usage {
            input_tokens: Some(tokens(data, "inputTokens")),
            output_tokens: Some(tokens(data, "outputTokens")),
            cache_read_tokens: Some(tokens(data, "cachedReadTokens")),
            cache_write_tokens: Some(tokens(data, "cacheCreationTokens")),
            reported_cost_nanos: cost.as_u64().map(|ticks| ticks / TICKS_PER_NANO),
            ..Usage::default()
        },
        keys: vec![format!("{turn_key}:{}", model.map_or("", String::as_str))],
        ..Record::default()
    };
    let whole = &turn["costUsdTicks"];
    let Some(models) = turn["modelUsage"].as_object().filter(|it| !it.is_empty()) else {
        return vec![make(None, turn, whole)];
    };
    models
        .iter()
        .map(|(model, data)| {
            let own = &data["costUsdTicks"];
            let cost = if own.is_null() && models.len() == 1 {
                whole
            } else {
                own
            };
            make(Some(model), data, cost)
        })
        .collect()
}
