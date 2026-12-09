use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Default)]
pub(super) struct Index {
    pub roots: HashMap<String, PathBuf>,
    pub names: HashMap<String, String>,
    pub rollouts: OnceLock<HashMap<String, PathBuf>>,
    archived: OnceLock<HashMap<String, PathBuf>>,
    home: PathBuf,
}

impl Index {
    pub fn read(dir: &Path) -> Self {
        let home = dir.parent().unwrap_or(dir);
        Self {
            roots: project_roots(home).unwrap_or_default(),
            names: names(home).unwrap_or_default(),
            home: home.to_owned(),
            ..Default::default()
        }
    }

    pub fn rollout(&self, id: &str) -> Option<&PathBuf> {
        self.rollouts.get()?.get(id).or_else(|| {
            self.archived
                .get_or_init(|| {
                    self.home
                        .join("archived_sessions")
                        .read_dir()
                        .into_iter()
                        .flatten()
                        .take(super::DISCOVERY_LIMIT)
                        .filter_map(|e| index_path(e.ok()?.path()))
                        .collect()
                })
                .get(id)
        })
    }
}

pub fn index_path(path: PathBuf) -> Option<(String, PathBuf)> {
    let file = path.file_name()?.to_str()?.strip_prefix("rollout-")?;
    let stem = file
        .strip_suffix(".jsonl.zst")
        .or_else(|| file.strip_suffix(".jsonl"))?;
    let id = stem.get(stem.len().checked_sub(36)?..)?;
    uuid::Uuid::parse_str(id).ok()?;
    Some((id.into(), path))
}

fn project_roots(home: &Path) -> rusqlite::Result<HashMap<String, PathBuf>> {
    let db = Connection::open_with_flags(
        home.join("state_5.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    db.busy_timeout(std::time::Duration::from_millis(100))?;
    let mut stmt=db.prepare("SELECT t.id,r.path FROM threads t JOIN project_roots r ON r.project_id=t.project_id ORDER BY t.rowid DESC,r.position LIMIT 100000")?;
    let mut rows = stmt.query([])?;
    let mut roots = HashMap::new();
    while let Some(row) = rows.next()? {
        let path: String = row.get(1)?;
        if Path::new(&path).is_absolute() {
            roots
                .entry(row.get(0)?)
                .or_insert_with(|| PathBuf::from(path));
        }
    }
    Ok(roots)
}

fn names(home: &Path) -> Option<HashMap<String, String>> {
    const LIMIT: u64 = 1024 * 1024;
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, nix::libc::O_NONBLOCK);
    let file = options.open(home.join("session_index.jsonl")).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let offset = file.metadata().ok()?.len().saturating_sub(LIMIT);
    let mut reader = BufReader::new(file);
    reader.seek(SeekFrom::Start(offset)).ok()?;
    if offset > 0 {
        reader.skip_until(b'\n').ok()?;
    }
    let mut names = HashMap::new();
    for line in std::io::Read::take(reader, LIMIT)
        .lines()
        .map_while(Result::ok)
    {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let (Some(id), Some(name)) = (
            v["id"].as_str(),
            v["thread_name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        ) {
            names.insert(id.into(), name.into());
        }
    }
    Some(names)
}
