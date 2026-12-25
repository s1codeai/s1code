use s1_provider::Env;
use s1_provider::shell_env::login_environment;
use std::collections::BTreeSet;
use std::path::Path;

use crate::agent::path::agent_home;
use s1_protocol::model::AgentKind;

const ACCESS_SUFFIX: &str = "_API_KEY";
const ACCESS_PREFIX: &str = "ANTHROPIC_";
const ACCESS_VARIABLES: &[&str] = &[
    "AWS_ACCESS_KEY_ID",
    "AWS_BEARER_TOKEN_BEDROCK",
    "AWS_DEFAULT_REGION",
    "AWS_PROFILE",
    "AWS_REGION",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_VERTEX",
    "CLOUD_ML_REGION",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GOOGLE_CLOUD_LOCATION",
    "GOOGLE_CLOUD_PROJECT",
    "GOOGLE_GENAI_USE_VERTEXAI",
    "OPENAI_BASE_URL",
];

pub fn agent_environment(env: Env) -> Env {
    let named: BTreeSet<String> = [AgentKind::Codex, AgentKind::Grok]
        .into_iter()
        .filter_map(|kind| agent_home(kind, &env))
        .filter_map(|home| std::fs::read_to_string(Path::new(&home).join("config.toml")).ok())
        .flat_map(|config| named_variables(&config))
        .collect();
    login_environment(
        env,
        Some(&|name| grants_access(name) || named.contains(name)),
    )
}

fn grants_access(name: &str) -> bool {
    name.ends_with(ACCESS_SUFFIX)
        || name.starts_with(ACCESS_PREFIX)
        || ACCESS_VARIABLES.contains(&name)
}

fn named_variables(config: &str) -> BTreeSet<String> {
    let config: toml::Table = config.parse().unwrap_or_default();
    ["model_providers", "model"]
        .into_iter()
        .filter_map(|section| config.get(section)?.as_table())
        .flat_map(toml::Table::values)
        .flat_map(|entry| {
            let key = entry.get("env_key").into_iter().flat_map(|key| {
                key.as_array()
                    .map_or(std::slice::from_ref(key), Vec::as_slice)
            });
            let headers = entry
                .get("env_http_headers")
                .and_then(toml::Value::as_table)
                .into_iter()
                .flat_map(toml::Table::values);
            key.chain(headers)
        })
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_variables_that_give_an_agent_access_are_wanted() {
        for name in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "GEMINI_API_KEY",
            "XAI_API_KEY",
            "CLAUDE_CODE_USE_BEDROCK",
        ] {
            assert!(grants_access(name), "{name}");
        }
        for name in ["GITHUB_TOKEN", "CLAUDE_CONFIG_DIR", "PATH", "SSH_AUTH_SOCK"] {
            assert!(!grants_access(name), "{name}");
        }
    }

    #[test]
    fn the_agents_own_configuration_names_the_variables_its_endpoints_read() {
        let codex = named_variables(
            r#"
            model = "gpt-5"
            model_provider = "relay"
            [model_providers.relay]
            env_key = "RELAY_KEY"
            env_http_headers = { "X-Team" = "RELAY_TEAM" }
            [model_providers.local]
            base_url = "http://127.0.0.1:1234/v1"
            "#,
        );
        assert_eq!(
            codex,
            BTreeSet::from(["RELAY_KEY".into(), "RELAY_TEAM".into()])
        );
        let grok = named_variables("[model.mine]\nenv_key = [\"FIRST\", \"SECOND\"]");
        assert_eq!(grok, BTreeSet::from(["FIRST".into(), "SECOND".into()]));
        assert!(named_variables("model_providers = 1").is_empty());
        assert!(named_variables("not toml").is_empty());
    }
}
