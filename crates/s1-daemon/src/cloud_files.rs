use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use s1_protocol::ids::ThreadId;
use s1_protocol::platform::canonicalize;

use crate::atomic_file::parent_directory;
use crate::store::{Store, StoreResult};

pub(crate) fn root(home: &Path) -> Option<PathBuf> {
    crate::engine::configured_home(home).map(|home| home.join("cloud-files"))
}

fn dir(home: &Path, thread: &ThreadId) -> Option<PathBuf> {
    root(home).map(|root| root.join(thread.as_str()))
}

pub(crate) fn is_absolute(path: &str) -> bool {
    path.starts_with(['/', '\\']) || path.as_bytes().get(1) == Some(&b':')
}

fn below(path: &str) -> Option<PathBuf> {
    let mut place = PathBuf::new();
    for (at, part) in path.split(['/', '\\']).enumerate() {
        let part = match part.strip_suffix(':') {
            Some(drive) if at == 0 => drive,
            _ => part,
        };
        match part {
            "" | "." => {}
            "~" if at == 0 => {}
            ".." => return None,
            part if part.contains([':', '\0']) => return None,
            part => place.push(part),
        }
    }
    (!place.as_os_str().is_empty()).then_some(place)
}

pub(crate) fn keep(home: &Path, thread: &ThreadId, path: &str, bytes: &[u8]) -> io::Result<()> {
    let Some(dir) = dir(home, thread) else {
        return Ok(());
    };
    let copy = dir.join(below(path).ok_or(io::ErrorKind::InvalidFilename)?);
    std::fs::create_dir_all(parent_directory(&copy))?;
    std::fs::write(copy, bytes)
}

pub(crate) fn kept(home: &Path, thread: &ThreadId) -> Option<PathBuf> {
    dir(home, thread).filter(|dir| dir.is_dir())
}

pub(crate) fn find(home: &Path, thread: &ThreadId, path: &str) -> Option<PathBuf> {
    let dir = kept(home, thread)?;
    let place = below(path)?;
    let exact = dir.join(&place);
    let copy = if exact.is_file() {
        exact
    } else if is_absolute(path) {
        return None;
    } else {
        newest_ending_with(&dir, &place)?
    };
    canonicalize(copy).ok()
}

fn newest_ending_with(dir: &Path, place: &Path) -> Option<PathBuf> {
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                folders.push(path);
            } else if path.ends_with(place) {
                let at = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if newest.as_ref().is_none_or(|(newer, _)| at > *newer) {
                    newest = Some((at, path));
                }
            }
        }
    }
    newest.map(|(_, path)| path)
}

pub(crate) fn drop_orphans(home: &Path, store: &Store) -> StoreResult<()> {
    let folders = root(home).and_then(|root| std::fs::read_dir(root).ok());
    for entry in folders.into_iter().flatten().flatten() {
        let thread = ThreadId::from_raw(entry.file_name().to_string_lossy());
        if store.has_thread(&thread)? {
            continue;
        }
        if let Err(error) = std::fs::remove_dir_all(entry.path()) {
            tracing::warn!(%thread, %error, "copies of cloud files could not be removed");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(home: &Path, thread: &ThreadId, path: &str) -> Option<String> {
        find(home, thread, path).map(|copy| std::fs::read_to_string(copy).unwrap())
    }

    #[test]
    fn copies_keep_the_paths_of_either_kind_of_machine() {
        let home = tempfile::tempdir().unwrap();
        let (home, thread) = (home.path(), ThreadId::from_raw("thr_1"));
        assert_eq!(kept(home, &thread), None);
        for (path, text) in [
            ("/workspace/repo/docs/plan.md", "linux"),
            (r"C:\Users\cloud\plan.html", "windows"),
        ] {
            keep(home, &thread, path, text.as_bytes()).unwrap();
            assert_eq!(opened(home, &thread, path).as_deref(), Some(text));
        }
        assert_eq!(
            opened(home, &thread, "docs/plan.md").as_deref(),
            Some("linux")
        );
        assert_eq!(opened(home, &thread, "/docs/plan.md"), None);
        assert_eq!(opened(home, &thread, "plan"), None);
    }

    #[test]
    fn a_path_cannot_leave_the_folder_of_its_chat() {
        let home = tempfile::tempdir().unwrap();
        let (home, thread) = (home.path(), ThreadId::from_raw("thr_1"));
        for path in ["/a/../../thr_2/x", "", "/", "a/b:c", "a\0b"] {
            assert!(keep(home, &thread, path, b"x").is_err(), "{path:?}");
        }
        assert_eq!(kept(home, &thread), None);
    }
}
