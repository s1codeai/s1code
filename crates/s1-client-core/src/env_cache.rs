use serde::{Deserialize, Serialize};

use s1_protocol::ops::EnvSnapshot;

const VERSION: u32 = 1;
const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct CachedEnvironment {
    version: u32,
    environment_id: String,
    snapshot: EnvSnapshot,
}

pub fn encode(environment: &str, snapshot: EnvSnapshot) -> Option<String> {
    let cached = CachedEnvironment {
        version: VERSION,
        environment_id: environment.to_owned(),
        snapshot,
    };
    serde_json::to_string(&cached)
        .ok()
        .filter(|text| text.len() <= MAX_BYTES)
}

pub fn decode(environment: &str, text: &str) -> Option<EnvSnapshot> {
    let cached: CachedEnvironment = serde_json::from_str(text).ok()?;
    (cached.version == VERSION && cached.environment_id == environment).then_some(cached.snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::EnvState;
    use serde_json::json;

    const ENV: &str = "6f1c1f0e-8a52-4a8a-9c39-0d2a3f7e1b11";

    fn state() -> EnvState {
        EnvState::from_snapshot(
            serde_json::from_value(json!({
                "env_seq": 9,
                "projects": [{"project_id":"prj_1","name":"storefront","workspace_root":"/srv/shop","created_at":1,"updated_at":1}],
                "threads": [], "agents": [],
                "permissions": [{"request_id":"req_1","thread_id":"thr_1","turn_id":"trn_1","action":"execute","title":"Run","options":[],"created_at":1}],
                "settings": {"defaults":{"agent_id":"codex"},"provider_instances":{"codex":{"driver":"codex","environment":{"KEY":"hidden-value"}}}},
            }))
            .unwrap(),
        )
    }

    #[test]
    fn a_saved_list_keeps_projects_but_not_requests_that_may_be_over() {
        let text = encode(ENV, state().lasting()).unwrap();
        let restored = decode(ENV, &text).unwrap();
        assert_eq!(restored.projects[0].name, "storefront");
        assert!(restored.permissions.is_empty());
        assert_eq!(
            restored.settings.defaults.agent_id.as_deref(),
            Some("codex")
        );
        assert!(!text.contains("hidden-value"));
    }

    #[test]
    fn a_list_of_another_machine_or_version_is_not_shown() {
        let text = encode(ENV, state().lasting()).unwrap();
        assert!(decode("0521b66e-0e3e-4094-8abf-f50416cf9005", &text).is_none());
        assert!(decode(ENV, &text.replace("\"version\":1", "\"version\":0")).is_none());
        assert!(decode(ENV, "{").is_none());
    }
}
