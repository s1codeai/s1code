use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{File, Metadata},
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

use super::{Engine, blocking};
use crate::agent::path::agent_home;
use s1_protocol::platform::canonicalize;
use s1_protocol::{AgentKind, ErrorCode, RpcError, ThreadId, Timestamp, now_ms, onboarding::*};
use serde_json::Value;
use sha2::{Digest, Sha256};

mod codex;
mod repository;
mod transcript;

const FILE_LIMIT: usize = 5000;
const DISCOVERY_LIMIT: usize = FILE_LIMIT * 4;
const META_LIMIT: usize = 64 * 1024 * 1024;
const IMPORT_LIMIT: usize = 100;
const RECENT_MS: i64 = 30 * 24 * 60 * 60 * 1000;

fn recent(now: Timestamp, at: Timestamp) -> bool {
    (now - RECENT_MS..=now).contains(&at)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Claude,
    Codex,
    Pi,
}

#[derive(Clone)]
struct Location {
    source: Source,
    kind: AgentKind,
    instance: String,
    directory: PathBuf,
    codex: Option<Arc<codex::Index>>,
}

#[derive(Clone)]
struct Session {
    location: Location,
    file: PathBuf,
    cwd: PathBuf,
    checkout: repository::Checkout,
    recorded_cwd: PathBuf,
    native: String,
    at: Timestamp,
    size: u64,
    device: u64,
    inode: u64,
    mtime_ns: i64,
}

impl Session {
    fn thread_id(&self) -> ThreadId {
        let mut hash = Sha256::new();
        hash.update(self.location.instance.as_bytes());
        hash.update([0]);
        hash.update(self.native.as_bytes());
        ThreadId::from_raw(format!("thr_import_{:x}", hash.finalize()))
    }

    fn matches(&self, m: &Metadata) -> bool {
        let (device, inode, mtime_ns) = metadata_stamp(m);
        self.size == m.len()
            && self.device == device
            && self.inode == inode
            && self.mtime_ns == mtime_ns
            && millis(m) == Some(self.at)
    }
}

fn metadata_stamp(m: &Metadata) -> (u64, u64, i64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino(), m.mtime_nsec())
    }
    #[cfg(not(unix))]
    {
        let nanos = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| i64::from(d.subsec_nanos()));
        (0, 0, nanos)
    }
}

fn millis(m: &Metadata) -> Option<i64> {
    m.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis()
        .try_into()
        .ok()
}

fn open(path: &Path) -> io::Result<(Box<dyn BufRead>, Metadata)> {
    #[cfg(not(unix))]
    if path.symlink_metadata()?.file_type().is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK,
    );
    let file = options.open(path)?;
    let stat = file.metadata()?;
    if !stat.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let input: Box<dyn Read> = if path.extension().is_some_and(|e| e == "zst") {
        Box::new(zstd::Decoder::new(file)?)
    } else {
        Box::new(file)
    };
    Ok((Box::new(BufReader::new(input)), stat))
}

