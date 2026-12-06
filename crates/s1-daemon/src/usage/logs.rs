use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use s1_protocol::event::Usage;
use s1_protocol::model::{AgentKind, Timestamp};
use s1_protocol::ops::{UsageBucket, UsageDay, UsageSummary, UsageSummaryParams};
use s1_protocol::settings::UsagePrice;
use s1_provider::shell_env::expand_home;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::agent::launcher::Launcher;
use crate::store::{Store, StoreError};
use crate::sync::LockExt;
use crate::usage::pricing::{Estimate, Table, Tier, usd_nanos};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Claude,
    Codex,
    Agy,
}

impl Source {
    pub(crate) fn for_kind(kind: &AgentKind) -> Option<Self> {
        match kind {
            AgentKind::Claude => Some(Self::Claude),
            AgentKind::Codex => Some(Self::Codex),
            AgentKind::Agy => Some(Self::Agy),
            AgentKind::Acp
            | AgentKind::Dsh
            | AgentKind::Fake
            | AgentKind::Opencode
            | AgentKind::Pi => None,
        }
    }

    fn for_agent_id(id: &str) -> Option<Self> {
        [Self::Claude, Self::Codex, Self::Agy]
            .into_iter()
            .find(|source| source.agent() == id)
    }

    fn agent(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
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
        match self {
            Self::Claude => location("CLAUDE_CONFIG_DIR", "~/.claude")
                .map(|root| root.join("projects"))
                .into_iter()
                .collect(),
            Self::Codex => location("CODEX_HOME", "~/.codex")
                .into_iter()
                .flat_map(|root| [root.join("sessions"), root.join("archived_sessions")])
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
    launcher
        .registry()
        .specs()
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
        if params.bucket_starts.len() <= 100 && params.history_starts.len() <= 371 {
            summary = summary.with_boundaries(params.bucket_starts, params.history_starts);
        }
        store.add_usage(summary.scan_since(), |at, agent, model, session, usage| {
            let kind = launcher.registry().get(&agent).map(|spec| &spec.kind);
            if kind == Some(&AgentKind::Fake) || agent == AgentKind::Fake.as_str() {
                return;
            }
            let local =
                kind.and_then(Source::for_kind).is_some() || Source::for_agent_id(&agent).is_some();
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
        if let Some(ms) = usage
            .stream_ms
            .filter(|ms| *ms >= crate::store::MIN_SPEED_STREAM_MS as u64 && output > 0)
        {
            bucket.stream_ms = bucket.stream_ms.saturating_add(ms);
            bucket.stream_tokens = bucket.stream_tokens.saturating_add(output);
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
        }
    }
}

fn add_cost(total: &mut Option<u64>, count: &mut u64, cost: Option<u64>) {
    if let Some(cost) = cost {
        *total = Some(total.unwrap_or_default().saturating_add(cost));
        *count += 1;
    }
}

const GUARD: usize = 64;

#[derive(Default, Serialize, Deserialize)]
struct FileCache {
    #[serde(skip)]
    needs_save: bool,
    modified: Option<SystemTime>,
    wal: Option<(u64, Option<SystemTime>)>,
    size: u64,
    offset: u64,
    guard: Option<[u8; 32]>,
    head: Option<[u8; 32]>,
    created: Option<SystemTime>,
    identity: Option<(u64, u64)>,
    records: Vec<Record>,
    codex: Codex,
}

fn identity(metadata: &Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

#[derive(Clone, Copy)]
struct FileIdentity {
    size: u64,
    id: Option<(u64, u64)>,
    created: Option<SystemTime>,
}

impl FileCache {
    fn read(&mut self, path: &Path, source: Source, metadata: &Metadata) -> io::Result<bool> {
        let created = metadata.created().ok();
        let modified = metadata.modified().ok();
        let size = metadata.len();
        let id = identity(metadata);
        let wal = (source == Source::Agy)
            .then(|| fs::metadata(crate::usage::agy::wal(path)).ok())
            .flatten()
            .map(|m| (m.len(), m.modified().ok()));
        if self.modified == modified
            && self.size == size
            && self.identity == id
            && self.wal == wal
            && self.created == created
        {
            return Ok(false);
        }
        let opened = FileIdentity { size, id, created };
        match source {
            Source::Agy => self.records = crate::usage::agy::read(path, modified)?,
            Source::Claude => self.append_lines(path, source, opened, |cache, line| {
                if let Ok(row) = serde_json::from_slice::<ClaudeRow>(line) {
                    cache.records.extend(claude(row));
                }
            })?,
            Source::Codex => self.append_lines(path, source, opened, |cache, line| {
                if let Ok(value) = serde_json::from_slice::<Value>(line) {
                    cache.records.extend(cache.codex.parse(&value));
                }
            })?,
        }
        self.created = created;
        self.modified = modified;
        self.size = size;
        self.identity = id;
        self.wal = wal;
        Ok(true)
    }

    fn append_lines(
        &mut self,
        path: &Path,
        source: Source,
        opened: FileIdentity,
        parse: impl Fn(&mut Self, &[u8]),
    ) -> io::Result<()> {
        let FileIdentity { size, id, created } = opened;
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        if identity(&metadata) != id || metadata.created().ok() != created || metadata.len() < size
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let appended = id.is_some()
            && id == self.identity
            && created == self.created
            && self.offset <= self.size
            && size > self.size
            && Some(read_guard(&mut file, 0, self.offset.min(GUARD as u64))?) == self.head
            && Some(read_tail(&mut file, self.offset)?) == self.guard;
        if !appended {
            *self = Self::default();
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::new(file.take(size - self.offset));
        let mut line = Vec::new();
        loop {
            line.clear();
            let count = reader.read_until(b'\n', &mut line)?;
            if count == 0 || line.last() != Some(&b'\n') {
                break;
            }
            self.offset += count as u64;
            if !relevant(source, &line) {
                continue;
            }
            parse(self, &line);
        }
        let mut file = reader.into_inner().into_inner();
        self.head = Some(read_guard(&mut file, 0, self.offset.min(GUARD as u64))?);
        self.guard = Some(read_tail(&mut file, self.offset)?);
        Ok(())
    }
}

fn read_tail(file: &mut File, offset: u64) -> io::Result<[u8; 32]> {
    let len = offset.min(GUARD as u64);
    read_guard(file, offset - len, len)
}

fn read_guard(file: &mut File, start: u64, len: u64) -> io::Result<[u8; 32]> {
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = [0; GUARD];
    let slice = &mut bytes[..len as usize];
    file.read_exact(slice)?;
    Ok(Sha256::digest(slice).into())
}

fn relevant(source: Source, line: &[u8]) -> bool {
    use memchr::memmem::Finder;

    static CLAUDE: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new(b"\"usage\""));
    static CODEX: LazyLock<[Finder<'static>; 5]> = LazyLock::new(|| {
        [
            b"\"token_count\"".as_slice(),
            b"\"token_usage_record\"",
            b"\"turn_context\"",
            b"\"session_meta\"",
            b"\"thread_settings_applied\"",
        ]
        .map(Finder::new)
    });
    match source {
        Source::Claude => CLAUDE.find(line).is_some(),
        Source::Codex => CODEX.iter().any(|marker| marker.find(line).is_some()),
        Source::Agy => false,
    }
}

const SCAN_CACHE: &str = "usage-scan-v1";
type FileKey = (Source, PathBuf);

#[derive(Default)]
pub(crate) struct Scanner {
    files: HashMap<FileKey, FileCache>,
    home: PathBuf,
}

fn cache_file(directory: &Path, source: Source, path: &Path) -> PathBuf {
    let hash = Sha256::digest(path.as_os_str().as_encoded_bytes());
    directory.join(format!("{}-{hash:x}.json", source.agent()))
}

impl FileCache {
    fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn persist(&self, path: &Path) -> anyhow::Result<()> {
        use std::io::Write;
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        {
            let mut writer = BufWriter::new(temporary.as_file_mut());
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
        }
        temporary.persist(path)?;
        Ok(())
    }
}

impl Scanner {
    pub(crate) fn set_home(&mut self, home: &Path) {
        if self.home != home {
            self.home = home.to_owned();
            self.files.clear();
        }
    }

    pub(crate) fn add(
        &mut self,
        roots: &[(Source, PathBuf)],
        rates: &Table,
        overrides: &BTreeMap<String, UsagePrice>,
        summary: &mut Summary,
    ) {
        let since = summary.scan_since();
        let cache_dir = self.home.join(SCAN_CACHE);
        let persistent =
            !self.home.as_os_str().is_empty() && fs::create_dir_all(&cache_dir).is_ok();
        let cache_dir = persistent.then_some(cache_dir);
        let mut files = self.collect_files(roots, since, cache_dir.as_deref());
        refresh_caches(&mut files);
        if let Some(cache_dir) = &cache_dir {
            prune_cache_dir(cache_dir, &files);
        }
        self.files = files
            .into_iter()
            .filter_map(|file| file.cache.map(|cache| (file.key, cache)))
            .collect();
        for (source, path, record) in self
            .merged_records()
            .into_iter()
            .filter(|(_, _, record)| record.at >= since)
        {
            let estimate = rates.estimate(
                overrides,
                record.model.as_deref(),
                record.rate_model.as_deref(),
                record.tier,
                &record.usage,
            );
            let fallback = path.to_string_lossy();
            let session = record.session.as_deref().unwrap_or(&fallback);
            summary.add_session(record.at, source.agent(), session);
            summary.add(
                record.at,
                source.agent(),
                record.model.as_deref(),
                &record.usage,
                estimate,
                Tally::Full,
            );
        }
    }

    fn collect_files(
        &mut self,
        roots: &[(Source, PathBuf)],
        since: Timestamp,
        cache_dir: Option<&Path>,
    ) -> Vec<ScanFile> {
        let mut files = Vec::new();
        let mut directories = HashSet::new();
        let mut stack = roots.to_vec();
        stack.sort_by(|a, b| a.1.cmp(&b.1));
        while let Some((source, directory)) = stack.pop() {
            if !directories.insert((source, directory.clone())) {
                continue;
            }
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|entry| entry.file_name());
            for entry in entries {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    stack.push((source, path));
                } else if kind.is_file()
                    && path.extension().is_some_and(|ext| {
                        ext == if source == Source::Agy { "db" } else { "jsonl" }
                    })
                    && let Ok(metadata) = entry.metadata()
                {
                    if source != Source::Agy && modified_before(&metadata, since) {
                        continue;
                    }
                    let disk = cache_dir
                        .filter(|_| source != Source::Agy)
                        .map(|directory| cache_file(directory, source, &path));
                    let key = (source, path);
                    let cache = self.files.remove(&key);
                    files.push(ScanFile {
                        key,
                        metadata,
                        cache,
                        disk,
                    });
                }
            }
        }
        files
    }

    fn merged_records(&self) -> Vec<(Source, &PathBuf, Record)> {
        let mut files: Vec<_> = self.files.iter().collect();
        files.sort_by(|a, b| a.0.1.cmp(&b.0.1));
        let mut records: Vec<Option<(Source, &PathBuf, Record)>> = Vec::new();
        let mut keyed = HashMap::new();
        for ((source, path), file) in files {
            for record in file.records.iter().filter(|r| r.nonempty()) {
                let mut index = None;
                for key in &record.keys {
                    if let Some(&existing) = keyed.get(&(*source, key.clone())) {
                        let existing: usize = existing;
                        let target = *index.get_or_insert(existing);
                        if existing != target
                            && let Some((_, _, duplicate)) = records[existing].take()
                            && let Some((_, _, record)) = records[target].as_mut()
                        {
                            record.merge(&duplicate);
                            for alias in duplicate.keys {
                                keyed.insert((*source, alias.clone()), target);
                                record.keys.push(alias);
                            }
                        }
                    }
                }
                if let Some(index) = index {
                    if let Some((_, _, held)) = records[index].as_mut() {
                        held.merge(record);
                        for key in &record.keys {
                            if keyed.insert((*source, key.clone()), index).is_none() {
                                held.keys.push(key.clone());
                            }
                        }
                    }
                } else {
                    let index = records.len();
                    for key in &record.keys {
                        keyed.insert((*source, key.clone()), index);
                    }
                    records.push(Some((*source, path, record.clone())));
                }
            }
        }
        records.into_iter().flatten().collect()
    }
}

struct ScanFile {
    key: FileKey,
    metadata: Metadata,
    cache: Option<FileCache>,
    disk: Option<PathBuf>,
}

fn modified_before(metadata: &Metadata, since: Timestamp) -> bool {
    metadata
        .modified()
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .is_some_and(|age| (age.as_millis() as i64) < since.saturating_sub(129_600_000))
}

fn refresh_caches(files: &mut [ScanFile]) {
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let chunk_size = files.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        for chunk in files.chunks_mut(chunk_size) {
            scope.spawn(|| chunk.iter_mut().for_each(refresh_cache));
        }
    });
}

