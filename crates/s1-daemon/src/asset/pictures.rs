use std::collections::{HashMap, HashSet};
use std::fs::{DirBuilder, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use s1_protocol::platform::canonicalize;
use s1_protocol::{ErrorCode, RpcError};

use crate::atomic_file::write_atomic;
use crate::engine::blocking;
use crate::sync::LockExt;

const REMEMBERED_REFUSALS: usize = 1000;

pub(super) struct Pictures {
    folder: &'static str,
    limit: u64,
    making: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    refused: Mutex<HashSet<String>>,
}

pub(super) enum NotMade {
    Never(RpcError),
    Now(RpcError),
}

fn create(folder: &Path) -> io::Result<PathBuf> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.recursive(true).create(folder)?;
    canonicalize(folder)
}

fn used(path: &Path) -> bool {
    File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .is_ok()
}

fn prune(folder: &Path, limit: u64) -> io::Result<()> {
    let mut pictures = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            pictures.push((metadata.modified()?, metadata.len(), entry.path()));
        }
    }
    pictures.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    for (_, size, path) in pictures {
        total += size;
        if total > limit {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn save(path: &Path, picture: &[u8], limit: u64) -> io::Result<()> {
    write_atomic(path, |file| file.write_all(picture))?;
    if let Some(folder) = path.parent()
        && let Err(error) = prune(folder, limit)
    {
        tracing::warn!(%error, "could not clear old pictures");
    }
    Ok(())
}

impl Pictures {
    pub fn new(folder: &'static str, limit: u64) -> Self {
        Self {
            folder,
            limit,
            making: Mutex::default(),
            refused: Mutex::default(),
        }
    }

    pub async fn kept(
        &self,
        home: &Path,
        name: &str,
        make: impl Future<Output = Result<Vec<u8>, NotMade>>,
    ) -> Result<PathBuf, RpcError> {
        let path = create(&home.join(self.folder))
            .map_err(RpcError::internal)?
            .join(name);
        if used(&path) {
            return Ok(path);
        }
        let turn = self
            .making
            .locked()
            .entry(name.to_owned())
            .or_default()
            .clone();
        let _turn = turn.lock().await;
        let made = self.make(&path, name, make).await;
        self.making.locked().remove(name);
        made.map(|()| path)
    }

    async fn make(
        &self,
        path: &Path,
        name: &str,
        make: impl Future<Output = Result<Vec<u8>, NotMade>>,
    ) -> Result<(), RpcError> {
        if used(path) {
            return Ok(());
        }
        if self.refused.locked().contains(name) {
            return Err(ErrorCode::NotFound.into());
        }
        let picture = match make.await {
            Ok(picture) => picture,
            Err(NotMade::Now(error)) => return Err(error),
            Err(NotMade::Never(error)) => {
                self.refuse(name);
                return Err(error);
            }
        };
        let (path, limit) = (path.to_owned(), self.limit);
        blocking(move || save(&path, &picture, limit))
            .await?
            .map_err(RpcError::internal)
    }

    fn refuse(&self, name: &str) {
        let mut refused = self.refused.locked();
        if refused.len() >= REMEMBERED_REFUSALS {
            refused.clear();
        }
        refused.insert(name.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_full_folder_drops_the_pictures_that_were_not_used_for_longest() {
        let home = tempfile::tempdir().unwrap();
        let folder = create(&home.path().join("covers")).unwrap();
        let now = SystemTime::now();
        for (name, age) in [("old", 30), ("older", 40), ("new", 10)] {
            let path = folder.join(name);
            std::fs::write(&path, [0; 10]).unwrap();
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(now - Duration::from_secs(age))
                .unwrap();
        }
        assert!(used(&folder.join("older")));
        prune(&folder, 20).unwrap();
        assert!(folder.join("older").exists());
        assert!(folder.join("new").exists());
        assert!(!folder.join("old").exists());
        assert!(!used(&folder.join("old")));
    }

    #[tokio::test]
    async fn a_picture_is_made_once_and_a_refusal_is_remembered() {
        let home = tempfile::tempdir().unwrap();
        let pictures = Pictures::new("sources", 15);
        let made = Cell::new(0);
        let ask = async |name: &str, answer: Result<Vec<u8>, NotMade>| {
            let make = async {
                made.set(made.get() + 1);
                answer
            };
            pictures.kept(home.path(), name, make).await
        };
        let first = ask("a", Ok(vec![1; 10])).await.unwrap();
        assert_eq!(ask("a", Ok(vec![2; 10])).await.unwrap(), first);
        assert_eq!(std::fs::read(&first).unwrap(), [1; 10]);
        assert_eq!(made.get(), 1);

        let never = || Err(NotMade::Never(ErrorCode::NotFound.into()));
        let offline = || Err(NotMade::Now(ErrorCode::NotFound.into()));
        for (name, answer, tries) in [("b", never as fn() -> _, 1), ("c", offline as fn() -> _, 2)]
        {
            made.set(0);
            for _ in 0..2 {
                assert!(ask(name, answer()).await.is_err());
            }
            assert_eq!(made.get(), tries, "{name}");
        }

        std::fs::File::options()
            .write(true)
            .open(&first)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        ask("d", Ok(vec![3; 10])).await.unwrap();
        assert!(!first.exists(), "15 bytes hold only the newest");
    }
}
