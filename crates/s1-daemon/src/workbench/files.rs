use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use s1_protocol::ErrorCode;
use s1_protocol::attachment::{MAX_IMAGE_BYTES, workspace_image_mime};
use s1_protocol::error::RpcError;
use s1_protocol::ops::{WorkspaceFileContent, WorkspaceImageContent};
use s1_protocol::platform::canonicalize;
use s1_protocol::workbench::{
    EntryKind, WorkspaceEntries, WorkspaceEntry, WorkspaceSearch, WorkspaceSearchHit,
    WorkspaceSearchKind,
};

use s1_provider::attachment::image_mime_from_bytes;

use crate::git::Git;

const MAX_ENTRIES: usize = 2_000;
const MAX_SEARCH_PATHS: usize = 50_000;
const MAX_SEARCH_LIMIT: usize = 200;
const MAX_DEPTH: usize = 12;
const MAX_READ_BYTES: usize = 256 * 1024;
const BINARY_PROBE: usize = 8_000;

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".next",
    ".venv",
    ".turbo",
    ".cache",
    "__pycache__",
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
];

const SKIP_FILES: &[&str] = &[".DS_Store", "Thumbs.db"];

const BINARY_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "pdf", "zip", "tar", "gz", "bz2", "xz", "7z",
    "wasm", "sqlite", "sqlite3", "db", "bin", "exe", "dll", "dylib", "so", "o", "a", "ttf", "otf",
    "woff", "woff2", "mp3", "mp4", "mov", "avi", "wav", "flac",
];

type Candidate = (String, EntryKind);

fn is_likely_binary(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    BINARY_EXTS
        .iter()
        .any(|candidate| ext.eq_ignore_ascii_case(candidate))
}

pub async fn entries(
    root: &Path,
    dir: &str,
    git: &Git,
    access: &HostAccess<'_>,
) -> Result<WorkspaceEntries, RpcError> {
    let dir = dir.trim_end_matches('/');
    let path = if dir.is_empty() {
        root.to_path_buf()
    } else {
        follow(root, dir, access)?
    };
    if !path.is_dir() {
        return Err(not_found(dir));
    }
    let prefix = dir.to_owned();
    let mut entries = crate::engine::blocking(move || read_entries(&path, &prefix)).await?;
    let truncated = entries.len() > MAX_ENTRIES;
    entries.truncate(MAX_ENTRIES);
    let mut queried: Vec<String> = entries.iter().map(|e| e.path.clone()).collect();
    if !dir.is_empty() {
        queried.push(dir.to_owned());
    }
    let (status, ignored) = tokio::join!(git.status(), git.ignored(&queried));
    if let Some(status) = status {
        let inside_ignored = !dir.is_empty() && ignored.contains(dir);
        for entry in &mut entries {
            entry.ignored = inside_ignored || ignored.contains(&entry.path);
            match entry.kind {
                EntryKind::File => entry.git = status.file(&entry.path),
                EntryKind::Dir => {
                    entry.git = status.dir(&entry.path);
                    entry.changed_inside = status.changed_inside(&entry.path);
                }
            }
        }
    }
    Ok(WorkspaceEntries {
        root: root.display().to_string(),
        dir: dir.to_owned(),
        entries,
        truncated,
    })
}

fn read_entries(path: &Path, dir: &str) -> Vec<WorkspaceEntry> {
    let Ok(listing) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut names: BinaryHeap<_> = listing
        .flatten()
        .enumerate()
        .filter_map(|(index, entry)| {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy().into_owned();
            if name == ".git" || SKIP_FILES.contains(&name.as_str()) {
                return None;
            }
            let mut kind = entry.file_type().ok()?;
            if kind.is_symlink() {
                kind = std::fs::metadata(entry.path()).ok()?.file_type();
            }
            (kind.is_dir() || kind.is_file())
                .then(|| Reverse((kind.is_file(), name.to_lowercase(), name, index, file_name)))
        })
        .collect();
    std::iter::from_fn(|| names.pop())
        .filter_map(|Reverse((file, _, name, _, file_name))| {
            let absolute = path.join(file_name);
            let size_bytes = if file {
                Some(std::fs::metadata(&absolute).ok()?.len())
            } else {
                None
            };
            let path = if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            };
            Some(WorkspaceEntry {
                binary: file && is_likely_binary(&absolute),
                size_bytes,
                name,
                path,
                kind: if file {
                    EntryKind::File
                } else {
                    EntryKind::Dir
                },
                ignored: false,
                git: None,
                changed_inside: false,
            })
        })
        .take(MAX_ENTRIES + 1)
        .collect()
}

