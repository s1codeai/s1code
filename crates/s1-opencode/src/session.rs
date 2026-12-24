use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::context::ContextReport;
use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::{ItemBody, ItemStatus};
use s1_protocol::permission::Decision;
use s1_protocol::shell::is_compact_command;
use s1_protocol::task::InteractionMode;
use s1_provider::attachment::{SavedAttachment, prompt_text};
use s1_provider::tool::ToolOutput;
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, EventSink, Instruction, McpServerConfig, Prompt,
    SessionConfig, StartError, TurnOptions,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::background::{Background, interrupt};
use crate::forms;
use crate::http::{Client, check_response, read_location};
use crate::normalize::{parse_model_ref, tool_body};
use crate::permissions::{Approvals, allow_once, answer_permission};
use crate::policy::Policy;
use crate::recovery::{Snapshot, restore, snapshot};
use crate::server::{ManagedServer, StreamEvent};
use crate::turn::{TextStream, TurnState};

const RECONCILE_TIMEOUT: Duration = Duration::from_secs(10);
const CATALOG_REFRESH_TIMEOUT: Duration = Duration::from_secs(2);
const CONTEXT_TIMEOUT: Duration = Duration::from_secs(2);

pub async fn start_with_server(
    server: Arc<ManagedServer>,
    config: SessionConfig,
) -> Result<DriverHandle, StartError> {
    let lease = server.lease()?;
    server.wait_connected().await?;
    let (handle, events, commands) = DriverHandle::channel();
    let mut policy = Policy::new(&config);
    policy.refresh_agents(&server.client).await;
    let session_id = open_session(&server, &config, &mut policy, &events).await?;
    mount_instructions(&server, &session_id, &config).await;

    let stream = server.subscribe(&session_id);
    events.ready(session_id.clone());

    tokio::spawn(async move {
        let resumed = config.resume.as_deref() == Some(&session_id);
        Session::open(&server, &session_id, config, policy, events)
            .await
            .run(commands, stream, resumed)
            .await;
        server.unsubscribe(&session_id);
        drop(lease);
    });

    Ok(handle)
}

async fn open_session(
    server: &ManagedServer,
    config: &SessionConfig,
    policy: &mut Policy,
    events: &EventSink,
) -> Result<String, StartError> {
    if let Some(resume_id) = &config.resume {
        match server
            .client
            .get_json(&format!("/api/session/{resume_id}"))
            .await
        {
            Ok((status, _)) if status.is_success() => {
                policy.sync(&server.client, resume_id).await?;
                return Ok(resume_id.clone());
            }
            Ok((status, _)) => events.resume_failed(format!(
                "OpenCode session {resume_id} unavailable ({status})"
            )),
            Err(error) => events.resume_failed(error.to_string()),
        }
    }

    let mut body = json!({
        "location": {"directory": config.cwd},
        "permissions": policy.rules(&[]),
    });
    if let Some(title) = &config.title {
        body["title"] = json!(title);
    }
    if config.interaction_mode == InteractionMode::Plan {
        body["agent"] = json!("plan");
    }
    if let Some(model) = config
        .model
        .as_deref()
        .and_then(|m| parse_model_ref(m, config.effort.as_deref()))
    {
        body["model"] = model;
    }

    let (status, resp) = server.client.post_json("/api/session", body).await?;
    if !status.is_success() {
        return Err(StartError::Failed(format!(
            "Failed to create OpenCode session ({status})"
        )));
    }
    resp["data"]["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| StartError::Failed("Missing OpenCode session id".into()))
}

async fn mount_instructions(server: &ManagedServer, session_id: &str, config: &SessionConfig) {
    for instruction in &config.instructions {
        if instruction.text.trim().is_empty() {
            continue;
        }
        put_instruction(&server.client, session_id, instruction).await;
    }
}

async fn put_instruction(client: &Client, session_id: &str, instruction: &Instruction) -> bool {
    let path = format!(
        "/api/experimental/session/{session_id}/instructions/entries/{}",
        instruction.key
    );
    client
        .put_json(&path, json!({"value": instruction.text}))
        .await
        .is_ok_and(|(status, _)| status.is_success())
}

enum Input {
    Command(Option<DriverCommand>),
    Event(Option<StreamEvent>),
    ReadShells,
    Output(Option<Result<crate::background::ShellRead, tokio::task::JoinError>>),
}

struct Session<'a> {
    server: &'a ManagedServer,
    client: &'a Client,
    session_id: &'a str,
    mcp: Option<McpServerConfig>,
    policy: Policy,
    model: Option<String>,
    effort: Option<String>,
    events: EventSink,
    busy: bool,
    halted: bool,
    prompt_id: Option<String>,
    report_id: Option<String>,
    tools: HashMap<String, (String, Value)>,
    background: Background,
    approvals: Approvals,
    turn: TurnState,
    compaction: Option<String>,
    catalog: Value,
    runtime: Option<String>,
}