fn locations(engine: &Engine) -> Vec<Location> {
    let launcher = engine.launcher();
    let settings = engine.settings();
    let mut seen = HashSet::new();
    let mut specs = launcher.specs(&settings);
    specs.sort_by_key(|s| (s.id != s.kind.as_str(), s.id.clone()));
    specs
        .into_iter()
        .filter_map(|spec| {
            let agent = settings.agent_or_default(&spec.id);
            if !agent.enabled {
                return None;
            }
            let env = launcher.effective(&spec, &agent).env;
            let home = agent_home(spec.kind, &env)?;
            let (source, dir) = match spec.kind {
                AgentKind::Claude => (Source::Claude, Path::new(&home).join("projects")),
                AgentKind::Codex => {
                    let root = settings
                        .provider_instances
                        .get(&spec.id)
                        .and_then(|p| p.config.shadow_home_path.as_ref())
                        .map(|p| s1_provider::expand_home(p, &env))
                        .unwrap_or(home);
                    (Source::Codex, Path::new(&root).join("sessions"))
                }
                AgentKind::Pi => (
                    Source::Pi,
                    env.get("PI_CODING_AGENT_SESSION_DIR")
                        .map(|p| PathBuf::from(s1_provider::expand_home(p, &env)))
                        .unwrap_or_else(|| Path::new(&home).join("sessions")),
                ),
                AgentKind::Acp
                | AgentKind::Agy
                | AgentKind::Dsh
                | AgentKind::Fake
                | AgentKind::Grok
                | AgentKind::Opencode => return None,
            };
            let directory = canonicalize(&dir).ok()?;
            seen.insert((spec.kind, directory.clone()))
                .then(|| Location {
                    codex: (source == Source::Codex).then(|| Arc::new(codex::Index::read(&dir))),
                    source,
                    kind: spec.kind,
                    instance: spec.id,
                    directory,
                })
        })
        .collect()
}

#[derive(Default)]
struct Budget {
    entries: usize,
    records: usize,
    files: usize,
    bytes: usize,
    truncated: bool,
}

fn discover(
    dir: &Path,
    source: Source,
    depth: usize,
    limit: usize,
    budget: &mut Budget,
    files: &mut Vec<(i64, PathBuf)>,
) {
    let Ok(entries) = dir.read_dir() else { return };
    let mut children = Vec::new();
    for entry in entries.flatten() {
        if budget.entries >= limit {
            budget.truncated = true;
            break;
        }
        budget.entries += 1;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && depth > 0 {
            children.push(path);
        } else if kind.is_file() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let accepted = match source {
                Source::Codex => {
                    name.starts_with("rollout-")
                        && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
                }
                Source::Claude => depth == 0 && name.ends_with(".jsonl"),
                Source::Pi => name.ends_with(".jsonl"),
            };
            if accepted
                && let Ok(m) = entry.metadata()
                && let Some(at) = millis(&m)
            {
                files.push((at, path));
            }
        }
    }
    children.sort_unstable();
    for child in children.into_iter().rev() {
        if budget.entries >= limit {
            budget.truncated = true;
            break;
        }
        discover(&child, source, depth - 1, limit, budget, files);
    }
}

