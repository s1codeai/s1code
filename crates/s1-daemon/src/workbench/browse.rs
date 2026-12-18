use std::cmp::Ordering;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use s1_protocol::workbench::{
    FilesystemBrowseEntry, FilesystemBrowseFailure as Reason, FilesystemBrowseParams,
    FilesystemBrowseResult,
};
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::Semaphore;

use crate::worktree::directory::normalize;

const MAX_PATH_LENGTH: usize = 4096;

fn failure(reason: Reason) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", reason.as_str())
}

fn read_failure(error: io::Error, parent: &Path) -> RpcError {
    let mut failure = failure(Reason::ReadDirectoryFailed)
        .with("parentPath", parent.to_string_lossy().into_owned());
    if error.kind() == ErrorKind::NotFound {
        failure = failure.with("pathMissing", true);
    }
    failure
}

fn resolve_target(path: &str, cwd: Option<&str>, home: Option<&Path>) -> Result<PathBuf, RpcError> {
    if !cfg!(windows)
        && (path.starts_with("\\\\")
            || matches!(path.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':'] | [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]))
    {
        return Err(failure(Reason::WindowsPathUnsupported));
    }
    let expand = |value: &str| {
        let adjusted = value
            .strip_prefix("~\\")
            .map(|suffix| format!("~/{suffix}"));
        s1_provider::expand_home_in(
            adjusted.as_deref().unwrap_or(value),
            home.map(Path::as_os_str),
        )
    };
    let target = if matches!(path, "." | "..")
        || ["./", "../", ".\\", "..\\"]
            .into_iter()
            .any(|prefix| path.starts_with(prefix))
    {
        let cwd = cwd.ok_or_else(|| failure(Reason::CurrentProjectRequired))?;
        expand(cwd).join(path)
    } else {
        expand(path)
    };
    std::path::absolute(&target)
        .map(|path| normalize(&path))
        .map_err(|error| read_failure(error, &target))
}

pub(crate) async fn browse(
    params: FilesystemBrowseParams,
) -> Result<FilesystemBrowseResult, RpcError> {
    let path = params.partial_path.trim();
    if path.is_empty() || path.encode_utf16().count() > MAX_PATH_LENGTH {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "partialPath"));
    }
    if params
        .cwd
        .as_deref()
        .is_some_and(|cwd| cwd.trim().is_empty() || cwd.encode_utf16().count() > MAX_PATH_LENGTH)
    {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "cwd"));
    }
    let home = std::env::home_dir();
    let resolved = resolve_target(path, params.cwd.as_deref(), home.as_deref())?;
    let list_folder = path == "~" || path.ends_with(['/', '\\']);
    let parent = if list_folder {
        resolved.as_path()
    } else {
        resolved.parent().unwrap_or(&resolved)
    };
    let prefix = if list_folder {
        ""
    } else {
        resolved
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
    };
    let entries = match browse_entries(parent, prefix, list_folder || prefix.starts_with('.')).await
    {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => Vec::new(),
        Err(error) => return Err(read_failure(error, parent)),
    };
    Ok(FilesystemBrowseResult {
        parent_path: parent.to_string_lossy().into_owned(),
        entries,
    })
}

