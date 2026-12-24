use super::*;
use http::{Request, Uri};
use http_body_util::Full;
use hyper::body::Bytes;
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(super) enum Flow {
    Remote,
    Delegate,
    Worktree,
    Inbox,
    SidebarReview,
    MoveThread,
    MachineLink,
    Secret,
}

fn endpoint(server: &McpServerConfig) -> Result<http::uri::Authority, String> {
    let url: Uri = server.url.parse().map_err(|_| "Invalid MCP endpoint")?;
    if url.scheme_str() != Some("http")
        || url.host() != Some("127.0.0.1")
        || url.path_and_query().map(|path| path.as_str()) != Some("/mcp")
    {
        return Err("Expected the local daemon MCP endpoint".into());
    }
    url.authority()
        .cloned()
        .ok_or_else(|| "MCP endpoint has no authority".into())
}

async fn request(
    authority: &http::uri::Authority,
    request: Request<Full<Bytes>>,
) -> Result<Bytes, String> {
    let response = crate::http::send(authority.as_str(), request)
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Daemon returned HTTP {}", response.status()));
    }
    crate::http::body(response)
        .await
        .map_err(|error| error.to_string())
}

async fn call(server: &McpServerConfig, name: &str, args: Value) -> Result<Value, String> {
    let authority = endpoint(server)?;
    let post = Request::post("/mcp")
        .header("Host", authority.as_str())
        .header("Authorization", &server.authorization)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .header("MCP-Protocol-Version", "2025-06-18")
        .header("Connection", "close")
        .body(Full::new(Bytes::from(
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": args }
            })
            .to_string(),
        )))
        .map_err(|_| "Invalid MCP request")?;
    let bytes = request(&authority, post).await?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    let result = &data["result"];
    if let Some(content) = result
        .get("structuredContent")
        .filter(|_| result["isError"] != true)
    {
        Ok(content.clone())
    } else {
        Err(result["content"][0]["text"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| data["error"]["message"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "MCP returned no tool result".into()))
    }
}

async fn send_demo_attachment(server: &McpServerConfig) -> Result<Value, String> {
    const NOTES: &[u8] = b"# Sandbox notes\nReview the parser.\n";
    let mut metadata = json!({
        "type": "file", "name": "notes.md", "mimeType": "text/markdown", "sizeBytes": NOTES.len()
    });
    let prepared = call(
        server,
        "s1_attachment_prepare_upload",
        json!({ "upload": metadata }),
    )
    .await?;
    let id = prepared["attachmentId"]
        .as_str()
        .ok_or("Missing upload identifier")?;
    let path = prepared["relativeUrl"]
        .as_str()
        .filter(|path| path.starts_with("/api/attachments/upload/"))
        .ok_or("Invalid daemon upload path")?;
    let authority = endpoint(server)?;
    let post = Request::post(path)
        .header("Host", authority.as_str())
        .header("Content-Length", NOTES.len())
        .header("Connection", "close")
        .body(Full::new(Bytes::from_static(NOTES)))
        .map_err(|_| "Invalid attachment upload request")?;
    metadata["id"] = json!(id);
    let result = async {
        request(&authority, post).await?;
        call(
            server,
            "s1_thread_send_attachments",
            json!({ "mode": "queue", "message": "Review @src/parser.rs", "attachments": [metadata] }),
        )
        .await
    }
    .await;
    if result.is_err() {
        let _ = call(
            server,
            "s1_attachment_discard",
            json!({ "attachmentId": id }),
        )
        .await;
    }
    result
}

fn question_wake(prompt: &str) -> Option<(String, String)> {
    let rest = prompt
        .split_once("s1_pending_request action read, threadId ")?
        .1;
    let (thread, rest) = rest.split_once(", and requestId ")?;
    let request = rest.split(['.', ' ']).next()?;
    Some((thread.to_owned(), request.to_owned()))
}

async fn answer_pending(
    server: &McpServerConfig,
    thread: String,
    request: String,
) -> Result<Value, String> {
    let read = call(
        server,
        "s1_pending_request",
        json!({ "action": "read", "threadId": thread, "requestId": request }),
    )
    .await?;
    let mut answers = serde_json::Map::new();
    for question in read["questions"].as_array().into_iter().flatten() {
        let Some(id) = question["id"].as_str() else {
            continue;
        };
        let label = question["options"][0]["label"]
            .as_str()
            .unwrap_or("Proceed");
        answers.insert(id.to_owned(), json!(label));
    }
    call(
        server,
        "s1_pending_request",
        json!({ "action": "respond", "threadId": thread, "requestId": request, "answers": answers }),
    )
    .await
}

