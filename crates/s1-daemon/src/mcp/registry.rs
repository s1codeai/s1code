use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::Instant;

use base64::Engine as _;
use s1_protocol::ids::ThreadId;
use sha2::{Digest, Sha256};

use super::role::Role;
use crate::sync::LockExt;

const DEFAULT_LIVENESS: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Capability {
    Orchestration,
    PeerLinks,
    Worktree,
    BackgroundWait,
    PullRequests,
    Issues,
    Browser,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub thread_id: ThreadId,
    pub provider_session_id: String,
    pub agent_id: String,
    pub subagent: bool,
    pub role: Role,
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
    push_approval: Option<(String, Instant, PushApproval)>,
    loaded_tools: BTreeSet<String>,
}

pub(super) struct PushApproval {
    pub arguments: [u8; 32],
    pub digest: String,
    pub attempts: u8,
}

type TokenHash = [u8; 32];

pub struct Registry {
    records: Mutex<HashMap<TokenHash, Record>>,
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

    fn lock(&self) -> MutexGuard<'_, HashMap<TokenHash, Record>> {
        self.records.locked()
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
            provider_session_id: uuid::Uuid::new_v4().to_string(),
            agent_id: agent_id.to_owned(),
            subagent,
            role: Role::Chat,
            capabilities,
        };
        self.lock().insert(
            hash_token(&raw),
            Record {
                scope: scope.clone(),
                last_alive: Instant::now(),
                expired: false,
                push_approval: None,
                loaded_tools: BTreeSet::new(),
            },
        );
        (scope, raw)
    }

    pub fn resolve(&self, raw: &str) -> Option<Scope> {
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

    pub fn load_tools(&self, scope: &Scope, names: impl IntoIterator<Item = String>) {
        if let Some(record) = self
            .lock()
            .values_mut()
            .find(|entry| entry.scope.provider_session_id == scope.provider_session_id)
        {
            record.loaded_tools.extend(names);
        }
    }

    pub fn loaded_tools(&self, scope: &Scope) -> BTreeSet<String> {
        self.lock()
            .values()
            .find(|entry| entry.scope.provider_session_id == scope.provider_session_id)
            .map(|entry| entry.loaded_tools.clone())
            .unwrap_or_default()
    }

    pub(super) fn request_push_approval(
        &self,
        scope: &Scope,
        approval: PushApproval,
    ) -> Option<String> {
        let mut records = self.lock();
        let record = records
            .values_mut()
            .find(|entry| entry.scope.provider_session_id == scope.provider_session_id)?;
        let token = random_token();
        record.push_approval = Some((token.clone(), Instant::now(), approval));
        Some(token)
    }

    pub(super) fn take_push_approval(
        &self,
        scope: &Scope,
        state: &str,
        arguments: [u8; 32],
    ) -> Option<PushApproval> {
        let mut records = self.lock();
        let record = records
            .values_mut()
            .find(|entry| entry.scope.provider_session_id == scope.provider_session_id)?;
        let (token, issued, approval) = record.push_approval.as_ref()?;
        if token != state
            || approval.arguments != arguments
            || issued.elapsed() > Duration::from_secs(300)
        {
            return None;
        }
        record.push_approval.take().map(|(_, _, approval)| approval)
    }
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("system randomness unavailable");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn hash_token(raw: &str) -> TokenHash {
    Sha256::digest(raw.as_bytes()).into()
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
    fn issues_resolves_and_revokes() {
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
    fn push_approval_belongs_to_one_request_and_provider_session() {
        let registry = Registry::default();
        let (scope, _) = registry.issue(&ThreadId::new(), "claude", false, caps());
        let (other, _) = registry.issue(&ThreadId::new(), "codex", false, caps());
        let arguments = [1; 32];
        let token = registry
            .request_push_approval(
                &scope,
                PushApproval {
                    arguments,
                    digest: "approved".into(),
                    attempts: 1,
                },
            )
            .unwrap();
        assert!(
            registry
                .take_push_approval(&scope, &token, [2; 32])
                .is_none()
        );
        assert!(
            registry
                .take_push_approval(&other, &token, arguments)
                .is_none()
        );
        assert_eq!(
            registry
                .take_push_approval(&scope, &token, arguments)
                .unwrap()
                .digest,
            "approved"
        );
        assert!(
            registry
                .take_push_approval(&scope, &token, arguments)
                .is_none()
        );
    }

    #[test]
    fn loaded_tools_belong_to_one_provider_session_and_end_with_it() {
        let registry = Registry::default();
        let thread = ThreadId::new();
        let (scope, _) = registry.issue(&thread, "agy", false, caps());
        let (other, _) = registry.issue(&ThreadId::new(), "agy", false, caps());
        registry.load_tools(&scope, ["s1_thread_send".to_owned()]);
        assert_eq!(
            registry.loaded_tools(&scope),
            BTreeSet::from(["s1_thread_send".to_owned()])
        );
        assert!(registry.loaded_tools(&other).is_empty());
        let (renewed, _) = registry.issue(&thread, "agy", false, caps());
        assert!(registry.loaded_tools(&renewed).is_empty());
        assert!(registry.loaded_tools(&scope).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn idle_tokens_expire() {
        let liveness = Duration::from_secs(60);
        let registry = Registry::with_liveness(liveness);
        let (_, raw) = registry.issue(&ThreadId::new(), "codex", false, caps());
        assert!(registry.resolve(&raw).is_some());
        tokio::time::advance(liveness + Duration::from_millis(1)).await;
        assert_eq!(registry.resolve(&raw), None);
    }
}
