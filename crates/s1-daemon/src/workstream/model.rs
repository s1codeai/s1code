use std::time::Duration;

use s1_protocol::ids::ThreadId;
use s1_protocol::model::Timestamp;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::clock;
use crate::engine::Engine;

const TIMEOUT: Duration = Duration::from_secs(90);
pub(crate) const QUESTIONS_A_DAY: u32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Silence {
    NoModel,
    Failed,
    Spent,
}

pub(crate) async fn ask_for<T: DeserializeOwned>(
    engine: &Engine,
    project: &ThreadId,
    prompt: String,
    schema: Value,
    now: Timestamp,
) -> Result<T, Silence> {
    if engine.background_generator().is_none() {
        return Err(Silence::NoModel);
    }
    let allowed = engine
        .store()
        .may_ask(project, &clock::day_of(now), QUESTIONS_A_DAY)
        .map_err(|error| {
            tracing::warn!(%project, %error, "a project's questions were not counted");
            Silence::Failed
        })?;
    if !allowed {
        return Err(Silence::Spent);
    }
    ask(engine, prompt, schema).await
}

pub(crate) async fn ask<T: DeserializeOwned>(
    engine: &Engine,
    prompt: String,
    schema: Value,
) -> Result<T, Silence> {
    let generator = engine.background_generator().ok_or(Silence::NoModel)?;
    let request = generator.generate(engine.home(), prompt, schema);
    let answer = match tokio::time::timeout(TIMEOUT, request).await {
        Ok(Ok(value)) => serde_json::from_value(value).map_err(|error| error.to_string()),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("no answer in time".to_owned()),
    };
    answer.map_err(|error| {
        tracing::warn!(%error, "a project's background question failed");
        Silence::Failed
    })
}

pub(crate) fn cut(text: &str, chars: usize) -> &str {
    text.char_indices()
        .nth(chars)
        .map_or(text, |(at, _)| &text[..at])
}

pub(crate) fn listed<T: AsRef<str>>(lines: &[T]) -> String {
    if lines.is_empty() {
        return "nothing".into();
    }
    lines
        .iter()
        .map(|line| format!("- {}", line.as_ref()))
        .collect::<Vec<_>>()
        .join("\n")
}