impl<'session> Turn<'session> {
    pub(super) async fn wake(&mut self) -> Result<(), Stop> {
        if self.variant == Some(Variant::Nested)
            && let Some((thread, request)) = question_wake(self.prompt)
        {
            let args = json!({ "action": "respond", "threadId": thread, "requestId": request });
            self.mcp_tool("s1_pending_request", &args, |server| {
                answer_pending(server, thread.clone(), request.clone())
            })
            .await?;
            return self
                .message("Answered the delegated task's question.")
                .await;
        }
        if self.prompt.contains("The user linked a machine")
            || self.prompt.contains("The user declined to link a machine.")
        {
            let mut response = "Received the machine link decision.".to_owned();
            if let Some((_, id)) = self.prompt.split_once("Use environmentId ")
                && let Some(id) = id.split_whitespace().next()
                && let Some(server) = self.mcp
                && let Ok(threads) = call(
                    server,
                    "s1_thread_list",
                    json!({"environmentId":id,"limit":1}),
                )
                .await
                && let Some(link) = threads["threads"][0]["link"].as_str()
            {
                response.push_str("\n\n");
                response.push_str(link);
            }
            return self.message(&response).await;
        }
        self.message("Received the delegated task update.").await
    }

    pub(super) async fn mcp_call(&mut self, name: &str, args: Value) -> Result<(), Stop> {
        self.mcp_tool(name, &args, |server| call(server, name, args.clone()))
            .await
    }

    pub(super) async fn development_review(
        &mut self,
        model: &str,
        title: &str,
        task: &str,
    ) -> Result<(), Stop> {
        self.mcp_call(
            "delegate_task",
            json!({
                "mode": "wait", "role": "review", "title": title, "task": task,
                "target": { "model": model },
            }),
        )
        .await
    }

    pub(super) async fn attachment_demo(&mut self) -> Result<(), Stop> {
        if !self
            .capabilities
            .attachments
            .contains(&s1_protocol::attachment::AttachmentKind::File)
        {
            return self.message("File attachments are unavailable.").await;
        }
        self.mcp_tool(
            "s1_thread_send_attachments",
            &Value::Null,
            send_demo_attachment,
        )
        .await
    }