fn small_text(path: &Path) -> Option<String> {
    let (reader, stat) = open(path).ok()?;
    if stat.len() > 1024 * 1024 {
        return None;
    }
    let mut text = String::new();
    reader.take(1024 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

fn identity(row: &Value, source: Source) -> Option<(&str, &str)> {
    match source {
        Source::Claude => Some((row["cwd"].as_str()?, row["sessionId"].as_str()?)),
        Source::Codex if row["type"] == "session_meta" => Some((
            row["payload"]["cwd"].as_str()?,
            row["payload"]["id"]
                .as_str()
                .or_else(|| row["payload"]["session_id"].as_str())?,
        )),
        Source::Pi if row["type"] == "session" => Some((row["cwd"].as_str()?, row["id"].as_str()?)),
        Source::Codex | Source::Pi => None,
    }
}

fn metadata(
    location: &Location,
    file: PathBuf,
    budget: &mut Budget,
    context: &mut ScanContext,
) -> Option<Session> {
    let (reader, m) = open(&file).ok()?;
    let limit = (META_LIMIT - budget.bytes).min(1024 * 1024);
    let mut limited = BufReader::new(reader.take(limit as u64));
    let mut line = Vec::new();
    for _ in 0..1000 {
        if budget.records >= 100_000 {
            budget.truncated = true;
            return None;
        }
        line.clear();
        let bytes = limited.read_until(b'\n', &mut line).ok()?;
        budget.bytes += bytes;
        if bytes == 0 {
            break;
        }
        budget.records += 1;
        let Ok(row) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if location.source == Source::Codex
            && row["type"] == "session_meta"
            && row["payload"]["source"].as_object().is_some_and(|source| {
                source.contains_key("subagent") || source.contains_key("subAgent")
            })
        {
            return None;
        }
        let Some((cwd, id)) = identity(&row, location.source) else {
            continue;
        };
        if id.trim().is_empty() || !Path::new(cwd).is_absolute() {
            return None;
        }
        let recorded_cwd = PathBuf::from(cwd);
        let actual = canonicalize(&recorded_cwd).unwrap_or_else(|_| recorded_cwd.clone());
        if context.owned(&actual) {
            return None;
        }
        let cwd = if context.scratch(&actual) {
            canonicalize(location.codex.as_ref()?.roots.get(id)?).ok()?
        } else {
            actual
        };
        if context.scratch(&cwd) || context.owned(&cwd) {
            return None;
        }
        if !cwd.is_dir() {
            return None;
        }
        let native = if location.source == Source::Pi {
            file.to_str()?
        } else {
            id
        }
        .to_owned();
        let checkout = context
            .checkouts
            .entry(cwd.clone())
            .or_insert_with(|| repository::checkout(&cwd))
            .clone();
        if context.scratch(&checkout.root) || context.owned(&checkout.root) {
            return None;
        }
        let (device, inode, mtime_ns) = metadata_stamp(&m);
        return Some(Session {
            location: location.clone(),
            file,
            cwd,
            checkout,
            recorded_cwd,
            native,
            at: millis(&m)?,
            size: m.len(),
            device,
            inode,
            mtime_ns,
        });
    }
    if budget.bytes == META_LIMIT
        || !limited.fill_buf().ok()?.is_empty()
        || (limited.get_ref().limit() == 0
            && (m.len() > limit as u64 || file.extension().is_some_and(|ext| ext == "zst")))
    {
        budget.truncated = true;
    }
    None
}

struct Scan {
    sessions: Vec<Session>,
    truncated: bool,
}

struct ScanContext {
    checkouts: BTreeMap<PathBuf, repository::Checkout>,
    home: Option<PathBuf>,
    base: Option<PathBuf>,
}
impl ScanContext {
    fn owned(&self, p: &Path) -> bool {
        self.base.as_ref().is_some_and(|b| p.starts_with(b))
    }
    fn scratch(&self, p: &Path) -> bool {
        self.home.as_ref().is_some_and(|h| {
            p == h || p.starts_with(h.join("Downloads")) || p.starts_with(h.join("Documents/Codex"))
        }) || p == Path::new("/tmp")
            || p == Path::new("/private/tmp")
            || p == std::env::temp_dir()
    }
}

fn discover_home(location: &Location, limit: usize) -> (Vec<(i64, PathBuf)>, Budget) {
    let mut budget = Budget::default();
    let mut files = Vec::new();
    let depth = if location.source == Source::Codex {
        3
    } else {
        1
    };
    discover(
        &location.directory,
        location.source,
        depth,
        limit,
        &mut budget,
        &mut files,
    );
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    (files, budget)
}

fn scan_homes(
    homes: Vec<Location>,
    context: &mut ScanContext,
    sessions: &mut Vec<Session>,
    file_limit: usize,
) -> bool {
    let count = homes.len();
    let mut discoveries = Vec::new();
    for (i, home) in homes.into_iter().enumerate() {
        let limit = DISCOVERY_LIMIT / count + usize::from(i < DISCOVERY_LIMIT % count);
        let (files, budget) = discover_home(&home, limit);
        discoveries.push((home, files, budget));
    }
    let mut unused = DISCOVERY_LIMIT - discoveries.iter().map(|(_, _, b)| b.entries).sum::<usize>();
    while unused > 0 {
        let mut pending = discoveries.iter().filter(|(_, _, b)| b.truncated).count();
        if pending == 0 {
            break;
        }
        for (home, files, budget) in &mut discoveries {
            if unused == 0 || !budget.truncated {
                continue;
            }
            let limit = budget.entries + unused.div_ceil(pending);
            let (more, next) = discover_home(home, limit);
            unused = unused.saturating_sub(next.entries.saturating_sub(budget.entries));
            *files = more;
            *budget = next;
            pending -= 1;
        }
    }
    let mut budget = Budget::default();
    let mut queue = std::collections::VecDeque::new();
    for (location, files, discovery) in discoveries {
        budget.truncated |= discovery.truncated;
        if let Some(idx) = &location.codex {
            idx.rollouts.get_or_init(|| {
                files
                    .iter()
                    .filter_map(|(_, p)| codex::index_path(p.clone()))
                    .collect()
            });
        }
        queue.push_back((location, files.into_iter()));
    }
    while let Some((location, mut files)) = queue.pop_front() {
        let Some((_, path)) = files.next() else {
            continue;
        };
        if budget.files == file_limit || budget.bytes == META_LIMIT || budget.records >= 100_000 {
            return true;
        }
        budget.files += 1;
        if let Some(s) = metadata(&location, path, &mut budget, context) {
            sessions.push(s);
        }
        queue.push_back((location, files));
    }
    budget.truncated
}

fn scan(engine: &Engine) -> Scan {
    let mut context = ScanContext {
        checkouts: Default::default(),
        home: s1_provider::shell_env::home_from_env(engine.launcher().env())
            .map(PathBuf::from)
            .map(|p| canonicalize(&p).unwrap_or(p)),
        base: canonicalize(engine.home()).ok(),
    };
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for location in locations(engine) {
        groups
            .entry(location.kind.as_str())
            .or_default()
            .push(location);
    }
    let mut sessions = Vec::new();
    let mut truncated = false;
    for (_, homes) in groups {
        truncated |= scan_homes(homes, &mut context, &mut sessions, FILE_LIMIT);
    }
    sessions.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.file.cmp(&b.file)));
    let mut seen = HashSet::new();
    sessions.retain(|s| seen.insert((s.location.instance.clone(), s.native.clone())));
    Scan {
        sessions,
        truncated,
    }
}

