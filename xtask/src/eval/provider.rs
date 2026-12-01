use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use super::error::EvalError;
use super::wire::Response;

const MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2023-06-01";
const TOOL_SEARCH_BETA: &str = "advanced-tool-use-2025-11-20";
const KEY_VARIABLE: &str = "ANTHROPIC_API_KEY";
const RETRIES: u32 = 8;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(600);

pub trait ModelClient {
    async fn messages<B: Serialize + Sync>(&self, body: &B) -> Result<Response, EvalError>;
}

pub struct Provider {
    http: reqwest::Client,
    api_key: String,
}

pub fn api_key(root: &Path) -> Option<String> {
    if let Ok(key) = std::env::var(KEY_VARIABLE)
        && !key.trim().is_empty()
    {
        return Some(key.trim().to_owned());
    }
    let text = fs::read_to_string(root.join(".env")).ok()?;
    text.lines().find_map(|line| {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (name, value) = line.split_once('=')?;
        if name.trim() != KEY_VARIABLE {
            return None;
        }
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        (!value.is_empty()).then(|| value.to_owned())
    })
}

impl Provider {
    pub fn new(api_key: String) -> Result<Self, EvalError> {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()?;
        Ok(Self { http, api_key })
    }

    pub fn redact(&self, text: &str) -> String {
        if self.api_key.is_empty() {
            text.to_owned()
        } else {
            text.replace(&self.api_key, "[redacted]")
        }
    }
}

fn retryable(status: u16) -> bool {
    status == 408 || status == 429 || status >= 500
}

pub fn backoff(attempt: u32) -> Duration {
    let base = 2f64.powi(attempt as i32 + 1).min(60.0);
    let unit = f64::from(getrandom::u32().unwrap_or(u32::MAX / 2)) / f64::from(u32::MAX);
    Duration::from_secs_f64(base * (0.8 + 0.4 * unit))
}

impl ModelClient for Provider {
    async fn messages<B: Serialize + Sync>(&self, body: &B) -> Result<Response, EvalError> {
        let mut attempt = 0;
        loop {
            let sent = self
                .http
                .post(MESSAGES_URL)
                .header("x-api-key", &self.api_key)
                .header("anthropic-version", API_VERSION)
                .header("anthropic-beta", TOOL_SEARCH_BETA)
                .json(body)
                .send()
                .await;
            let failure = match sent {
                Ok(response) if response.status().is_success() => {
                    return Ok(response.json::<Response>().await?);
                }
                Ok(response) => {
                    let status = response.status().as_u16();
                    let body = response.text().await.unwrap_or_default();
                    let error = EvalError::Api { status, body };
                    if !retryable(status) {
                        return Err(error);
                    }
                    error
                }
                Err(error) if error.is_timeout() || error.is_connect() || error.is_request() => {
                    EvalError::Http(error)
                }
                Err(error) => return Err(error.into()),
            };
            if attempt == RETRIES {
                return Err(failure);
            }
            tokio::time::sleep(backoff(attempt)).await;
            attempt += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_to_a_minute_with_jitter() {
        let secs = |attempt| backoff(attempt).as_secs_f64();
        assert!((1.6..=2.4).contains(&secs(0)));
        assert!((6.4..=9.6).contains(&secs(2)));
        assert!((48.0..=72.0).contains(&secs(7)));
        let total: f64 = (0..RETRIES)
            .map(|attempt| 2f64.powi(attempt as i32 + 1).min(60.0))
            .sum();
        assert_eq!(total, 242.0);
    }

    #[test]
    fn only_rate_limits_overloads_and_server_errors_retry() {
        assert!(retryable(429));
        assert!(retryable(529));
        assert!(retryable(500));
        assert!(!retryable(400));
        assert!(!retryable(401));
    }
}
