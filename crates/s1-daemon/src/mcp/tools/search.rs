use std::cmp::Ordering;

use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::{ThreadSummary, Timestamp, now_ms};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use super::Context;
use crate::mcp::error::{ToolResult, ensure_local};
use crate::mcp::thread_link;
use crate::mcp::time::IsoTime;

const DEFAULT_LIMIT: usize = 50;
const MESSAGE_LIMIT: usize = 50;
const FILLER: &[&str] = &[
    "a", "an", "and", "for", "in", "of", "on", "the", "to", "with",
];
const DECAY_MS: f64 = 14.0 * 24.0 * 60.0 * 60.0 * 1000.0;
const SNIPPET_LEAD: usize = 24;
const SNIPPET_RAW: usize = 480;
const SNIPPET_SHOWN: usize = 238;

#[derive(Debug)]
pub struct Query(String);

impl<'de> Deserialize<'de> for Query {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        let trimmed = raw.trim();
        let length = trimmed.encode_utf16().count();
        if !(2..=200).contains(&length) {
            return Err(D::Error::custom("expected a query of 2 to 200 characters"));
        }
        Ok(Self(trimmed.to_owned()))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SearchLimit(usize);

impl<'de> Deserialize<'de> for SearchLimit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u64::deserialize(deserializer)?;
        if !(1..=50).contains(&value) {
            return Err(D::Error::custom("expected a limit between 1 and 50"));
        }
        Ok(Self(value as usize))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchArgs {
    environment_id: Option<String>,
    query: Query,
    limit: Option<SearchLimit>,
    project_id: Option<ProjectId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Title,
    User,
    Assistant,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    thread_id: ThreadId,
    project_id: ProjectId,
    title: String,
    link: String,
    source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message_created_at: Option<IsoTime>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    current_thread_id: Option<ThreadId>,
    matches: Vec<Match>,
}

pub fn fold(text: &str) -> String {
    let lowered = text
        .to_lowercase()
        .replace('ς', "σ")
        .replace(['\u{2018}', '\u{2019}'], "'");
    let collapsed = lowered.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace())
        .to_owned()
}

fn words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TokenScore {
    score: f64,
    whole: bool,
}

fn token_score(token: &str, field: &str, mid_word: bool) -> TokenScore {
    let mut best = TokenScore::default();
    for word in words(field) {
        if word == token {
            return TokenScore {
                score: 1.0,
                whole: true,
            };
        }
        if word.starts_with(token) {
            let score = 0.7 + 0.2 * token.chars().count() as f64 / word.chars().count() as f64;
            if score > best.score {
                best = TokenScore {
                    score,
                    whole: false,
                };
            }
        }
    }
    if best.score == 0.0 && mid_word && token.chars().count() >= 4 && field.contains(token) {
        best.score = 0.3;
    }
    best
}

struct Field {
    text: String,
    weight: f64,
    mid_word: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Ranked {
    quality: f64,
    whole_words: usize,
    score: f64,
}

fn class(quality: f64) -> u8 {
    match quality {
        q if q >= 1.5 => 3,
        q if q >= 0.7 => 2,
        q if q >= 0.4 => 1,
        _ => 0,
    }
}

fn boost(now: Timestamp, at: Timestamp) -> f64 {
    let age = (now - at).max(0) as f64;
    (1.0 + 2f64.powf(-age / DECAY_MS)).min(2.5)
}

fn rank_title(
    query: &str,
    exact: bool,
    thread: &ThreadSummary,
    project: &str,
    now: Timestamp,
) -> Option<Ranked> {
    let title = fold(&thread.title);
    let branch = thread
        .branch
        .as_deref()
        .map(|branch| fold(branch.strip_prefix("s1code/").unwrap_or(branch)))
        .unwrap_or_default();
    let fields = [
        Field {
            text: title.clone(),
            weight: 1.0,
            mid_word: true,
        },
        Field {
            text: branch,
            weight: 0.6,
            mid_word: false,
        },
        Field {
            text: fold(project),
            weight: 0.25,
            mid_word: false,
        },
    ];
    if exact {
        let found = fields.iter().find(|field| field.text.contains(query))?;
        let quality = found.weight + if title == query { 0.5 } else { 0.0 };
        return Some(Ranked {
            quality,
            whole_words: 1,
            score: quality * boost(now, thread.updated_at),
        });
    }
    let tokens: Vec<&str> = query.split(' ').filter(|token| !token.is_empty()).collect();
    let has_content = tokens.iter().any(|token| !FILLER.contains(token));
    let mut total = 0.0;
    let mut counted = 0;
    let mut whole_words = 0;
    for token in &tokens {
        let best = fields
            .iter()
            .map(|field| {
                let scored = token_score(token, &field.text, field.mid_word);
                (scored.score * field.weight, scored.whole)
            })
            .fold(
                (0.0, false),
                |acc, next| if next.0 > acc.0 { next } else { acc },
            );
        if best.0 == 0.0 {
            if has_content && FILLER.contains(token) {
                continue;
            }
            return None;
        }
        total += best.0;
        counted += 1;
        whole_words += usize::from(best.1);
    }
    if counted == 0 {
        return None;
    }
    let mut quality = total / counted as f64;
    if title == query {
        quality += 0.5;
    } else if tokens.len() > 1 && title.contains(query) {
        quality += 0.25;
    }
    Some(Ranked {
        quality,
        whole_words,
        score: quality * boost(now, thread.updated_at),
    })
}

fn compare_ranked(left: &Ranked, right: &Ranked) -> Ordering {
    let key = |ranked: &Ranked| {
        (
            class(ranked.quality).min(2),
            class(ranked.quality),
            ranked.whole_words,
        )
    };
    key(right).cmp(&key(left)).then_with(|| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(Ordering::Equal)
    })
}

