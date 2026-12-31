use std::time::Duration;

use s1_protocol::item::SystemCode;
use s1_protocol::shell::is_compact_command;
use serde_json::Value;

use super::{CAPACITY_MAX_RETRIES, PROVIDER_RETRY_BUDGET, Session, Timer};
use crate::errors;
use crate::wire;

pub(super) struct Failure {
    pub(super) native_message: String,
    pub(super) native_code: Option<String>,
    pub(super) message: String,
    pub(super) auth: bool,
}

impl Session {
    pub(super) fn on_error(&mut self, params: &Value) {
        let Some(turn) = self.turn.as_mut() else {
            return;
        };
        if let (Some(native), Some(turn_id)) = (
            turn.native_id.as_deref(),
            params.get("turnId").and_then(Value::as_str),
        ) && native != turn_id
        {
            return;
        }
        let error = params.get("error").unwrap_or(&Value::Null);
        let native_message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let details = error
            .get("additionalDetails")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_owned);
        let info = error.get("codexErrorInfo").unwrap_or(&Value::Null);
        let message = details
            .or_else(|| (!native_message.is_empty()).then(|| native_message.clone()))
            .unwrap_or_else(|| wire::DEFAULT_FAILURE_MESSAGE.to_owned());
        if params.get("willRetry").and_then(Value::as_bool) == Some(true) {
            let fresh = turn.retry.is_none();
            turn.retry = Some(message);
            if fresh {
                turn.retry_gen += 1;
                let (generation, retry_gen) = (turn.generation, turn.retry_gen);
                self.arm(
                    generation,
                    Timer::RetryBudget(retry_gen),
                    PROVIDER_RETRY_BUDGET,
                );
            }
        } else {
            turn.latest_failure = Some(Failure {
                native_code: errors::error_info_code(info),
                auth: errors::error_info_is_auth(info),
                native_message,
                message,
            });
        }
    }

    pub(super) fn capacity_retry(&mut self, error: Option<&Value>) -> bool {
        let Some(turn) = self.turn.as_mut() else {
            return false;
        };
        let code = match error
            .and_then(|e| e.get("codexErrorInfo"))
            .filter(|i| !i.is_null())
        {
            Some(info) => errors::error_info_code(info),
            None => turn
                .latest_failure
                .as_ref()
                .and_then(|f| f.native_code.clone()),
        };
        if code.as_deref() != Some("serverOverloaded")
            || is_compact_command(&turn.text)
            || turn.capacity_attempt >= CAPACITY_MAX_RETRIES
            || turn.interrupting
        {
            return false;
        }
        turn.capacity_attempt += 1;
        turn.capacity_waiting = true;
        if let Some(turn_id) = turn.native_id.take() {
            self.finished.insert(turn_id);
        }
        let delay = (2_000u64 << (turn.capacity_attempt - 1)).min(30_000);
        let generation = turn.generation;
        self.arm(
            generation,
            Timer::CapacityRetry,
            Duration::from_millis(delay),
        );
        true
    }

    pub(super) fn failure(&self, error: Option<&Value>) -> (SystemCode, String) {
        let turn = self.turn.as_ref();
        let latest = turn.and_then(|t| t.latest_failure.as_ref());
        let message = error
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty());
        let detail = match (latest, message) {
            (Some(latest), None) => latest.message.clone(),
            (Some(latest), Some(m)) if m == latest.native_message => latest.message.clone(),
            (_, Some(m)) => m.to_owned(),
            (None, None) => turn
                .and_then(|t| t.retry.clone())
                .unwrap_or_else(|| wire::DEFAULT_FAILURE_MESSAGE.to_owned()),
        };
        let auth = error
            .and_then(|e| e.get("codexErrorInfo"))
            .is_some_and(errors::error_info_is_auth)
            || latest.is_some_and(|l| l.auth);
        let code = if auth {
            SystemCode::AgentAuthRequired
        } else {
            SystemCode::AgentError
        };
        (code, detail)
    }

    pub(super) fn complete_retry(&mut self) {
        if let Some(turn) = self.turn.as_mut()
            && turn.retry.take().is_some()
        {
            turn.retry_gen += 1;
        }
    }
}
