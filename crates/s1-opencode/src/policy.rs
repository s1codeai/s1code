use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use s1_provider::{SessionConfig, StartError};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::http::{Client, check_response, location_query, read_location};

const AGENTS_TIMEOUT: Duration = Duration::from_secs(5);
const AGENTS_POLL: Duration = Duration::from_millis(250);

pub(crate) const MOUNT_PREFIX: &str = "s1code-";
pub(crate) const MOUNT_DIGITS: usize = 16;

fn mcp_name(thread_key: &str) -> String {
    let digest = format!("{:x}", Sha256::digest(thread_key.as_bytes()));
    format!("{MOUNT_PREFIX}{}", &digest[..MOUNT_DIGITS])
}

fn agent_name(interaction: InteractionMode) -> &'static str {
    match interaction {
        InteractionMode::Default => "build",
        InteractionMode::Plan => "plan",
    }
}

pub(crate) fn rule(action: &str, resource: &str, effect: &str) -> Value {
    json!({"action": action, "resource": resource, "effect": effect})
}

fn covers(pattern: &str, resource: &str) -> bool {
    let any = regex::escape(&pattern.replace('\\', "/"))
        .replace("\\*", ".*")
        .replace("\\?", ".");
    let whole = match any.strip_suffix(" .*") {
        Some(command) => format!("(?s)^{command}( .*)?$"),
        None => format!("(?s)^{any}$"),
    };
    regex::Regex::new(&whole).is_ok_and(|whole| whole.is_match(&resource.replace('\\', "/")))
}

fn permissions(
    mode: PermissionMode,
    interaction: InteractionMode,
    grants: &[Value],
    paths: &[Value],
    mcp: &str,
) -> Vec<Value> {
    let mut rules = if mode == PermissionMode::FullAccess {
        vec![rule("*", "*", "allow")]
    } else {
        let edit = if mode == PermissionMode::AutoAcceptEdits {
            "allow"
        } else {
            "ask"
        };
        let mut rules = vec![
            rule("shell", "*", "ask"),
            rule("edit", "*", edit),
            rule("external_directory", "*", "ask"),
        ];
        rules.extend_from_slice(grants);
        rules
    };
    if interaction == InteractionMode::Plan {
        rules.push(rule("edit", "*", "deny"));
    }
    if mode != PermissionMode::FullAccess || interaction == InteractionMode::Plan {
        rules.extend_from_slice(paths);
    }
    rules.push(rule("s1code-*", "*", "deny"));
    rules.push(rule(&format!("{mcp}_*"), "*", "allow"));
    rules
}