#[derive(Debug, Clone)]
struct MessageHit {
    thread: ThreadSummary,
    source: Source,
    quality: f64,
    hits: usize,
    offset: usize,
    text: String,
    created_at: Timestamp,
}

fn occurrence_quality(text: &str, token: &str) -> Option<(f64, usize)> {
    let mut best: Option<(f64, usize)> = None;
    for (index, _) in text.match_indices(token) {
        let before = text[..index].chars().next_back();
        let after = text[index + token.len()..].chars().next();
        let starts = before.is_none_or(|c| !c.is_alphanumeric());
        let ends = after.is_none_or(|c| !c.is_alphanumeric());
        let quality = match (starts, ends) {
            (true, true) => 1.0,
            (true, false) => 0.8,
            (false, _) if token.chars().count() >= 4 => 0.3,
            _ => continue,
        };
        if best.is_none_or(|(current, _)| quality > current) {
            best = Some((quality, index));
        }
    }
    best
}

fn message_quality(text: &str, query: &str, exact: bool) -> Option<(f64, usize)> {
    let folded = fold(text);
    if exact {
        return folded.find(query).map(|offset| (1.0, offset));
    }
    let long: Vec<&str> = query
        .split(' ')
        .filter(|token| token.chars().count() >= 3)
        .collect();
    if long.is_empty() {
        return None;
    }
    let mut worst = f64::MAX;
    let mut first = usize::MAX;
    for token in &long {
        let (quality, offset) = occurrence_quality(&folded, token)?;
        worst = worst.min(quality);
        first = first.min(offset);
    }
    if long.len() > 1 && folded.contains(query) {
        worst += 0.25;
    }
    Some((worst, first))
}

pub fn snippet(text: &str, offset: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let offset = text[..offset.min(text.len())].chars().count();
    let mut start = offset.saturating_sub(SNIPPET_LEAD);
    if start > 0
        && let Some(space) = chars[start..offset].iter().position(|c| c.is_whitespace())
    {
        start += space + 1;
    }
    while start < chars.len() && is_attached_mark(chars[start]) {
        start += 1;
    }
    let raw_end = (start + SNIPPET_RAW).min(chars.len());
    let raw: String = chars[start..raw_end].iter().collect();
    let cleaned = raw.replace("**", "").replace('`', "");
    let shown = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown_chars: Vec<char> = shown.chars().collect();
    let end = shown_chars.len().min(SNIPPET_SHOWN);
    let body: String = shown_chars[..end].iter().collect();
    let lead = if start > 0 { "…" } else { "" };
    let tail = if end < shown_chars.len() || raw_end < chars.len() {
        "…"
    } else {
        ""
    };
    format!("{lead}{body}{tail}")
}

fn is_attached_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{200D}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{FE0F}')
}

