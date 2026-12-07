use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::event::Usage;
use s1_protocol::model::now_ms;
use s1_protocol::settings::UsagePrice;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

const RATES_URL: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
const RATES_API_URL: &str =
    "https://api.github.com/repos/BerriAI/litellm/contents/model_prices_and_context_window.json";
const DAY_MS: i64 = 86_400_000;
const RETRY_MS: i64 = 60_000;

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Tier {
    #[default]
    Standard,
    Fast,
    Ultrafast,
}

#[derive(Clone, Copy, PartialEq)]
struct Rates {
    input: f64,
    output: f64,
    read: f64,
    write: f64,
    write_1h: f64,
}

impl Rates {
    fn scale(self, factor: f64) -> Self {
        Self {
            input: self.input * factor,
            output: self.output * factor,
            read: self.read * factor,
            write: self.write * factor,
            write_1h: self.write_1h * factor,
        }
    }

    fn cost(self, usage: &Usage) -> Option<u64> {
        let read = usage.cache_read_tokens.unwrap_or_default();
        let write = usage.cache_write_tokens.unwrap_or_default();
        let fresh = usage.input_tokens?.checked_sub(read)?.checked_sub(write)?;
        let one_hour = usage.cache_write_1h_tokens.unwrap_or_default().min(write);
        let usd = fresh as f64 * self.input
            + read as f64 * self.read
            + (write - one_hour) as f64 * self.write
            + one_hour as f64 * self.write_1h
            + usage.output_tokens? as f64 * self.output;
        usd_nanos(usd)
    }
}

pub fn usd_nanos(usd: f64) -> Option<u64> {
    let nanos = usd * 1e9;
    (nanos.is_finite() && (0.0..u64::MAX as f64).contains(&nanos)).then(|| nanos.round() as u64)
}

impl From<&UsagePrice> for Rates {
    fn from(price: &UsagePrice) -> Self {
        let input = price.input as f64 / 1e15;
        let write = price.cache_write.map_or(input, |v| v as f64 / 1e15);
        Self {
            input,
            output: price.output as f64 / 1e15,
            read: price.cache_read.map_or(input, |v| v as f64 / 1e15),
            write,
            write_1h: write,
        }
    }
}

#[derive(Clone, PartialEq)]
struct SpeedRates {
    standard: Rates,
    fast: Option<Rates>,
    ultrafast: Option<Rates>,
}

impl SpeedRates {
    fn at(&self, tier: Tier) -> Option<Rates> {
        match tier {
            Tier::Standard => Some(self.standard),
            Tier::Fast => self.fast,
            Tier::Ultrafast => self.ultrafast,
        }
    }

    fn merge(&mut self, other: &Self) -> Option<()> {
        fn combine(target: &mut Option<Rates>, incoming: Option<Rates>) -> Option<()> {
            match (*target, incoming) {
                (Some(a), Some(b)) if a != b => None,
                _ => {
                    *target = target.or(incoming);
                    Some(())
                }
            }
        }
        (self.standard == other.standard).then_some(())?;
        combine(&mut self.fast, other.fast)?;
        combine(&mut self.ultrafast, other.ultrafast)
    }
}

#[derive(Clone, PartialEq)]
struct ModelRates {
    base: SpeedRates,
    tiers: BTreeMap<u64, SpeedRates>,
}

impl ModelRates {
    fn at(&self, prompt: u64, tier: Tier) -> Rates {
        let context = self.tiers.range(..prompt).next_back().map(|(_, v)| v);
        context
            .and_then(|v| v.at(tier))
            .or_else(|| self.base.at(tier))
            .or_else(|| context.map(|v| v.standard))
            .unwrap_or(self.base.standard)
    }

    fn merge(&mut self, other: &Self) -> Option<()> {
        self.base.merge(&other.base)?;
        if self.tiers.is_empty() {
            self.tiers = other.tiers.clone();
        } else if !other.tiers.is_empty() {
            (self.tiers.len() == other.tiers.len()).then_some(())?;
            for (threshold, rate) in &mut self.tiers {
                rate.merge(other.tiers.get(threshold)?)?;
            }
        }
        Some(())
    }
}

