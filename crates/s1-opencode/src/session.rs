use std::collections::HashMap;
use std::sync::Arc;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ItemStatus, SystemCode};
use s1_protocol::permission::Decision;
use s1_protocol::task::InteractionMode;
use s1_provider::attachment::{SavedAttachment, prompt_text};
use s1_provider::{
    DriverCommand, DriverEvent, DriverHandle, McpServerConfig, SessionConfig, StartError,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::http::{Client, location_query};
use crate::normalize::{parse_model_ref, parse_permission, tool_body};
use crate::policy::{Policy, check_response, read_location, rule};
use crate::recovery::{Snapshot, TurnState, snapshot};
use crate::server::{ManagedServer, StreamEvent};

pub async fn start_with_server(
    server: Arc<ManagedServer>,
    config: SessionConfig,
) -> Result<DriverHandle, StartError> {
    let lease = server
        .borrow()
        .ok_or_else(|| StartError::Failed("OpenCode server exited".into()))?;
    server.wait_connected().await?;
    let (tx, events) = mpsc::unbounded_channel();
    let mut policy = Policy::new(&config);
    policy.refresh_agents(&server.client).await;
    let session_id = open_session(&server, &config, &mut policy, &tx).await?;
    mount_instructions(&server, &session_id, &config).await;

    let sse_rx = server.subscribe(&session_id);
    let (commands, cmd_rx) = mpsc::unbounded_channel();
    let _ = tx.send(DriverEvent::Ready {
        native_id: session_id.clone(),
    });

    tokio::spawn(async move {
        run_loop(&server, &session_id, config.mcp, policy, cmd_rx, sse_rx, tx).await;
        server.unsubscribe(&session_id);
        drop(lease);
    });

    Ok(DriverHandle { commands, events })
}

async fn open_session(
    server: &ManagedServer,
    config: &SessionConfig,
    policy: &mut Policy,
    tx: &mpsc::UnboundedSender<DriverEvent>,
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
            Ok((status, _)) => {
                let _ = tx.send(DriverEvent::ResumeFailed {
                    detail: format!("OpenCode session {resume_id} unavailable ({status})"),
                });
            }
            Err(err) => {
                let _ = tx.send(DriverEvent::ResumeFailed {
                    detail: err.to_string(),
                });
            }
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

    let (status, resp) = server
        .client
        .post_json("/api/session", body)
        .await
        .map_err(|e| StartError::Failed(e.to_string()))?;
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

async fn mount_mcp(client: &Client, policy: &Policy, mcp: &McpServerConfig) {
    let path = location_query(
        &format!("/api/experimental/mcp/{}", policy.mcp),
        &policy.cwd,
    );
    let body = json!({
        "config": {
            "type": "remote",
            "url": mcp.url,
            "headers": {"Authorization": mcp.authorization},
            "oauth": false,
        }
    });
    let _ = client.put_json(&path, body).await;
}

async fn mount_instructions(server: &ManagedServer, session_id: &str, config: &SessionConfig) {
    for instruction in &config.instructions {
        if instruction.text.trim().is_empty() {
            continue;
        }
        let path = format!(
            "/api/experimental/session/{session_id}/instructions/entries/{}",
            instruction.key
        );
        let _ = server
            .client
            .put_json(&path, json!({"value": instruction.text}))
            .await;
    }
}

async fn run_loop(
    server: &ManagedServer,
    session_id: &str,
    mcp: Option<McpServerConfig>,
    mut policy: Policy,
    mut commands: mpsc::UnboundedReceiver<DriverCommand>,
    mut sse: mpsc::UnboundedReceiver<StreamEvent>,
    tx: mpsc::UnboundedSender<DriverEvent>,
) {
    let client = &server.client;
    let mut busy = false;
    let mut prompt_id = None;
    let mut tools: HashMap<String, (String, Value)> = HashMap::new();
    let mut approvals: HashMap<String, Value> = HashMap::new();
    let mut turn = TurnState::default();
    let mut catalog = read_location(client, "/api/model", &policy.cwd).await;

    enum Input {
        Command(Option<DriverCommand>),
        Event(Option<StreamEvent>),
    }

    loop {
        let input = tokio::select! {
            command = commands.recv() => Input::Command(command),
            event = sse.recv() => Input::Event(event),
        };
        match input {
            Input::Command(None | Some(DriverCommand::Shutdown)) => {
                if busy {
                    let _ = client
                        .post_json(&format!("/api/session/{session_id}/interrupt"), json!({}))
                        .await;
                }
                if mcp.is_some() {
                    let _ = client
                        .request(
                            http::Method::DELETE,
                            &location_query(
                                &format!("/api/experimental/mcp/{}", policy.mcp),
                                &policy.cwd,
                            ),
                            None,
                        )
                        .await;
                }
                return;
            }
            Input::Command(Some(DriverCommand::Prompt {
                text, attachments, ..
            })) => {
                let body = prompt_body(&text, &attachments, busy).await;
                let result = async {
                    if !busy {
                        policy.sync(client, session_id).await?;
                        if let Some(mcp) = &mcp {
                            mount_mcp(client, &policy, mcp).await;
                        }
                    }
                    check_response(
                        client
                            .post_json(&format!("/api/session/{session_id}/prompt"), body)
                            .await,
                        "send OpenCode prompt",
                    )
                }
                .await;
                match result {
                    Ok(reply) if !busy => {
                        busy = true;
                        turn = TurnState::default();
                        prompt_id = reply["data"]["id"].as_str().map(str::to_owned);
                    }
                    Ok(_) => {}
                    Err(_) if busy => {
                        let _ = tx.send(DriverEvent::SteerRejected { text, attachments });
                    }
                    Err(error) => {
                        finish(
                            &tx,
                            StopReason::Failed,
                            Some(error.to_string()),
                            Usage::default(),
                        );
                    }
                }
            }
            Input::Command(Some(DriverCommand::Interrupt)) => {
                let _ = server
                    .client
                    .post_json(&format!("/api/session/{session_id}/interrupt"), json!({}))
                    .await;
                for (req_id, request) in approvals.drain() {
                    let asker = request["sessionID"].as_str().unwrap_or(session_id);
                    let _ = client
                        .post_json(
                            &format!("/api/session/{asker}/permission/{req_id}/reply"),
                            json!({"decision": "reject"}),
                        )
                        .await;
                    let _ = tx.send(DriverEvent::ApprovalWithdrawn {
                        request_key: req_id,
                    });
                }
            }
            Input::Command(Some(DriverCommand::Configure(options))) => {
                if options.model.is_some() {
                    policy.model = options.model;
                }
                if options.effort.is_some() {
                    policy.effort = options.effort;
                }
                if let Some(model_ref) = policy
                    .model
                    .as_deref()
                    .and_then(|m| parse_model_ref(m, policy.effort.as_deref()))
                {
                    let _ = client
                        .post_json(
                            &format!("/api/session/{session_id}/model"),
                            json!({"model": model_ref}),
                        )
                        .await;
                }
            }
            Input::Command(Some(DriverCommand::SetInteractionMode(mode))) => {
                policy.interaction = mode;
                let _ = policy.sync(client, session_id).await;
            }
            Input::Command(Some(DriverCommand::SetMode(mode))) => {
                policy.mode = mode;
                let _ = policy.sync(client, session_id).await;
            }
            Input::Command(Some(DriverCommand::Answer {
                request_key,
                decision,
            })) => {
                if let Some(request) = approvals.remove(&request_key) {
                    answer_permission(client, &mut policy, &request_key, &request, decision).await;
                }
            }
            Input::Command(Some(DriverCommand::AnswerQuestion { .. })) => {}
            Input::Event(None) => {
                let _ = tx.send(DriverEvent::Exited {
                    detail: "OpenCode event stream closed".into(),
                });
                return;
            }
            Input::Event(Some(StreamEvent::Reconnected)) if busy => {
                let recovery = tokio::time::timeout(
                    std::time::Duration::from_secs(10),
                    snapshot(client, session_id, prompt_id.as_deref(), &policy.children),
                )
                .await;
                match recovery {
                    Ok(Ok(Snapshot {
                        messages,
                        active,
                        pending,
                    })) => {
                        let outcome = turn.restore(&tx, &messages, &catalog, active);
                        if active {
                            for (asker, requests) in pending {
                                restore_requests(client, &tx, &mut approvals, &asker, &requests)
                                    .await;
                            }
                        } else {
                            busy = false;
                            withdraw(&tx, &mut approvals);
                            let detail = (outcome == StopReason::Failed)
                                .then(|| "OpenCode turn failed while reconnecting".into());
                            finish(&tx, outcome, detail, std::mem::take(&mut turn.total));
                        }
                    }
                    _ => {
                        let _ = tx.send(DriverEvent::Exited {
                            detail: "Could not reconcile the OpenCode turn after reconnecting"
                                .into(),
                        });
                        return;
                    }
                }
            }
            Input::Event(Some(StreamEvent::Reconnected)) => {}
            Input::Event(Some(StreamEvent::Native(event))) => {
                let data = &event["data"];
                let asker = data["sessionID"].as_str().unwrap_or(session_id);
                if event["type"] == "session.created" && asker != session_id {
                    policy.children.insert(asker.to_owned());
                }
                match event["type"].as_str() {
                    Some("session.text.delta") => {
                        turn.emit_text(&tx, data, "text", DeltaChannel::Message, false);
                    }
                    Some("session.text.ended") => {
                        turn.emit_text(&tx, data, "text", DeltaChannel::Message, true);
                    }
                    Some("session.reasoning.delta") => {
                        turn.emit_text(&tx, data, "reasoning", DeltaChannel::Thought, false);
                    }
                    Some("session.reasoning.ended") => {
                        turn.emit_text(&tx, data, "reasoning", DeltaChannel::Thought, true);
                    }
                    Some("session.tool.input.started") => {
                        if let Some(id) = data["id"].as_str() {
                            let name = data["name"].as_str().unwrap_or("tool").to_owned();
                            tools.insert(id.to_owned(), (name.clone(), Value::Null));
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: ItemStatus::Running,
                                body: tool_body(&name, &Value::Null, None, false),
                                urgent: true,
                            });
                        }
                    }
                    Some("session.tool.called") => {
                        if let Some(id) = data["id"].as_str() {
                            let entry = tools
                                .entry(id.to_owned())
                                .or_insert_with(|| ("tool".into(), Value::Null));
                            entry.1 = data["input"].clone();
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: ItemStatus::Running,
                                body: tool_body(&entry.0, &entry.1, None, false),
                                urgent: true,
                            });
                        }
                    }
                    Some("session.tool.success") => {
                        if let Some(id) = data["id"].as_str() {
                            let (name, input) = tools
                                .remove(id)
                                .unwrap_or_else(|| ("tool".into(), Value::Null));
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: ItemStatus::Completed,
                                body: tool_body(&name, &input, Some(&data["content"]), false),
                                urgent: true,
                            });
                        }
                    }
                    Some("session.tool.failed") => {
                        if let Some(id) = data["id"].as_str() {
                            let (name, input) = tools
                                .remove(id)
                                .unwrap_or_else(|| ("tool".into(), Value::Null));
                            let _ = tx.send(DriverEvent::Tool {
                                key: id.to_owned(),
                                status: ItemStatus::Failed,
                                body: tool_body(&name, &input, Some(&data["error"]), true),
                                urgent: true,
                            });
                        }
                    }
                    Some("permission.asked") if busy => {
                        show_permission(&tx, &mut approvals, data);
                    }
                    Some("permission.replied") => {
                        if let Some(req_id) = data["requestID"].as_str()
                            && approvals.remove(req_id).is_some()
                        {
                            let _ = tx.send(DriverEvent::ApprovalWithdrawn {
                                request_key: req_id.to_owned(),
                            });
                        }
                    }
                    Some("form.created") => cancel_form(client, &data["form"]).await,
                    Some("session.step.ended" | "session.step.failed")
                        if busy && asker == session_id =>
                    {
                        turn.add(
                            data["assistantMessageID"].as_str(),
                            &data["tokens"],
                            &catalog,
                        );
                    }
                    Some(
                        kind @ ("session.execution.succeeded"
                        | "session.execution.interrupted"
                        | "session.execution.failed"),
                    ) if busy && asker == session_id => {
                        busy = false;
                        withdraw(&tx, &mut approvals);
                        let (stop, detail) = match kind {
                            "session.execution.succeeded" => (StopReason::EndTurn, None),
                            "session.execution.interrupted" => (StopReason::Cancelled, None),
                            _ => (
                                StopReason::Failed,
                                Some(
                                    data["error"]["message"]
                                        .as_str()
                                        .unwrap_or("OpenCode turn failed")
                                        .to_owned(),
                                ),
                            ),
                        };
                        finish(&tx, stop, detail, std::mem::take(&mut turn.total));
                    }
                    Some("session.step.started") if busy && asker == session_id => {
                        turn.select_model(&data["model"]);
                        if turn.context_window(&catalog).is_none() {
                            let refreshed = tokio::time::timeout(
                                std::time::Duration::from_secs(2),
                                read_location(client, "/api/model", &policy.cwd),
                            )
                            .await;
                            if let Ok(catalog_update) = refreshed
                                && catalog_update["data"].is_array()
                            {
                                catalog = catalog_update;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn prompt_body(text: &str, attachments: &[SavedAttachment], steer: bool) -> Value {
    let mut body = json!({"text": prompt_text(text, attachments).trim()});
    if steer {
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

async fn answer_permission(
    client: &Client,
    policy: &mut Policy,
    key: &str,
    request: &Value,
    decision: Decision,
) {
    let Some(session) = request["sessionID"].as_str() else {
        return;
    };
    let action = request["action"].as_str().unwrap_or_default();
    if decision == Decision::AllowSession {
        let grants = policy.session_grants(session);
        for pattern in request["save"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let grant = rule(action, pattern, "allow");
            if !grants.contains(&grant) {
                grants.push(grant);
            }
        }
        let _ = policy.write_rules(client, session).await;
    }
    let body = if decision == Decision::Deny {
        let resources = request["resources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let target = if resources.is_empty() {
            String::new()
        } else {
            format!(" ({resources})")
        };
        let _ = client.post_json(
            &format!("/api/session/{session}/synthetic"),
            json!({
                "text": format!("The user declined the {action} request{target}. Do not retry it; continue without it or ask the user how to proceed."),
                "delivery": "steer",
                "resume": false
            }),
        ).await;
        json!({"decision": "reject", "message": "The user declined this request."})
    } else {
        json!({"decision": "once"})
    };
    let _ = client
        .post_json(
            &format!("/api/session/{session}/permission/{key}/reply"),
            body,
        )
        .await;
}

fn withdraw(tx: &mpsc::UnboundedSender<DriverEvent>, approvals: &mut HashMap<String, Value>) {
    for (request_key, _) in approvals.drain() {
        let _ = tx.send(DriverEvent::ApprovalWithdrawn { request_key });
    }
}

fn finish(
    tx: &mpsc::UnboundedSender<DriverEvent>,
    stop: StopReason,
    detail: Option<String>,
    usage: Usage,
) {
    let _ = tx.send(DriverEvent::TurnEnded {
        stop,
        failure: detail.map(|detail| (SystemCode::AgentError, detail)),
        usage,
    });
}

async fn cancel_form(client: &Client, form: &Value) {
    if let (Some(asker), Some(id)) = (form["sessionID"].as_str(), form["id"].as_str()) {
        let _ = client.request(
            http::Method::DELETE,
            &format!("/api/session/{asker}/form/{id}"),
            Some(json!({"message": "This client cannot display the question. Continue without an answer."})),
        ).await;
    }
}

fn show_permission(
    tx: &mpsc::UnboundedSender<DriverEvent>,
    approvals: &mut HashMap<String, Value>,
    data: &Value,
) {
    if let Some(request) = parse_permission(data)
        && !approvals.contains_key(&request.request_key)
    {
        approvals.insert(request.request_key.clone(), data.clone());
        let _ = tx.send(DriverEvent::Approval(request));
    }
}

async fn restore_requests(
    client: &Client,
    tx: &mpsc::UnboundedSender<DriverEvent>,
    approvals: &mut HashMap<String, Value>,
    asker: &str,
    requests: &crate::recovery::Pending,
) {
    approvals.retain(|key, request| {
        if request["sessionID"] == asker
            && !requests
                .permissions
                .iter()
                .any(|entry| entry["id"] == key.as_str())
        {
            let _ = tx.send(DriverEvent::ApprovalWithdrawn {
                request_key: key.clone(),
            });
            false
        } else {
            true
        }
    });
    for request in &requests.permissions {
        show_permission(tx, approvals, request);
    }
    for form in &requests.forms {
        cancel_form(client, form).await;
    }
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
        let body = prompt_body("Describe these", &attachments, true).await;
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
