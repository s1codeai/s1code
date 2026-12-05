use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use s1_protocol::event::{DeltaChannel, StopReason, Usage};
use s1_protocol::item::{ItemStatus, SystemCode};
use s1_protocol::permission::Decision;
use s1_protocol::task::InteractionMode;
use s1_provider::{DriverCommand, DriverEvent, DriverHandle, SessionConfig, StartError};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::normalize::{parse_model_ref, parse_permission, permission_rules, tool_body};
use crate::server::ManagedServer;

pub async fn start_with_server(
    server: Arc<ManagedServer>,
    config: SessionConfig,
) -> Result<DriverHandle, StartError> {
    let (tx, events) = mpsc::unbounded_channel();
    let session_id = open_session(&server, &config, &tx).await?;
    mount_mcp_and_instructions(&server, &session_id, &config).await;

    let sse_rx = server.subscribe(&session_id);
    let (commands, cmd_rx) = mpsc::unbounded_channel();
    let _ = tx.send(DriverEvent::Ready {
        native_id: session_id.clone(),
    });

    tokio::spawn(async move {
        run_loop(server, session_id, config, cmd_rx, sse_rx, tx).await;
    });

    Ok(DriverHandle { commands, events })
}

async fn open_session(
    server: &ManagedServer,
    config: &SessionConfig,
    tx: &mpsc::UnboundedSender<DriverEvent>,
) -> Result<String, StartError> {
    if let Some(resume_id) = &config.resume {
        match server
            .client
            .get_json(&format!("/api/session/{resume_id}"))
            .await
        {
            Ok((status, _)) if status.is_success() => return Ok(resume_id.clone()),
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
        "permissions": permission_rules(config.mode),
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

async fn mount_mcp_and_instructions(
    server: &ManagedServer,
    session_id: &str,
    config: &SessionConfig,
) {
    if let Some(mcp) = &config.mcp {
        let path = format!("/api/experimental/mcp/{}", mcp.name);
        let body = json!({
            "config": {
                "type": "remote",
                "url": mcp.url,
                "headers": {
                    "Authorization": mcp.authorization,
                },
                "oauth": false,
            }
        });
        let _ = server.client.put_json(&path, body).await;
    }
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
    server: Arc<ManagedServer>,
    session_id: String,
    config: SessionConfig,
    mut commands: mpsc::UnboundedReceiver<DriverCommand>,
    mut sse: mpsc::UnboundedReceiver<Value>,
    tx: mpsc::UnboundedSender<DriverEvent>,
) {
    let mut busy = false;
    let mut model = config.model;
    let mut effort = config.effort;
    let mut tools: HashMap<String, (String, Value)> = HashMap::new();
    let mut approvals: HashSet<String> = HashSet::new();
    let mut usage = Usage::default();

    enum Input {
        Command(Option<DriverCommand>),
        Event(Option<Value>),
    }

    loop {
        let input = tokio::select! {
            command = commands.recv() => Input::Command(command),
            event = sse.recv() => Input::Event(event),
        };
        match input {
            Input::Command(None | Some(DriverCommand::Shutdown)) => {
                server.unsubscribe(&session_id);
                return;
            }
            Input::Command(Some(DriverCommand::Prompt {
                text, attachments, ..
            })) => {
                let mut body = json!({"text": text});
                if busy {
                    body["delivery"] = json!("steer");
                }
                let files: Vec<Value> = attachments
                    .iter()
                    .filter_map(|item| {
                        let path = item.path.as_ref()?;
                        Some(json!({
                            "path": path,
                            "mime": item.attachment.mime_type,
                            "filename": item.attachment.name,
                        }))
                    })
                    .collect();
                if !files.is_empty() {
                    body["files"] = Value::Array(files);
                }
                let was_busy = busy;
                if !was_busy {
                    busy = true;
                    usage = Usage::default();
                }
                let res = server
                    .client
                    .post_json(&format!("/api/session/{session_id}/prompt"), body)
                    .await;
                if !matches!(res, Ok((status, _)) if status.is_success()) {
                    if was_busy {
                        let _ = tx.send(DriverEvent::SteerRejected { text, attachments });
                    } else {
                        busy = false;
                        let detail = match res {
                            Ok((status, _)) => format!("OpenCode prompt failed ({status})"),
                            Err(err) => err.to_string(),
                        };
                        let _ = tx.send(DriverEvent::TurnEnded {
                            stop: StopReason::Failed,
                            failure: Some((SystemCode::AgentError, detail)),
                            usage: Usage::default(),
                        });
                    }
                }
            }
            Input::Command(Some(DriverCommand::Interrupt)) => {
                let _ = server
                    .client
                    .post_json(&format!("/api/session/{session_id}/interrupt"), json!({}))
                    .await;
                for req_id in approvals.drain() {
                    let _ = server
                        .client
                        .post_json(
                            &format!("/api/session/{session_id}/permission/{req_id}/reply"),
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
                    model = options.model;
                }
                if options.effort.is_some() {
                    effort = options.effort;
                }
                if let Some(model_ref) = model
                    .as_deref()
                    .and_then(|m| parse_model_ref(m, effort.as_deref()))
                {
                    let _ = server
                        .client
                        .post_json(
                            &format!("/api/session/{session_id}/model"),
                            json!({"model": model_ref}),
                        )
                        .await;
                }
            }
            Input::Command(Some(DriverCommand::SetInteractionMode(mode))) => {
                let agent = match mode {
                    InteractionMode::Plan => "plan",
                    InteractionMode::Default => "build",
                };
                let _ = server
                    .client
                    .post_json(
                        &format!("/api/session/{session_id}/agent"),
                        json!({"agent": agent}),
                    )
                    .await;
            }
            Input::Command(Some(DriverCommand::Answer {
                request_key,
                decision,
            })) => {
                approvals.remove(&request_key);
                let reply = match decision {
                    Decision::AllowOnce => "once",
                    Decision::AllowSession => "always",
                    Decision::Deny => "reject",
                };
                let _ = server
                    .client
                    .post_json(
                        &format!("/api/session/{session_id}/permission/{request_key}/reply"),
                        json!({"decision": reply}),
                    )
                    .await;
            }
            Input::Command(Some(DriverCommand::AnswerQuestion {
                request_key,
                answers,
            })) => {
                let _ = server
                    .client
                    .post_json(
                        &format!("/api/session/{session_id}/form/{request_key}/reply"),
                        json!({"answer": answers}),
                    )
                    .await;
            }
            Input::Command(Some(DriverCommand::SetMode(_))) => {}
            Input::Event(None) => {
                let _ = tx.send(DriverEvent::Exited {
                    detail: "OpenCode event stream closed".into(),
                });
                server.unsubscribe(&session_id);
                return;
            }
            Input::Event(Some(event)) => {
                let data = &event["data"];
                match event["type"].as_str() {
                    Some("session.text.delta") => {
                        if let Some(delta) = data["delta"].as_str() {
                            let msg = data["assistantMessageID"].as_str().unwrap_or("m");
                            let ord = data["ordinal"].as_u64().unwrap_or(0);
                            let _ = tx.send(DriverEvent::Text {
                                key: format!("{msg}:text:{ord}"),
                                channel: DeltaChannel::Message,
                                delta: delta.to_owned(),
                            });
                        }
                    }
                    Some("session.text.ended") => {
                        let msg = data["assistantMessageID"].as_str().unwrap_or("m");
                        let ord = data["ordinal"].as_u64().unwrap_or(0);
                        let _ = tx.send(DriverEvent::TextDone {
                            key: format!("{msg}:text:{ord}"),
                            channel: DeltaChannel::Message,
                            text: data["text"].as_str().map(str::to_owned),
                        });
                    }
                    Some("session.reasoning.delta") => {
                        if let Some(delta) = data["delta"].as_str() {
                            let msg = data["assistantMessageID"].as_str().unwrap_or("m");
                            let ord = data["ordinal"].as_u64().unwrap_or(0);
                            let _ = tx.send(DriverEvent::Text {
                                key: format!("{msg}:reasoning:{ord}"),
                                channel: DeltaChannel::Thought,
                                delta: delta.to_owned(),
                            });
                        }
                    }
                    Some("session.reasoning.ended") => {
                        let msg = data["assistantMessageID"].as_str().unwrap_or("m");
                        let ord = data["ordinal"].as_u64().unwrap_or(0);
                        let _ = tx.send(DriverEvent::TextDone {
                            key: format!("{msg}:reasoning:{ord}"),
                            channel: DeltaChannel::Thought,
                            text: data["text"].as_str().map(str::to_owned),
                        });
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
                    Some("permission.asked") => {
                        if let Some(req) = parse_permission(data) {
                            approvals.insert(req.request_key.clone());
                            let _ = tx.send(DriverEvent::Approval(req));
                        }
                    }
                    Some("permission.replied") => {
                        if let Some(req_id) = data["requestID"].as_str()
                            && approvals.remove(req_id)
                        {
                            let _ = tx.send(DriverEvent::ApprovalWithdrawn {
                                request_key: req_id.to_owned(),
                            });
                        }
                    }
                    Some("session.usage.updated") => {
                        let tokens = &data["tokens"];
                        if let Some(input) = tokens["input"].as_u64() {
                            usage.input_tokens = Some(input);
                        }
                        if let Some(output) = tokens["output"].as_u64() {
                            usage.output_tokens = Some(output);
                        }
                    }
                    Some("session.execution.succeeded") => {
                        busy = false;
                        approvals.clear();
                        let _ = tx.send(DriverEvent::TurnEnded {
                            stop: StopReason::EndTurn,
                            failure: None,
                            usage: std::mem::take(&mut usage),
                        });
                    }
                    Some("session.execution.interrupted") => {
                        busy = false;
                        approvals.clear();
                        let _ = tx.send(DriverEvent::TurnEnded {
                            stop: StopReason::Cancelled,
                            failure: None,
                            usage: std::mem::take(&mut usage),
                        });
                    }
                    Some("session.execution.failed") => {
                        busy = false;
                        approvals.clear();
                        let msg = data["error"]["message"]
                            .as_str()
                            .unwrap_or("OpenCode turn failed")
                            .to_owned();
                        let _ = tx.send(DriverEvent::TurnEnded {
                            stop: StopReason::Failed,
                            failure: Some((SystemCode::AgentError, msg)),
                            usage: std::mem::take(&mut usage),
                        });
                    }
                    _ => {}
                }
            }
        }
    }
}
