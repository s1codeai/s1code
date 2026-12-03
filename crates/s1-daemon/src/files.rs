use std::io::Read;
use std::path::{Component, Path, PathBuf};

use s1_protocol::ErrorCode;
use s1_protocol::error::RpcError;
use s1_protocol::ops::{WorkspaceFile, WorkspaceFileContent, WorkspaceFileList};

const MAX_FILES: usize = 4_000;
const MAX_DEPTH: usize = 12;
const MAX_READ_BYTES: usize = 256 * 1024;

const SKIP_NAMES: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".DS_Store",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "vendor",
];

pub fn list(root: &Path) -> Result<WorkspaceFileList, RpcError> {
    let mut files = Vec::new();
    walk(root, root, 0, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let truncated = files.len() > MAX_FILES;
    files.truncate(MAX_FILES);
    Ok(WorkspaceFileList {
        root: root.display().to_string(),
        files,
        truncated,
    })
}

fn walk(
    root: &Path,
    dir: &Path,
    depth: usize,
    files: &mut Vec<WorkspaceFile>,
) -> Result<(), RpcError> {
    if depth > MAX_DEPTH || files.len() > MAX_FILES {
        return Ok(());
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if SKIP_NAMES.contains(&name.as_ref()) {
            continue;
        }
        let path = entry.path();
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if metadata.is_dir() {
            walk(root, &path, depth + 1, files)?;
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        let relative = match path.strip_prefix(root) {
            Ok(relative) => relative,
            Err(_) => continue,
        };
        let size = metadata.len();
        files.push(WorkspaceFile {
            path: relative.to_string_lossy().replace('\\', "/"),
            size_bytes: Some(size),
            binary: false,
        });
        if files.len() > MAX_FILES {
            return Ok(());
        }
    }
    Ok(())
}

pub fn read(root: &Path, requested: &str) -> Result<WorkspaceFileContent, RpcError> {
    let path = resolve(root, requested)?;
    let file = std::fs::File::open(&path).map_err(|_| not_found(requested))?;
    let metadata = file.metadata().map_err(|_| not_found(requested))?;
    if !metadata.is_file() {
        return Err(not_found(requested));
    }
    let size = metadata.len();
    let mut bytes = Vec::with_capacity(size.min(MAX_READ_BYTES as u64) as usize + 1);
    file.take((MAX_READ_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| not_found(requested))?;
    let binary = bytes.iter().take(8_000).any(|byte| *byte == 0);
    let truncated = bytes.len() > MAX_READ_BYTES;
    let end = if binary {
        bytes.len().min(MAX_READ_BYTES)
    } else {
        utf8_truncation_end(&bytes, MAX_READ_BYTES)
    };
    let text = if binary {
        String::new()
    } else {
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    };
    Ok(WorkspaceFileContent {
        path: requested.to_owned(),
        text,
        size_bytes: size,
        binary,
        truncated,
    })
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

fn invalid_path(requested: &str) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("path", requested)
}

fn resolve(root: &Path, requested: &str) -> Result<PathBuf, RpcError> {
    let relative = Path::new(requested);
    if relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(invalid_path(requested));
    }
    let joined = root.join(relative);
    let canonical = std::fs::canonicalize(&joined).map_err(|_| not_found(requested))?;
    let root = std::fs::canonicalize(root).map_err(|_| not_found(requested))?;
    if !canonical.starts_with(&root) {
        return Err(invalid_path(requested));
    }
    Ok(canonical)
}

fn not_found(path: &str) -> RpcError {
    RpcError::new(ErrorCode::NotFound)
        .with("kind", "file")
        .with("path", path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("README.md"), "# demo\n").unwrap();
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::write(root.join("node_modules/skip.js"), "x").unwrap();
        std::fs::write(root.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        (dir, root)
    }

    #[test]
    fn lists_tracked_files_and_skips_heavy_directories() {
        let (_dir, root) = sandbox();
        let list = list(&root).unwrap();
        let paths: Vec<&str> = list.files.iter().map(|file| file.path.as_str()).collect();
        assert!(paths.contains(&"src/main.rs"));
        assert!(paths.contains(&"README.md"));
        assert!(!paths.iter().any(|path| path.contains("node_modules")));
        assert!(!list.truncated);
    }

    #[test]
    fn reads_text_and_flags_binary_files() {
        let (_dir, root) = sandbox();
        let text = read(&root, "src/main.rs").unwrap();
        assert_eq!(text.text, "fn main() {}\n");
        assert!(!text.binary);
        let binary = read(&root, "blob.bin").unwrap();
        assert!(binary.binary);
        assert!(binary.text.is_empty());
    }

    #[test]
    fn refuses_paths_outside_the_workspace() {
        let (_dir, root) = sandbox();
        assert_eq!(
            read(&root, "../etc/passwd").unwrap_err().code,
            ErrorCode::InvalidParams
        );
        assert_eq!(
            read(&root, "src/../../etc/passwd").unwrap_err().code,
            ErrorCode::InvalidParams
        );
        assert_eq!(
            read(&root, "/etc/passwd").unwrap_err().code,
            ErrorCode::InvalidParams
        );
        assert_eq!(
            read(&root, "missing.rs").unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn lists_root_dotfiles_and_skips_noise_at_every_depth() {
        let (_dir, root) = sandbox();
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        std::fs::create_dir_all(root.join(".agents")).unwrap();
        std::fs::write(root.join(".agents/note.md"), "# note\n").unwrap();
        std::fs::create_dir_all(root.join(".cargo")).unwrap();
        std::fs::write(root.join(".cargo/config.toml"), "[build]\n").unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(root.join(".DS_Store"), "noise").unwrap();
        std::fs::write(root.join("src/.DS_Store"), "nested-noise").unwrap();
        std::fs::create_dir_all(root.join("src/vendor")).unwrap();
        std::fs::write(root.join("src/vendor/dep.js"), "x").unwrap();

        let listed = list(&root).unwrap();
        let paths: Vec<&str> = listed.files.iter().map(|file| file.path.as_str()).collect();
        assert!(paths.contains(&".gitignore"));
        assert!(paths.contains(&".agents/note.md"));
        assert!(paths.contains(&".cargo/config.toml"));
        assert!(!paths.iter().any(|path| path.starts_with(".git/")));
        assert!(!paths.iter().any(|path| path.ends_with(".DS_Store")));
        assert!(!paths.iter().any(|path| path.contains("vendor/")));
    }

    #[test]
    fn large_text_file_is_not_marked_binary_in_list() {
        let (_dir, root) = sandbox();
        let large = "package = \"demo\"\n".repeat(40_000);
        assert!(large.len() > 512 * 1024);
        std::fs::write(root.join("Cargo.lock"), &large).unwrap();

        let listed = list(&root).unwrap();
        let entry = listed
            .files
            .iter()
            .find(|file| file.path == "Cargo.lock")
            .expect("Cargo.lock listed");
        assert!(!entry.binary);
        assert_eq!(entry.size_bytes, Some(large.len() as u64));
    }

    #[test]
    fn bounded_read_trims_at_utf8_character_boundary() {
        let (_dir, root) = sandbox();
        let chinese = "中".repeat(100_000);
        std::fs::write(root.join("large_zh.txt"), &chinese).unwrap();

        let content = read(&root, "large_zh.txt").unwrap();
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

        let emoji_content = read(&root, "emoji.txt").unwrap();
        assert!(emoji_content.truncated);
        assert!(!emoji_content.binary);
        assert_eq!(emoji_content.text.len(), MAX_READ_BYTES - 1);
        assert!(!emoji_content.text.contains('\u{FFFD}'));
        assert!(emoji_content.text.chars().all(|ch| ch == 'a'));

        let exact = "b".repeat(MAX_READ_BYTES);
        std::fs::write(root.join("exact.txt"), &exact).unwrap();
        let exact_content = read(&root, "exact.txt").unwrap();
        assert!(!exact_content.truncated);
        assert_eq!(exact_content.text.len(), MAX_READ_BYTES);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_escaping_workspace_root() {
        let (_dir, root) = sandbox();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        std::fs::write(&secret, "top-secret").unwrap();
        std::os::unix::fs::symlink(&secret, root.join("escape.txt")).unwrap();

        let err = read(&root, "escape.txt").unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams);
    }
}
