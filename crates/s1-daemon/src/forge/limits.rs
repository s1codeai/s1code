use std::collections::HashMap;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use reqwest::{StatusCode, header::HeaderMap};
use s1_protocol::model::Timestamp;

use super::{Error, GitHubHost, GraphQlError, Priority};
use crate::sync::LockExt;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Resource {
    Rest,
    GraphQl,
}

pub(super) type Key = (GitHubHost, [u8; 32]);

const FIRST_PAUSE_MS: Timestamp = 30_000;
const MAX_PAUSE_MS: Timestamp = 15 * 60_000;

#[derive(Default)]
pub(super) struct Limits {
    state: Mutex<HashMap<Key, HostLimits>>,
}

#[derive(Default)]
struct HostLimits {
    quota: HashMap<Resource, Quota>,
    generation: u64,
    strikes: u32,
    paused_until: Timestamp,
}

#[derive(Clone, Copy)]
struct Quota {
    remaining: u64,
    limit: u64,
    reset_at: Timestamp,
}

impl Limits {
    pub(super) fn admit(
        &self,
        key: &Key,
        resource: Resource,
        priority: Priority,
        now: Timestamp,
    ) -> Result<u64, Error> {
        let states = self.state.locked();
        let Some(state) = states.get(key) else {
            return Ok(0);
        };
        let quota = state.quota.get(&resource).filter(|quota| {
            quota.reset_at > now
                && match priority {
                    Priority::Interactive => quota.remaining == 0,
                    Priority::Background => quota.remaining.saturating_mul(10) < quota.limit,
                }
        });
        let retry_at = match priority {
            Priority::Interactive => quota.map_or(0, |quota| quota.reset_at),
            Priority::Background => quota.map_or(state.paused_until, |quota| {
                quota.reset_at.max(state.paused_until)
            }),
        };
        if retry_at > now {
            return Err(Error::RateLimited { retry_at });
        }
        Ok(state.generation)
    }

    pub(super) fn observe(
        &self,
        key: &Key,
        requested: Resource,
        headers: &HeaderMap,
        now: Timestamp,
    ) {
        let Some(quota) = quota(headers, now) else {
            return;
        };
        let resource = match value(headers, "x-ratelimit-resource") {
            Some("core") => Resource::Rest,
            Some("graphql") => Resource::GraphQl,
            Some(_) => return,
            None => requested,
        };
        let mut states = self.state.locked();
        let quotas = &mut states.entry(key.clone()).or_default().quota;
        if quotas
            .get(&resource)
            .is_none_or(|before| quota.reset_at >= before.reset_at)
        {
            quotas.insert(resource, quota);
        }
    }

    pub(super) fn pause(
        &self,
        key: &Key,
        lease: u64,
        retry_at: Option<Timestamp>,
        now: Timestamp,
    ) -> Timestamp {
        let mut states = self.state.locked();
        let state = states.entry(key.clone()).or_default();
        if lease == state.generation {
            let cooldown = FIRST_PAUSE_MS
                .saturating_mul(1 << state.strikes.min(5))
                .min(MAX_PAUSE_MS);
            state.paused_until = state.paused_until.max(
                retry_at
                    .filter(|until| *until > now)
                    .unwrap_or_else(|| now.saturating_add(cooldown)),
            );
            state.strikes = state.strikes.saturating_add(1);
            state.generation = state.generation.wrapping_add(1);
        } else if let Some(retry_at) = retry_at {
            state.paused_until = state.paused_until.max(retry_at);
        }
        state.paused_until
    }

    pub(super) fn success(&self, key: &Key, lease: u64, now: Timestamp) {
        if let Some(state) = self.state.locked().get_mut(key)
            && state.generation == lease
            && state.paused_until <= now
        {
            state.strikes = 0;
        }
    }
}

fn value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn reset(headers: &HeaderMap, now: Timestamp) -> Option<Timestamp> {
    let seconds = value(headers, "x-ratelimit-reset")?
        .parse::<Timestamp>()
        .ok()?;
    seconds.checked_mul(1_000).filter(|at| *at > now)
}

fn quota(headers: &HeaderMap, now: Timestamp) -> Option<Quota> {
    let remaining = value(headers, "x-ratelimit-remaining")?.parse().ok()?;
    let limit = value(headers, "x-ratelimit-limit")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    Some(Quota {
        remaining,
        limit,
        reset_at: reset(headers, now)?,
    })
}

pub(super) fn retry_at(headers: &HeaderMap, now: Timestamp) -> Option<Timestamp> {
    let from_header = value(headers, "retry-after").and_then(|value| {
        if let Ok(seconds) = value.parse::<u64>() {
            let delay = Timestamp::try_from(seconds.checked_mul(1_000)?).ok()?;
            return now.checked_add(delay);
        }
        let at = httpdate::parse_http_date(value)
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?;
        Timestamp::try_from(at.as_millis())
            .ok()
            .filter(|at| *at > now)
    });
    from_header.or_else(|| reset(headers, now))
}

fn names_limit(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("rate limit") || lower.contains("abuse detection mechanism")
}

pub(super) fn rate_limited(
    status: StatusCode,
    headers: &HeaderMap,
    body: &[u8],
    errors: &[GraphQlError],
) -> bool {
    let quota_empty = value(headers, "x-ratelimit-remaining") == Some("0");
    status == StatusCode::TOO_MANY_REQUESTS
        || (!errors.is_empty()
            && (quota_empty
                || errors.iter().any(|error| {
                    error.kind.as_deref() == Some("RATE_LIMITED")
                        || error.message.as_deref().is_some_and(names_limit)
                })))
        || (status == StatusCode::FORBIDDEN
            && (quota_empty
                || headers.contains_key("retry-after")
                || names_limit(&String::from_utf8_lossy(body))))
}
