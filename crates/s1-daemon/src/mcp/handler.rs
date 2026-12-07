use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeResult, ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities,
    Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};

use super::catalog;
use super::error::FailurePayload;
use super::registry::{Capability, Scope};
use super::tools::{self, CallError, Context};
use crate::engine::Engine;

#[derive(Clone)]
pub struct Handler {
    pub engine: Arc<Engine>,
}

fn scope_of(context: &RequestContext<RoleServer>) -> Result<Scope, McpError> {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.extensions.get::<Scope>())
        .cloned()
        .ok_or_else(|| McpError::invalid_request("thread_credential_required", None))
}

pub fn invalid_arguments(tool: &Tool, message: &str) -> CallToolResult {
    let schema = serde_json::to_string(&*tool.input_schema).unwrap_or_default();
    CallToolResult::error(vec![ContentBlock::text(format!(
        "{message}\nExpected inputSchema: {schema}"
    ))])
}

impl ServerHandler for Handler {
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                super::SERVER_NAME,
                env!("CARGO_PKG_VERSION"),
            ))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let scope = self.project_clone_scope(self.github_scope(scope_of(&context)?).await);
        Ok(ListToolsResult::with_all_items(catalog::visible(&scope)))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let scope = scope_of(&context)?;
        let scope = match tools::ToolName::parse(&request.name) {
            Some(tool) if tool.pull_request() || tool.issue() => self.github_scope(scope).await,
            Some(tools::ToolName::ProjectClone) => self.project_clone_scope(scope),
            _ => scope,
        };
        let (Some(tool), Some(definition)) = (
            catalog::resolve(&request.name, &scope),
            catalog::definition(&request.name),
        ) else {
            return Err(McpError::invalid_params(
                format!("Unknown tool: {}", request.name),
                None,
            ));
        };
        self.engine.mcp().registry.touch(&scope.thread_id);
        let cx = Context {
            engine: &self.engine,
            scope: &scope,
            push_approval: super::push_approval::ClientInput {
                form: context
                    .protocol_version()
                    .is_some_and(|version| version >= ProtocolVersion::V_2026_07_28)
                    && context
                        .meta
                        .client_capabilities()
                        .and_then(|capabilities| capabilities.elicitation)
                        .is_some_and(|elicitation| elicitation.form.is_some()),
                state: request.request_state.as_deref(),
                responses: request.input_responses.as_ref(),
            },
        };
        let outcome = match catalog::normalize_arguments(
            definition,
            request.arguments.unwrap_or_default(),
        ) {
            Ok(args) if tool == tools::ToolName::ProjectClone => tokio::select! {
                biased;
                () = context.ct.cancelled() => return Err(McpError::invalid_request("Project clone cancelled", None)),
                outcome = tools::call(&cx, tool, args) => outcome,
            },
            Ok(args) => tools::call(&cx, tool, args).await,
            Err(message) => Err(CallError::Arguments(message)),
        };
        let result = match outcome {
            Ok(value) => CallToolResult::structured(value),
            Err(CallError::InputRequired(input)) => return Ok(input.into()),
            Err(CallError::Arguments(message)) => invalid_arguments(definition, &message),
            Err(CallError::Failed(error)) if tool.issue() => {
                CallToolResult::error(vec![ContentBlock::text(error.message)])
            }
            Err(CallError::Failed(error)) => {
                let payload = serde_json::to_string(&FailurePayload::from(&error))
                    .map_err(|err| McpError::internal_error(err.to_string(), None))?;
                CallToolResult::error(vec![ContentBlock::text(payload)])
            }
        };
        Ok(result.into())
    }
}

impl Handler {
    fn project_clone_scope(&self, mut scope: Scope) -> Scope {
        if self
            .engine
            .store()
            .thread(&scope.thread_id)
            .is_ok_and(|thread| Engine::may_clone_for_agent(&thread))
        {
            scope.capabilities.insert(Capability::ProjectClone);
        }
        scope
    }

    async fn github_scope(&self, mut scope: Scope) -> Scope {
        if self
            .engine
            .github_repository(&scope.thread_id)
            .await
            .is_some()
        {
            scope.capabilities.insert(Capability::PullRequests);
            scope.capabilities.insert(Capability::Issues);
        }
        scope
    }
}