fn skills(root: &Path, query: &str, limit: usize) -> WorkspaceSearch {
    let mut paths = Vec::new();
    let needle = query.trim().to_lowercase();
    for base in [".agents/skills", ".claude/skills"] {
        let Ok(dir) = resolve(root, base) else {
            continue;
        };
        let Ok(list) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in list.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let path = format!("{base}/{name}/SKILL.md");
            if name.to_lowercase().contains(&needle)
                && resolve(root, &path).is_ok_and(|path| path.is_file())
            {
                paths.push(path);
            }
        }
    }
    paths.sort();
    let truncated = paths.len() > limit;
    let entries = paths
        .into_iter()
        .take(limit)
        .map(|path| WorkspaceSearchHit {
            path,
            kind: EntryKind::File,
        })
        .collect();
    WorkspaceSearch { entries, truncated }
}

pub async fn search(
    root: &Path,
    query: &str,
    limit: u32,
    git: &Git,
    kind: WorkspaceSearchKind,
) -> Result<WorkspaceSearch, RpcError> {
    let limit = (limit as usize).clamp(1, MAX_SEARCH_LIMIT);
    if kind == WorkspaceSearchKind::Skills {
        let root = root.to_path_buf();
        let query = query.to_owned();
        return tokio::task::spawn_blocking(move || skills(&root, &query, limit))
            .await
            .map_err(RpcError::internal);
    }
    let query = query.trim().to_lowercase();
    if query.is_empty() && kind == WorkspaceSearchKind::Paths {
        return Ok(WorkspaceSearch::default());
    }
    let listed = match git.is_repo().await {
        Ok(true) => git.listed_files().await,
        Ok(false) => None,
        Err(error) => {
            tracing::debug!(%error, "Git status unavailable during file search");
            None
        }
    };
    let (candidates, capped) = match listed {
        Some(files) => listed_candidates(files, kind == WorkspaceSearchKind::Paths),
        None => {
            let root = root.to_path_buf();
            tokio::task::spawn_blocking(move || walk_paths(&root))
                .await
                .map_err(RpcError::internal)?
        }
    };
    let mut hits: Vec<_> = candidates
        .iter()
        .enumerate()
        .filter(|(_, (_, entry))| kind != WorkspaceSearchKind::Files || *entry == EntryKind::File)
        .filter_map(|(index, (path, _))| {
            fuzzy_score(&query, path)
                .map(|score| (Reverse(score), path.len(), path.as_str(), index))
        })
        .collect();
    let truncated = capped || hits.len() > limit;
    if hits.len() > limit {
        hits.select_nth_unstable(limit);
        hits.truncate(limit);
    }
    hits.sort_unstable();
    Ok(WorkspaceSearch {
        entries: hits
            .into_iter()
            .map(|(_, _, path, index)| WorkspaceSearchHit {
                path: path.to_owned(),
                kind: candidates[index].1,
            })
            .collect(),
        truncated,
    })
}

fn listed_candidates(files: Vec<String>, include_dirs: bool) -> (Vec<Candidate>, bool) {
    let capped = files.len() > MAX_SEARCH_PATHS;
    let mut dirs = BTreeSet::new();
    let mut out = Vec::with_capacity(files.len().min(MAX_SEARCH_PATHS));
    for file in files.into_iter().take(MAX_SEARCH_PATHS) {
        if include_dirs {
            let mut path = file.as_str();
            while let Some((dir, _)) = path.rsplit_once('/') {
                if !dirs.insert(dir.to_owned()) {
                    break;
                }
                path = dir;
            }
        }
        out.push((file, EntryKind::File));
    }
    out.extend(dirs.into_iter().map(|dir| (dir, EntryKind::Dir)));
    (out, capped)
}