impl<'a> Session<'a> {
    async fn open(
        server: &'a ManagedServer,
        session_id: &'a str,
        config: SessionConfig,
        policy: Policy,
        events: EventSink,
    ) -> Self {
        let catalog = read_location(&server.client, "/api/model", &policy.cwd).await;
        Self {
            background: Background::default(),
            server,
            client: &server.client,
            session_id,
            mcp: config.mcp,
            policy,
            model: config.model,
            effort: config.effort,
            events,
            busy: false,
            halted: false,
            prompt_id: None,
            report_id: None,
            tools: HashMap::new(),
            approvals: Approvals::default(),
            turn: TurnState::default(),
            compaction: None,
            catalog,
            runtime: None,
        }
    }

    async fn recover(&mut self) -> bool {
        self.background
            .recover(
                self.client,
                self.session_id,
                &self.policy.cwd,
                &self.policy.children,
            )
            .await;
        let children = self.background.descendants(self.session_id);
        self.server.restore_children(self.session_id, &children);
        self.policy.children.extend(children.iter().cloned());
        self.background.publish(&self.events, self.busy);
        if self.busy && !self.reconcile().await {
            self.events
                .exited("Could not reconcile the OpenCode turn after reconnecting");
            return false;
        }
        if !self.busy
            && !matches!(
                tokio::time::timeout(
                    RECONCILE_TIMEOUT,
                    self.approvals
                        .recover_children(self.client, &self.events, &children)
                )
                .await,
                Ok(Ok(()))
            )
        {
            self.events
                .exited("Could not restore OpenCode child requests");
            return false;
        }
        true
    }