    async fn mcp_tool<F: Future<Output = Result<Value, String>>>(
        &mut self,
        name: &str,
        args: &Value,
        execute: impl FnOnce(&'session McpServerConfig) -> F,
    ) -> Result<(), Stop> {
        let key = self.key("mcp");
        let server_name = self
            .mcp
            .map(|server| server.name.as_str())
            .unwrap_or_default();
        let body = |result: Option<Value>| {
            crate::delegation::delegation_body(server_name, name, args, result.as_ref())
                .unwrap_or_else(|| {
                    let target = (!server_name.is_empty()).then(|| server_name.to_owned());
                    ItemBody::generic(ActionCode::Call, name, target, result)
                })
        };
        self.tool(&key, ItemStatus::Running, body(None));
        let Some(server) = self.mcp else {
            self.tool(
                &key,
                ItemStatus::Failed,
                body(Some(json!("Daemon MCP is unavailable."))),
            );
            return Ok(());
        };
        let request = tokio::time::timeout(server.timeout, execute(server));
        tokio::pin!(request);
        let outcome = loop {
            tokio::select! {
                output = &mut request => break output.unwrap_or_else(|_| Err("MCP request timed out".into())),
                command = self.command_input() => {
                    self.screen(command)?;
                }
            }
        };
        let (status, result) = match outcome {
            Ok(result) => (ItemStatus::Completed, result),
            Err(error) => (ItemStatus::Failed, json!(error)),
        };
        self.tool(&key, status, body(Some(result)));
        Ok(())
    }

    async fn secret_request(&mut self) -> Result<(), Stop> {
        self.mcp_call(
            "send_to_user",
            json!({ "message": "**Staging sign-in.** Your account already has a card on file, so Checkout needs a card-less staging account." }),
        )
        .await?;
        self.mcp_call(
            "request_secret",
            json!({
                "label": "Staging login",
                "reason": "Sign in to staging with a card-less account for the Checkout test.",
                "url": "https://staging.example.com/sign-in",
                "fields": [
                    { "name": "email", "label": "Email", "secret": false },
                    { "name": "password", "label": "Password" },
                    { "name": "otp", "label": "One-time code", "optional": true }
                ]
            }),
        )
        .await?;
        self.message("Finished the staging sign-in step.").await
    }

    async fn inbox_approval(&mut self) -> Result<(), Stop> {
        const COMMAND: &str = "echo fake-inbox";
        let key = self.key("inbox");
        let body = self.exec(COMMAND, None, CommandOutput::default());
        let approved = self
            .gate(
                &key,
                ActionCode::Execute,
                COMMAND,
                body.clone(),
                Consent::Always,
            )
            .await?;
        if approved {
            self.tool(&key, ItemStatus::Completed, body);
        }
        Ok(())
    }

    pub(super) async fn orchestration(&mut self, flow: Flow) -> Result<(), Stop> {
        if matches!(flow, Flow::Inbox) {
            match self.variant {
                Some(Variant::Question) => {
                    return self.ask("Which sandbox change should we review?").await;
                }
                Some(Variant::Approval) => return self.inbox_approval().await,
                _ => {}
            }
        }
        if self.mcp.is_none() {
            return self
                .message("Connect the Fake Agent to the daemon MCP endpoint to run this scenario.")
                .await;
        }
        match flow {
            Flow::Remote => {
                self.inbox_approval().await?;
                self.mcp_call("delegate_task",json!({
                    "mode":"wait","title":"Remote connection review","target":{"model":"profile"},"task":"Report the active capabilities."
                })).await
            }
            Flow::SidebarReview => {
                self.mcp_call("delegate_task", json!({
                    "mode":"wait", "role":"test", "title":"Verify sidebar interactions",
                    "target":{"model":"sidebar-review"}, "task":"Check hover and context menus across both locales and drawer widths."
                })).await
            }
            Flow::Delegate if self.variant == Some(Variant::Relay) => {
                self.mcp_call(
                    "delegate_task",
                    json!({
                        "target": {"model":"approvals"}, "task": "Review nested approvals", "title": "Nested approvals"
                    }),
                )
                .await
            }
            Flow::Delegate if self.variant == Some(Variant::Nested) => self.delegate_nested().await,
            Flow::Delegate if self.variant == Some(Variant::Cloud) => self.delegate_cloud().await,
            Flow::Delegate if self.variant == Some(Variant::CloudFiles) => {
                self.await_cloud_files().await
            }
            Flow::Delegate => self.delegate_reviews().await,
            Flow::Worktree => self.delegate_worktrees().await,
            Flow::Inbox => self.launch_inbox().await,
            Flow::MoveThread if self.prompt.ends_with("Check the transferred workspace.")=>{
                let history=self.prompt.contains("Previous chat context");
                if history {self.message("Resumed with the conversation and its workspace.").await}
                else {self.message("No earlier messages received.").await}
            }
            Flow::MoveThread => self.mcp_call("s1_thread_handoff",json!({
                "continuationPrompt":"Check the transferred workspace."
            })).await,
            Flow::MachineLink => self.mcp_call("s1_environment_link",json!({
                "hint":"Build host","reason":"Run the tests on another machine.","requestedAccess":"read-only"
            })).await,
            Flow::Secret => self.secret_request().await,
        }
    }

    async fn delegate_nested(&mut self) -> Result<(), Stop> {
        self.mcp_call(
            "delegate_task",
            json!({
                "target": {"model":"delegate-relay"}, "task": "Relay the review to a nested agent", "title": "Sandbox relay"
            }),
        )
        .await?;
        if self.capabilities.questions {
            self.mcp_call(
                "delegate_task",
                json!({
                    "target": {"model":"inbox-question"}, "task": "Pick the sandbox change", "title": "Sandbox question"
                }),
            )
            .await?;
        }
        Ok(())
    }

    async fn delegate_reviews(&mut self) -> Result<(), Stop> {
        self.mcp_call(
            "delegate_task",
            json!({
                "target": {"model":"approvals"}, "task": "Review pending approvals", "title": "Sandbox approvals"
            }),
        )
        .await?;
        self.mcp_call(
            "delegate_task",
            json!({
                "target": {"model": if self.capabilities.questions { "question" } else { "markdown" }}, "task": "Review parser cases",
                "title": "Sandbox questions", "mode": "wait"
            }),
        )
        .await
    }

    async fn delegate_cloud(&mut self) -> Result<(), Stop> {
        for (title, model, isolation) in [
            ("Connection test on macOS", "tools", "cloud"),
            ("Connection test on Windows", "steer", "cloud"),
            ("Review the connection code", "markdown", "shared"),
        ] {
            self.mcp_call("delegate_task", json!({
                "target": {"model": model}, "task": title, "title": title, "isolation": isolation
            })).await?;
        }
        Ok(())
    }

    async fn await_cloud_files(&mut self) -> Result<(), Stop> {
        for (title, model, isolation) in [
            ("Connection report from macOS", "cloud-files", "cloud"),
            ("Review the connection code", "markdown", "shared"),
        ] {
            self.mcp_call("delegate_task", json!({
                "target": {"model": model}, "task": title, "title": title, "isolation": isolation, "mode": "wait"
            })).await?;
        }
        Ok(())
    }

    async fn delegate_worktrees(&mut self) -> Result<(), Stop> {
        if sandbox::sandbox_repo(self.cwd).await.is_none() {
            return self.message(sandbox::REQUIRED).await;
        }
        for (title, variant) in [
            ("Sandbox worktree A", "alpha"),
            ("Sandbox worktree B", "beta"),
        ] {
            self.mcp_call("delegate_task", json!({
                "target": {"model": format!("edit-{variant}")}, "task": format!("Edit sandbox {variant}"), "title": title, "isolation": "worktree"
            })).await?;
        }
        Ok(())
    }

    async fn launch_inbox(&mut self) -> Result<(), Stop> {
        if !self.capabilities.questions {
            return self.message("Questions are unavailable.").await;
        }
        self.mcp_call(
            "s1_thread_launch",
            json!({
                "title": "Inbox question", "message": "Review the sandbox change", "modelSelection": {"instanceId":self.profile.id(),"model":"inbox-question"}
            }),
        )
        .await?;
        self.mcp_call(
            "delegate_task",
            json!({
                "title": "Inbox child approval", "task": "Inspect the sandbox", "target":{"model":"inbox-approval"}
            }),
        )
        .await?;
        self.inbox_approval().await
    }
}