fn walk_paths(root: &Path) -> (Vec<Candidate>, bool) {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(listing) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in listing.flatten() {
            if out.len() >= MAX_SEARCH_PATHS {
                return (out, true);
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let relative = relative.to_string_lossy().replace('\\', "/");
            if file_type.is_dir() {
                if SKIP_DIRS.contains(&name.as_str()) {
                    continue;
                }
                out.push((relative, EntryKind::Dir));
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if file_type.is_file() && !SKIP_FILES.contains(&name.as_str()) {
                out.push((relative, EntryKind::File));
            }
        }
    }
    (out, false)
}

fn subsequence(query: &str, text: &str) -> Option<i64> {
    let mut query = query.chars();
    let mut next = query.next()?;
    let mut score = 0;
    let mut adjacent = false;
    let mut boundary = true;
    for ch in text.chars() {
        let matched = ch == next;
        if matched {
            score += 1 + i64::from(adjacent) * 5 + i64::from(boundary) * 3;
            let Some(wanted) = query.next() else {
                return Some(score);
            };
            next = wanted;
        }
        adjacent = matched;
        boundary = matches!(ch, '/' | '_' | '-' | '.' | ' ');
    }
    None
}

fn fuzzy_score(query: &str, path: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let lower = path.to_lowercase();
    let mut score = subsequence(query, &lower)?;
    let name = lower.rsplit('/').next()?;
    if let Some(name_score) = subsequence(query, name) {
        score += 1_000 + name_score;
        if name.contains(query) {
            score += 500;
        }
        if name.starts_with(query) {
            score += 300;
        }
        if name == query || name.split('.').next() == Some(query) {
            score += 200;
        }
    } else if lower.contains(query) {
        score += 200;
    }
    Some(score * 4 - lower.chars().count() as i64)
}

#[derive(Default)]
pub struct HostAccess<'a> {
    pub home: Option<&'a Path>,
    pub private: Option<&'a Path>,
    pub shared: Vec<PathBuf>,
}

impl HostAccess<'_> {
    pub(crate) fn refuses(&self, root: &Path, path: &Path) -> bool {
        let Some(private) = self.private.and_then(|dir| canonicalize(dir).ok()) else {
            return false;
        };
        let opens = |dir: &Path| {
            canonicalize(dir).is_ok_and(|dir| {
                dir != private && dir.starts_with(&private) && path.starts_with(dir)
            })
        };
        path.starts_with(&private) && !opens(root) && !self.shared.iter().any(|dir| opens(dir))
    }
}

pub fn read(
    root: &Path,
    requested: &str,
    access: &HostAccess<'_>,
) -> Result<WorkspaceFileContent, RpcError> {
    read_at(&resolve_readable(root, requested, access)?, requested)
}

pub(crate) fn read_at(path: &Path, requested: &str) -> Result<WorkspaceFileContent, RpcError> {
    let metadata = std::fs::metadata(path).map_err(|_| not_found(requested))?;
    if !metadata.is_file() {
        return Err(not_found(requested));
    }
    let size = metadata.len();
    let file = File::open(path).map_err(|_| not_found(requested))?;
    preview(file, requested, size)
}

fn preview(
    mut file: impl Read,
    requested: &str,
    size: u64,
) -> Result<WorkspaceFileContent, RpcError> {
    let mut bytes = Vec::with_capacity(size.min(MAX_READ_BYTES as u64 + 1) as usize);
    file.by_ref()
        .take(BINARY_PROBE as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| not_found(requested))?;
    let binary = bytes.contains(&0);
    if !binary && bytes.len() == BINARY_PROBE {
        file.take((MAX_READ_BYTES + 1 - BINARY_PROBE) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| not_found(requested))?;
    }
    let truncated = bytes.len() > MAX_READ_BYTES || size > MAX_READ_BYTES as u64;
    let text = if binary {
        String::new()
    } else {
        bytes.truncate(utf8_truncation_end(&bytes, MAX_READ_BYTES));
        String::from_utf8(bytes)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
    };
    Ok(WorkspaceFileContent {
        path: requested.to_owned(),
        text,
        size_bytes: size,
        binary,
        truncated,
    })
}

pub(crate) struct ImageBytes {
    pub mime_type: String,
    pub data: Vec<u8>,
}

impl From<ImageBytes> for WorkspaceImageContent {
    fn from(image: ImageBytes) -> Self {
        Self {
            mime_type: image.mime_type,
            data_base64: STANDARD.encode(image.data),
        }
    }
}