    async fn run(
        mut self,
        mut commands: mpsc::UnboundedReceiver<DriverCommand>,
        mut stream: mpsc::UnboundedReceiver<StreamEvent>,
        resumed: bool,
    ) {
        if resumed && !self.recover().await {
            return;
        }
        let mut reads = tokio::task::JoinSet::new();
        let mut ticker = tokio::time::interval(Duration::from_secs(2));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let input = tokio::select! {
                _ = ticker.tick(), if reads.is_empty() && self.background.has_shells() => Input::ReadShells,
                result = reads.join_next(), if !reads.is_empty() => Input::Output(result),
                command = commands.recv() => Input::Command(command),
                event = stream.recv() => Input::Event(event),
            };
            match input {
                Input::ReadShells => {
                    self.background
                        .read_shells(self.client, &self.policy.cwd, &mut reads)
                }
                Input::Output(Some(Ok(read))) => self.background.apply_output(read, &self.events),
                Input::Output(Some(Err(_)) | None) => {}
                Input::Command(None | Some(DriverCommand::Shutdown)) => return self.close().await,
                Input::Command(Some(command)) => self.on_command(command).await,
                Input::Event(None) => {
                    return self.events.exited("OpenCode event stream closed");
                }
                Input::Event(Some(StreamEvent::Reconnected)) => {
                    if !self.recover().await {
                        return;
                    }
                }
                Input::Event(Some(StreamEvent::Native(event))) => self.on_event(&event).await,
            }
        }
    }

    async fn close(&mut self) {
        if self.busy || !self.background.is_empty() {
            self.interrupt_work().await;
        }
        self.background.clear(&self.events);
        if self.mcp.is_some() {
            let _ = self
                .client
                .request(http::Method::DELETE, &self.policy.mcp_path(), None)
                .await;
        }
    }

    async fn interrupt_work(&mut self) {
        let stopped = interrupt(self.client, self.session_id).await;
        self.background
            .stop(
                self.client,
                &self.policy.cwd,
                self.session_id,
                &self.policy.children,
                stopped,
                &self.events,
            )
            .await;
        self.background.publish(&self.events, self.busy);
    }

    async fn on_command(&mut self, command: DriverCommand) {
        match command {
            DriverCommand::Prompt(prompt) => self.prompt(prompt).await,
            DriverCommand::Interrupt => {
                self.halted = true;
                self.interrupt_work().await;
                self.approvals
                    .reject(self.client, &self.events, self.session_id)
                    .await;
            }
            DriverCommand::Configure(options) => self.configure(options).await,
            DriverCommand::SetInteractionMode(mode) => {
                self.policy.interaction = mode;
                let _ = self.policy.sync(self.client, self.session_id).await;
            }
            DriverCommand::SetMode(mode) => {
                self.policy.mode = mode;
                let _ = self.policy.sync(self.client, self.session_id).await;
            }
            DriverCommand::Answer {
                request_key,
                decision,
            } => self.answer(&request_key, decision).await,
            DriverCommand::AnswerQuestion {
                request_key,
                answers,
            } => {
                self.approvals
                    .answer_form(self.client, &request_key, &answers)
                    .await
            }
            DriverCommand::StopSubagent { .. } | DriverCommand::Shutdown => {}
        }
    }

    async fn prompt(&mut self, prompt: Prompt) {
        let delivery = if self.busy {
            Delivery::Steer
        } else {
            self.sync_runtime().await;
            Delivery::Prompt
        };
        let sent = if delivery == Delivery::Prompt
            && prompt.attachments.is_empty()
            && is_compact_command(&prompt.text)
        {
            self.send_compact().await
        } else {
            let body = prompt_body(&prompt.text, &prompt.attachments, delivery).await;
            self.send_prompt(body).await
        };
        match sent {
            Ok(reply) if !self.busy => {
                self.halted = false;
                self.begin_turn(reply["data"]["id"].as_str().map(str::to_owned));
            }
            Ok(_) => {}
            Err(_) if self.busy => self.events.steer_rejected(prompt),
            Err(error) => {
                self.events.turn_ended(
                    StopReason::Failed,
                    Some(error.to_string()),
                    Usage::default(),
                );
            }
        }
    }

    fn begin_turn(&mut self, prompt_id: Option<String>) {
        self.busy = true;
        self.turn = TurnState::default();
        self.prompt_id = prompt_id;
        self.report_id = None;
    }

    async fn on_wake(&mut self) {
        if self.halted {
            interrupt(self.client, self.session_id).await;
            return;
        }
        let report = self.report_id.take();
        self.begin_turn(report);
        self.events.emit(DriverEvent::WakeStarted);
    }

    async fn sync_runtime(&mut self) {
        let runtime = s1_provider::RuntimeInfo {
            harness: "OpenCode",
            model: self.model.as_deref(),
            ..Default::default()
        }
        .instruction();
        if self.runtime.as_deref() == Some(runtime.text.as_str()) {
            return;
        }
        if put_instruction(self.client, self.session_id, &runtime).await {
            self.runtime = Some(runtime.text);
        }
    }

    async fn send_prompt(&mut self, body: Value) -> Result<Value, StartError> {
        if !self.busy {
            self.policy.sync(self.client, self.session_id).await?;
            if let Some(mcp) = &self.mcp {
                mount_mcp(self.client, &self.policy, mcp).await;
            }
        }
        let path = format!("/api/session/{}/prompt", self.session_id);
        check_response(
            self.client.post_json(&path, body).await,
            "send OpenCode prompt",
        )
    }

    async fn send_compact(&self) -> Result<Value, StartError> {
        let path = format!("/api/session/{}/compact", self.session_id);
        check_response(
            self.client.post_json(&path, json!({})).await,
            "compact OpenCode session",
        )
    }

    async fn on_compaction(&mut self, kind: &str, event: &Value) {
        let (status, body) = match kind {
            "session.compaction.started" => {
                let id = event["id"].as_str().unwrap_or(self.session_id);
                self.compaction = Some(format!("compact:{id}"));
                (ItemStatus::Running, ItemBody::compaction())
            }
            "session.compaction.ended" => (ItemStatus::Completed, ItemBody::compaction()),
            _ => (
                ItemStatus::Failed,
                ItemBody::compaction_failed(event["data"]["error"]["message"].as_str()),
            ),
        };
        let Some(key) = self.compaction.clone() else {
            return;
        };
        self.events.tool(key, status, body);
        if status.is_terminal() {
            self.compaction = None;
        }
        if status == ItemStatus::Completed {
            self.read_context().await;
        }
    }

    async fn read_context(&self) {
        let path = format!(
            "/api/experimental/session/{}/context/usage",
            self.session_id
        );
        let read = tokio::time::timeout(CONTEXT_TIMEOUT, self.client.get_json(&path)).await;
        if let Ok(Ok((status, reply))) = read
            && status.is_success()
            && let Some(used) = reply["data"]["estimatedTotal"].as_u64()
            && let Some(report) = ContextReport::from_turn_tokens(
                used,
                reply["data"]["window"]["limit"].as_u64().unwrap_or(0),
                0,
                0,
                0,
                0,
            )
        {
            self.events.emit(DriverEvent::Context(report));
        }
    }

    fn report_context(&self) {
        if let Some(report) = self.turn.context_report() {
            self.events.emit(DriverEvent::Context(report));
        }
    }

    async fn configure(&mut self, options: TurnOptions) {
        if options.model.is_some() {
            self.model = options.model;
        }
        self.effort = options.effort;
        if let Some(model_ref) = self
            .model
            .as_deref()
            .and_then(|m| parse_model_ref(m, self.effort.as_deref()))
        {
            let path = format!("/api/session/{}/model", self.session_id);
            let _ = self
                .client
                .post_json(&path, json!({"model": model_ref}))
                .await;
        }
    }

    async fn answer(&mut self, request_key: &str, decision: Decision) {
        if let Some(request) = self.approvals.take(request_key) {
            answer_permission(
                self.client,
                &mut self.policy,
                request_key,
                &request,
                decision,
            )
            .await;
            for waiting in self.approvals.granted(&self.policy) {
                allow_once(self.client, &waiting).await;
            }
        }
    }

    async fn on_form(&mut self, form: &Value) {
        let asker = form["sessionID"].as_str().unwrap_or(self.session_id);
        if self.busy || self.background.descendants(self.session_id).contains(asker) {
            self.approvals.ask(self.client, &self.events, form).await;
        } else {
            forms::cancel(self.client, form, Some(forms::SKIPPED)).await;
        }
    }

    async fn reconcile(&mut self) -> bool {
        let recovery = tokio::time::timeout(
            RECONCILE_TIMEOUT,
            snapshot(
                self.client,
                self.session_id,
                self.prompt_id.as_deref(),
                &self.policy.children,
            ),
        )
        .await;
        let Ok(Ok(Snapshot {
            messages,
            active,
            pending,
        })) = recovery
        else {
            return false;
        };
        let outcome = restore(
            &mut self.turn,
            &self.events,
            &messages,
            &self.catalog,
            active,
        );
        self.report_context();
        if active {
            for (asker, requests) in pending {
                self.approvals
                    .restore(self.client, &self.events, &asker, &requests)
                    .await;
            }
        } else {
            let detail = (outcome == StopReason::Failed)
                .then(|| "OpenCode turn failed while reconnecting".into());
            self.end_turn(outcome, detail);
        }
        true
    }

    fn end_turn(&mut self, stop: StopReason, detail: Option<String>) {
        self.busy = false;
        if let Some(key) = self.compaction.take() {
            let status = if stop == StopReason::EndTurn {
                ItemStatus::Completed
            } else {
                ItemStatus::Cancelled
            };
            self.events.tool(key, status, ItemBody::compaction());
        }
        self.background.settled(&self.events);
        let children = self.background.descendants(self.session_id);
        let pending = self.approvals.withdraw(&self.events, &children);
        self.events
            .turn_ended(stop, detail, std::mem::take(&mut self.turn.total));
        self.approvals.show_again(&self.events, pending);
    }

    async fn on_event(&mut self, event: &Value) {
        let data = &event["data"];
        let asker = data["sessionID"].as_str().unwrap_or(self.session_id);
        let own = asker == self.session_id;
        if event["type"] == "session.created" && !own {
            self.policy.children.insert(asker.to_owned());
        }
        match event["type"].as_str() {
            Some("session.text.delta") => {
                self.turn.text_delta(&self.events, data, TextStream::Text);
            }
            Some("session.text.ended") => {
                self.turn.text_ended(&self.events, data, TextStream::Text);
            }
            Some("session.reasoning.delta") => {
                self.turn
                    .text_delta(&self.events, data, TextStream::Reasoning);
            }
            Some("session.reasoning.ended") => {
                self.turn
                    .text_ended(&self.events, data, TextStream::Reasoning);
            }
            Some(
                kind @ ("session.tool.input.started"
                | "session.tool.called"
                | "session.tool.success"
                | "session.tool.failed"),
            ) => self.on_tool(kind, data),
            Some("session.tool.progress") => self.background_tool("session.tool.progress", data),
            Some(
                kind @ ("shell.exited"
                | "shell.deleted"
                | "experimental.job.updated"
                | "session.inbox.enqueued"),
            ) => self.on_background(kind, data, asker).await,
            Some("permission.asked")
                if self.busy || self.background.descendants(self.session_id).contains(asker) =>
            {
                if self.policy.granted(data) {
                    allow_once(self.client, data).await;
                } else {
                    self.approvals.show(&self.events, data);
                }
            }
            Some("permission.replied") => {
                if let Some(request_key) = data["requestID"].as_str() {
                    self.approvals.replied(&self.events, request_key);
                }
            }
            Some("form.created") => self.on_form(&data["form"]).await,
            Some("form.replied" | "form.cancelled") => {
                if let Some(id) = data["id"].as_str() {
                    self.approvals.settled(&self.events, id);
                }
            }
            Some(
                kind @ ("session.step.started"
                | "session.step.first-token"
                | "session.step.streamed"
                | "session.step.ended"
                | "session.step.failed"),
            ) if self.busy && own => self.on_step(kind, event).await,
            Some(
                kind @ ("session.compaction.started"
                | "session.compaction.ended"
                | "session.compaction.failed"),
            ) if self.busy && own => self.on_compaction(kind, event).await,
            Some("session.execution.started") if !self.busy && own => self.on_wake().await,
            Some("session.execution.succeeded") if self.busy && own => {
                self.end_turn(StopReason::EndTurn, None);
            }
            Some("session.execution.interrupted") if self.busy && own => {
                self.end_turn(StopReason::Cancelled, None);
            }
            Some("session.execution.failed") if self.busy && own => {
                let detail = data["error"]["message"]
                    .as_str()
                    .unwrap_or("OpenCode turn failed");
                self.end_turn(StopReason::Failed, Some(detail.to_owned()));
            }
            _ => {}
        }
    }

    async fn on_background(&mut self, kind: &str, data: &Value, asker: &str) {
        match kind {
            "session.inbox.enqueued" => {
                let item = &data["item"];
                if asker == self.session_id && !self.busy && item["type"] == "synthetic" {
                    self.report_id = data["inboxID"].as_str().map(str::to_owned);
                }
                self.background.report(item, asker, self.busy);
            }
            "experimental.job.updated" => {
                self.background.job_update(&data["info"], self.busy);
            }
            _ => {
                let Some(id) = data["id"].as_str() else {
                    return;
                };
                let deleted = kind == "shell.deleted";
                self.background
                    .finish_shell(
                        self.client,
                        &self.policy.cwd,
                        &self.events,
                        id,
                        data,
                        deleted,
                    )
                    .await;
                self.background.ended(id, self.busy);
            }
        }
        self.background.publish(&self.events, self.busy);
    }

    async fn on_step(&mut self, kind: &str, event: &Value) {
        let data = &event["data"];
        match kind {
            "session.step.started" => self.select_model(&data["model"]).await,
            "session.step.first-token" => self.turn.first_token(&event["created"]),
            "session.step.streamed" => self.turn.streamed(&event["created"]),
            _ => {
                let tokens = &data["tokens"];
                self.turn
                    .add(data["assistantMessageID"].as_str(), tokens, &self.catalog);
                self.events.generated(self.turn.generated(tokens));
                if tokens["input"].is_u64() {
                    self.report_context();
                }
            }
        }
    }

    fn background_tool(&mut self, kind: &str, data: &Value) {
        let Some(id) = data["id"].as_str() else {
            return;
        };
        let tool = self.tools.get(id);
        let name = tool.map(|(name, _)| name.as_str()).unwrap_or_default();
        let input = if kind == "session.tool.called" {
            &data["input"]
        } else {
            tool.map(|(_, input)| input).unwrap_or(&Value::Null)
        };
        self.background.tool(
            kind,
            data,
            name,
            input,
            data["sessionID"].as_str().unwrap_or(self.session_id),
        );
        self.background.publish(&self.events, self.busy);
    }

    fn on_tool(&mut self, kind: &str, data: &Value) {
        self.background_tool(kind, data);
        let Some(id) = data["id"].as_str() else {
            return;
        };
        match kind {
            "session.tool.input.started" => {
                let name = data["name"].as_str().unwrap_or("tool").to_owned();
                let body = tool_body(&name, &Value::Null, ToolOutput::Pending);
                self.tools.insert(id.to_owned(), (name, Value::Null));
                self.events.tool(id, ItemStatus::Running, body);
            }
            "session.tool.called" => {
                let (name, input) = self
                    .tools
                    .entry(id.to_owned())
                    .or_insert_with(|| ("tool".into(), Value::Null));
                *input = data["input"].clone();
                let body = tool_body(name, input, ToolOutput::Pending);
                self.events.tool(id, ItemStatus::Running, body);
            }
            _ => {
                let (name, input) = self
                    .tools
                    .remove(id)
                    .unwrap_or_else(|| ("tool".into(), Value::Null));
                if name == "shell" && self.background.emit_running_shell(&self.events, id, data) {
                    return;
                }
                let (status, output) = if kind == "session.tool.success" {
                    (
                        ItemStatus::Completed,
                        ToolOutput::Succeeded(&data["content"]),
                    )
                } else {
                    (ItemStatus::Failed, ToolOutput::Failed(&data["error"]))
                };
                self.events
                    .tool(id, status, tool_body(&name, &input, output));
            }
        }
    }

    async fn select_model(&mut self, model: &Value) {
        self.turn.select_model(model);
        if self.turn.context_window(&self.catalog).is_some() {
            return;
        }
        let refreshed = tokio::time::timeout(
            CATALOG_REFRESH_TIMEOUT,
            read_location(self.client, "/api/model", &self.policy.cwd),
        )
        .await;
        if let Ok(catalog) = refreshed
            && catalog["data"].is_array()
        {
            self.catalog = catalog;
        }
    }
}

