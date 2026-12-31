use std::collections::BTreeSet;
use std::sync::Arc;

use s1_daemon::agent::launcher::Launcher;
use s1_daemon::engine::Engine;
use s1_daemon::mcp::error::FailurePayload;
use s1_daemon::mcp::handler::invalid_arguments;
use s1_daemon::mcp::tools::{self, CallError, Context, ToolName};
use s1_daemon::mcp::{Capability, Scope, catalog};
use s1_daemon::store::{NewThread, Store};
use s1_protocol::model::now_ms;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::BackgroundKind;
use s1_provider::driver::BackgroundTask;
use s1_provider::{AgentKind, AgentRegistry, AgentSpec, Env};
use serde_json::Value;

use super::error::EvalError;
use super::sample::ToolAnswer;

const TOOL: &str = "s1_background_wait";
const AGENT: &str = "claude";

pub struct BackgroundWait {
    engine: Arc<Engine>,
    scope: Scope,
}

fn daemon(message: impl ToString) -> EvalError {
    EvalError::Daemon {
        tool: TOOL,
        message: message.to_string(),
    }
}

impl BackgroundWait {
    pub fn new(running: &[String], cwd: &str) -> Result<Self, EvalError> {
        let store = Arc::new(Store::open_in_memory().map_err(daemon)?);
        let registry =
            AgentRegistry::empty().with(AgentSpec::new(AGENT, "Claude", AgentKind::Claude, AGENT));
        let launcher = Arc::new(Launcher::new(registry, Env::new()));
        let engine = Engine::new(store.clone(), launcher, "mcp-tool-use-eval");
        let project = store
            .create_project(cwd, "app", Some(AGENT), now_ms())
            .map_err(daemon)?;
        let thread = store
            .create_thread(
                NewThread {
                    project_id: project.project_id,
                    parent_thread_id: None,
                    title: "mcp-tool-use-eval".into(),
                    agent_id: AGENT.into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: PermissionMode::FullAccess,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                now_ms(),
            )
            .map_err(daemon)?;
        let tasks = running
            .iter()
            .map(|task_id| BackgroundTask {
                task_id: task_id.clone(),
                tool_key: None,
                kind: BackgroundKind::Command,
                description: None,
                command: None,
                auto_awaited: false,
                scheduled_at: None,
            })
            .collect();
        engine.mcp().rosters.replace(&thread.thread_id, tasks);
        let capabilities = BTreeSet::from([
            Capability::Orchestration,
            Capability::Worktree,
            Capability::BackgroundWait,
        ]);
        let (scope, _) = engine
            .mcp()
            .registry
            .issue(&thread.thread_id, AGENT, false, capabilities);
        Ok(Self { engine, scope })
    }

    pub async fn call(&self, input: &Value) -> Result<ToolAnswer, EvalError> {
        let definition =
            catalog::definition(TOOL).ok_or_else(|| daemon("the catalog has no definition"))?;
        let args = input.as_object().cloned().unwrap_or_default();
        let cx = Context::new(&self.engine, &self.scope);
        let outcome = match catalog::normalize_arguments(definition, args) {
            Ok(args) => tools::call(&cx, ToolName::BackgroundWait, args).await,
            Err(message) => Err(CallError::Arguments(message)),
        };
        Ok(match outcome {
            Ok(value) => ToolAnswer::ok(value.to_string()),
            Err(CallError::Arguments(message)) => {
                let result = invalid_arguments(definition, &message);
                let text = result
                    .content
                    .iter()
                    .filter_map(|block| block.as_text())
                    .map(|text| text.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                ToolAnswer::error(text)
            }
            Err(CallError::Failed(error)) => {
                ToolAnswer::error(serde_json::to_string(&FailurePayload::from(&error))?)
            }
            Err(CallError::InputRequired(_)) => {
                return Err(daemon("background wait requested input"));
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn wait() -> BackgroundWait {
        BackgroundWait::new(&["bq7m2x9k".to_owned()], "/home/user/app").unwrap()
    }

    #[tokio::test]
    async fn a_running_task_matches() {
        let answer = wait()
            .call(&json!({ "taskIds": ["bq7m2x9k"] }))
            .await
            .unwrap();
        assert!(!answer.is_error, "{}", answer.text);
        assert_eq!(answer.text, r#"{"matched":["bq7m2x9k"],"unmatched":[]}"#);
    }

    #[tokio::test]
    async fn an_unknown_task_is_s1codes_own_error() {
        let answer = wait()
            .call(&json!({ "taskIds": ["placeholder"] }))
            .await
            .unwrap();
        assert!(answer.is_error);
        assert!(
            answer.text.contains("\"code\":\"invalid_request\""),
            "{}",
            answer.text
        );
        assert!(
            answer
                .text
                .contains("None of these IDs is running background work")
        );
    }

    #[tokio::test]
    async fn unknown_arguments_are_refused_with_the_schema() {
        let answer = wait()
            .call(&json!({ "taskIds": ["bq7m2x9k"], "extra": 1 }))
            .await
            .unwrap();
        assert!(answer.is_error);
        assert!(
            answer.text.contains("Expected inputSchema"),
            "{}",
            answer.text
        );
    }
}