fn rate(
    entry: &Value,
    suffix: &str,
    parent: Option<Rates>,
    output_fallback: Option<f64>,
) -> Option<Rates> {
    let number = |key: &str| {
        entry[format!("{key}{suffix}")]
            .as_f64()
            .filter(|v| *v >= 0.0)
    };
    let input = number("input_cost_per_token")?;
    let output = number("output_cost_per_token").or(output_fallback)?;
    let cache = |key, inherited: fn(Rates) -> f64, fallback| {
        number(key)
            .or_else(|| {
                let base = parent.filter(|v| v.input > 0.0)?;
                Some(inherited(base) / base.input * input)
            })
            .unwrap_or(fallback)
    };
    let write = cache("cache_creation_input_token_cost", |v| v.write, input);
    Some(Rates {
        input,
        output,
        read: cache("cache_read_input_token_cost", |v| v.read, input),
        write,
        write_1h: cache(
            "cache_creation_input_token_cost_above_1hr",
            |v| v.write_1h,
            write,
        ),
    })
}

fn speed_rates(entry: &Value, suffix: &str, standard: Rates) -> SpeedRates {
    let fast = entry["provider_specific_entry"]["fast"]
        .as_f64()
        .filter(|v| *v > 0.0)
        .map(|v| standard.scale(v))
        .or_else(|| rate(entry, &format!("{suffix}_priority"), Some(standard), None));
    SpeedRates {
        standard,
        fast,
        ultrafast: rate(entry, &format!("{suffix}_ultrafast"), Some(standard), None),
    }
}

#[derive(Default)]
pub struct Table(HashMap<String, ModelRates>);

impl Table {
    fn parse(document: &Value) -> Self {
        let Some(entries) = document.as_object() else {
            return Self::default();
        };
        let mut models: HashMap<_, _> = entries
            .iter()
            .filter_map(|(key, entry)| {
                let base = rate(entry, "", None, None)?;
                let mut tiers = BTreeMap::new();
                for field in entry.as_object()?.keys() {
                    let Some((threshold, _)) = field
                        .strip_prefix("input_cost_per_token_above_")
                        .and_then(|v| v.split_once("k_tokens"))
                    else {
                        continue;
                    };
                    let Ok(threshold) = threshold.parse::<u64>() else {
                        continue;
                    };
                    let Some(tokens) = threshold.checked_mul(1000) else {
                        continue;
                    };
                    let suffix = format!("_above_{threshold}k_tokens");
                    let standard =
                        rate(entry, &suffix, Some(base), Some(base.output)).unwrap_or(base);
                    tiers.insert(tokens, speed_rates(entry, &suffix, standard));
                }
                Some((
                    key.trim().to_ascii_lowercase(),
                    ModelRates {
                        base: speed_rates(entry, "", base),
                        tiers,
                    },
                ))
            })
            .collect();
        let mut aliases: HashMap<_, (bool, Option<ModelRates>)> = HashMap::new();
        for (key, value) in &models {
            let (prefix, alias) = match key.split_once('/') {
                Some((prefix, rest)) => (prefix, rest.rsplit('/').next().unwrap_or(rest)),
                None => ("", key.strip_prefix("anthropic.").unwrap_or(key)),
            };
            if alias.is_empty() || models.contains_key(alias) {
                continue;
            }
            let first_party = matches!(
                prefix,
                "anthropic" | "deepseek" | "gemini" | "meta" | "mistral" | "openai" | "xai"
            );
            let held = aliases
                .entry(alias.to_owned())
                .or_insert_with(|| (first_party, Some(value.clone())));
            if first_party && !held.0 {
                *held = (true, Some(value.clone()));
            } else if first_party == held.0
                && held.1.as_mut().is_some_and(|v| v.merge(value).is_none())
            {
                held.1 = None;
            }
        }
        models.extend(
            aliases
                .into_iter()
                .filter_map(|(alias, (_, rate))| Some((alias, rate?))),
        );
        Self(models)
    }