async fn mount_mcp(client: &Client, policy: &Policy, mcp: &McpServerConfig) {
    let body = json!({
        "config": {
            "type": "remote",
            "url": mcp.url,
            "headers": {"Authorization": mcp.authorization},
            "oauth": false,
        }
    });
    let _ = client.put_json(&policy.mcp_path(), body).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Prompt,
    Steer,
}

async fn prompt_body(text: &str, attachments: &[SavedAttachment], delivery: Delivery) -> Value {
    let mut body = json!({"text": prompt_text(text, attachments).trim()});
    if delivery == Delivery::Steer {
        body["delivery"] = json!("steer");
    }
    let mut files = Vec::new();
    for saved in attachments {
        if saved.attachment.is_native_image()
            && let Some(path) = &saved.path
            && tokio::fs::try_exists(path).await.unwrap_or(false)
            && let Ok(url) = url::Url::from_file_path(path)
        {
            files.push(json!({"uri": url.as_str(), "name": saved.attachment.name}));
        }
    }
    if !files.is_empty() {
        body["files"] = Value::Array(files);
    }
    body
}

#[cfg(test)]
mod tests {
    use s1_protocol::attachment::{Attachment, AttachmentKind};
    use std::path::PathBuf;

    use super::*;

    #[tokio::test]
    async fn prompt_uses_file_uris_only_for_existing_native_images() {
        let temp = tempfile::tempdir().unwrap();
        let picture = temp.path().join("test image.png");
        let notes = temp.path().join("notes.txt");
        std::fs::write(&picture, []).unwrap();
        std::fs::write(&notes, []).unwrap();
        let saved = |name: &str, kind, mime: &str, path: PathBuf| SavedAttachment {
            path: Some(path),
            text: None,
            attachment: Attachment {
                kind,
                id: name.into(),
                name: name.into(),
                mime_type: mime.into(),
                size_bytes: 0,
                source: None,
            },
        };
        let attachments = [
            saved(
                "test image.png",
                AttachmentKind::Image,
                "image/png",
                picture.clone(),
            ),
            saved("notes.txt", AttachmentKind::File, "text/plain", notes),
            saved(
                "missing.png",
                AttachmentKind::Image,
                "image/png",
                temp.path().join("missing.png"),
            ),
        ];
        let body = prompt_body("Describe these", &attachments, Delivery::Steer).await;
        assert_eq!(body["delivery"], "steer");
        assert!(body["text"].as_str().unwrap().contains("notes.txt"));
        assert!(body["text"].as_str().unwrap().contains("missing.png"));
        assert_eq!(
            body["files"],
            json!([{
                "uri": url::Url::from_file_path(&picture).unwrap().as_str(),
                "name": "test image.png"
            }])
        );
    }
}
