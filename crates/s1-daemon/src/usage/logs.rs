use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use s1_protocol::event::Usage;
use s1_protocol::model::parse_timestamp;
use s1_protocol::model::{AgentKind, Timestamp};
use s1_protocol::ops::{
    UsageBucket, UsageDay, UsageSource, UsageSourceStatus, UsageSources, UsageSummary,
    UsageSummaryParams,
};
use s1_protocol::settings::UsagePrice;
use s1_provider::shell_env::expand_home;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::agent::launcher::Launcher;
use crate::store::{Store, StoreError};
use crate::sync::LockExt;
use crate::usage::pricing::{Estimate, Table, Tier, usd_nanos};

mod claude;
mod codex;
mod grok;
mod scan;

pub(crate) use scan::Scanner;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Claude,
    Codex,
    Agy,
    Grok,
}

impl Source {
    pub(crate) fn for_kind(kind: &AgentKind) -> Option<Self> {
        match kind {
            AgentKind::Claude => Some(Self::Claude),
            AgentKind::Codex => Some(Self::Codex),
            AgentKind::Agy => Some(Self::Agy),
            AgentKind::Grok => Some(Self::Grok),
            AgentKind::Acp
            | AgentKind::Dsh
            | AgentKind::Fake
            | AgentKind::Opencode
            | AgentKind::Pi => None,
        }
    }

    fn for_agent_id(id: &str) -> Option<Self> {
        [Self::Claude, Self::Codex, Self::Agy, Self::Grok]
            .into_iter()
            .find(|source| source.agent() == id)
    }

    fn agent(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
            Self::Grok => "grok",
        }
    }

    fn keeps(self, path: &Path) -> bool {
        match self {
            Self::Claude | Self::Codex => path.extension().is_some_and(|ext| ext == "jsonl"),
            Self::Agy => path.extension().is_some_and(|ext| ext == "db"),
            Self::Grok => path.file_name().is_some_and(|name| name == grok::LOG),
        }
    }

    fn roots(self, env: &s1_provider::Env) -> Vec<PathBuf> {
        let location = |key: &str, fallback: &str| {
            let path = env
                .get(key)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback);
            let expanded = expand_home(path, env);
            Path::new(&expanded)
                .is_absolute()
                .then(|| PathBuf::from(expanded))
        };
        let configured = |kind| {
            let (variable, fallback) = crate::agent::path::home_location(kind)?;
            location(variable, fallback)
        };
        match self {
            Self::Claude => configured(AgentKind::Claude)
                .map(|root| root.join("projects"))
                .into_iter()
                .collect(),
            Self::Codex => configured(AgentKind::Codex)
                .into_iter()
                .flat_map(|root| [root.join("sessions"), root.join("archived_sessions")])
                .collect(),
            Self::Grok => configured(AgentKind::Grok)
                .into_iter()
                .flat_map(|root| [root.join("sessions"), root.join("agent-host/sessions")])
                .collect(),
            Self::Agy => match env
                .get("ANTIGRAVITY_DATA_DIR")
                .filter(|v| !v.trim().is_empty())
            {
                Some(paths) => paths
                    .split(',')
                    .map(|p| expand_home(p.trim(), env))
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .collect(),
                None => [
                    "~/.gemini/antigravity",
                    "~/.gemini/antigravity-cli",
                    "~/.gemini/antigravity-ide",
                    "~/.gemini/antigravity-backup",
                    "~/.config/antigravity",
                ]
                .into_iter()
                .filter_map(|path| location("", path))
                .collect(),
            },
        }
    }
}

pub(crate) fn roots(launcher: &Launcher) -> Vec<(Source, PathBuf)> {
    let settings = launcher.settings().get();
    let mut seen = HashSet::new();
    launcher
        .specs(&settings)
        .iter()
        .filter_map(|spec| {
            let source = Source::for_kind(&spec.kind)?;
            let command = launcher.effective(spec, &settings.agent_or_default(&spec.id));
            Some(
                source
                    .roots(&command.env)
                    .into_iter()
                    .map(move |path| (source, path)),
            )
        })
        .flatten()
        .filter(|entry| seen.insert(entry.clone()))
        .collect()
}

