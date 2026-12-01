use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use s1_protocol::ids::ThreadId;
use sha2::{Digest, Sha256};

const DEFAULT_LIVENESS: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Capability {
    Orchestration,
    Worktree,
    BackgroundWait,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub thread_id: ThreadId,
    pub provider_session_id: String,
    pub agent_id: String,
    pub subagent: bool,
    pub capabilities: BTreeSet<Capability>,
}

impl Scope {
    pub fn has(&self, capability: Capability) -> bool {
        self.capabilities.contains(&capability)
    }
}

struct Record {
    scope: Scope,
    last_alive: Instant,
    expired: bool,
}

pub struct Registry {
    records: Mutex<HashMap<String, Record>>,
    liveness: Duration,
}

impl Default for Registry {
    fn default() -> Self {
        Self::with_liveness(DEFAULT_LIVENESS)
    }
}

impl Registry {
    pub fn with_liveness(liveness: Duration) -> Self {
        Self {
            records: Mutex::new(HashMap::new()),
            liveness,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Record>> {
        self.records.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn issue(
        &self,
        thread_id: &ThreadId,
        agent_id: &str,
        subagent: bool,
        capabilities: BTreeSet<Capability>,
    ) -> (Scope, String) {
        self.revoke_thread(thread_id);
        let raw = random_token();
        let scope = Scope {
            thread_id: thread_id.clone(),
            provider_session_id: random_uuid(),
            agent_id: agent_id.to_owned(),
            subagent,
            capabilities,
        };
        self.lock().insert(
            hash_token(&raw),
            Record {
                scope: scope.clone(),
                last_alive: Instant::now(),
                expired: false,
            },
        );
        (scope, raw)
    }

    pub fn resolve(&self, raw: &str) -> Option<Scope> {
        if raw.is_empty() {
            return None;
        }
        let mut records = self.lock();
        let record = records.get_mut(&hash_token(raw))?;
        if record.expired || record.last_alive.elapsed() > self.liveness {
            record.expired = true;
            return None;
        }
        record.last_alive = Instant::now();
        Some(record.scope.clone())
    }

    pub fn touch(&self, thread_id: &ThreadId) {
        for record in self.lock().values_mut() {
            if record.scope.thread_id == *thread_id {
                record.last_alive = Instant::now();
                record.expired = false;
            }
        }
    }

    pub fn revoke_thread(&self, thread_id: &ThreadId) {
        self.lock()
            .retain(|_, record| record.scope.thread_id != *thread_id);
    }
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("system randomness unavailable");
    bytes
}

fn random_token() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes::<32>())
}

fn random_uuid() -> String {
    let mut b = random_bytes::<16>();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn hash_token(raw: &str) -> String {
    Sha256::digest(raw.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps() -> BTreeSet<Capability> {
        [Capability::Orchestration, Capability::Worktree]
            .into_iter()
            .collect()
    }

    #[test]
    fn issues_resolves_and_revokes_like_t3() {
        let registry = Registry::default();
        let thread = ThreadId::new();
        let (scope, raw) = registry.issue(&thread, "claude", false, caps());
        assert_eq!(raw.len(), 43);
        assert_eq!(registry.resolve(&raw), Some(scope.clone()));
        assert_eq!(registry.resolve("nope"), None);
        let (_, second) = registry.issue(&thread, "claude", true, caps());
        assert_eq!(registry.resolve(&raw), None);
        assert!(registry.resolve(&second).unwrap().subagent);
        registry.revoke_thread(&thread);
        assert_eq!(registry.resolve(&second), None);
    }

    #[test]
    fn idle_tokens_expire() {
        let registry = Registry::with_liveness(Duration::ZERO);
        let (_, raw) = registry.issue(&ThreadId::new(), "codex", false, caps());
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(registry.resolve(&raw), None);
    }
}