fn agent_paths(agents: &Value, agent: &str, interaction: InteractionMode) -> Vec<Value> {
    let mut paths = Vec::new();
    for name in [
        Some(agent),
        (interaction == InteractionMode::Plan).then_some("plan"),
    ]
    .into_iter()
    .flatten()
    {
        let Some(rules) = agents["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|entry| entry["id"] == name)
            .and_then(|entry| entry["permissions"].as_array())
        else {
            continue;
        };
        for rule in rules.iter().filter(|entry| {
            entry["effect"] == "allow"
                && entry["resource"]
                    .as_str()
                    .is_some_and(|resource| resource != "*")
                && matches!(
                    entry["action"].as_str(),
                    Some("edit" | "external_directory")
                )
        }) {
            if !paths.contains(rule) {
                paths.push(rule.clone());
            }
        }
    }
    paths
}

pub(crate) struct Policy {
    pub mode: PermissionMode,
    pub interaction: InteractionMode,
    agent: Option<InteractionMode>,
    agents: Value,
    pub cwd: PathBuf,
    tracked_paths: Vec<Value>,
    pub mcp: String,
    leads: bool,
    grants: HashMap<String, Vec<Value>>,
    written: HashMap<String, Vec<Value>>,
    pub children: HashSet<String>,
}

impl Policy {
    pub fn new(config: &SessionConfig) -> Self {
        Self {
            mode: config.mode,
            interaction: config.interaction_mode,
            agent: None,
            agents: Value::Null,
            cwd: config.cwd.clone(),
            tracked_paths: config
                .extra_roots
                .iter()
                .filter_map(|root| {
                    let path = root.to_str()?;
                    if path.contains(['*', '?']) {
                        return None;
                    }
                    let resource = format!(
                        "{}/*",
                        path.trim_end_matches(['/', std::path::MAIN_SEPARATOR])
                    );
                    Some(rule("external_directory", &resource, "allow"))
                })
                .collect(),
            mcp: mcp_name(&config.thread_key),
            leads: config.leads,
            grants: HashMap::new(),
            written: HashMap::new(),
            children: HashSet::new(),
        }
    }

    pub async fn refresh_agents(&mut self, client: &Client) {
        if self.agents["data"]
            .as_array()
            .is_some_and(|agents| !agents.is_empty())
        {
            return;
        }
        let _ = tokio::time::timeout(AGENTS_TIMEOUT, async {
            loop {
                self.agents = read_location(client, "/api/agent", &self.cwd).await;
                if self.agents["data"]
                    .as_array()
                    .is_none_or(|agents| !agents.is_empty())
                {
                    return;
                }
                tokio::time::sleep(AGENTS_POLL).await;
            }
        })
        .await;
    }

    pub fn mcp_path(&self) -> String {
        location_query(&format!("/api/experimental/mcp/{}", self.mcp), &self.cwd)
    }

    pub fn session_grants(&mut self, session: &str) -> &mut Vec<Value> {
        self.grants.entry(session.to_owned()).or_default()
    }

    pub fn granted(&self, request: &Value) -> bool {
        let grants = request["sessionID"]
            .as_str()
            .and_then(|session| self.grants.get(session));
        let (Some(grants), Some(resources)) = (grants, request["resources"].as_array()) else {
            return false;
        };
        !resources.is_empty()
            && resources.iter().all(|resource| {
                grants.iter().any(|grant| {
                    grant["action"] == request["action"]
                        && grant["resource"]
                            .as_str()
                            .zip(resource.as_str())
                            .is_some_and(|(pattern, resource)| covers(pattern, resource))
                })
            })
    }

    pub fn rules(&self, grants: &[Value]) -> Vec<Value> {
        let mut paths = agent_paths(&self.agents, agent_name(self.interaction), self.interaction);
        paths.extend_from_slice(&self.tracked_paths);
        let mut rules = permissions(self.mode, self.interaction, grants, &paths, &self.mcp);
        if self.leads {
            rules.push(rule("subagent", "*", "deny"));
        }
        rules
    }

    pub async fn sync(&mut self, client: &Client, root: &str) -> Result<(), StartError> {
        if self.agent != Some(self.interaction) {
            self.refresh_agents(client).await;
            let response = client
                .post_json(
                    &format!("/api/session/{root}/agent"),
                    json!({"agent": agent_name(self.interaction)}),
                )
                .await;
            check_response(response, "switch OpenCode agent")?;
            self.agent = Some(self.interaction);
        }
        self.write_rules(client, root).await?;
        for child in self.children.clone() {
            let _ = self.write_rules(client, &child).await;
        }
        Ok(())
    }

    pub async fn write_rules(&mut self, client: &Client, session: &str) -> Result<(), StartError> {
        let grants = self
            .grants
            .get(session)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let rules = self.rules(grants);
        if self.written.get(session) != Some(&rules) {
            let response = client
                .request(
                    http::Method::PATCH,
                    &format!("/api/session/{session}"),
                    Some(json!({"permissions": rules})),
                )
                .await;
            check_response(response, "set OpenCode permissions")?;
            self.written.insert(session.to_owned(), rules);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_patterns_cover_what_opencode_would_match() {
        for (pattern, resource) in [
            ("*", "src/a b.rs"),
            ("cargo test *", "cargo test"),
            ("cargo test *", "cargo test --all"),
            ("docs/*.md", "docs\\guide\\start.md"),
            ("file?.txt", "file1.txt"),
        ] {
            assert!(covers(pattern, resource), "{pattern} {resource}");
        }
        for (pattern, resource) in [
            ("cargo test *", "cargo testing"),
            ("cargo test *", "cd x && cargo test"),
            ("docs/*.md", "docs/a.md.exe"),
            ("a.b", "axb"),
        ] {
            assert!(!covers(pattern, resource), "{pattern} {resource}");
        }
    }

    #[test]
    fn mode_rules_keep_plan_paths_and_scope_mcp_in_full_access() {
        use InteractionMode::{Default, Plan};
        use PermissionMode::{ApprovalRequired, Auto, AutoAcceptEdits, FullAccess};

        let first = mcp_name("thread-a");
        let second = mcp_name("thread-b");
        assert_ne!(first, second);
        let guard = rule("s1code-*", "*", "deny");
        let own = rule(&format!("{first}_*"), "*", "allow");
        let shell = rule("shell", "*", "ask");
        let edit = rule("edit", "*", "ask");
        let external = rule("external_directory", "*", "ask");
        for mode in [ApprovalRequired, Auto] {
            assert_eq!(
                permissions(mode, Default, &[], &[], &first),
                [
                    shell.clone(),
                    edit.clone(),
                    external.clone(),
                    guard.clone(),
                    own.clone()
                ],
            );
        }
        assert_eq!(
            permissions(AutoAcceptEdits, Default, &[], &[], &first),
            [
                shell,
                rule("edit", "*", "allow"),
                external,
                guard.clone(),
                own.clone()
            ],
        );
        let path = rule("edit", ".opencode/plans/*", "allow");
        assert_eq!(
            permissions(FullAccess, Plan, &[], std::slice::from_ref(&path), &first),
            [
                rule("*", "*", "allow"),
                rule("edit", "*", "deny"),
                path,
                guard.clone(),
                own
            ],
        );
        assert_eq!(
            permissions(FullAccess, Default, &[], &[], &second),
            [
                rule("*", "*", "allow"),
                guard,
                rule(&format!("{second}_*"), "*", "allow")
            ],
        );
    }

    #[test]
    fn a_lead_cannot_start_opencode_subagents() {
        let mut config = SessionConfig::new("thread-a", "/w", "opencode");
        let denied = rule("subagent", "*", "deny");
        assert!(!Policy::new(&config).rules(&[]).contains(&denied));
        config.leads = true;
        assert_eq!(Policy::new(&config).rules(&[]).last(), Some(&denied));
    }
}