pub fn read_image(root: &Path, requested: &str) -> Result<WorkspaceImageContent, RpcError> {
    read_image_bytes(root, requested).map(Into::into)
}

pub(crate) fn read_image_bytes(root: &Path, requested: &str) -> Result<ImageBytes, RpcError> {
    let invalid = || RpcError::new(ErrorCode::InvalidParams).with("path", requested);
    workspace_image_mime(requested).ok_or_else(invalid)?;
    if is_network_path(requested) {
        return Err(invalid());
    }
    read_image_at(&root.join(requested), requested)
}

pub(crate) fn read_image_at(path: &Path, requested: &str) -> Result<ImageBytes, RpcError> {
    let invalid = || RpcError::new(ErrorCode::InvalidParams).with("path", requested);
    let path = canonicalize(path).map_err(|_| not_found(requested))?;
    let mime_type = path
        .to_str()
        .and_then(workspace_image_mime)
        .ok_or_else(invalid)?;
    let metadata = path.metadata().map_err(|_| not_found(requested))?;
    if !metadata.is_file() {
        return Err(not_found(requested));
    }
    let too_large = || invalid().with("max_bytes", MAX_IMAGE_BYTES);
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(too_large());
    }
    let file = File::open(path).map_err(|_| not_found(requested))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| not_found(requested))?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(too_large());
    }
    Ok(ImageBytes {
        mime_type: image_mime_from_bytes(&bytes).unwrap_or(mime_type).into(),
        data: bytes,
    })
}

fn is_network_path(path: &str) -> bool {
    let mut chars = path.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('/' | '\\'), Some('/' | '\\'))
    )
}

fn utf8_truncation_end(bytes: &[u8], max_bytes: usize) -> usize {
    if bytes.len() <= max_bytes {
        return bytes.len();
    }
    let mut pos = max_bytes.saturating_sub(1);
    while pos > 0 && max_bytes - pos < 4 && (bytes[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    match std::str::from_utf8(&bytes[pos..max_bytes]) {
        Err(err) if err.valid_up_to() == 0 && err.error_len().is_none() => pos,
        _ => max_bytes,
    }
}

pub fn resolve_readable(
    root: &Path,
    requested: &str,
    access: &HostAccess<'_>,
) -> Result<PathBuf, RpcError> {
    let invalid = || RpcError::new(ErrorCode::InvalidParams).with("path", requested);
    if is_network_path(requested) {
        return Err(invalid());
    }
    let host = Path::new(requested);
    let canonical = match requested.strip_prefix("~/") {
        Some(rest) => canonicalize(access.home.ok_or_else(invalid)?.join(rest))
            .map_err(|_| not_found(requested))?,
        None if requested.starts_with('/') || host.is_absolute() => {
            canonicalize(host).map_err(|_| not_found(requested))?
        }
        None => locate(root, requested)?,
    };
    permitted(root, canonical, requested, access)
}

fn follow(root: &Path, requested: &str, access: &HostAccess<'_>) -> Result<PathBuf, RpcError> {
    permitted(root, locate(root, requested)?, requested, access)
}

fn permitted(
    root: &Path,
    canonical: PathBuf,
    requested: &str,
    access: &HostAccess<'_>,
) -> Result<PathBuf, RpcError> {
    let inside = canonicalize(root).is_ok_and(|root| canonical.starts_with(root));
    if access.refuses(root, &canonical)
        || (!inside && is_network_path(&canonical.to_string_lossy()))
    {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("path", requested));
    }
    Ok(canonical)
}

pub fn resolve(root: &Path, requested: &str) -> Result<PathBuf, RpcError> {
    let canonical = locate(root, requested)?;
    let root = canonicalize(root).map_err(|_| not_found(requested))?;
    if !canonical.starts_with(&root) {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("path", requested));
    }
    Ok(canonical)
}

fn locate(root: &Path, requested: &str) -> Result<PathBuf, RpcError> {
    let relative = Path::new(requested);
    if requested.is_empty()
        || relative.is_absolute()
        || relative.has_root()
        || requested.starts_with('/')
        || requested.starts_with('\\')
        || relative.components().any(|component| {
            matches!(
                component,
                std::path::Component::Prefix(_)
                    | std::path::Component::RootDir
                    | std::path::Component::ParentDir
            )
        })
        || requested.split('/').any(|part| part == "..")
        || requested.split('\\').any(|part| part == "..")
    {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("path", requested));
    }
    canonicalize(root.join(relative)).map_err(|_| not_found(requested))
}

