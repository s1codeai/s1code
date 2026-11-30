use s1_protocol::event::Usage;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Breakdown {
    input: u64,
    cached: u64,
    output: u64,
    reasoning: u64,
}

impl Breakdown {
    fn from(value: Option<&Value>) -> Option<Self> {
        let value = value?;
        let field = |key: &str| value.get(key).and_then(Value::as_i64).unwrap_or(0).max(0) as u64;
        Some(Self {
            input: field("inputTokens"),
            cached: field("cachedInputTokens"),
            output: field("outputTokens"),
            reasoning: field("reasoningOutputTokens"),
        })
    }

    fn regressed(&self, previous: &Self) -> bool {
        self.input < previous.input
            || self.cached < previous.cached
            || self.output < previous.output
            || self.reasoning < previous.reasoning
    }

    fn minus(&self, previous: &Self) -> Self {
        Self {
            input: self.input - previous.input,
            cached: self.cached - previous.cached,
            output: self.output - previous.output,
            reasoning: self.reasoning - previous.reasoning,
        }
    }
}

#[derive(Debug, Default)]
pub struct TurnUsage {
    baseline: Option<Breakdown>,
    active: Option<String>,
    total: Breakdown,
    observed: bool,
}

impl TurnUsage {
    pub fn begin(&mut self, turn_id: &str, fresh: bool) {
        if self.active.as_deref() == Some(turn_id) {
            return;
        }
        self.active = Some(turn_id.to_owned());
        if fresh {
            self.total = Breakdown::default();
            self.observed = false;
        }
    }

    pub fn update(&mut self, turn_id: &str, token_usage: &Value) {
        let Some(current) = Breakdown::from(token_usage.get("total")) else {
            return;
        };
        if self.active.as_deref() != Some(turn_id) {
            self.baseline = Some(current);
            return;
        }
        let last = Breakdown::from(token_usage.get("last")).unwrap_or_default();
        let delta = match &self.baseline {
            Some(previous) if !current.regressed(previous) => current.minus(previous),
            _ => last,
        };
        self.baseline = Some(current);
        if delta != Breakdown::default() {
            self.observed = true;
        }
        self.total.input += delta.input;
        self.total.cached += delta.cached;
        self.total.output += delta.output;
        self.total.reasoning += delta.reasoning;
    }

    pub fn complete(&mut self) -> Usage {
        self.active = None;
        let usage = if self.observed {
            Usage {
                input_tokens: Some(self.total.input),
                output_tokens: Some(self.total.output),
            }
        } else {
            Usage::default()
        };
        self.total = Breakdown::default();
        self.observed = false;
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn usage(total: (u64, u64), last: (u64, u64)) -> Value {
        json!({
            "total": { "totalTokens": total.0 + total.1, "inputTokens": total.0, "cachedInputTokens": 0,
                       "cacheWriteInputTokens": 0, "outputTokens": total.1, "reasoningOutputTokens": 0 },
            "last": { "totalTokens": last.0 + last.1, "inputTokens": last.0, "cachedInputTokens": 0,
                      "cacheWriteInputTokens": 0, "outputTokens": last.1, "reasoningOutputTokens": 0 },
            "modelContextWindow": 258400
        })
    }

    #[test]
    fn first_update_uses_last_then_deltas_of_total() {
        let mut state = TurnUsage::default();
        state.begin("t1", true);
        state.update("t1", &usage((22438, 288), (22438, 288)));
        state.update("t1", &usage((45221, 315), (22783, 27)));
        assert_eq!(
            state.complete(),
            Usage {
                input_tokens: Some(45221),
                output_tokens: Some(315)
            }
        );
    }

    #[test]
    fn updates_for_other_turns_only_move_the_baseline() {
        let mut state = TurnUsage::default();
        state.update("old", &usage((100, 10), (100, 10)));
        state.begin("t2", true);
        state.update("old", &usage((150, 12), (50, 2)));
        state.update("t2", &usage((200, 20), (50, 8)));
        assert_eq!(
            state.complete(),
            Usage {
                input_tokens: Some(50),
                output_tokens: Some(8)
            }
        );
        state.begin("t3", true);
        assert_eq!(state.complete(), Usage::default());
    }
}