fn message_hits(
    cx: &Context<'_>,
    threads: &[&ThreadSummary],
    query: &str,
    exact: bool,
) -> ToolResult<Vec<MessageHit>> {
    let mut hits = Vec::new();
    for thread in threads {
        let mut best: Option<MessageHit> = None;
        let mut count = 0;
        for item in cx.store().timeline(&thread.thread_id)? {
            let (source, text) = match &item.body {
                ItemBody::UserMsg {
                    text,
                    delegated_from: None,
                    ..
                } => (Source::User, text),
                ItemBody::AgentMsg { text } => (Source::Assistant, text),
                _ => continue,
            };
            let Some((quality, offset)) = message_quality(text, query, exact) else {
                continue;
            };
            let better = best.as_ref().is_none_or(|current| {
                quality > current.quality
                    || (quality == current.quality
                        && (source == Source::User && current.source != Source::User
                            || item.created_at > current.created_at))
            });
            if best
                .as_ref()
                .is_none_or(|current| quality > current.quality)
            {
                count = 0;
            }
            if best
                .as_ref()
                .is_none_or(|current| quality >= current.quality)
            {
                count += 1;
            }
            if better {
                let folded = fold(text);
                best = Some(MessageHit {
                    thread: (*thread).clone(),
                    source,
                    quality,
                    hits: 0,
                    offset,
                    text: folded,
                    created_at: item.created_at,
                });
            }
        }
        if let Some(mut hit) = best {
            hit.hits = count;
            hits.push(hit);
        }
    }
    let now = now_ms();
    hits.sort_by(|left, right| {
        let strong = |hit: &MessageHit| hit.quality >= 0.8;
        let weight = |hit: &MessageHit| {
            (1.0 + (1.0 + hit.hits as f64).log2()) * boost(now, hit.thread.updated_at)
        };
        strong(right)
            .cmp(&strong(left))
            .then_with(|| {
                right
                    .quality
                    .partial_cmp(&left.quality)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| {
                weight(right)
                    .partial_cmp(&weight(left))
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| right.created_at.cmp(&left.created_at))
    });
    hits.truncate(MESSAGE_LIMIT);
    Ok(hits)
}

pub fn search(cx: &Context<'_>, args: SearchArgs) -> ToolResult<SearchResult> {
    ensure_local(args.environment_id.as_deref())?;
    let caller = cx.caller().ok();
    let project = args
        .project_id
        .or_else(|| caller.as_ref().map(|thread| thread.project_id.clone()));
    let raw = args.query.0;
    let exact = raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"');
    let query = fold(&raw);
    let limit = args.limit.map_or(DEFAULT_LIMIT, |limit| limit.0);
    let projects = cx.store().projects()?;
    let now = now_ms();
    let threads = cx.store().threads()?;
    let candidates: Vec<&ThreadSummary> = threads
        .iter()
        .filter(|thread| !thread.archived && thread.parent_thread_id.is_none())
        .filter(|thread| {
            project
                .as_ref()
                .is_none_or(|project| *project == thread.project_id)
        })
        .collect();
    let mut titled: Vec<(&ThreadSummary, Ranked)> = candidates
        .iter()
        .filter_map(|thread| {
            let project_name = projects
                .iter()
                .find(|candidate| candidate.project_id == thread.project_id)
                .map_or("", |candidate| candidate.name.as_str());
            rank_title(&query, exact, thread, project_name, now).map(|ranked| (*thread, ranked))
        })
        .collect();
    titled.sort_by(|left, right| compare_ranked(&left.1, &right.1));
    let title_ids: Vec<&ThreadId> = titled.iter().map(|(thread, _)| &thread.thread_id).collect();
    let remaining: Vec<&ThreadSummary> = candidates
        .iter()
        .copied()
        .filter(|thread| !title_ids.contains(&&thread.thread_id))
        .collect();
    let messages = message_hits(cx, &remaining, &query, exact)?;
    let slots = messages.len().min(limit / 5);
    let mut matches: Vec<Match> = titled
        .iter()
        .take(limit.saturating_sub(slots))
        .map(|(thread, _)| Match {
            thread_id: thread.thread_id.clone(),
            project_id: thread.project_id.clone(),
            title: thread.title.clone(),
            link: thread_link(&thread.thread_id),
            source: Source::Title,
            snippet: None,
            message_created_at: None,
        })
        .collect();
    matches.extend(messages.into_iter().map(|hit| Match {
        thread_id: hit.thread.thread_id.clone(),
        project_id: hit.thread.project_id.clone(),
        title: hit.thread.title.clone(),
        link: thread_link(&hit.thread.thread_id),
        source: hit.source,
        snippet: Some(snippet(&hit.text, hit.offset)),
        message_created_at: Some(IsoTime(hit.created_at)),
    }));
    matches.truncate(limit);
    Ok(SearchResult {
        current_thread_id: caller.map(|thread| thread.thread_id),
        matches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_score_like_t3() {
        assert_eq!(token_score("login", "fix login bug", true).score, 1.0);
        let prefix = token_score("log", "fix login bug", true).score;
        assert!((prefix - (0.7 + 0.2 * 3.0 / 5.0)).abs() < 1e-9);
        assert_eq!(token_score("ogin", "fix login bug", true).score, 0.3);
        assert_eq!(token_score("ogin", "fix login bug", false).score, 0.0);
        assert_eq!(class(1.5), 3);
        assert_eq!(class(0.69), 1);
    }

    #[test]
    fn folding_and_snippets_follow_t3() {
        assert_eq!(fold("  \"Fix   the Bug\" "), "fix the bug");
        let text = format!("{} needle here", "word ".repeat(20));
        let offset = text.find("needle").unwrap();
        let shown = snippet(&text, offset);
        assert!(shown.starts_with('…'));
        assert!(shown.contains("needle here"));
        assert_eq!(snippet("short **bold** `code`", 0), "short bold code");
    }
}
