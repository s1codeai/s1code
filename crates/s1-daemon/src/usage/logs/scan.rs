use s1_protocol::platform::canonicalize;

use super::claude::{ClaudeRow, claude};
use super::codex::Codex;
use super::*;

const GUARD: usize = 64;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct FileCache {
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
    pub(super) records: Vec<Record>,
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

pub(super) const SCAN_CACHE: &str = "usage-scan-v1";
type FileKey = (Source, PathBuf);

#[derive(Default)]
pub(crate) struct Scanner {
    files: HashMap<FileKey, FileCache>,
    home: PathBuf,
}

pub(super) fn cache_file(directory: &Path, source: Source, path: &Path) -> PathBuf {
    let hash = Sha256::digest(path.as_os_str().as_encoded_bytes());
    directory.join(format!("{}-{hash:x}.json", source.agent()))
}

impl FileCache {
    pub(super) fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn persist(&self, path: &Path) -> anyhow::Result<()> {
        use std::io::Write;
        crate::atomic_file::write_atomic(path, |file| {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()
        })?;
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
        let separate = summary.sources.is_some();
        let mut roots: Vec<_> = roots
            .iter()
            .map(|(source, path)| ScanRoot::new(*source, path, separate))
            .collect();
        roots.sort_by(|a, b| a.path.cmp(&b.path));
        let cache_dir = self.home.join(SCAN_CACHE);
        let persistent = crate::engine::configured_home(&self.home).is_some()
            && fs::create_dir_all(&cache_dir).is_ok();
        let cache_dir = persistent.then_some(cache_dir);
        let mut files = self.collect_files(&mut roots, since, cache_dir.as_deref());
        refresh_caches(&mut files);
        for file in &files {
            if file.cache.is_none() {
                roots[file.root].errored = true;
            }
        }
        if let Some(cache_dir) = &cache_dir {
            prune_cache_dir(cache_dir, &files);
        }
        self.files = files
            .into_iter()
            .filter_map(|file| file.cache.map(|cache| (file.key, cache)))
            .collect();
        let mut per_root: Vec<_> = roots
            .iter()
            .filter(|_| separate)
            .map(|_| {
                Summary::new(summary.since, summary.history_since).with_boundaries(
                    summary.bucket_starts.clone(),
                    summary.history_starts.clone(),
                )
            })
            .collect();
        for (source, path, record) in self
            .merged_records()
            .into_iter()
            .filter(|(_, _, record)| record.at >= since)
        {
            let target = if separate {
                let Some(index) = roots
                    .iter()
                    .rposition(|root| root.source == source && path.starts_with(&root.path))
                else {
                    continue;
                };
                &mut per_root[index]
            } else {
                &mut *summary
            };
            let estimate = rates.estimate(
                overrides,
                record.model.as_deref(),
                record.rate_model.as_deref(),
                record.tier,
                &record.usage,
            );
            let fallback = path.to_string_lossy();
            let session = record.session.as_deref().unwrap_or(&fallback);
            target.add_session(record.at, source.agent(), session);
            target.add(
                record.at,
                source.agent(),
                record.model.as_deref(),
                &record.usage,
                estimate,
                Tally::Full,
            );
        }
        if let Some(sources) = &mut summary.sources {
            sources.logs = roots
                .into_iter()
                .zip(per_root)
                .filter_map(|(root, tally)| root.finish(tally))
                .collect();
        }
    }

    fn collect_files(
        &mut self,
        roots: &mut [ScanRoot],
        since: Timestamp,
        cache_dir: Option<&Path>,
    ) -> Vec<ScanFile> {
        let mut files = Vec::new();
        let mut directories = HashSet::new();
        let mut stack: Vec<_> = roots
            .iter()
            .enumerate()
            .map(|(index, root)| (index, root.path.clone()))
            .collect();
        while let Some((index, directory)) = stack.pop() {
            let root = &mut roots[index];
            if !directories.insert((root.source, root.resolved_path(&directory))) {
                continue;
            }
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => {
                    root.read = true;
                    entries
                }
                Err(error) => {
                    if directory != root.path || error.kind() != io::ErrorKind::NotFound {
                        root.errored = true;
                    }
                    continue;
                }
            };
            let mut entries: Vec<_> = entries
                .filter_map(|entry| match entry {
                    Ok(entry) => Some(entry),
                    Err(_) => {
                        root.errored = true;
                        None
                    }
                })
                .collect();
            entries.sort_by_key(|entry| entry.file_name());
            for entry in entries {
                let Ok(kind) = entry.file_type() else {
                    root.errored = true;
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    stack.push((index, path));
                } else if kind.is_file()
                    && path.extension().is_some_and(|ext| {
                        ext == if root.source == Source::Agy {
                            "db"
                        } else {
                            "jsonl"
                        }
                    })
                {
                    let Ok(metadata) = entry.metadata() else {
                        root.errored = true;
                        continue;
                    };
                    if root.source != Source::Agy && modified_before(&metadata, since) {
                        continue;
                    }
                    let disk = cache_dir
                        .filter(|_| root.source != Source::Agy)
                        .map(|directory| cache_file(directory, root.source, &path));
                    let key = (root.source, path);
                    let cache = self.files.remove(&key);
                    files.push(ScanFile {
                        root: index,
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
    root: usize,
    key: FileKey,
    metadata: Metadata,
    cache: Option<FileCache>,
    disk: Option<PathBuf>,
}

struct ScanRoot {
    source: Source,
    path: PathBuf,
    resolved: Option<PathBuf>,
    read: bool,
    errored: bool,
}

impl ScanRoot {
    fn new(source: Source, path: &Path, separate: bool) -> Self {
        Self {
            source,
            path: path.to_owned(),
            resolved: separate.then(|| canonicalize(path).ok()).flatten(),
            read: false,
            errored: false,
        }
    }

    fn resolved_path(&self, path: &Path) -> PathBuf {
        match (&self.resolved, path.strip_prefix(&self.path)) {
            (Some(root), Ok(relative)) => root.join(relative),
            (Some(_), Err(_)) | (None, _) => path.to_owned(),
        }
    }

    fn finish(self, mut summary: Summary) -> Option<UsageSource> {
        let status = match (self.read, self.errored) {
            (true, false) => UsageSourceStatus::Ok,
            (true, true) => UsageSourceStatus::Partial,
            (false, true) => UsageSourceStatus::Failed,
            (false, false) => return None,
        };
        let agent_id = self.source.agent();
        let mut session_ids: Vec<_> = summary
            .sessions
            .remove(agent_id)
            .into_iter()
            .flatten()
            .map(|session| host_digest(b"session\0").chain_update(session).finalize())
            .map(|id| format!("{id:x}"))
            .collect();
        session_ids.sort_unstable();
        let summary = summary.finish();
        let path = self.resolved.unwrap_or(self.path);
        Some(UsageSource {
            id: directory_id(&path),
            path: path.to_string_lossy().into_owned(),
            agent_id: agent_id.into(),
            status,
            session_ids,
            buckets: summary.buckets,
            history: summary.history,
        })
    }
}

fn host_digest(domain: &[u8]) -> Sha256 {
    static HOST: LazyLock<String> = LazyLock::new(|| {
        if let Ok(id) = fs::read_to_string("/etc/machine-id")
            && !id.trim().is_empty()
        {
            return id.trim().to_owned();
        }
        crate::environment_label::system_hostname()
            .map(|host| host.to_string_lossy().into_owned())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    });
    Sha256::new()
        .chain_update(domain)
        .chain_update(HOST.as_bytes())
        .chain_update(b"\0")
}

fn directory_id(path: &Path) -> String {
    let mut key = host_digest(b"directory\0");
    if let Ok(metadata) = path.metadata()
        && let Some((device, inode)) = identity(&metadata)
    {
        key.update(device.to_le_bytes());
        key.update(inode.to_le_bytes());
        if let Ok(created) = metadata
            .created()
            .and_then(|time| time.duration_since(UNIX_EPOCH).map_err(io::Error::other))
        {
            key.update(created.as_nanos().to_le_bytes());
        }
    } else {
        key.update(path.as_os_str().as_encoded_bytes());
    }
    format!("{:x}", key.finalize())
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
