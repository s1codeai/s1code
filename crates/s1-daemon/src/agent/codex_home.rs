use s1_protocol::platform::canonicalize;

use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;

fn create_symlink(target: &Path, link: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }
}

const SHARED_DIRECTORIES: &[&str] = &[
    "sessions",
    "archived_sessions",
    "sqlite",
    "shell_snapshots",
    "worktrees",
    "skills",
    "plugins",
    "cache",
    "logs",
    "mcp-oauth-locks",
    "thread-writer-locks",
];

fn private(name: &str) -> bool {
    matches!(name, "auth.json" | "auth.lock" | "models_cache.json")
        || name
            .strip_prefix("models_cache.")
            .and_then(|suffix| suffix.strip_suffix(".json"))
            .is_some_and(|origin| !origin.is_empty() && !origin.contains('.'))
}

fn conflict(path: &Path) -> Error {
    Error::new(ErrorKind::AlreadyExists, path.display().to_string())
}

pub fn prepare(shared: &Path, shadow: &Path) -> Result<()> {
    fs::create_dir_all(shared)?;
    fs::create_dir_all(shadow)?;
    let shared = canonicalize(shared)?;
    let shadow = canonicalize(shadow)?;
    if shared.starts_with(&shadow) || shadow.starts_with(&shared) {
        return Err(conflict(&shadow));
    }
    for entry in fs::read_dir(&shadow)? {
        let entry = entry?;
        if private(&entry.file_name().to_string_lossy()) && entry.file_type()?.is_symlink() {
            if entry.file_name() == "auth.json" {
                return Err(conflict(&entry.path()));
            }
            fs::remove_file(entry.path())?;
        }
    }
    for directory in SHARED_DIRECTORIES {
        fs::create_dir_all(shared.join(directory))?;
    }
    for entry in fs::read_dir(&shared)? {
        let name = entry?.file_name();
        let name_text = name.to_string_lossy();
        if private(&name_text)
            || matches!(name_text.as_ref(), "log" | "memories" | "tmp" | ".DS_Store")
        {
            continue;
        }
        let target = shared.join(&name);
        let link = shadow.join(&name);
        match create_symlink(&target, &link) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                if fs::read_link(&link).is_ok_and(|existing| {
                    shadow.join(&existing) == target
                        || canonicalize(&link).is_ok_and(|resolved| resolved == target)
                }) {
                    continue;
                }
                return Err(conflict(&link));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_session_and_config_but_never_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("shared");
        let shadow = dir.path().join("shadow");
        fs::create_dir(&shared).unwrap();
        fs::write(shared.join("auth.json"), "main").unwrap();
        fs::write(shared.join("config.toml"), "shared config").unwrap();
        prepare(&shared, &shadow).unwrap();
        assert!(!shadow.join("auth.json").exists());
        fs::write(shadow.join("auth.json"), "secondary").unwrap();
        prepare(&shared, &shadow).unwrap();
        assert_eq!(
            fs::read_to_string(shadow.join("config.toml")).unwrap(),
            "shared config"
        );
        assert_eq!(
            fs::read_to_string(shared.join("auth.json")).unwrap(),
            "main"
        );
        assert_eq!(
            fs::read_to_string(shadow.join("auth.json")).unwrap(),
            "secondary"
        );
        assert!(shadow.join("sessions").is_dir());
        assert!(prepare(&shared, &shared).is_err());
    }
}