async fn browse_entries(
    parent: &Path,
    prefix: &str,
    show_hidden: bool,
) -> io::Result<Vec<FilesystemBrowseEntry>> {
    let mut directory = tokio::fs::read_dir(parent).await?;
    let prefix = prefix.to_lowercase();
    let mut entries = Vec::new();
    while let Some(entry) = directory.next_entry().await? {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.trim_end() != name
            || (!show_hidden && name.starts_with('.'))
            || !name.to_lowercase().starts_with(&prefix)
        {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type().await?;
        let repository = if kind.is_dir() {
            tokio::fs::symlink_metadata(path.join(".git")).await.is_ok()
        } else if kind.is_symlink() {
            let Some(repository) = symlink_repository(path.clone()).await else {
                continue;
            };
            repository
        } else {
            continue;
        };
        entries.push(FilesystemBrowseEntry {
            name,
            full_path: path.to_string_lossy().into_owned(),
            repository,
        });
    }
    let mut keyed: Vec<_> = entries
        .into_iter()
        .map(|entry| (entry.name.to_lowercase(), entry))
        .collect();
    keyed.sort_by(|(left, a), (right, b)| {
        compare_names(left, right).then_with(|| a.name.cmp(&b.name))
    });
    Ok(keyed.into_iter().map(|(_, entry)| entry).collect())
}

fn compare_names(left: &str, right: &str) -> Ordering {
    let (mut left, mut right) = (left.as_bytes(), right.as_bytes());
    while let (Some((&a, rest_a)), Some((&b, rest_b))) = (left.split_first(), right.split_first()) {
        if a.is_ascii_digit() && b.is_ascii_digit() {
            let (digits_a, rest_a) =
                left.split_at(left.iter().take_while(|byte| byte.is_ascii_digit()).count());
            let (digits_b, rest_b) = right.split_at(
                right
                    .iter()
                    .take_while(|byte| byte.is_ascii_digit())
                    .count(),
            );
            let a = &digits_a[digits_a.iter().take_while(|byte| **byte == b'0').count()..];
            let b = &digits_b[digits_b.iter().take_while(|byte| **byte == b'0').count()..];
            let order = a.len().cmp(&b.len()).then_with(|| a.cmp(b));
            if order != Ordering::Equal {
                return order;
            }
            (left, right) = (rest_a, rest_b);
        } else if a != b {
            return a.cmp(&b);
        } else {
            (left, right) = (rest_a, rest_b);
        }
    }
    left.len().cmp(&right.len())
}

async fn symlink_repository(path: PathBuf) -> Option<bool> {
    static PENDING: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(2));
    let permit = PENDING.try_acquire().ok()?;
    let probe = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        path.metadata()
            .ok()?
            .is_dir()
            .then(|| path.join(".git").symlink_metadata().is_ok())
    });
    tokio::time::timeout(Duration::from_secs(1), probe)
        .await
        .ok()?
        .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(path: impl AsRef<Path>) -> FilesystemBrowseParams {
        FilesystemBrowseParams {
            partial_path: path.as_ref().to_string_lossy().into_owned(),
            cwd: None,
        }
    }

    #[tokio::test]
    async fn lists_folders_and_git_markers_with_case_insensitive_prefixes() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        for name in ["zeta10", "Beta", ".config", "alpha", "zeta2"] {
            std::fs::create_dir(base.join(name)).unwrap();
        }
        if !cfg!(windows) {
            std::fs::create_dir(base.join("bad ")).unwrap();
        }
        std::fs::write(base.join("Beta/.git"), "gitdir: elsewhere").unwrap();
        std::fs::write(base.join("before.txt"), "").unwrap();
        let listed = browse(input(format!("{}/", base.display()))).await.unwrap();
        assert_eq!(listed.parent_path, base.to_string_lossy());
        assert_eq!(
            listed
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            [".config", "alpha", "Beta", "zeta2", "zeta10"]
        );
        let matched = browse(input(base.join("BE"))).await.unwrap();
        assert_eq!(
            matched.entries,
            [FilesystemBrowseEntry {
                name: "Beta".into(),
                full_path: base.join("Beta").display().to_string(),
                repository: true,
            }]
        );
        let hidden = browse(input(base.join(".c"))).await.unwrap();
        assert_eq!(hidden.entries[0].name, ".config");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn follows_only_symlinks_to_directories() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        std::fs::create_dir_all(base.join("repository/.git")).unwrap();
        std::fs::write(base.join("file"), "").unwrap();
        for (target, link) in [
            ("repository", "linked-dir"),
            ("file", "linked-file"),
            ("missing", "linked-missing"),
        ] {
            std::os::unix::fs::symlink(target, base.join(link)).unwrap();
        }
        let result = browse(input(base.join("linked"))).await.unwrap();
        assert_eq!(result.entries.len(), 1);
        assert_eq!(result.entries[0].name, "linked-dir");
        assert!(result.entries[0].repository);
    }

    #[tokio::test]
    async fn resolves_home_and_relative_paths_and_reports_missing_folders() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        assert_eq!(
            resolve_target("~/one/../two", None, Some(base)).unwrap(),
            base.join("two")
        );
        let cwd = base.to_str().unwrap();
        assert_eq!(
            resolve_target("./one/../two", Some(cwd), None).unwrap(),
            base.join("two")
        );
        let missing_cwd = browse(input("./dir")).await.unwrap_err();
        assert_eq!(missing_cwd.params["reason"], "current_project_required");
        if !cfg!(windows) {
            let windows = browse(input("C:\\Users")).await.unwrap_err();
            assert_eq!(windows.params["reason"], "windows_path_unsupported");
        }
        let missing = browse(input(format!("{}/missing/", base.display())))
            .await
            .unwrap_err();
        assert_eq!(missing.params["reason"], "read_directory_failed");
        assert_eq!(missing.params["pathMissing"], true);
    }
}
