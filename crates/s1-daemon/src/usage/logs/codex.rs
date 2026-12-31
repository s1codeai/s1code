use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
struct Counts {
    input: u64,
    output: u64,
    cached: u64,
    written: u64,
    reasoning: u64,
    total: u64,
}

impl Counts {
    fn read(data: &Value) -> Option<Self> {
        let input = data["input_tokens"].as_u64()?;
        let output = data["output_tokens"].as_u64()?;
        let cached = data["cached_input_tokens"]
            .as_u64()
            .or_else(|| data["cache_read_input_tokens"].as_u64())
            .unwrap_or_default();
        let written = tokens(data, "cache_write_input_tokens").min(input.saturating_sub(cached));
        let reasoning = tokens(data, "reasoning_output_tokens");
        let total = data["total_tokens"]
            .as_u64()
            .unwrap_or(input.checked_add(output)?);
        Some(Self {
            input,
            output,
            cached: cached.min(input),
            written,
            reasoning: reasoning.min(output),
            total,
        })
    }

    fn usage(self) -> Usage {
        Tokens {
            fresh: self.input - self.cached - self.written,
            read: self.cached,
            write: self.written,
            output: self.output,
            write_1h: 0,
        }
        .usage(None)
    }

    fn request(self) -> bool {
        self.total > 0 && self.input.checked_add(self.output) == Some(self.total)
    }

    fn minus(self, other: Self) -> Option<Self> {
        let delta = Self {
            input: self.input.checked_sub(other.input)?,
            output: self.output.checked_sub(other.output)?,
            cached: self.cached.checked_sub(other.cached)?,
            written: self.written.checked_sub(other.written)?,
            reasoning: self.reasoning.checked_sub(other.reasoning)?,
            total: self.total.checked_sub(other.total)?,
        };
        (delta.cached.saturating_add(delta.written) <= delta.input
            && delta.reasoning <= delta.output
            && delta.input.checked_add(delta.output) == Some(delta.total))
        .then_some(delta)
    }

    fn plus(self, other: Self) -> Self {
        Self {
            input: self.input.saturating_add(other.input),
            output: self.output.saturating_add(other.output),
            cached: self.cached.saturating_add(other.cached),
            written: self.written.saturating_add(other.written),
            reasoning: self.reasoning.saturating_add(other.reasoning),
            total: self.total.saturating_add(other.total),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Codex {
    session: Option<String>,
    model: Option<String>,
    tier: Tier,
    baseline: Option<(Timestamp, Counts)>,
    last: Option<Counts>,
    fork_at: Option<Timestamp>,
    ledger: bool,
    pending: Vec<(Counts, Record)>,
}

impl Codex {
    pub(super) fn parse(&mut self, row: &Value) -> Vec<Record> {
        let payload = &row["payload"];
        match row["type"].as_str() {
            Some("session_meta") if self.session.is_none() => {
                self.session = text(payload, "id").or_else(|| text(payload, "session_id"));
                if payload["forked_from_id"].is_string()
                    || payload["source"]["subagent"]["thread_spawn"]["parent_thread_id"].is_string()
                {
                    self.fork_at = timestamp(row);
                }
            }
            Some("turn_context") => {
                self.ledger = false;
                if let Some(model) = text(payload, "model") {
                    self.model = Some(model);
                }
            }
            Some("token_usage_record") => {
                if let (Some(at), Some(counts)) = (timestamp(row), Counts::read(&payload["usage"]))
                    && counts.request()
                    && !self.fork_copy(at)
                {
                    let id = text(payload, "response_id");
                    let record = self.record(at, counts, id.as_deref(), None);
                    if id.is_none() {
                        self.pending.push((counts, record));
                    } else {
                        self.ledger = true;
                        let mut baseline = self
                            .baseline
                            .map_or(Counts::default(), |(_, counts)| counts);
                        let mut result: Vec<_> = self
                            .pending
                            .drain(..)
                            .map(|(counts, row)| {
                                baseline = baseline.plus(counts);
                                row
                            })
                            .collect();
                        self.baseline = Some((at, baseline.plus(counts)));
                        result.push(record);
                        return result;
                    }
                }
            }
            Some("event_msg") => match payload["type"].as_str() {
                Some("thread_settings_applied") => {
                    self.tier = match payload["thread_settings"]["service_tier"].as_str() {
                        Some("priority" | "fast") => Tier::Fast,
                        Some("ultrafast") => Tier::Ultrafast,
                        _ => Tier::Standard,
                    };
                }
                Some("token_count") => {
                    if let Some(at) = timestamp(row) {
                        return self.snapshot(at, &payload["info"]);
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Vec::new()
    }

    fn fork_copy(&mut self, at: Timestamp) -> bool {
        if self
            .fork_at
            .is_some_and(|previous| at.saturating_sub(previous) < 1000)
        {
            self.fork_at = Some(at);
            return true;
        }
        self.fork_at = None;
        false
    }

    fn snapshot(&mut self, at: Timestamp, info: &Value) -> Vec<Record> {
        let cumulative = Counts::read(&info["total_token_usage"]);
        let previous = self.baseline;
        if self.fork_copy(at) || self.ledger {
            if let Some(total) = cumulative {
                self.baseline = Some((at, total));
            }
            return Vec::new();
        }
        if let Some(total) = cumulative {
            if previous.is_some_and(|(prev_at, old)| old == total || prev_at > at) {
                return Vec::new();
            }
            self.baseline = Some((at, total));
        } else if !info["total_token_usage"].is_null() {
            return Vec::new();
        }
        let Some(last) = Counts::read(&info["last_token_usage"]).filter(|last| last.request())
        else {
            self.last = None;
            return Vec::new();
        };
        let mut result = Vec::new();
        if let Some(total) = cumulative {
            let valid = total == last
                || match previous {
                    None => total.minus(last).is_some(),
                    Some((old_at, old)) => match total.minus(old) {
                        Some(delta) if delta == last => true,
                        Some(delta) => {
                            let pending = self
                                .pending
                                .iter()
                                .fold(Counts::default(), |sum, (counts, _)| sum.plus(*counts));
                            let tail = self
                                .pending
                                .last()
                                .and_then(|(counts, _)| counts.minus(last));
                            if delta == pending
                                && let Some(tail) = tail
                                && let Some((_, mut final_record)) = self.pending.pop()
                            {
                                result.extend(self.pending.drain(..).map(|(_, row)| row));
                                if tail.request() {
                                    final_record.usage = tail.usage();
                                    result.push(final_record);
                                }
                                true
                            } else {
                                false
                            }
                        }
                        None => at > old_at && total.minus(last).is_some(),
                    },
                };
            if !valid {
                return result;
            }
        } else {
            if self.last == Some(last) {
                return result;
            }
            self.baseline = Some((at, previous.map_or(last, |(_, total)| total.plus(last))));
        }
        self.pending.clear();
        self.last = Some(last);
        result.push(self.record(at, last, None, cumulative));
        result
    }

    fn record(
        &self,
        at: Timestamp,
        counts: Counts,
        response: Option<&str>,
        cumulative: Option<Counts>,
    ) -> Record {
        let key = self.session.as_ref().map(|session| match response {
            Some(id) => format!("{session}:request:{id}"),
            None => format!(
                "{session}:snapshot:{at}:{}:{}:{}:{}",
                counts.input,
                counts.output,
                counts.cached,
                cumulative.map_or(0, |v| v.total)
            ),
        });
        Record {
            at,
            model: self.model.clone(),
            session: self.session.clone(),
            tier: self.tier,
            usage: counts.usage(),
            keys: key.into_iter().collect(),
            ..Record::default()
        }
    }
}
