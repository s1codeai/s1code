use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use s1_protocol::context::plain_context_text;
use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::item::ItemBody;
use s1_protocol::model::{ThreadSummary, Timestamp};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::Context;
use super::threads::is_listed;
use crate::mcp::args::StrictLimit;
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

pub type SearchLimit = StrictLimit<50>;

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
    let stripped: String = text
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect();
    let lowered = stripped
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

const WHOLE_WORD: f64 = 1.0;
const MID_WORD: f64 = 0.3;
const TYPO: f64 = 0.45;
const JOINED_WORDS: f64 = 0.6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TokenScore {
    score: f64,
    whole: bool,
    start: bool,
}

fn within_one_edit(left: &[char], right: &[char], swap_only: bool) -> bool {
    let allowed = if swap_only { 0 } else { 1 };
    if left.len().abs_diff(right.len()) > allowed {
        return false;
    }
    let same = left.iter().zip(right).take_while(|(a, b)| a == b).count();
    let (rest_left, rest_right) = (&left[same..], &right[same..]);
    let swapped = rest_left.len() > 1
        && rest_right.len() > 1
        && rest_left[0] == rest_right[1]
        && rest_left[1] == rest_right[0]
        && rest_left[2..] == rest_right[2..];
    if swap_only {
        return swapped;
    }
    let tail = |slice: &[char]| slice.get(1..).unwrap_or_default().to_vec();
    swapped
        || rest_left == rest_right
        || tail(rest_left) == tail(rest_right)
        || tail(rest_left) == rest_right
        || rest_left == tail(rest_right).as_slice()
}

fn typo_score(token: &str, field: &str) -> Option<f64> {
    let token: Vec<char> = token.chars().collect();
    if token.len() < 3 || !token.iter().any(|c| c.is_alphabetic()) {
        return None;
    }
    let short = token.len() <= 4;
    for word in words(field) {
        let word: Vec<char> = word.chars().collect();
        let first_kept = word.first() == token.first()
            || (token.len() > 3 && word.first() == token.get(1) && word.get(1) == token.first());
        if !first_kept {
            continue;
        }
        let lengths = if short {
            vec![token.len(), token.len() + 1]
        } else {
            vec![token.len(), token.len() - 1, token.len() + 1]
        };
        for length in lengths.into_iter().filter(|length| *length <= word.len()) {
            if within_one_edit(&token, &word[..length], short && length == token.len()) {
                return Some(TYPO);
            }
        }
    }
    None
}

