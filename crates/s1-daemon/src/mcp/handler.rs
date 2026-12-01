use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, InitializeResult,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use serde_json::{Value, json};

use super::registry::Scope;
use super::{catalog, tools};
use crate::engine::Engine;

#[derive(Clone)]
pub struct Handler {
    pub engine: Arc<Engine>,
}

fn scope_of(context: &RequestContext<RoleServer>) -> Option<Scope> {
    context
        .extensions
        .get::<http::request::Parts>()?
        .extensions
        .get::<Scope>()
        .cloned()
}

fn unauthenticated() -> McpError {
    McpError::invalid_request("thread_credential_required", None)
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
        let scope = scope_of(&context).ok_or_else(unauthenticated)?;
        Ok(ListToolsResult::with_all_items(catalog::visible(&scope)))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let scope = scope_of(&context).ok_or_else(unauthenticated)?;
        let name = request.name.as_ref();
        if !catalog::is_callable(name, &scope) {
            return Err(McpError::invalid_params(
                format!("Unknown tool: {name}"),
                None,
            ));
        }
        self.engine.mcp().registry.touch(&scope.thread_id);
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let result = match tools::call(&self.engine, &scope, name, arguments).await {
            Ok(value) => CallToolResult::structured(value),
            Err(failure) => CallToolResult::structured_error(json!({
                "_tag": "OrchestratorMcpFailure",
                "code": failure.code,
                "message": failure.message,
            })),
        };
        Ok(result.into())
    }
}
