use super::*;
use http::{Request, Uri};
use http_body_util::Full;
use hyper::body::Bytes;
use s1_protocol::item::DelegationStatus;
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
    Project,
    Tasks,
    Cards,
    Opening,
    Posts,
}

const REPORT: &str = "<!doctype html><html><head><style>body{margin:0;font:14px var(--font-sans);color:var(--foreground)}table{border-collapse:collapse;width:100%}td,th{padding:8px 12px 8px 0;border-bottom:1px solid var(--border);text-align:left}</style></head><body><table><tr><th>Step</th><th>Before</th><th>After</th></tr><tr><td>Read the settings</td><td>180 ms</td><td>40 ms</td></tr><tr><td>Open the store</td><td>320 ms</td><td>210 ms</td></tr></table></body></html>";

pub(super) fn bars(widths: &[u32]) -> String {
    let rows: String = widths
        .iter()
        .enumerate()
        .map(|(at, width)| {
            let top = 24 + at * 44;
            format!("<rect x=\"24\" y=\"{top}\" width=\"{width}\" height=\"28\" rx=\"6\" fill=\"#4f8ef7\"/>")
        })
        .collect();
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 360 164\">{rows}</svg>")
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
        if self.plays("tasks") {
            return self.list().await;
        }
        if self.plays("project") {
            return self.report_results().await;
        }
        self.message("Received the delegated task update.").await
    }

    fn plays(&self, name: &str) -> bool {
        self.variant.is_none()
            && self
                .next_model
                .as_deref()
                .and_then(super::scenarios::select)
                .is_some_and(|(scenario, _)| scenario.name == name)
    }

    async fn report_results(&mut self) -> Result<(), Stop> {
        let lines: Vec<_> = s1_protocol::wake::outcomes(self.prompt)
            .map(|outcome| match outcome.status {
                Some(DelegationStatus::Completed) => {
                    outcome.text.lines().next().unwrap_or_default().to_owned()
                }
                Some(status) if status.is_terminal() => {
                    "One chat stopped before it finished. I will look at why before I send it on."
                        .to_owned()
                }
                _ => "One chat needs your answer before it can go on.".to_owned(),
            })
            .filter(|line| !line.is_empty())
            .collect();
        if lines.is_empty() {
            return self.message("NO_REPLY").await;
        }
        self.message(&lines.join("\n\n")).await
    }

    async fn project_report(&mut self) -> Result<(), Stop> {
        let cwd = self.cwd.display().to_string();
        let (steps, command, output, report) = if !self.prompt.contains("Write the release note") {
            (
                [
                    "Measure the build folder",
                    "Remove unused targets",
                    "Run the tests",
                ],
                "du -sh target",
                "640M\ttarget",
                "The build folder went from 1.9 GB to 640 MB, and all 212 tests pass.\n\nI removed three targets that nothing uses. A clean build is 40 s shorter.",
            )
        } else {
            (
                ["Read the results", "Write the note", "Check the numbers"],
                "git log --oneline -5",
                "a1b2c3d Cache the file list",
                "The release note is ready: start is 250 ms faster and the build folder is a third of its size.\n\nBoth numbers come from the chats it builds on.",
            )
        };
        self.progress(&steps, 0);
        self.command(&cwd, command, output, 0).await?;
        self.progress(&steps, 2);
        self.command(&cwd, "cargo test --workspace", "212 passed", 0)
            .await?;
        self.progress(&steps, 3);
        self.message(report).await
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
        self.mcp_result(name, args, execute).await.map(drop)
    }

    async fn mcp_result<F: Future<Output = Result<Value, String>>>(
        &mut self,
        name: &str,
        args: &Value,
        execute: impl FnOnce(&'session McpServerConfig) -> F,
    ) -> Result<Option<Value>, Stop> {
        let key = self.key("mcp");
        let server_name = self
            .mcp
            .map(|server| server.name.as_str())
            .unwrap_or_default();
        let body = |result: Option<Value>| crate::tool::mcp_body(server_name, name, args, result);
        self.tool(&key, ItemStatus::Running, body(None));
        let Some(server) = self.mcp else {
            self.tool(
                &key,
                ItemStatus::Failed,
                body(Some(json!("Daemon MCP is unavailable."))),
            );
            return Ok(None);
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
        self.tool(&key, status, body(Some(result.clone())));
        Ok(Some(result))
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
            Flow::Project if self.variant == Some(Variant::Report) => self.project_report().await,
            Flow::Project => self.run_project().await,
            Flow::Tasks => self.list().await,
            Flow::Cards => self.save_cards().await,
            Flow::Opening => self.take_goal().await,
            Flow::Posts => self.post_list().await,
        }
    }

    async fn run_project(&mut self) -> Result<(), Stop> {
        if self.n > 1 {
            return self.message("Done, the way you asked.").await;
        }
        self.mcp_call(
            "project_memory",
            json!({
                "action": "save", "text": "Measure startup on the slowest supported laptop",
                "topic": "startup", "detail": "Median of ten cold starts, with the power adapter in."
            }),
        )
        .await?;
        self.mcp_call(
            "project_memory",
            json!({"action": "save", "text": "Ask before deleting anything"}),
        )
        .await?;
        self.mcp_call(
            "project_files",
            json!({"action": "save", "to": "Startup time.html", "html": REPORT}),
        )
        .await?;
        self.mcp_call(
            "project_post",
            json!({
                "action": "post", "files": ["Startup time.html"],
                "title": "Opening the app now takes 250 ms instead of 500 ms on the slowest laptop",
                "body": "Reading the settings gave most of it. The table shows each step."
            }),
        )
        .await?;
        self.mcp_call(
            "project_ask",
            json!({
                "title": "The old file cache still takes 1.2 GB, should it go?",
                "options": [
                    {"label": "Delete it", "detail": "Version 0.1.1 and older rebuild it once"},
                    {"label": "Keep it for a month"}
                ]
            }),
        )
        .await?;
        self.mcp_call(
            "project_schedule",
            json!({
                "action": "create", "name": "Measure startup", "time": "09:00",
                "prompt": "Measure the startup time and compare it with yesterday."
            }),
        )
        .await?;
        self.send_out_chats().await?;
        self.message("Four chats are working on it. The release note starts once the startup numbers and the build output are in.")
            .await
    }

    pub(super) async fn open_project(&mut self) -> Result<(), Stop> {
        if !self.plays("opening") {
            return self.message("NO_REPLY").await;
        }
        self.mcp_call(
            "project_ask",
            json!({
                "title": "What should this project look after?",
                "options": [
                    {"label": "A faster start", "detail": "Measures the start first, changes nothing"},
                    {"label": "Fewer open bugs", "detail": "Sorts the twelve open reports"}
                ]
            }),
        )
        .await?;
        self.message("`src/main.ts:5` waits for every chat before the window opens.")
            .await
    }

    async fn take_goal(&mut self) -> Result<(), Stop> {
        let said = self.prompt.trim_end().lines().last().unwrap_or_default();
        self.mcp_call("project_goal", json!({ "goal": said }))
            .await?;
        self.message("The first step is on the list as an idea.")
            .await
    }

    async fn save_cards(&mut self) -> Result<(), Stop> {
        let page = json!({"action": "save", "to": "Startup time.html", "html": REPORT});
        if self.n == 1 {
            self.mcp_call("project_files", page).await?;
            return self
                .message("The first numbers, from one machine only.")
                .await;
        }
        self.save_pictures().await?;
        self.message("Three machines agree: the start takes half as long.")
            .await?;
        self.mcp_call("project_files", page).await
    }

    async fn post_list(&mut self) -> Result<(), Stop> {
        let list = self.prompt.find("[{").zip(self.prompt.rfind("}]"));
        let list = list.and_then(|(start, end)| self.prompt.get(start..end + 2));
        let Some(posts) = list.and_then(|list| serde_json::from_str::<Vec<Value>>(list).ok())
        else {
            return self
                .message("Send the posts as a JSON list on one line.")
                .await;
        };
        if posts.iter().any(|post| post.get("files").is_some()) {
            self.save_pictures().await?;
        }
        for mut args in posts {
            let chat = args.as_object_mut().and_then(|args| args.remove("by"));
            if let Some(title) = chat {
                let sent = json!({
                    "target": {"model": "posts"}, "role": "research", "title": title,
                    "task": json!([args]).to_string(), "isolation": "shared"
                });
                self.mcp_call("delegate_task", sent).await?;
                continue;
            }
            let tool = if args.get("options").is_some() {
                "project_ask"
            } else {
                "project_post"
            };
            self.mcp_call(tool, args).await?;
        }
        self.message("Every post is up.").await
    }

    async fn save_pictures(&mut self) -> Result<(), Stop> {
        for (name, text) in [
            ("Before.svg", bars(&[180, 320, 90])),
            ("After.svg", bars(&[40, 210, 60])),
            (
                "Release note.md",
                "# Faster start\n\nOpening the app takes half as long.\n".into(),
            ),
        ] {
            let path = self.cwd.join(name);
            tokio::fs::write(&path, text)
                .await
                .map_err(|_| Stop::Exit)?;
            self.mcp_call("project_files", json!({"action": "save", "path": path}))
                .await?;
        }
        Ok(())
    }

    async fn send_out_chats(&mut self) -> Result<(), Stop> {
        let asks = if self.capabilities.questions {
            "question"
        } else {
            "markdown"
        };
        let (edits, isolation) = match sandbox::sandbox_repo(self.cwd).await {
            Some(_) => ("edit-alpha", "worktree"),
            None => ("tools", "shared"),
        };
        let mut before = Vec::new();
        for (title, model, role, isolation) in [
            ("Compare startup time", asks, "research", "shared"),
            (
                "Check the long tables",
                "inbox-approval",
                "review",
                "shared",
            ),
            ("Cache the file list", edits, "implementation", isolation),
            (
                "Tidy the build output",
                "project-report",
                "research",
                "shared",
            ),
        ] {
            let args = json!({
                "target": {"model": model}, "role": role, "title": title,
                "task": title, "isolation": isolation
            });
            let sent = self
                .mcp_result("delegate_task", &args, |server| {
                    call(server, "delegate_task", args.clone())
                })
                .await?;
            if matches!(title, "Compare startup time" | "Tidy the build output") {
                before.extend(sent.and_then(|sent| Some(sent["taskId"].as_str()?.to_owned())));
            }
        }
        self.mcp_call(
            "delegate_task",
            json!({
                "target": {"model": "project-report"}, "role": "general",
                "title": "Write the release note", "after": before,
                "task": "Write the release note from the two results. Keep the measured numbers, name nothing that did not ship, and stay under 120 words. Leave the file next to the last note and end with the numbers you used."
            }),
        )
        .await?;
        Ok(())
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
            ("Connection test on Ubuntu", "cloud-refused", "cloud"),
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
