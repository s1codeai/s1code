use std::path::{Path, PathBuf};

use s1_protocol::ops::{WorkspaceFile, WorkspaceFileContent, WorkspaceFileList};
use s1_protocol::error::RpcError;
use s1_protocol::ErrorCode;

const MAX_FILES: usize = 4_000;
const MAX_DEPTH: usize = 12;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_READ_BYTES: usize = 256 * 1024;

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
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
        if name.starts_with('.') && depth == 0 && name != ".github" {
            continue;
        }
        let path = entry.path();
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if metadata.is_dir() {
            if SKIP_DIRS.contains(&name.as_ref()) {
                continue;
            }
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
            binary: size > MAX_FILE_BYTES,
        });
        if files.len() > MAX_FILES {
            return Ok(());
        }
    }
    Ok(())
}

pub fn read(root: &Path, requested: &str) -> Result<WorkspaceFileContent, RpcError> {
    let path = resolve(root, requested)?;
    let metadata = std::fs::metadata(&path).map_err(|_| not_found(requested))?;
    if !metadata.is_file() {
        return Err(not_found(requested));
    }
    let size = metadata.len();
    let bytes = std::fs::read(&path).map_err(|_| not_found(requested))?;
    let binary = bytes.iter().take(8_000).any(|byte| *byte == 0);
    let truncated = bytes.len() > MAX_READ_BYTES || size > MAX_FILE_BYTES;
    let slice = &bytes[..bytes.len().min(MAX_READ_BYTES)];
    let text = if binary {
        String::new()
    } else {
        String::from_utf8_lossy(slice).into_owned()
    };
    Ok(WorkspaceFileContent {
        path: requested.to_owned(),
        text,
        size_bytes: size,
        binary,
        truncated,
    })
}

fn resolve(root: &Path, requested: &str) -> Result<PathBuf, RpcError> {
    let relative = Path::new(requested);
    if relative.is_absolute() || requested.split('/').any(|part| part == "..") {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("path", requested));
    }
    let joined = root.join(relative);
    let canonical = std::fs::canonicalize(&joined).map_err(|_| not_found(requested))?;
    let root = std::fs::canonicalize(root).map_err(|_| not_found(requested))?;
    if !canonical.starts_with(&root) {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("path", requested));
    }
    Ok(canonical)
}

fn not_found(path: &str) -> RpcError {
    RpcError::new(ErrorCode::NotFound).with("kind", "file").with("path", path)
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
        assert!(read(&root, "../etc/passwd").is_err());
        assert!(read(&root, "/etc/passwd").is_err());
        assert!(read(&root, "missing.rs").is_err());
    }
}