impl Engine {
    pub(crate) async fn agent_catalog(
        self: &Arc<Self>,
        p: CatalogQuery,
    ) -> Result<CatalogResult, RpcError> {
        match p {
            CatalogQuery::Workspace(w) => self
                .workspace_catalog(w)
                .await
                .map(CatalogResult::Workspace),
            CatalogQuery::History {
                catalog: HistoryCatalog::AgentSessions,
            } => {
                let engine = self.clone();
                blocking(move || {
                    let scan = scan(&engine);
                    let mut projects = HashMap::new();
                    for project in engine.store().projects()? {
                        projects.insert(project.workspace_root, project.project_id);
                    }
                    let now = now_ms();
                    let mut by_root = BTreeMap::new();
                    for s in scan.sessions {
                        let path = s.checkout.root.to_string_lossy().into_owned();
                        let row = by_root
                            .entry(path)
                            .or_insert_with_key(|path| ProjectCandidate {
                                title: s.checkout.root.file_name().map_or_else(
                                    || path.clone(),
                                    |s| s.to_string_lossy().into_owned(),
                                ),
                                project_id: projects.remove(path),
                                path: path.clone(),
                                git: s.checkout.git.clone(),
                                sources: Vec::new(),
                                thread_count: 0,
                                recent_thread_count: Some(0),
                                last_active_at: s.at,
                            });
                        row.thread_count += 1;
                        if recent(now, s.at) {
                            row.recent_thread_count = row
                                .recent_thread_count
                                .map(|count| (count + 1).min(IMPORT_LIMIT));
                        }
                        if !row.sources.contains(&s.location.kind) {
                            row.sources.push(s.location.kind);
                        }
                    }
                    let mut candidates: Vec<_> = by_root.into_values().collect();
                    candidates.sort_by_key(|c| std::cmp::Reverse(c.last_active_at));
                    Ok(CatalogResult::History(SessionScan {
                        candidates,
                        truncated: scan.truncated,
                        scanned_at: now,
                    }))
                })
                .await?
            }
        }
    }