    fn lookup(&self, model: &str) -> Option<&ModelRates> {
        let key = model.trim().to_ascii_lowercase();
        let key = key.split('[').next()?;
        let bare = key.rsplit('/').next()?;
        if matches!(
            bare,
            "" | "<synthetic>" | "synthetic" | "opus" | "sonnet" | "haiku" | "fable"
        ) {
            return None;
        }
        self.0.get(key)
    }

    pub fn estimate(
        &self,
        overrides: &BTreeMap<String, UsagePrice>,
        model: Option<&str>,
        rate_model: Option<&str>,
        tier: Tier,
        usage: &Usage,
    ) -> Estimate {
        let custom = model.and_then(|name| overrides.get(name.trim()));
        let rates = custom.map(Rates::from).or_else(|| {
            Some(
                rate_model
                    .and_then(|name| self.lookup(name))
                    .or_else(|| self.lookup(model?))?
                    .at(usage.input_tokens?, tier),
            )
        });
        let reported = usage.reported_cost_nanos.filter(|_| custom.is_none());
        let read = usage.cache_read_tokens.unwrap_or_default();
        Estimate {
            cost: reported.or_else(|| rates?.cost(usage)),
            cache_savings: rates
                .filter(|_| read > 0)
                .map(|rates| (read as f64 * (rates.input - rates.read) * 1e9).round() as i64),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Estimate {
    pub cost: Option<u64>,
    pub cache_savings: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedRates {
    fetched_at_ms: i64,
    document: Value,
}

#[derive(Default)]
pub struct Pricing {
    state: Arc<Mutex<PricingState>>,
}

#[derive(Default)]
struct PricingState {
    table: Arc<Table>,
    loaded: bool,
    fetched_at: Option<i64>,
    last_attempt: Option<i64>,
    refresh: Option<tokio::sync::watch::Receiver<bool>>,
}

impl Pricing {
    pub async fn rates(&self, home: &Path) -> Arc<Table> {
        let cache = self.state.clone();
        let path = home.join("usage-model-rates.json");
        let mut state = cache.lock().await;
        if !state.loaded {
            state.loaded = true;
            if let Ok(bytes) = tokio::fs::read(&path).await
                && let Ok(saved) = serde_json::from_slice::<SavedRates>(&bytes)
            {
                let table = Table::parse(&saved.document);
                if !table.0.is_empty() {
                    state.table = Arc::new(table);
                    state.fetched_at = Some(saved.fetched_at_ms);
                }
            }
        }
        let now = now_ms();
        if let Some(refresh) = &state.refresh {
            if !state.table.0.is_empty() {
                return state.table.clone();
            }
            let mut refresh = refresh.clone();
            drop(state);
            let _ = refresh.changed().await;
            return cache.lock().await.table.clone();
        }
        if state
            .fetched_at
            .is_some_and(|at| now.saturating_sub(at) < DAY_MS)
            || state
                .last_attempt
                .is_some_and(|at| now.saturating_sub(at) < RETRY_MS)
        {
            return state.table.clone();
        }
        state.last_attempt = Some(now);
        let (done, refresh) = tokio::sync::watch::channel(false);
        state.refresh = Some(refresh);
        let stale = state.table.clone();
        let wait = stale.0.is_empty();
        drop(state);
        let refresh = tokio::spawn(async move {
            let fetched = fetch_rates().await;
            if let Some((saved, _)) = &fetched
                && let Ok(bytes) = serde_json::to_vec(saved)
            {
                let _ = tokio::task::spawn_blocking(move || save_rates(&path, &bytes)).await;
            }
            let mut state = cache.lock().await;
            state.refresh = None;
            if let Some((saved, table)) = fetched {
                state.table = Arc::new(table);
                state.fetched_at = Some(saved.fetched_at_ms);
            }
            done.send_replace(true);
            state.table.clone()
        });
        if wait {
            refresh.await.unwrap_or(stale)
        } else {
            stale
        }
    }
}

async fn fetch_rates() -> Option<(SavedRates, Table)> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("s1code")
        .build()
        .ok()?;
    for (url, accept) in [
        (RATES_URL, "application/json"),
        (RATES_API_URL, "application/vnd.github.raw+json"),
    ] {
        let Ok(response) = client.get(url).header("accept", accept).send().await else {
            continue;
        };
        let Ok(response) = response.error_for_status() else {
            continue;
        };
        let Ok(document) = response.json::<Value>().await else {
            continue;
        };
        let table = Table::parse(&document);
        if !table.0.is_empty() {
            return Some((
                SavedRates {
                    fetched_at_ms: now_ms(),
                    document,
                },
                table,
            ));
        }
    }
    None
}

fn save_rates(path: &Path, bytes: &[u8]) {
    let _ = crate::atomic_file::write_atomic(path, |file| std::io::Write::write_all(file, bytes));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saved_rates_are_private_and_leave_no_temporary_file() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("usage-model-rates.json");
        save_rates(&path, b"{}");
        assert_eq!(std::fs::read(&path).unwrap(), b"{}");
        assert!(!home.path().join("usage-model-rates.json.tmp").exists());
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn price_uses_provider_aliases_cache_tiers_and_explicit_overrides() {
        let table = Table::parse(&json!({
            "anthropic/claude-example": {
                "input_cost_per_token": 0.000004,
                "output_cost_per_token": 0.000020,
                "cache_read_input_token_cost": 0.0000002,
                "cache_creation_input_token_cost": 0.000005,
                "cache_creation_input_token_cost_above_1hr": 0.000008,
                "input_cost_per_token_above_200k_tokens": 0.000008,
                "provider_specific_entry": { "fast": 2 }
            },
            "reseller/claude-example": { "input_cost_per_token": 0.1, "output_cost_per_token": 0.1 },
            "a/ambiguous": { "input_cost_per_token": 0.1, "output_cost_per_token": 0.1 },
            "b/ambiguous": { "input_cost_per_token": 0.2, "output_cost_per_token": 0.2 }
        }));
        let mut usage = Usage {
            input_tokens: Some(10_000),
            cache_read_tokens: Some(4_000),
            cache_write_tokens: Some(2_000),
            cache_write_1h_tokens: Some(1_000),
            output_tokens: Some(100),
            ..Usage::default()
        };
        let mut overrides = BTreeMap::new();
        let model = Some("claude-example[1m]");
        assert_eq!(
            table
                .estimate(&overrides, model, None, Tier::Standard, &usage)
                .cost,
            Some(31_800_000)
        );
        assert_eq!(
            table
                .estimate(&overrides, model, None, Tier::Fast, &usage)
                .cost,
            Some(63_600_000)
        );
        assert_eq!(
            table
                .estimate(&overrides, model, None, Tier::Fast, &usage)
                .cache_savings,
            Some(30_400_000)
        );
        for unknown in ["ambiguous", "unknown-model", "opus"] {
            assert_eq!(
                table
                    .estimate(&overrides, Some(unknown), None, Tier::Standard, &usage)
                    .cost,
                None
            );
        }
        usage.reported_cost_nanos = Some(17);
        assert_eq!(
            table
                .estimate(&overrides, model, None, Tier::Standard, &usage)
                .cost,
            Some(17)
        );
        overrides.insert(
            "claude-example[1m]".into(),
            UsagePrice {
                input: 1_000_000_000,
                output: 2_000_000_000,
                cache_read: Some(0),
                cache_write: None,
            },
        );
        assert_eq!(
            table
                .estimate(&overrides, model, None, Tier::Standard, &usage)
                .cost,
            Some(6_200_000)
        );
    }
}
