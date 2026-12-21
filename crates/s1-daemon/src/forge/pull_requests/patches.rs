use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};

use s1_client_core::read_cache::ReadCache;
use sha2::{Digest, Sha256};
use tokio::time::Instant;

use super::Repository;
use crate::forge::GitHubHost;

const COUNT: usize = 8;
const BUDGET: usize = 64 * 1024 * 1024;

type Key = (GitHubHost, String, String, NonZeroU32, String);

pub(in crate::forge) struct Patches {
    started: Instant,
    entries: Mutex<ReadCache<Key, Arc<str>>>,
}

impl Default for Patches {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            entries: Mutex::new(ReadCache::new(COUNT, BUDGET)),
        }
    }
}

pub(super) fn tag(patch: &str) -> String {
    let digest = Sha256::digest(patch.as_bytes());
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn key(repo: &Repository, number: NonZeroU32, tag: &str) -> Key {
    (
        repo.host.clone(),
        repo.owner.clone(),
        repo.name.clone(),
        number,
        tag.to_owned(),
    )
}

impl Patches {
    pub(super) fn get(&self, repo: &Repository, number: NonZeroU32, tag: &str) -> Option<Arc<str>> {
        let now = self.started.elapsed();
        let mut entries = self.entries.lock().ok()?;
        entries
            .get(&key(repo, number, tag), now, std::time::Duration::MAX)
            .map(|(patch, _)| patch.clone())
    }

    pub(super) fn put(&self, repo: &Repository, number: NonZeroU32, tag: &str, patch: Arc<str>) {
        let now = self.started.elapsed();
        if let Ok(mut entries) = self.entries.lock() {
            let weight = patch.len();
            entries.put(key(repo, number, tag), patch, now, weight);
        }
    }
}
