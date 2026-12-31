use std::path::{Path, PathBuf};

use s1_protocol::ids::ThreadId;
use s1_protocol::model::{ProjectSummary, Timestamp};
use s1_protocol::{ErrorCode, RpcError};
use time::OffsetDateTime;
use time::macros::format_description;

use crate::store::{Store, StoreError};

pub const PROJECT_NAME: &str = "No workspace";
const SLUG_WORDS: usize = 5;
const SLUG_CHARS: usize = 48;
const ID_TAIL: usize = 8;

#[derive(Debug, thiserror::Error)]
pub enum ScratchError {
    #[error("the scratch folder {} is inside the Git checkout {}", .root.display(), .repository.display())]
    InsideCheckout { root: PathBuf, repository: PathBuf },
    #[error("no free scratch folder name under {}", .0.display())]
    NoFolder(PathBuf),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<ScratchError> for RpcError {
    fn from(err: ScratchError) -> Self {
        match err {
            ScratchError::InsideCheckout { root, repository } => {
                RpcError::new(ErrorCode::ScratchInsideCheckout)
                    .with("path", root.display().to_string())
                    .with("repository", repository.display().to_string())
            }
            ScratchError::Store(err) => err.into(),
            other @ (ScratchError::NoFolder(_) | ScratchError::Io(_)) => RpcError::internal(other),
        }
    }
}

pub fn root(home: &Path) -> PathBuf {
    crate::engine::configured_home(home).map_or_else(
        || std::env::temp_dir().join("s1code-scratch"),
        |home| home.join("scratch"),
    )
}

pub struct Ensured {
    pub project: ProjectSummary,
    pub changed: bool,
}

pub async fn ensure_project(
    store: &Store,
    home: &Path,
    at: Timestamp,
) -> Result<Ensured, ScratchError> {
    let root = root(home);
    tokio::fs::create_dir_all(&root).await?;
    if let Some(repository) = enclosing_checkout(&root).await {
        return Err(ScratchError::InsideCheckout { root, repository });
    }
    let (project, changed) =
        store.ensure_scratch_project(&root.to_string_lossy(), PROJECT_NAME, at)?;
    Ok(Ensured { project, changed })
}

async fn enclosing_checkout(root: &Path) -> Option<PathBuf> {
    for dir in root.ancestors() {
        if tokio::fs::try_exists(dir.join(".git"))
            .await
            .unwrap_or(false)
        {
            return Some(dir.to_owned());
        }
    }
    None
}

pub fn slug(text: &str) -> String {
    let lowered = text.to_lowercase();
    let words: Vec<&str> = lowered
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(SLUG_WORDS)
        .collect();
    let joined = words.join("-");
    let cut: String = joined.chars().take(SLUG_CHARS).collect();
    cut.trim_end_matches('-').to_owned()
}

fn day(at: Timestamp) -> String {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1_000_000)
        .ok()
        .and_then(|time| {
            time.format(format_description!("[year]-[month]-[day]"))
                .ok()
        })
        .unwrap_or_default()
}

fn folder_names(seed: &str, thread: &ThreadId, at: Timestamp) -> Vec<String> {
    let date = day(at);
    let slug = slug(seed);
    let id: String = thread
        .as_str()
        .strip_prefix(ThreadId::PREFIX)
        .unwrap_or(thread.as_str())
        .to_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let tail: String = id
        .chars()
        .skip(id.chars().count().saturating_sub(ID_TAIL))
        .collect();
    let name = |part: &str| {
        [date.as_str(), slug.as_str(), part]
            .into_iter()
            .filter(|segment| !segment.is_empty())
            .collect::<Vec<_>>()
            .join("-")
    };
    vec![
        name(&tail),
        name(&id),
        name(&format!(
            "{id}-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        )),
    ]
}

pub async fn thread_folder(
    root: &Path,
    seed: &str,
    thread: &ThreadId,
    at: Timestamp,
) -> Result<PathBuf, ScratchError> {
    tokio::fs::create_dir_all(root).await?;
    for name in folder_names(seed, thread, at) {
        let folder = root.join(name);
        match tokio::fs::create_dir(&folder).await {
            Ok(()) => return Ok(folder),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Err(ScratchError::NoFolder(root.to_path_buf()))
}

pub(crate) fn incoming_folder(
    root: &Path,
    seed: &str,
    thread: &ThreadId,
    at: Timestamp,
) -> std::io::Result<tempfile::TempDir> {
    let names = folder_names(seed, thread, at);
    let prefix = names.first().ok_or(std::io::ErrorKind::InvalidInput)?;
    tempfile::Builder::new()
        .prefix(&format!("{prefix}-"))
        .tempdir_in(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_carry_the_date_and_the_thread() {
        assert_eq!(
            slug("Fix the Login bug, then ship it today"),
            "fix-the-login-bug-then"
        );
        assert_eq!(slug("!!!"), "");
        let thread = ThreadId::from_raw("thr_0123456789ABCDEF");
        let names = folder_names("Hello there", &thread, 1_796_256_000_000);
        assert_eq!(names[0], "2026-12-03-hello-there-89abcdef");
        assert_eq!(names[1], "2026-12-03-hello-there-0123456789abcdef");
        assert_eq!(
            folder_names("", &thread, 1_796_256_000_000)[0],
            "2026-12-03-89abcdef"
        );
    }

    #[tokio::test]
    async fn a_taken_name_falls_back_to_the_full_id() {
        let dir = tempfile::tempdir().unwrap();
        let thread = ThreadId::from_raw("thr_0123456789ABCDEF");
        let first = thread_folder(dir.path(), "same", &thread, 0).await.unwrap();
        let second = thread_folder(dir.path(), "same", &thread, 0).await.unwrap();
        assert_ne!(first, second);
        assert!(second.ends_with("1970-01-01-same-0123456789abcdef"));
    }

    #[tokio::test]
    async fn a_root_inside_a_checkout_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let store = Store::open_in_memory().unwrap();
        let err = ensure_project(&store, &dir.path().join("home"), 1)
            .await
            .err()
            .unwrap();
        let err = RpcError::from(err);
        assert_eq!(err.code, ErrorCode::ScratchInsideCheckout);
        assert_eq!(
            err.params["repository"],
            dir.path().display().to_string().as_str()
        );
        assert!(store.projects().unwrap().is_empty());
    }
}