    pub(crate) async fn import_sessions(
        self: &Arc<Self>,
        p: ImportParams,
    ) -> Result<ImportResult, RpcError> {
        let engine = self.clone();
        blocking(move || {
            use crate::sync::LockExt;
            let _reading = engine.history_import.locked();
            let project = engine.store().project(&p.project_id)?;
            if project.workspace_root != p.expected_workspace_root || project.is_scratch() {
                return Err(ErrorCode::InvalidParams.into());
            }
            let now = now_ms();
            let mut result = ImportResult::default();
            let mut remaining = 4_u64 * 1024 * 1024 * 1024;
            let mut attempted = 0;
            for s in scan(&engine).sessions {
                if s.checkout.root != Path::new(&project.workspace_root) || !recent(now, s.at) {
                    continue;
                }
                let id = s.thread_id();
                if engine
                    .store()
                    .owns_history(&id, &s.location.instance, &s.native)?
                {
                    continue;
                }
                if attempted >= IMPORT_LIMIT || s.size > remaining {
                    result.skipped_count += 1;
                    continue;
                }
                let Some(history) = transcript::read(&s, &mut remaining) else {
                    result.skipped_count += 1;
                    continue;
                };
                attempted += 1;
                let new = crate::store::NewThread {
                    project_id: project.project_id.clone(),
                    parent_thread_id: None,
                    title: s
                        .location
                        .codex
                        .as_ref()
                        .and_then(|idx| idx.names.get(&s.native))
                        .cloned()
                        .unwrap_or(history.title),
                    agent_id: s.location.instance,
                    model_id: history.model,
                    effort: None,
                    service_tier: None,
                    permission_mode: engine.settings().permission_mode(),
                    interaction_mode: Default::default(),
                    created_by: s1_protocol::model::Actor::User,
                    creation_source: s1_protocol::model::CreationSource::Provider,
                };
                let first = history
                    .items
                    .first()
                    .map_or(s.at, |(at, _)| (*at).min(s.at));
                let mut thread = new.summary(id, first);
                thread.updated_at = s.at;
                if s.checkout.root != s.cwd {
                    thread.worktree_path = Some(s.cwd.to_string_lossy().into_owned());
                    thread.branch = s.checkout.branch;
                }
                if engine.store().import_history(
                    &mut thread,
                    &project.workspace_root,
                    &s.native,
                    history.items,
                )? {
                    engine.hub().thread_upserted(&thread);
                    result.imported_count += 1;
                }
            }
            Ok(result)
        })
        .await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welcome_scan_shares_a_drivers_file_limit_across_its_enabled_homes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut homes = Vec::new();
        let project = tmp.path().join("project");
        std::fs::create_dir(&project).unwrap();
        for id in ["pi", "pi-work"] {
            let dir = tmp.path().join(id);
            std::fs::create_dir(&dir).unwrap();
            for n in 0..3 {
                let row =
                    serde_json::json!({"type":"session","cwd":project,"id":format!("{id}-{n}")});
                std::fs::write(dir.join(format!("{n}.jsonl")), row.to_string()).unwrap();
            }
            homes.push(Location {
                source: Source::Pi,
                kind: AgentKind::Pi,
                instance: id.into(),
                directory: dir,
                codex: None,
            });
        }
        let mut cx = ScanContext {
            home: None,
            base: None,
            checkouts: Default::default(),
        };
        let mut sessions = Vec::new();
        assert!(scan_homes(homes, &mut cx, &mut sessions, 2));
        assert_eq!(sessions.len(), 2);
        assert_ne!(sessions[0].location.instance, sessions[1].location.instance);
    }
}
