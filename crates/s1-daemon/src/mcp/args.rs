use std::ops::Deref;
use std::time::Duration;

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

use s1_protocol::task::ProviderOption;

const DEFAULT_WAIT: Duration = Duration::from_secs(30);
const MAX_WAIT: Duration = Duration::from_secs(45);

pub fn thread_wait_timeout(timeout_ms: Option<f64>) -> Result<Duration, String> {
    let max = MAX_WAIT.as_millis();
    let default = DEFAULT_WAIT.as_millis();
    match timeout_ms {
        None => Ok(DEFAULT_WAIT),
        Some(ms) if !ms.is_finite() || ms < 1.0 => Err(format!(
            "timeoutMs ({ms}) must be between 1 and {max} ms for s1_thread_wait (default {default})."
        )),
        Some(ms) if ms > max as f64 => Err(format!(
            "timeoutMs ({ms}) exceeds the {max} ms maximum for s1_thread_wait. Pass timeoutMs <= {max} (default {default}) and call again on timeout."
        )),
        Some(ms) => Ok(Duration::from_millis(ms as u64)),
    }
}

pub fn wait_budget(timeout_ms: Option<f64>) -> Duration {
    timeout_ms
        .filter(|ms| ms.is_finite())
        .map_or(DEFAULT_WAIT, |ms| Duration::from_millis(ms.max(1.0) as u64))
        .min(MAX_WAIT)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text<const MAX: usize>(String);

pub type Prompt = Text<120_000>;
pub type Title = Text<512>;
pub type RequestKey = Text<256>;
pub type Name = Text<{ usize::MAX }>;

impl<const MAX: usize> Text<MAX> {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl Name {
    pub(crate) fn of(value: &str) -> Option<Self> {
        let value = value.trim();
        (!value.is_empty()).then(|| Self(value.to_owned()))
    }
}

impl RequestKey {
    pub fn or_random(key: Option<&Self>) -> String {
        key.map_or_else(
            || uuid::Uuid::new_v4().to_string(),
            |key| key.as_str().to_owned(),
        )
    }
}

impl<const MAX: usize> Deref for Text<MAX> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for Text<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(D::Error::custom("expected a non-empty string"));
        }
        if trimmed.chars().count() > MAX {
            return Err(D::Error::custom(format!(
                "expected at most {MAX} characters"
            )));
        }
        Ok(Self(trimmed.to_owned()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit<const MAX: usize>(usize);

impl<const MAX: usize> Limit<MAX> {
    pub fn get(self) -> usize {
        self.0
    }

    pub fn or(limit: Option<Self>, default: usize) -> usize {
        limit.map_or(default, Self::get)
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for Limit<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u64::deserialize(deserializer)? {
            0 => Err(D::Error::custom("expected a positive integer")),
            value => Ok(Self(usize::try_from(value).unwrap_or(MAX).min(MAX))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrictLimit<const MAX: usize>(usize);

impl<const MAX: usize> StrictLimit<MAX> {
    pub fn or(limit: Option<Self>, default: usize) -> usize {
        limit.map_or(default, |limit| limit.0)
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for StrictLimit<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match usize::try_from(u64::deserialize(deserializer)?) {
            Ok(value) if (1..=MAX).contains(&value) => Ok(Self(value)),
            _ => Err(D::Error::custom(format!(
                "expected a limit between 1 and {MAX}"
            ))),
        }
    }
}

pub fn page<T>(items: Vec<T>, cursor: usize, limit: usize) -> (Vec<T>, Option<usize>) {
    let total = items.len();
    let page: Vec<T> = items.into_iter().skip(cursor).take(limit).collect();
    let end = cursor + page.len();
    (page, (end < total).then_some(end))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options(pub Vec<ProviderOption>);

impl<'de> Deserialize<'de> for Options {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Form {
            List(Vec<ProviderOption>),
            Record(Map<String, Value>),
        }
        let options = match Form::deserialize(deserializer)? {
            Form::List(list) => list,
            Form::Record(record) => record
                .into_iter()
                .map(|(id, value)| ProviderOption { id, value })
                .collect(),
        };
        Ok(Self(
            options.into_iter().filter(|o| !o.value.is_null()).collect(),
        ))
    }
}

pub fn nullable<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub fn json_or_text<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    match Option::<Value>::deserialize(deserializer)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => serde_json::from_str(&text)
            .map(Some)
            .map_err(D::Error::custom),
        Some(value) => serde_json::from_value(value)
            .map(Some)
            .map_err(D::Error::custom),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn thread_wait_refuses_timeouts_outside_its_range() {
        assert_eq!(thread_wait_timeout(None), Ok(Duration::from_secs(30)));
        assert_eq!(
            thread_wait_timeout(Some(45_000.0)),
            Ok(Duration::from_secs(45))
        );
        assert_eq!(
            thread_wait_timeout(Some(50_000.0)).unwrap_err(),
            "timeoutMs (50000) exceeds the 45000 ms maximum for s1_thread_wait. Pass timeoutMs <= 45000 (default 30000) and call again on timeout."
        );
        assert_eq!(
            thread_wait_timeout(Some(0.0)).unwrap_err(),
            "timeoutMs (0) must be between 1 and 45000 ms for s1_thread_wait (default 30000)."
        );
    }

    #[derive(Debug, Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "json_or_text")]
        target: Option<Target>,
        limit: Option<Limit<100>>,
        title: Option<Title>,
    }

    #[derive(Debug, Deserialize)]
    struct Target {
        options: Option<Options>,
    }

    #[test]
    fn loose_arguments_are_decoded() {
        let probe: Probe = serde_json::from_value(json!({
            "target": "{\"options\":{\"effort\":\"high\",\"fast\":null}}",
            "limit": 500,
            "title": "  Review  ",
        }))
        .unwrap();
        let options = probe.target.unwrap().options.unwrap().0;
        assert_eq!(
            options,
            vec![ProviderOption {
                id: "effort".into(),
                value: json!("high")
            }]
        );
        assert_eq!(probe.limit.unwrap().get(), 100);
        assert_eq!(probe.title.unwrap().as_str(), "Review");
        assert!(serde_json::from_value::<Probe>(json!({ "limit": 0 })).is_err());
        assert!(serde_json::from_value::<Probe>(json!({ "title": "  " })).is_err());
    }
}