fn joined_score(token: &str, field: &str) -> Option<f64> {
    let parts = words(field);
    for start in 0..parts.len() {
        let mut joined = String::new();
        for (offset, word) in parts[start..].iter().enumerate() {
            joined.push_str(word);
            if offset == 0 {
                continue;
            }
            if joined == token {
                return Some(JOINED_WORDS);
            }
            let tail = token.strip_prefix(joined.trim_end_matches(*word));
            let partial = tail.is_some_and(|rest| !rest.is_empty() && word.starts_with(rest));
            if partial && (start == 0 || tail.is_some_and(|rest| rest.chars().count() >= 3)) {
                return Some(JOINED_WORDS);
            }
            if !token.starts_with(&joined) {
                break;
            }
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Typos {
    Exact,
    Tolerated,
}

#[derive(Clone, Copy, Debug)]
struct Scoring {
    mid_word: bool,
    primary: bool,
    typos: Typos,
}

fn token_score(token: &str, field: &str, scoring: Scoring) -> TokenScore {
    let mut best = TokenScore::default();
    for word in words(field) {
        if word == token {
            return TokenScore {
                score: WHOLE_WORD,
                whole: true,
                start: true,
            };
        }
        if word.starts_with(token) {
            let score = 0.7 + 0.2 * token.chars().count() as f64 / word.chars().count() as f64;
            if score > best.score {
                best = TokenScore {
                    score,
                    whole: false,
                    start: true,
                };
            }
        }
    }
    if best.score == 0.0 && scoring.mid_word && token.chars().count() >= 4 && field.contains(token)
    {
        best.score = MID_WORD;
    }
    if best.score <= MID_WORD
        && scoring.primary
        && let Some(score) = joined_score(token, field)
    {
        return TokenScore {
            score,
            whole: false,
            start: false,
        };
    }
    if best.score <= MID_WORD
        && scoring.typos == Typos::Tolerated
        && let Some(score) = typo_score(token, field)
    {
        return TokenScore {
            score,
            whole: false,
            start: false,
        };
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
    strong: bool,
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
    typos: Typos,
) -> Option<Ranked> {
    let title = fold(&plain_context_text(&thread.title));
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
            strong: true,
        });
    }
    let tokens: Vec<&str> = query.split(' ').filter(|token| !token.is_empty()).collect();
    let has_content = tokens.iter().any(|token| !FILLER.contains(token));
    let mut total = 0.0;
    let mut counted = 0;
    let mut whole_words = 0;
    let mut strong = true;
    for token in &tokens {
        let best = fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let scoring = Scoring {
                    mid_word: field.mid_word,
                    primary: index == 0,
                    typos,
                };
                let scored = token_score(token, &field.text, scoring);
                (scored.score * field.weight, scored.whole, scored.start)
            })
            .fold(
                (0.0, false, false),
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
        strong &= best.2;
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
        strong,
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

#[derive(Debug)]
struct MessageHit<'a> {
    thread: &'a ThreadSummary,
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

fn message_quality(folded: &str, query: &str, exact: bool, long: &[&str]) -> Option<(f64, usize)> {
    if exact {
        return folded.find(query).map(|offset| (1.0, offset));
    }
    let mut worst = f64::MAX;
    let mut first = usize::MAX;
    for token in long {
        let (quality, offset) = occurrence_quality(folded, token)?;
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

fn message_hits<'a>(
    cx: &Context<'_>,
    threads: &[&'a ThreadSummary],
    query: &str,
    exact: bool,
) -> ToolResult<Vec<MessageHit<'a>>> {
    let long: Vec<&str> = query
        .split(' ')
        .filter(|token| token.chars().count() >= 3)
        .collect();
    if !exact && long.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits = Vec::new();
    for &thread in threads {
        let mut best: Option<MessageHit> = None;
        let mut count = 0;
        for item in cx.store().message_items(&thread.thread_id)? {
            let (source, text) = match &item.body {
                ItemBody::UserMsg { text, .. } if item.body.is_user_authored() => {
                    (Source::User, plain_context_text(text))
                }
                ItemBody::AgentMsg { text } | ItemBody::SentMessage { text } => {
                    (Source::Assistant, Cow::Borrowed(text.as_str()))
                }
                ItemBody::UserMsg { .. }
                | ItemBody::Thought { .. }
                | ItemBody::Plan { .. }
                | ItemBody::ProposedPlan { .. }
                | ItemBody::Question { .. }
                | ItemBody::ReadSearch { .. }
                | ItemBody::EditDiff { .. }
                | ItemBody::ExecCommand { .. }
                | ItemBody::Delegation { .. }
                | ItemBody::Generic { .. }
                | ItemBody::ContextReset { .. }
                | ItemBody::System { .. }
                | ItemBody::HandoffRequest { .. }
                | ItemBody::LinkRequest { .. }
                | ItemBody::SecretRequest { .. }
                | ItemBody::HtmlRender { .. }
                | ItemBody::Ask { .. }
                | ItemBody::ProjectFile { .. } => continue,
            };
            let folded = fold(&text);
            let Some((quality, offset)) = message_quality(&folded, query, exact, &long) else {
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
                best = Some(MessageHit {
                    thread,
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
    let now = cx.engine.clock().now_ms();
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
    let own = cx.project_chats()?;
    let only_own = !own.is_empty() && args.project_id.is_none();
    let project = args
        .project_id
        .or_else(|| caller.as_ref().map(|thread| thread.project_id.clone()))
        .filter(|_| !only_own);
    let raw = args.query.0;
    let exact = raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"');
    let query = fold(&raw);
    let limit = SearchLimit::or(args.limit, DEFAULT_LIMIT);
    let projects: HashMap<_, _> = cx
        .store()
        .projects()?
        .into_iter()
        .map(|project| (project.project_id, project.name))
        .collect();
    let now = cx.engine.clock().now_ms();
    let mut candidates = cx
        .store()
        .listed_threads(project.as_ref(), !own.is_empty())?;
    candidates
        .retain(|thread| is_listed(thread, &own) && (!only_own || own.contains(&thread.thread_id)));
    let rank = |typos: Typos| -> Vec<(&ThreadSummary, Ranked)> {
        candidates
            .iter()
            .filter_map(|thread| {
                let project_name = projects.get(&thread.project_id).map_or("", String::as_str);
                rank_title(&query, exact, thread, project_name, now, typos)
                    .map(|ranked| (thread, ranked))
            })
            .collect()
    };
    let mut titled = rank(Typos::Exact);
    if !titled.iter().any(|(_, ranked)| ranked.strong) {
        titled = rank(Typos::Tolerated);
    }
    titled.sort_by(|left, right| compare_ranked(&left.1, &right.1));
    let title_ids: HashSet<_> = titled.iter().map(|(thread, _)| &thread.thread_id).collect();
    let remaining: Vec<&ThreadSummary> = candidates
        .iter()
        .filter(|thread| !title_ids.contains(&thread.thread_id))
        .collect();
    let messages = message_hits(cx, &remaining, &query, exact)?;
    let slots = messages.len().min(limit / 5);
    let mut matches: Vec<Match> = titled
        .iter()
        .take(limit.saturating_sub(slots))
        .map(|(thread, _)| Match {
            thread_id: thread.thread_id.clone(),
            project_id: thread.project_id.clone(),
            title: plain_context_text(&thread.title).into_owned(),
            link: thread_link(&thread.thread_id, Some(&plain_context_text(&thread.title))),
            source: Source::Title,
            snippet: None,
            message_created_at: None,
        })
        .collect();
    matches.extend(messages.into_iter().map(|hit| Match {
        thread_id: hit.thread.thread_id.clone(),
        project_id: hit.thread.project_id.clone(),
        title: plain_context_text(&hit.thread.title).into_owned(),
        link: thread_link(
            &hit.thread.thread_id,
            Some(&plain_context_text(&hit.thread.title)),
        ),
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

    const PRIMARY_EXACT: Scoring = Scoring {
        mid_word: false,
        primary: true,
        typos: Typos::Exact,
    };

    const PRIMARY_MID_WORD: Scoring = Scoring {
        mid_word: true,
        primary: true,
        typos: Typos::Exact,
    };

    const PRIMARY_TOLERANT: Scoring = Scoring {
        mid_word: false,
        primary: true,
        typos: Typos::Tolerated,
    };

    const SECONDARY_EXACT: Scoring = Scoring {
        mid_word: false,
        primary: false,
        typos: Typos::Exact,
    };

    #[test]
    fn tokens_score_by_how_much_they_match() {
        assert_eq!(
            token_score("login", "fix login bug", PRIMARY_MID_WORD).score,
            1.0
        );
        let prefix = token_score("log", "fix login bug", PRIMARY_MID_WORD).score;
        assert!((prefix - (0.7 + 0.2 * 3.0 / 5.0)).abs() < 1e-9);
        assert_eq!(
            token_score("ogin", "fix login bug", PRIMARY_MID_WORD).score,
            0.3
        );
        assert_eq!(
            token_score("ogin", "fix login bug", SECONDARY_EXACT).score,
            0.0
        );
        assert_eq!(class(1.5), 3);
        assert_eq!(class(0.69), 1);
    }

    #[test]
    fn typos_and_joined_words_score_lower() {
        assert_eq!(
            token_score("githbu", "github actions", PRIMARY_TOLERANT).score,
            TYPO
        );
        assert_eq!(
            token_score("githbu", "github actions", PRIMARY_EXACT).score,
            0.0
        );
        assert_eq!(
            token_score("srv", "server setup", PRIMARY_TOLERANT).score,
            TYPO
        );
        assert_eq!(
            token_score("cron", "configure", PRIMARY_TOLERANT).score,
            0.0
        );
        assert_eq!(token_score("ihtub", "github", PRIMARY_TOLERANT).score, 0.0);
        assert_eq!(
            token_score("vscode", "vs code setup", PRIMARY_EXACT).score,
            JOINED_WORDS
        );
        assert_eq!(token_score("123", "pr 124", PRIMARY_TOLERANT).score, 0.0);
        assert_eq!(fold("Café Ünïcode"), "cafe unicode");
    }

    #[test]
    fn queries_are_folded_and_snippets_are_cut() {
        assert_eq!(fold("  \"Fix   the Bug\" "), "fix the bug");
        let text = format!("{} needle here", "word ".repeat(20));
        let offset = text.find("needle").unwrap();
        let shown = snippet(&text, offset);
        assert!(shown.starts_with('…'));
        assert!(shown.contains("needle here"));
        assert_eq!(snippet("short **bold** `code`", 0), "short bold code");
    }
}
