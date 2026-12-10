use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use s1_protocol::{ErrorCode, RpcError};

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub(crate) enum DirectoryError {
    #[error("worktree directory must be absolute")]
    NotAbsolute,
    #[error("worktree directory cannot be a filesystem root")]
    FilesystemRoot,
    #[error("worktree directory could not be resolved")]
    Unavailable,
}

impl From<DirectoryError> for RpcError {
    fn from(error: DirectoryError) -> Self {
        let reason = match error {
            DirectoryError::NotAbsolute => "not_absolute",
            DirectoryError::FilesystemRoot => "filesystem_root",
            DirectoryError::Unavailable => "unavailable",
        };
        Self::new(ErrorCode::InvalidParams)
            .with("field", "worktreesDirectory")
            .with("reason", reason)
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

pub(crate) fn exists_or_inaccessible(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

pub(crate) fn available_target(path: &Path) -> bool {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_dir() => path
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_none()),
        Err(error) => error.kind() == ErrorKind::NotFound,
        _ => false,
    }
}

pub(crate) fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(text) = path.to_str() {
            if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{unc}"));
            }
            if let Some(drive) = text.strip_prefix(r"\\?\") {
                return PathBuf::from(drive);
            }
        }
    }
    path
}

pub(crate) fn real_location(path: &Path) -> Option<PathBuf> {
    let mut ancestor = path;
    let mut missing = Vec::new();
    loop {
        match std::fs::canonicalize(ancestor) {
            Ok(mut real) => {
                if !real.is_dir() {
                    return None;
                }
                real.extend(missing.into_iter().rev());
                return Some(strip_verbatim_prefix(real));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                if std::fs::symlink_metadata(ancestor).is_ok() {
                    return None;
                }
                missing.push(ancestor.file_name()?);
                ancestor = ancestor.parent()?;
            }
            Err(_) => return None,
        }
    }
}

fn checked_root(path: PathBuf) -> Result<PathBuf, DirectoryError> {
    if !path.is_absolute() {
        return Err(DirectoryError::NotAbsolute);
    }
    let real = real_location(&path).ok_or(DirectoryError::Unavailable)?;
    if real.parent().is_none() {
        return Err(DirectoryError::FilesystemRoot);
    }
    Ok(real)
}

pub(crate) fn resolve(setting: &str, default: &Path) -> Result<PathBuf, DirectoryError> {
    let path = if setting.is_empty() {
        default.to_owned()
    } else if let Some(relative) = setting.strip_prefix("~/") {
        let home = std::env::home_dir().ok_or(DirectoryError::NotAbsolute)?;
        home.join(relative.trim_start_matches('/'))
    } else {
        PathBuf::from(setting)
    };
    if setting.chars().any(char::is_control) {
        return Err(DirectoryError::Unavailable);
    }
    checked_root(path)
}

pub(crate) fn managed_location(path: &Path, root: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || normalize(path).as_os_str() != path.as_os_str() {
        return None;
    }
    let real = real_location(path)?;
    let relative = real.strip_prefix(root).ok()?;
    (root.parent().is_some() && relative.components().count() == 2).then_some(real)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_parent_component_uses_the_symlink_target_parent() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("remote/child");
        std::fs::create_dir_all(&target).unwrap();
        std::os::unix::fs::symlink(&target, temp.path().join("link")).unwrap();
        let value = temp.path().join("link/../worktrees");
        let expected = temp
            .path()
            .join("remote")
            .canonicalize()
            .unwrap()
            .join("worktrees");
        assert_eq!(
            resolve(value.to_str().unwrap(), Path::new("")).unwrap(),
            expected
        );
    }

    #[test]
    fn validates_managed_paths_after_resolving_the_nearest_existing_ancestor() {
        let temp = tempfile::tempdir().unwrap();
        let actual = temp.path().join("actual");
        std::fs::create_dir(&actual).unwrap();
        let alias = temp.path().join("alias");
        std::os::unix::fs::symlink(&actual, &alias).unwrap();
        let root = resolve(alias.to_str().unwrap(), Path::new("")).unwrap();
        assert_eq!(root, std::fs::canonicalize(&actual).unwrap());

        let expected = root.join("repository/branch");
        assert_eq!(
            managed_location(&alias.join("repository/branch"), &root),
            Some(expected)
        );
        for path in [
            alias.join("repository"),
            alias.join("repository/branch/nested"),
            alias.join("repository/branch/../other"),
            temp.path().join("outside/branch"),
        ] {
            assert_eq!(managed_location(&path, &root), None, "{path:?}");
        }
        std::os::unix::fs::symlink(temp.path(), actual.join("outside")).unwrap();
        assert_eq!(managed_location(&alias.join("outside/branch"), &root), None);
        assert_eq!(
            managed_location(Path::new("/tmp/repo"), Path::new("/")),
            None
        );
    }
}
