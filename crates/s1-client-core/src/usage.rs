use std::collections::{BTreeMap, HashSet};

use s1_protocol::ops::{UsageBucket, UsageDay, UsageSource, UsageSourceStatus, UsageSummary};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct MergedUsage {
    pub summary: UsageSummary,
    pub duplicate_sources: Vec<(String, String)>,
    pub incompatible: Vec<String>,
}

pub fn merge_usage<'a>(
    environments: impl IntoIterator<Item = (&'a str, &'a UsageSummary)>,
    allow_legacy: bool,
) -> MergedUsage {
    let mut merged = MergedUsage::default();
    let mut buckets = BTreeMap::new();
    let mut history = BTreeMap::new();
    let mut logs = BTreeMap::<_, Vec<_>>::new();
    for (env, summary) in environments {
        if let Some(sources) = &summary.sources {
            for source in &sources.logs {
                logs.entry((&source.agent_id, &source.id))
                    .or_default()
                    .push((env, sources.read_at, source));
            }
        } else if !allow_legacy {
            merged.incompatible.push(env.to_owned());
            continue;
        }

        for bucket in &summary.buckets {
            add_bucket(&mut buckets, bucket);
        }
        for day in &summary.history {
            add_day(&mut history, day);
        }
        for (agent, count) in &summary.sessions {
            let total = merged.summary.sessions.entry(agent.clone()).or_default();
            *total = total.saturating_add(*count);
        }
    }

    let mut log_sessions = BTreeMap::<_, HashSet<_>>::new();
    for ((agent, _), mut scans) in logs {
        scans.sort_by_key(|(env, read_at, source)| {
            (source.status, std::cmp::Reverse(*read_at), *env)
        });
        let [(_, read_at, owner), duplicates @ ..] = scans.as_slice() else {
            continue;
        };
        let mut sessions = &owner.session_ids;
        for bucket in &owner.buckets {
            add_bucket(&mut buckets, bucket);
        }
        for day in &owner.history {
            add_day(&mut history, day);
        }

        let mut seen_buckets: HashSet<_> = owner.buckets.iter().map(bucket_key).collect();
        let mut seen_days: HashSet<_> = owner.history.iter().map(day_key).collect();
        for (env, other_at, source) in duplicates {
            merged
                .duplicate_sources
                .push(((*env).into(), source.path.clone()));
            if owner.status == UsageSourceStatus::Ok
                && source.status == UsageSourceStatus::Partial
                && other_at > read_at
                && supplement(
                    source,
                    &mut seen_buckets,
                    &mut seen_days,
                    &mut buckets,
                    &mut history,
                )
                && source.session_ids.len() > sessions.len()
            {
                sessions = &source.session_ids;
            }
        }
        if !sessions.is_empty() {
            log_sessions.entry(agent).or_default().extend(sessions);
        }
    }
    for (agent, sessions) in log_sessions {
        let total = merged.summary.sessions.entry(agent.clone()).or_default();
        *total = total.saturating_add(sessions.len() as u64);
    }
    merged.duplicate_sources.sort_unstable();
    merged.duplicate_sources.dedup();
    merged.summary.buckets = buckets.into_values().collect();
    merged.summary.history = history.into_values().collect();
    merged
}

type BucketKey = (Option<i64>, i64, String, Option<String>);
type DayKey = (Option<i64>, i64);

fn bucket_key(bucket: &UsageBucket) -> BucketKey {
    (
        bucket.start,
        bucket.hour,
        bucket.agent_id.clone(),
        bucket.model_id.clone(),
    )
}

fn day_key(day: &UsageDay) -> DayKey {
    (day.start, day.day)
}

fn supplement(
    source: &UsageSource,
    seen_buckets: &mut HashSet<BucketKey>,
    seen_days: &mut HashSet<DayKey>,
    buckets: &mut BTreeMap<BucketKey, UsageBucket>,
    history: &mut BTreeMap<DayKey, UsageDay>,
) -> bool {
    let mut added = false;
    for bucket in &source.buckets {
        if seen_buckets.insert(bucket_key(bucket)) {
            add_bucket(buckets, bucket);
            added = true;
        }
    }
    for day in &source.history {
        if seen_days.insert(day_key(day)) {
            add_day(history, day);
        }
    }
    added
}

fn add_bucket(buckets: &mut BTreeMap<BucketKey, UsageBucket>, bucket: &UsageBucket) {
    let row = buckets
        .entry(bucket_key(bucket))
        .or_insert_with(|| UsageBucket {
            agent_id: bucket.agent_id.clone(),
            model_id: bucket.model_id.clone(),
            hour: bucket.hour,
            start: bucket.start,
            ..UsageBucket::default()
        });
    row.turns = row.turns.saturating_add(bucket.turns);
    row.input_tokens = row.input_tokens.saturating_add(bucket.input_tokens);
    row.output_tokens = row.output_tokens.saturating_add(bucket.output_tokens);
    row.cache_read_tokens = row
        .cache_read_tokens
        .saturating_add(bucket.cache_read_tokens);
    row.cache_write_tokens = row
        .cache_write_tokens
        .saturating_add(bucket.cache_write_tokens);
    row.timed_turns = row.timed_turns.saturating_add(bucket.timed_turns);
    row.unrated_cache_reads = row
        .unrated_cache_reads
        .saturating_add(bucket.unrated_cache_reads);
    row.stream_ms = row.stream_ms.saturating_add(bucket.stream_ms);
    row.stream_tokens = row.stream_tokens.saturating_add(bucket.stream_tokens);
    row.priced_turns = row.priced_turns.saturating_add(bucket.priced_turns);
    if let Some(cost) = bucket.cost_nanos {
        row.cost_nanos = Some(row.cost_nanos.unwrap_or_default().saturating_add(cost));
    }
    if let Some(savings) = bucket.cache_savings_nanos {
        row.cache_savings_nanos = Some(
            row.cache_savings_nanos
                .unwrap_or_default()
                .saturating_add(savings),
        );
    }
}

fn add_day(history: &mut BTreeMap<DayKey, UsageDay>, day: &UsageDay) {
    let row = history.entry(day_key(day)).or_insert_with(|| UsageDay {
        start: day.start,
        day: day.day,
        ..UsageDay::default()
    });
    row.tokens = row.tokens.saturating_add(day.tokens);
    row.turns = row.turns.saturating_add(day.turns);
    row.priced_turns = row.priced_turns.saturating_add(day.priced_turns);
    if let Some(cost) = day.cost_nanos {
        row.cost_nanos = Some(row.cost_nanos.unwrap_or_default().saturating_add(cost));
    }
}
