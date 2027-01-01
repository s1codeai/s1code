use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeResult, JsonObject, ListToolsResult, PaginatedRequestParams, ProtocolVersion,
    ServerCapabilities, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use s1_provider::{TOOL_CALL, TOOL_EXPOSURE_HEADER, TOOL_SEARCH, ToolExposure};
use serde_json::Value;

use super::catalog;
use super::error::{FailureCode, FailurePayload, ToolError};
use super::exposure;
use super::registry::{Capability, Scope};
use super::role::Role;
use super::tools::{self, CallError, Context, ToolName};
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

fn exposure_of(context: &RequestContext<RoleServer>) -> Result<Option<ToolExposure>, McpError> {
    let Some(value) = context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.headers.get(TOOL_EXPOSURE_HEADER))
    else {
        return Ok(None);
    };
    let value = String::from_utf8_lossy(value.as_bytes());
    ToolExposure::parse(value.trim()).map(Some).ok_or_else(|| {
        McpError::invalid_request(
            format!("Unknown {TOOL_EXPOSURE_HEADER} value: {}", value.trim()),
            None,
        )
    })
}

fn proxied(arguments: Option<rmcp::model::JsonObject>) -> Result<(String, JsonObject), McpError> {
    let arguments = arguments.unwrap_or_default();
    let name = arguments
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    if name.is_empty() {
        return Err(McpError::invalid_params("name is required.", None));
    }
    if name == TOOL_CALL || name == TOOL_SEARCH {
        return Err(McpError::invalid_params(
            format!("Cannot invoke '{name}' via tool_call."),
            None,
        ));
    }
    match arguments.get("arguments") {
        None | Some(Value::Null) => Ok((name, JsonObject::new())),
        Some(Value::Object(inner)) => Ok((name, inner.clone())),
        Some(_) => Err(McpError::invalid_params(
            "arguments must be a JSON object.",
            None,
        )),
    }
}

pub fn invalid_arguments(tool: &Tool, message: &str) -> CallToolResult {
    let schema = serde_json::to_string(&*tool.input_schema).unwrap_or_default();
    CallToolResult::error(vec![ContentBlock::text(format!(
        "{message}\nExpected inputSchema: {schema}"
    ))])
}

fn failure(error: &ToolError) -> Result<CallToolResult, McpError> {
    let payload = serde_json::to_string(&FailurePayload::from(error))
        .map_err(|err| McpError::internal_error(err.to_string(), None))?;
    Ok(CallToolResult::error(vec![ContentBlock::text(payload)]))
}

impl ServerHandler for Handler {
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .build(),
        )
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
        let scope = self
            .github_scope(
                self.preview_scope(self.role_scope(self.peer_scope(scope_of(&context)?))?),
            )
            .await;
        let mut cx = Context::new(&self.engine, &scope);
        cx.exposure = exposure_of(&context)?;
        Ok(ListToolsResult::with_all_items(exposure::listed(
            &cx, &scope,
        )))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let exposure = exposure_of(&context)?;
        let (name, arguments) = if request.name == TOOL_CALL {
            proxied(request.arguments.clone())?
        } else {
            (
                request.name.to_string(),
                request.arguments.clone().unwrap_or_default(),
            )
        };
        self.invoke(&request, &name, arguments, exposure, &context)
            .await
    }
}

impl Handler {
    async fn invoke(
        &self,
        request: &CallToolRequestParams,
        name: &str,
        arguments: JsonObject,
        exposure: Option<ToolExposure>,
        context: &RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let scope = self.role_scope(self.peer_scope(scope_of(context)?))?;
        let named = ToolName::parse(name);
        if let Some(tool) = named
            && !scope.role.may_use(tool)
        {
            return Ok(failure(&ToolError::new(
                FailureCode::CapabilityDenied,
                scope.role.refusal(),
            ))?
            .into());
        }
        let scope = match named {
            Some(tool) if tool.pull_request() || tool.issue() || tool == ToolName::ToolSearch => {
                self.github_scope(self.preview_scope(scope)).await
            }
            Some(tool) if tool.preview() => self.preview_scope(scope),
            _ => scope,
        };
        let (Some(tool), Some(definition)) = (
            catalog::resolve(name, &scope),
            catalog::offered(name, &scope),
        ) else {
            return Err(McpError::invalid_params(
                format!("Unknown tool: {name}"),
                None,
            ));
        };
        self.engine.mcp().registry.touch(&scope.thread_id);
        let cx = Context {
            linked: None,
            known_questions: None,
            engine: &self.engine,
            scope: &scope,
            exposure,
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
        let outcome = match catalog::normalize_arguments(&definition, arguments) {
            Ok(args) if tool == tools::ToolName::WorkspaceClone => tokio::select! {
                biased;
                () = context.ct.cancelled() => return Err(McpError::invalid_request("Project clone cancelled", None)),
                outcome = tools::call(&cx, tool, args) => outcome,
            },
            Ok(args) => tools::call(&cx, tool, args).await,
            Err(message) => Err(CallError::Arguments(message)),
        };
        if tool == ToolName::ToolSearch
            && let Ok(output) = &outcome
            && exposure::announces(exposure, output)
            && let Err(error) = context.peer.notify_tool_list_changed().await
        {
            tracing::debug!("tool list change notice failed: {error}");
        }
        let result = match outcome {
            Ok(mut value) if tool == ToolName::PreviewSnapshot => {
                let image = value
                    .as_object_mut()
                    .and_then(|result| result.remove("image"));
                let mut result = CallToolResult::structured(value);
                if let Some(Value::String(image)) = image {
                    result.content.push(ContentBlock::image(image, "image/png"));
                }
                result
            }
            Ok(value) => CallToolResult::structured(value),
            Err(CallError::InputRequired(input)) => return Ok(input.into()),
            Err(CallError::Arguments(message)) => invalid_arguments(&definition, &message),
            Err(CallError::Failed(error)) if tool.issue() => {
                CallToolResult::error(vec![ContentBlock::text(error.message)])
            }
            Err(CallError::Failed(error)) => failure(&error)?,
        };
        Ok(result.into())
    }

    fn peer_scope(&self, mut scope: Scope) -> Scope {
        if self.engine.remote.get().is_some() && scope.has(Capability::Orchestration) {
            scope.capabilities.insert(Capability::PeerLinks);
        }
        scope
    }

    fn role_scope(&self, mut scope: Scope) -> Result<Scope, McpError> {
        scope.role = Role::of(self.engine.store(), &scope.thread_id)
            .map_err(|error| McpError::internal_error(error.to_string(), None))?;
        Ok(scope)
    }

    fn preview_scope(&self, mut scope: Scope) -> Scope {
        if scope.has(Capability::Browser)
            && !self
                .engine
                .store()
                .thread(&scope.thread_id)
                .is_ok_and(|thread| {
                    !thread.archived
                        && thread.agent_id == scope.agent_id
                        && self
                            .engine
                            .settings()
                            .browser
                            .allows_agent(&thread.project_id)
                })
        {
            scope.capabilities.remove(&Capability::Browser);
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