fn refresh_cache(file: &mut ScanFile) {
    let (source, path) = &file.key;
    let mut cache = file.cache.take().unwrap_or_else(|| {
        file.disk
            .as_deref()
            .map(FileCache::load)
            .unwrap_or_default()
    });
    match cache.read(path, *source, &file.metadata) {
        Ok(changed) => {
            cache.needs_save |= changed;
            if cache.needs_save
                && let Some(disk) = &file.disk
            {
                match cache.persist(disk) {
                    Ok(()) => cache.needs_save = false,
                    Err(error) => tracing::debug!(%error, "could not persist usage scan cache"),
                }
            }
            file.cache = Some(cache);
        }
        Err(_) => {
            if let Some(disk) = &file.disk {
                let _ = fs::remove_file(disk);
            }
        }
    }
}

fn prune_cache_dir(cache_dir: &Path, files: &[ScanFile]) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let active: HashSet<_> = files.iter().filter_map(|file| file.disk.as_ref()).collect();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json") && !active.contains(&path) {
            let _ = fs::remove_file(path);
        }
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

fn parse_timestamp(value: &str) -> Option<Timestamp> {
    let at = OffsetDateTime::parse(value, &Rfc3339).ok()?;
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

fn tokens(row: &Value, key: &str) -> u64 {
    row[key].as_u64().unwrap_or_default()
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeRow {
    #[serde(rename = "type")]
    kind: String,
    timestamp: String,
    #[serde(default)]
    request_id: Value,
    #[serde(default)]
    session_id: Value,
    #[serde(default, rename = "costUSD")]
    cost_usd: Value,
    message: ClaudeMessage,
}

#[derive(serde::Deserialize)]
struct ClaudeMessage {
    #[serde(default)]
    id: Value,
    model: String,
    usage: Value,
}

fn claude(row: ClaudeRow) -> Vec<Record> {
    let ClaudeMessage {
        id,
        model,
        usage: data,
    } = row.message;
    let Some(at) = parse_timestamp(&row.timestamp) else {
        return Vec::new();
    };
    if row.kind != "assistant" || !data.is_object() || model == "<synthetic>" || model.is_empty() {
        return Vec::new();
    }
    let message_id = id.as_str().filter(|id| !id.is_empty());
    let request = row.request_id.as_str().filter(|id| !id.is_empty());
    let key = (message_id.is_some() || request.is_some()).then(|| {
        format!(
            "{}:{}",
            message_id.unwrap_or_default(),
            request.unwrap_or_default()
        )
    });
    let tier = if data["speed"] == "fast" {
        Tier::Fast
    } else {
        Tier::Standard
    };
    let session = row
        .session_id
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let make = |model, data: &Value, cost, key: Option<String>| Record {
        session: session.clone(),
        at,
        model: Some(model),
        tier,
        usage: Tokens {
            fresh: tokens(data, "input_tokens"),
            read: tokens(data, "cache_read_input_tokens"),
            write: tokens(data, "cache_creation_input_tokens"),
            output: tokens(data, "output_tokens"),
            write_1h: tokens(&data["cache_creation"], "ephemeral_1h_input_tokens"),
        }
        .usage(cost),
        keys: key.into_iter().collect(),
        ..Record::default()
    };
    let mut records = vec![make(
        model,
        &data,
        row.cost_usd.as_f64().and_then(usd_nanos),
        key.clone(),
    )];
    if let Some(iterations) = data["iterations"].as_array() {
        for (index, entry) in iterations
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry["type"] == "advisor_message")
        {
            if let Some(model) = text(entry, "model").filter(|model| model != "<synthetic>") {
                records.push(make(
                    model,
                    entry,
                    None,
                    key.as_ref().map(|key| format!("{key}:advisor:{index}")),
                ));
            }
        }
    }
    records
}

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
struct Codex {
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
    fn parse(&mut self, row: &Value) -> Vec<Record> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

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
            (1, 2_000, 300)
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
