use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, InitializeResult,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};

use super::catalog;
use super::error::FailurePayload;
use super::registry::Scope;
use super::tools::{self, Context};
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
        let scope = scope_of(&context)?;
        Ok(ListToolsResult::with_all_items(catalog::visible(&scope)))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let scope = scope_of(&context)?;
        let Some(tool) = catalog::resolve(&request.name, &scope) else {
            return Err(McpError::invalid_params(
                format!("Unknown tool: {}", request.name),
                None,
            ));
        };
        self.engine.mcp().registry.touch(&scope.thread_id);
        let cx = Context {
            engine: &self.engine,
            scope: &scope,
        };
        let result = match tools::call(&cx, tool, request.arguments.unwrap_or_default()).await {
            Ok(value) => CallToolResult::structured(value),
            Err(error) => {
                let payload = serde_json::to_value(FailurePayload::from(&error))
                    .map_err(|err| McpError::internal_error(err.to_string(), None))?;
                CallToolResult::structured_error(payload)
            }
        };
        Ok(result.into())
    }
}