pub(crate) struct SummaryRequest {
    pub(crate) params: UsageSummaryParams,
    pub(crate) home: PathBuf,
    pub(crate) roots: Vec<(Source, PathBuf)>,
    pub(crate) rates: Arc<Table>,
    pub(crate) scanner: Arc<Mutex<Scanner>>,
    pub(crate) launcher: Arc<Launcher>,
    pub(crate) store: Arc<Store>,
    pub(crate) overrides: BTreeMap<String, UsagePrice>,
}

impl SummaryRequest {
    pub(crate) fn run(self) -> Result<UsageSummary, StoreError> {
        let Self {
            params,
            home,
            roots,
            rates,
            scanner,
            launcher,
            store,
            overrides,
        } = self;
        let oldest = s1_protocol::model::now_ms() - 372 * 86_400_000;
        let history_since = params.history_since.map(|at| at.max(oldest));
        let mut summary = Summary::new(params.since, history_since);
        if params.by_source {
            summary.sources = Some(UsageSources {
                read_at: 0,
                logs: Vec::new(),
            });
        }
        if params.bucket_starts.len() <= 100 && params.history_starts.len() <= 371 {
            summary = summary.with_boundaries(params.bucket_starts, params.history_starts);
        }
        let kinds: HashMap<_, _> = launcher
            .specs(&launcher.settings().get())
            .into_iter()
            .map(|spec| (spec.id, spec.kind))
            .collect();
        store.add_usage(summary.scan_since(), |at, agent, model, session, usage| {
            let kind = kinds.get(&agent);
            if kind == Some(&AgentKind::Fake) || agent == AgentKind::Fake.as_str() {
                return;
            }
            let source = kind
                .and_then(Source::for_kind)
                .or_else(|| Source::for_agent_id(&agent));
            let local = source.is_some();
            let agent = source.map_or(agent, |source| source.agent().to_owned());
            let estimate = if local {
                Estimate::default()
            } else {
                summary.add_session(at, &agent, &session);
                rates.estimate(&overrides, model.as_deref(), None, Tier::default(), &usage)
            };
            let tally = if local { Tally::SpeedOnly } else { Tally::Full };
            summary.add(at, &agent, model.as_deref(), &usage, estimate, tally);
        })?;
        if !roots.is_empty() {
            let mut scanner = scanner.locked();
            scanner.set_home(&home);
            scanner.add(&roots, &rates, &overrides, &mut summary);
        }
        if let Some(sources) = &mut summary.sources {
            sources.read_at = s1_protocol::model::now_ms();
        }
        Ok(summary.finish())
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Record {
    pub(super) at: Timestamp,
    pub(super) model: Option<String>,
    pub(super) rate_model: Option<String>,
    pub(super) session: Option<String>,
    pub(super) tier: Tier,
    pub(super) usage: Usage,
    pub(super) keys: Vec<String>,
}

impl Record {
    pub(super) fn merge(&mut self, other: &Self) {
        let mine = Tokens::of(&self.usage);
        let other_tokens = Tokens::of(&other.usage);
        self.usage = Tokens {
            fresh: mine.fresh.max(other_tokens.fresh),
            read: mine.read.max(other_tokens.read),
            write: mine.write.max(other_tokens.write),
            output: mine.output.max(other_tokens.output),
            write_1h: self
                .usage
                .cache_write_1h_tokens
                .max(other.usage.cache_write_1h_tokens)
                .unwrap_or_default(),
        }
        .usage(
            self.usage
                .reported_cost_nanos
                .max(other.usage.reported_cost_nanos),
        );
        if self.model.is_none() {
            self.model.clone_from(&other.model);
            self.rate_model.clone_from(&other.rate_model);
        }
        if other.at < self.at || self.session.is_none() {
            self.session = other.session.clone().or_else(|| self.session.take());
        }
        self.at = self.at.min(other.at);
    }

    fn nonempty(&self) -> bool {
        self.usage.input_tokens.unwrap_or_default() > 0
            || self.usage.output_tokens.unwrap_or_default() > 0
            || self.usage.reported_cost_nanos.is_some()
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Tokens {
    pub(super) fresh: u64,
    pub(super) read: u64,
    pub(super) write: u64,
    pub(super) output: u64,
    pub(super) write_1h: u64,
}

impl Tokens {
    fn of(usage: &Usage) -> Self {
        let read = usage.cache_read_tokens.unwrap_or_default();
        let write = usage.cache_write_tokens.unwrap_or_default();
        Self {
            fresh: usage
                .input_tokens
                .unwrap_or_default()
                .saturating_sub(read)
                .saturating_sub(write),
            read,
            write,
            output: usage.output_tokens.unwrap_or_default(),
            write_1h: 0,
        }
    }

    pub(super) fn usage(self, reported: Option<u64>) -> Usage {
        Usage {
            input_tokens: Some(
                self.fresh
                    .saturating_add(self.read)
                    .saturating_add(self.write),
            ),
            output_tokens: Some(self.output),
            cache_read_tokens: Some(self.read),
            cache_write_tokens: Some(self.write),
            cache_write_1h_tokens: Some(self.write_1h),
            reported_cost_nanos: reported,
            ..Usage::default()
        }
    }
}

const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

fn bucket_start(starts: &[Timestamp], at: Timestamp) -> Option<Timestamp> {
    starts
        .get(
            starts
                .partition_point(|start| *start <= at)
                .checked_sub(1)?,
        )
        .copied()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tally {
    Full,
    SpeedOnly,
}

pub(crate) struct Summary {
    since: Timestamp,
    history_since: Option<Timestamp>,
    bucket_starts: Vec<Timestamp>,
    history_starts: Vec<Timestamp>,
    buckets: BTreeMap<(i64, String, Option<String>), UsageBucket>,
    history: BTreeMap<i64, UsageDay>,
    sessions: BTreeMap<String, HashSet<String>>,
    sources: Option<UsageSources>,
}

impl Summary {
    pub(crate) fn new(since: Timestamp, history_since: Option<Timestamp>) -> Self {
        Self {
            since,
            history_since,
            bucket_starts: Vec::new(),
            history_starts: Vec::new(),
            buckets: BTreeMap::new(),
            history: BTreeMap::new(),
            sessions: BTreeMap::new(),
            sources: None,
        }
    }

    pub(crate) fn with_boundaries(
        mut self,
        mut bucket_starts: Vec<Timestamp>,
        mut history_starts: Vec<Timestamp>,
    ) -> Self {
        bucket_starts.sort_unstable();
        history_starts.sort_unstable();
        self.bucket_starts = bucket_starts;
        self.history_starts = history_starts;
        self
    }

    pub(crate) fn scan_since(&self) -> Timestamp {
        self.history_since
            .map_or(self.since, |at| at.min(self.since))
    }

    pub(crate) fn add_session(&mut self, at: Timestamp, agent: &str, session: &str) {
        if at >= self.since {
            if let Some(sessions) = self.sessions.get_mut(agent) {
                if !sessions.contains(session) {
                    sessions.insert(session.to_owned());
                }
            } else {
                self.sessions
                    .insert(agent.to_owned(), HashSet::from([session.to_owned()]));
            }
        }
    }

    pub(crate) fn add(
        &mut self,
        at: Timestamp,
        agent: &str,
        model: Option<&str>,
        usage: &Usage,
        estimate: Estimate,
        tally: Tally,
    ) {
        let input = usage.input_tokens.unwrap_or_default();
        let output = usage.output_tokens.unwrap_or_default();
        if tally == Tally::Full && self.history_since.is_some_and(|since| at >= since) {
            let start = bucket_start(&self.history_starts, at);
            let day = start.unwrap_or(at).div_euclid(DAY_MS);
            let bucket = self
                .history
                .entry(start.unwrap_or(day * DAY_MS))
                .or_insert(UsageDay {
                    day,
                    start,
                    ..UsageDay::default()
                });
            bucket.tokens = bucket.tokens.saturating_add(input).saturating_add(output);
            bucket.turns += 1;
            add_cost(
                &mut bucket.cost_nanos,
                &mut bucket.priced_turns,
                estimate.cost,
            );
        }
        if at < self.since {
            return;
        }
        let start = bucket_start(&self.bucket_starts, at);
        let hour = start.unwrap_or(at).div_euclid(HOUR_MS);
        let bucket = self
            .buckets
            .entry((
                start.unwrap_or(hour * HOUR_MS),
                agent.to_owned(),
                model.map(str::to_owned),
            ))
            .or_insert_with(|| UsageBucket {
                agent_id: agent.to_owned(),
                model_id: model.map(str::to_owned),
                hour,
                start,
                turns: 0,
                input_tokens: 0,
                output_tokens: 0,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                stream_ms: 0,
                stream_tokens: 0,
                timed_turns: 0,
                cost_nanos: None,
                priced_turns: 0,
                cache_savings_nanos: None,
                unrated_cache_reads: 0,
            });
        if let (Some(ms), Some(tokens)) = (usage.stream_ms, usage.stream_tokens)
            && ms >= crate::store::MIN_SPEED_STREAM_MS as u64
            && tokens > 0
        {
            bucket.stream_ms = bucket.stream_ms.saturating_add(ms);
            bucket.stream_tokens = bucket.stream_tokens.saturating_add(tokens);
            bucket.timed_turns += 1;
        }
        if tally == Tally::Full {
            let Tokens { read, write, .. } = Tokens::of(usage);
            bucket.turns += 1;
            bucket.input_tokens = bucket.input_tokens.saturating_add(input);
            bucket.output_tokens = bucket.output_tokens.saturating_add(output);
            bucket.cache_read_tokens = bucket.cache_read_tokens.saturating_add(read);
            bucket.cache_write_tokens = bucket.cache_write_tokens.saturating_add(write);
            add_cost(
                &mut bucket.cost_nanos,
                &mut bucket.priced_turns,
                estimate.cost,
            );
            if let Some(savings) = estimate.cache_savings {
                bucket.cache_savings_nanos = Some(
                    bucket
                        .cache_savings_nanos
                        .unwrap_or_default()
                        .saturating_add(savings),
                );
            } else {
                bucket.unrated_cache_reads = bucket.unrated_cache_reads.saturating_add(read);
            }
        }
    }

    pub(crate) fn finish(self) -> UsageSummary {
        UsageSummary {
            buckets: self
                .buckets
                .into_values()
                .filter(|b| b.turns > 0 || b.stream_ms > 0)
                .collect(),
            history: self.history.into_values().collect(),
            sessions: self
                .sessions
                .into_iter()
                .map(|(agent, ids)| (agent, ids.len() as u64))
                .collect(),
            sources: self.sources,
        }
    }
}

fn add_cost(total: &mut Option<u64>, count: &mut u64, cost: Option<u64>) {
    if let Some(cost) = cost {
        *total = Some(total.unwrap_or_default().saturating_add(cost));
        *count += 1;
    }
}

fn text(row: &Value, key: &str) -> Option<String> {
    row[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn timestamp(row: &Value) -> Option<Timestamp> {
    parse_timestamp(row["timestamp"].as_str()?)
}

fn tokens(row: &Value, key: &str) -> u64 {
    row[key].as_u64().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::scan::{FileCache, SCAN_CACHE, cache_file};
    use super::*;
    use std::io::Write;

    #[test]
    fn usage_includes_separate_provider_homes_once() {
        use crate::settings::SettingsStore;
        use s1_protocol::settings::{ProviderInstance, Settings};
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("other");
        let mut settings = Settings::default();
        let mut claude = ProviderInstance::new(AgentKind::Claude);
        claude.config.home_path = Some(home.display().to_string());
        for name in ["one", "two"] {
            settings
                .provider_instances
                .insert(name.into(), claude.clone());
        }
        let launcher = Launcher::new(s1_provider::AgentRegistry::empty(), s1_provider::Env::new())
            .with_settings(Arc::new(SettingsStore::in_memory(settings)));
        assert_eq!(
            roots(&launcher),
            vec![(Source::Claude, home.join("projects"))]
        );
    }

    fn fixture() -> (tempfile::TempDir, Vec<(Source, PathBuf)>) {
        let temp = tempfile::tempdir().unwrap();
        let env = s1_provider::Env::from([
            (
                "HOME".into(),
                temp.path().join("home").to_string_lossy().into_owned(),
            ),
            (
                "CLAUDE_CONFIG_DIR".into(),
                temp.path().join("claude").to_string_lossy().into_owned(),
            ),
            (
                "CODEX_HOME".into(),
                temp.path().join("codex").to_string_lossy().into_owned(),
            ),
        ]);
        let roots: Vec<_> = [Source::Claude, Source::Codex]
            .into_iter()
            .flat_map(|source| {
                source
                    .roots(&env)
                    .into_iter()
                    .map(move |path| (source, path))
            })
            .collect();
        for (_, path) in &roots {
            fs::create_dir_all(path).unwrap();
        }
        (temp, roots)
    }

    fn scan(scanner: &mut Scanner, roots: &[(Source, PathBuf)]) -> Vec<UsageBucket> {
        let mut summary = Summary::new(0, None);
        scanner.add(roots, &Table::default(), &BTreeMap::new(), &mut summary);
        summary.finish().buckets
    }

    #[cfg(unix)]
    #[test]
    fn separated_scan_has_one_source_for_a_directory_and_its_symlink() {
        let (temp, roots) = fixture();
        let path = &roots[1].1;
        let alias = temp.path().join("other-sessions");
        std::os::unix::fs::symlink(path, &alias).unwrap();
        fs::write(
            path.join("rollout.jsonl"),
            concat!(
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"session\"}}\n",
                "{\"type\":\"token_usage_record\",\"timestamp\":\"2026-01-01T00:00:02Z\",\"payload\":{\"response_id\":\"one\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5}}}\n"
            ),
        )
        .unwrap();
        let scan = |roots: &[(Source, PathBuf)]| {
            let mut summary = Summary::new(0, Some(0));
            summary.sources = Some(UsageSources {
                read_at: 1,
                logs: Vec::new(),
            });
            Scanner::default().add(roots, &Table::default(), &BTreeMap::new(), &mut summary);
            let result = summary.finish();
            assert!(result.buckets.is_empty());
            let [source] = result.sources.unwrap().logs.try_into().unwrap();
            source
        };
        let first = scan(&[
            (Source::Codex, path.to_owned()),
            (Source::Codex, alias.clone()),
        ]);
        let second = scan(&[(Source::Codex, alias)]);
        assert_eq!(first, second);
        assert_eq!(first.buckets[0].input_tokens, 10);
        assert_eq!(first.history[0].tokens, 15);
        assert_eq!(first.status, UsageSourceStatus::Ok);
    }

    #[test]
    fn history_and_period_share_cost_but_only_count_period_sessions_and_speed() {
        let mut summary = Summary::new(DAY_MS + 1, Some(0));
        let logged = Tokens {
            fresh: 5,
            read: 80,
            write: 10,
            output: 5,
            write_1h: 0,
        }
        .usage(None);
        let priced = Estimate {
            cost: Some(20),
            cache_savings: Some(60),
        };

        summary.add_session(DAY_MS, "claude", "older");
        summary.add(
            DAY_MS,
            "claude",
            Some("model"),
            &logged,
            priced,
            Tally::Full,
        );
        for at in [DAY_MS + 1, DAY_MS * 2] {
            summary.add_session(at, "claude", "active");
            summary.add(at, "claude", Some("model"), &logged, priced, Tally::Full);
        }
        summary.add(
            DAY_MS * 2,
            "claude",
            Some("model"),
            &logged,
            Estimate::default(),
            Tally::Full,
        );
        let timed = Usage {
            stream_ms: Some(2_000),
            stream_tokens: Some(250),
            output_tokens: Some(300),
            ..Usage::default()
        };
        summary.add(
            DAY_MS * 2,
            "claude",
            Some("model"),
            &timed,
            Estimate::default(),
            Tally::SpeedOnly,
        );

        let result = summary.finish();
        assert_eq!(result.sessions["claude"], 1);
        assert_eq!(
            result
                .history
                .iter()
                .map(|day| (day.tokens, day.cost_nanos, day.priced_turns))
                .collect::<Vec<_>>(),
            [(200, Some(40), 2), (200, Some(20), 1)]
        );
        let last = &result.buckets[1];
        assert_eq!((last.input_tokens, last.output_tokens), (190, 10));
        assert_eq!((last.cache_read_tokens, last.cache_write_tokens), (160, 20));
        assert_eq!(
            (last.cache_savings_nanos, last.unrated_cache_reads),
            (Some(60), 80)
        );
        assert_eq!(
            (last.timed_turns, last.stream_ms, last.stream_tokens),
            (1, 2_000, 250)
        );
    }

    #[test]
    fn client_boundaries_split_records_within_the_same_utc_hour() {
        let midnight = DAY_MS - HOUR_MS / 2;
        let mut summary = Summary::new(midnight - HOUR_MS, Some(midnight - DAY_MS))
            .with_boundaries(
                vec![midnight - HOUR_MS, midnight],
                vec![midnight - DAY_MS, midnight],
            );
        let usage = Tokens {
            fresh: 1,
            ..Tokens::default()
        }
        .usage(None);
        for at in [midnight - 1, midnight] {
            summary.add(at, "claude", None, &usage, Estimate::default(), Tally::Full);
        }
        let summary = summary.finish();
        assert_eq!(
            summary
                .buckets
                .iter()
                .map(|row| row.start)
                .collect::<Vec<_>>(),
            [Some(midnight - HOUR_MS), Some(midnight)]
        );
        assert_eq!(
            summary
                .history
                .iter()
                .map(|row| (row.start, row.tokens))
                .collect::<Vec<_>>(),
            [(Some(midnight - DAY_MS), 1), (Some(midnight), 1)]
        );
    }

    #[test]
    fn scan_cache_survives_restart_and_discards_rotated_logs() {
        let (temp, roots) = fixture();
        let home = temp.path();
        let path = roots[1].1.join("rollout.jsonl");
        let context = r#"{"type":"turn_context","payload":{"model":"gpt-test"}}"#;
        let record = |response: &str, tokens: u64| {
            format!(
                r#"{{"type":"token_usage_record","timestamp":"2026-01-01T00:00:00Z","payload":{{"response_id":"{response}","usage":{{"input_tokens":{tokens},"output_tokens":5}}}}}}"#
            )
        };
        fs::write(&path, format!("{context}\n{}\n", record("one", 10))).unwrap();
        let mut cold = Scanner::default();
        cold.set_home(home);
        let original = scan(&mut cold, &roots);
        drop(cold);
        let mut warm = Scanner::default();
        warm.set_home(home);
        let disk = cache_file(&home.join(SCAN_CACHE), Source::Codex, &path);
        assert_eq!(FileCache::load(&disk).records.len(), 1);
        assert_eq!(scan(&mut warm, &roots), original);

        let mut separated = Summary::new(0, None);
        separated.sources = Some(UsageSources {
            read_at: 1,
            logs: Vec::new(),
        });
        warm.add(&roots, &Table::default(), &BTreeMap::new(), &mut separated);
        assert_eq!(FileCache::load(&disk).records.len(), 1);

        writeln!(
            fs::OpenOptions::new().append(true).open(&path).unwrap(),
            "{}",
            record("two", 20)
        )
        .unwrap();
        let appended = scan(&mut warm, &roots);
        assert_eq!(appended[0].model_id.as_deref(), Some("gpt-test"));
        assert_eq!(appended[0].input_tokens, 30);
        fs::rename(&path, path.with_extension("old")).unwrap();
        fs::write(&path, format!("{context}\n{}\n", record("three", 40))).unwrap();
        assert_eq!(scan(&mut warm, &roots)[0].input_tokens, 40);
        fs::rename(home.join(SCAN_CACHE), home.join("usage-scan-v0")).unwrap();
        let mut incompatible = Scanner::default();
        incompatible.set_home(home);
        assert!(FileCache::load(&disk).records.is_empty());
        assert_eq!(scan(&mut incompatible, &roots)[0].input_tokens, 40);

        fs::write(&path, "").unwrap();
        assert!(scan(&mut incompatible, &roots).is_empty());
    }

    #[test]
    fn claude_appends_only_complete_rows_and_deduplicates_streaming_and_copied_messages() {
        let (_temp, roots) = fixture();
        let path = roots[0].1.join("one.jsonl");
        let copy = roots[0].1.join("copy.jsonl");
        let first = r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","requestId":"r","costUSD":"", "message":{"id":"m","model":"claude-test","usage":{"input_tokens":5,"cache_read_input_tokens":3,"output_tokens":1}}}"#;
        let last = r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","requestId":"r","costUSD":0.01,"message":{"id":"m","model":"claude-test","usage":{"input_tokens":5,"cache_read_input_tokens":3,"output_tokens":11}}}"#;
        fs::write(&path, format!("{first}\n{last}")).unwrap();
        fs::write(copy, format!("{first}\n")).unwrap();
        let mut scanner = Scanner::default();
        let before = scan(&mut scanner, &roots);
        assert_eq!(
            (
                before[0].turns,
                before[0].input_tokens,
                before[0].output_tokens
            ),
            (1, 8, 1)
        );
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"\n")
            .unwrap();
        let after = scan(&mut scanner, &roots);
        assert_eq!(
            (
                after[0].turns,
                after[0].input_tokens,
                after[0].output_tokens
            ),
            (1, 8, 11)
        );
        assert_eq!(after[0].cost_nanos, Some(10_000_000));
        fs::write(path, "").unwrap();
        assert_eq!(scan(&mut scanner, &roots)[0].output_tokens, 1);
    }

    #[test]
    fn grok_turns_count_once_across_forks_and_the_subagents_they_include() {
        let temp = tempfile::tempdir().unwrap();
        let env = s1_provider::Env::from([(
            "GROK_HOME".into(),
            temp.path().to_string_lossy().into_owned(),
        )]);
        let roots: Vec<_> = Source::Grok
            .roots(&env)
            .into_iter()
            .map(|path| (Source::Grok, path))
            .collect();
        let save = |folder: &str, name: &str, value: &Value| {
            let folder = temp.path().join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(name), value.to_string()).unwrap();
        };
        let first = serde_json::json!({
            "turnNumber": 1, "endedAt": "2026-01-01T00:00:00.828137+00:00",
            "inputTokens": 3600, "outputTokens": 102, "cachedReadTokens": 3000,
            "cacheCreationTokens": 0, "reasoningTokens": 30, "costUsdTicks": 250_000_000,
            "modelUsage": {"grok-4.6": {
                "inputTokens": 3600, "outputTokens": 102, "cachedReadTokens": 3000,
                "cacheCreationTokens": 0, "reasoningTokens": 30
            }}
        });
        let second = serde_json::json!({
            "turnNumber": 1, "endedAt": "2026-01-01T00:00:05.091620+00:00", "turnId": "turn-2",
            "inputTokens": 1300, "outputTokens": 44, "cachedReadTokens": 1000,
            "modelUsage": {
                "grok-4.6": {"inputTokens": 1200, "outputTokens": 34, "cachedReadTokens": 1000},
                "grok-4.5": {"inputTokens": 100, "outputTokens": 10, "cachedReadTokens": 0}
            }
        });
        let report =
            |id: &str, turns: &[&Value]| serde_json::json!({"sessionId": id, "turns": turns});
        save("sessions/work/one", "usage.json", &report("one", &[&first]));
        save(
            "sessions/work/fork",
            "usage.json",
            &report("fork", &[&first]),
        );
        save(
            "sessions/work/child",
            "usage.json",
            &report("child", &[&second]),
        );
        save(
            "sessions/work/child",
            "summary.json",
            &serde_json::json!({"session_kind": "subagent_fork"}),
        );
        save(
            "agent-host/sessions/two",
            "usage.json",
            &report("two", &[&second]),
        );

        let mut scanner = Scanner::default();
        let buckets = scan(&mut scanner, &roots);
        let seen: Vec<_> = buckets
            .iter()
            .map(|it| {
                (
                    it.model_id.as_deref().unwrap(),
                    it.turns,
                    it.input_tokens,
                    it.cache_read_tokens,
                    it.cost_nanos,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("grok-4.5", 1, 100, 0, None),
                ("grok-4.6", 2, 4800, 4000, Some(25_000_000)),
            ]
        );

        save(
            "sessions/work/one",
            "usage.json",
            &report("one", &[&first, &second]),
        );
        assert_eq!(scan(&mut scanner, &roots), buckets);
    }

    #[test]
    fn codex_ledgers_replace_snapshots_and_archive_copies_are_deduped() {
        let (_temp, roots) = fixture();
        let rows = r#"{"type":"session_meta","timestamp":"2026-01-01T00:00:00Z","payload":{"id":"session"}}
{"type":"turn_context","payload":{"model":"gpt-test"}}
{"type":"token_usage_record","timestamp":"2026-01-01T00:00:02Z","payload":{"response_id":"one","usage":{"input_tokens":10,"cached_input_tokens":8,"output_tokens":5,"reasoning_output_tokens":3}}}
{"type":"event_msg","timestamp":"2026-01-01T00:00:03Z","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":10,"output_tokens":5},"total_token_usage":{"input_tokens":10,"output_tokens":5}}}}
{"type":"turn_context","payload":{"model":"gpt-other"}}
{"type":"event_msg","timestamp":"2026-01-01T01:00:03Z","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":20,"output_tokens":1},"total_token_usage":{"input_tokens":30,"output_tokens":6}}}}
{"type":"event_msg","timestamp":"2026-01-01T01:00:04Z","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":20,"output_tokens":1},"total_token_usage":{"input_tokens":30,"output_tokens":6}}}}
"#;
        for (_, root) in &roots[1..] {
            fs::write(root.join("rollout.jsonl"), rows).unwrap();
        }
        let mut summary = Summary::new(0, None);
        Scanner::default().add(&roots, &Table::default(), &BTreeMap::new(), &mut summary);
        let result = summary.finish();
        assert_eq!(result.sessions["codex"], 1);
        let result = result.buckets;
        assert_eq!(result.len(), 2);
        assert_eq!(
            (
                result[0].turns,
                result[0].input_tokens,
                result[0].output_tokens
            ),
            (1, 10, 5)
        );
        assert_eq!(result[0].model_id.as_deref(), Some("gpt-test"));
        assert_eq!(
            (
                result[1].turns,
                result[1].input_tokens,
                result[1].output_tokens
            ),
            (1, 20, 1)
        );
        assert_eq!(result[1].model_id.as_deref(), Some("gpt-other"));
    }
}