fn not_found(path: &str) -> RpcError {
    RpcError::new(ErrorCode::NotFound)
        .with("kind", "file")
        .with("path", path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_read(root: &Path, requested: &str) -> Result<WorkspaceFileContent, RpcError> {
        read(root, requested, &HostAccess::default())
    }

    fn sandbox() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("README.md"), "# demo\n").unwrap();
        std::fs::create_dir_all(root.join(".agents")).unwrap();
        std::fs::write(root.join(".agents/skill.md"), "skill\n").unwrap();
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::write(root.join("node_modules/skip.js"), "x").unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(root.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        (dir, root)
    }

    #[test]
    fn walk_includes_dotdirs_and_skips_heavy_dirs() {
        let (_dir, root) = sandbox();
        let (paths, capped) = walk_paths(&root);
        let paths: Vec<&str> = paths.iter().map(|(path, _)| path.as_str()).collect();
        assert!(paths.contains(&"src/main.rs"));
        assert!(paths.contains(&"src"));
        assert!(paths.contains(&".agents/skill.md"));
        assert!(!paths.iter().any(|path| path.contains("node_modules")));
        assert!(!paths.iter().any(|path| path.starts_with(".git")));
        assert!(!capped);
    }

    #[test]
    fn fuzzy_prefers_basename_contiguous_and_shorter_paths() {
        let query = "main";
        let name = fuzzy_score(query, "src/main.rs").unwrap();
        let deeper = fuzzy_score(query, "crates/app/src/main.rs").unwrap();
        let scattered = fuzzy_score(query, "src/my_app_in.rs").unwrap();
        let in_dir = fuzzy_score(query, "main/lib.rs").unwrap();
        assert!(name > deeper);
        assert!(deeper > scattered);
        assert!(name > in_dir);
        assert!(fuzzy_score(query, "src/lib.rs").is_none());
        let (files, _) = listed_candidates(vec!["a/b/c.rs".into()], true);
        let dirs: Vec<&str> = files
            .iter()
            .filter(|(_, kind)| *kind == EntryKind::Dir)
            .map(|(path, _)| path.as_str())
            .collect();
        assert_eq!(dirs, vec!["a", "a/b"]);
    }

    #[tokio::test]
    async fn file_search_keeps_the_highest_ranked_unicode_matches_and_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = Git::new(root, None);
        std::fs::create_dir(root.join("中文")).unwrap();
        for path in ["中文/b.md", "中文/a.md", "中文.txt", "中-文.txt"] {
            std::fs::write(root.join(path), "").unwrap();
        }
        let files = search(root, "中文", 3, &git, WorkspaceSearchKind::Files)
            .await
            .unwrap();
        assert!(files.truncated);
        let paths: Vec<_> = files.entries.iter().map(|hit| hit.path.as_str()).collect();
        assert_eq!(paths, ["中文.txt", "中-文.txt", "中文/a.md"]);
        let paths = search(root, "中文", 5, &git, WorkspaceSearchKind::Paths)
            .await
            .unwrap();
        assert!(!paths.truncated);
        assert_eq!(paths.entries[0].path, "中文");
        assert_eq!(paths.entries[0].kind, EntryKind::Dir);
        assert_eq!(paths.entries[4].path, "中文/b.md");
    }

    #[test]
    fn binary_previews_stop_reading_at_the_probe_and_text_keeps_its_utf8_boundary() {
        let mut reader = std::io::Cursor::new(vec![0; MAX_READ_BYTES + 2]);
        let size = 8_000_000_000;
        let content = preview(&mut reader, "archive.bin", size).unwrap();
        assert!(content.binary && content.text.is_empty() && content.truncated);
        assert_eq!(content.size_bytes, size);
        assert_eq!(reader.position(), 8_000);

        let mut text = vec![b'a'; MAX_READ_BYTES + 2];
        text[8_000] = 0;
        text[8_001] = 0xff;
        let mut reader = std::io::Cursor::new(text);
        let content = preview(&mut reader, "large.log", size).unwrap();
        assert!(!content.binary && content.truncated);
        assert!(content.text.contains("\0\u{FFFD}"));
        assert_eq!(reader.position(), MAX_READ_BYTES as u64 + 1);
    }

    #[test]
    fn only_the_first_page_and_one_extra_entry_are_materialized_in_directory_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        std::fs::create_dir(path.join("z-DIR")).unwrap();
        for n in (0..MAX_ENTRIES + 5).rev() {
            File::create(path.join(format!("file-{n:05}.txt"))).unwrap();
        }
        std::fs::write(path.join("A.txt"), "hello").unwrap();
        File::create(path.join("a-B.png")).unwrap();
        let rows = read_entries(path, "sub");
        assert_eq!(rows.len(), MAX_ENTRIES + 1);
        assert_eq!(rows[0].path, "sub/z-DIR");
        assert_eq!(rows[1].path, "sub/a-B.png");
        assert!(rows[1].binary);
        assert_eq!(rows[2].path, "sub/A.txt");
        assert_eq!(rows[2].size_bytes, Some(5));
        assert_eq!(
            rows.last().unwrap().name,
            format!("file-{:05}.txt", MAX_ENTRIES - 3)
        );
    }

    #[test]
    fn reads_text_truncates_large_files_and_flags_binary() {
        let (_dir, root) = sandbox();
        let text = workspace_read(&root, "src/main.rs").unwrap();
        assert_eq!(text.text, "fn main() {}\n");
        assert!(!text.binary);
        assert!(!text.truncated);

        let large = "a".repeat(MAX_READ_BYTES + 128);
        std::fs::write(root.join("large.txt"), &large).unwrap();
        let content = workspace_read(&root, "large.txt").unwrap();
        assert!(!content.binary);
        assert!(content.truncated);
        assert_eq!(content.text.len(), MAX_READ_BYTES);
        assert_eq!(content.size_bytes as usize, large.len());

        let binary = workspace_read(&root, "blob.bin").unwrap();
        assert!(binary.binary);
        assert!(binary.text.is_empty());
    }

    #[test]
    fn refuses_relative_paths_outside_the_workspace() {
        let (_dir, root) = sandbox();
        assert_eq!(
            workspace_read(&root, "").unwrap_err().code,
            ErrorCode::InvalidParams
        );
        assert_eq!(
            workspace_read(&root, "../etc/passwd").unwrap_err().code,
            ErrorCode::InvalidParams
        );
        assert_eq!(
            workspace_read(&root, r"\Windows\win.ini").unwrap_err().code,
            ErrorCode::InvalidParams
        );
        assert_eq!(
            workspace_read(&root, "missing.rs").unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn reads_host_files_outside_the_workspace_but_not_daemon_data() {
        let (_dir, root) = sandbox();
        let host = tempfile::tempdir().unwrap();
        let report = host.path().join("work/report.md");
        std::fs::create_dir_all(report.parent().unwrap()).unwrap();
        std::fs::write(&report, "# Report\n").unwrap();
        let data = host.path().join(".s1code");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("s1.db"), "state").unwrap();
        for path in [
            "worktrees/app/report.md",
            "attachments/notes.md",
            "secrets/key",
        ] {
            let path = data.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "shared").unwrap();
        }
        let access = HostAccess {
            home: Some(host.path()),
            private: Some(&data),
            shared: vec![data.join("worktrees"), data.join("attachments")],
        };
        let requested = report.to_str().unwrap();
        let content = read(&root, requested, &access).unwrap();
        assert_eq!(
            (content.path.as_str(), content.text.as_str()),
            (requested, "# Report\n")
        );
        assert_eq!(
            read(&root, "~/work/report.md", &access).unwrap().text,
            "# Report\n"
        );
        for shared in [
            data.join("worktrees/app/report.md").to_str().unwrap(),
            "~/.s1code/attachments/notes.md",
        ] {
            assert_eq!(read(&root, shared, &access).unwrap().text, "shared");
        }
        for refused in [
            data.join("s1.db").to_str().unwrap(),
            "~/.s1code/s1.db",
            "~/.s1code/secrets/key",
            "~/.s1code/worktrees/../secrets/key",
            "//nas.test/share/a.md",
            r"\\nas.test\share\a.md",
            r"\\?\C:\Windows\win.ini",
        ] {
            assert_eq!(
                read(&root, refused, &access).unwrap_err().code,
                ErrorCode::InvalidParams,
                "{refused}"
            );
        }
        assert_eq!(
            read(&root, "/missing/report.md", &access).unwrap_err().code,
            ErrorCode::NotFound
        );
        let no_home = HostAccess::default();
        assert_eq!(
            read(&root, "~/work/report.md", &no_home).unwrap_err().code,
            ErrorCode::InvalidParams
        );
        assert_eq!(
            read(&root, "src/main.rs", &access).unwrap().text,
            "fn main() {}\n"
        );
    }

    #[test]
    fn bounded_read_trims_at_utf8_character_boundary() {
        let (_dir, root) = sandbox();
        let chinese = "中".repeat(100_000);
        std::fs::write(root.join("large_zh.txt"), &chinese).unwrap();

        let content = workspace_read(&root, "large_zh.txt").unwrap();
        assert!(content.truncated);
        assert!(!content.binary);
        assert_eq!(content.size_bytes, chinese.len() as u64);
        assert!(content.text.len() <= MAX_READ_BYTES);
        assert_eq!(content.text.len() % 3, 0);
        assert!(!content.text.contains('\u{FFFD}'));
        assert!(content.text.chars().all(|ch| ch == '中'));

        let mut emoji_boundary = "a".repeat(MAX_READ_BYTES - 1);
        emoji_boundary.push_str("😀tail");
        std::fs::write(root.join("emoji.txt"), &emoji_boundary).unwrap();

        let emoji_content = workspace_read(&root, "emoji.txt").unwrap();
        assert!(emoji_content.truncated);
        assert!(!emoji_content.binary);
        assert_eq!(emoji_content.text.len(), MAX_READ_BYTES - 1);
        assert!(!emoji_content.text.contains('\u{FFFD}'));
        assert!(emoji_content.text.chars().all(|ch| ch == 'a'));

        let exact = "b".repeat(MAX_READ_BYTES);
        std::fs::write(root.join("exact.txt"), &exact).unwrap();
        let exact_content = workspace_read(&root, "exact.txt").unwrap();
        assert!(!exact_content.truncated);
        assert_eq!(exact_content.text.len(), MAX_READ_BYTES);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_reads_what_its_target_path_would_and_never_daemon_data() {
        use std::os::unix::fs::symlink;
        let (_dir, root) = sandbox();
        let outside = tempfile::tempdir().unwrap();
        let data = outside.path().join(".s1code");
        std::fs::create_dir_all(data.join("secrets")).unwrap();
        std::fs::write(data.join("secrets/key"), "top-secret").unwrap();
        std::fs::write(outside.path().join("notes.txt"), "notes").unwrap();
        symlink(outside.path(), root.join("linked")).unwrap();
        symlink(data.join("secrets/key"), root.join("escape.txt")).unwrap();
        let access = HostAccess {
            private: Some(&data),
            ..HostAccess::default()
        };
        assert_eq!(
            read(&root, "linked/notes.txt", &access).unwrap().text,
            "notes"
        );
        for refused in ["escape.txt", "linked/.s1code/secrets/key"] {
            let err = read(&root, refused, &access).unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidParams, "{refused}");
        }
        assert_eq!(
            resolve(&root, "linked/notes.txt").unwrap_err().code,
            ErrorCode::InvalidParams
        );
    }

    #[test]
    fn a_workspace_kept_in_the_data_directory_opens_its_own_files_only() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("custom/app");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("main.rs"), "fn main() {}").unwrap();
        std::fs::write(data.path().join("settings.json"), "{}").unwrap();
        let access = HostAccess {
            private: Some(data.path()),
            ..HostAccess::default()
        };
        let opened = |path: &str| read(&root, path, &access).unwrap().text;
        assert_eq!(opened("main.rs"), "fn main() {}");
        assert_eq!(
            opened(root.join("main.rs").to_str().unwrap()),
            "fn main() {}"
        );
        assert_eq!(
            read(data.path(), "settings.json", &access)
                .unwrap_err()
                .code,
            ErrorCode::InvalidParams
        );
    }
}
