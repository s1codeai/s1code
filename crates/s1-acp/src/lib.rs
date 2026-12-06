mod agy_children;
mod client_policy;
pub mod mcp;
pub mod probe;
pub mod profile;
pub mod protocol;
pub mod session;

use s1_protocol::model::Capabilities;
use s1_provider::{
    BoxFuture, DriverHandle, LaunchCommand, Provider, ProviderStatus, SessionConfig, StartError,
};

pub use profile::{AcpProfile, ProbeStrategy};

#[derive(Clone, Debug)]
pub struct AcpProvider {
    profile: AcpProfile,
}

impl AcpProvider {
    pub fn new(profile: AcpProfile) -> Self {
        Self { profile }
    }

    pub fn generic() -> Self {
        Self::new(AcpProfile::generic())
    }

    pub fn agy() -> Self {
        Self::new(AcpProfile::agy())
    }

    pub fn dsh() -> Self {
        Self::new(AcpProfile::dsh())
    }

    pub fn profile(&self) -> &AcpProfile {
        &self.profile
    }
}

impl Provider for AcpProvider {
    fn capabilities(&self) -> Capabilities {
        self.profile.capabilities.clone()
    }

    fn start(&self, config: SessionConfig) -> BoxFuture<Result<DriverHandle, StartError>> {
        let profile = self.profile.clone();
        Box::pin(session::start(profile, config))
    }

    fn probe(&self, command: LaunchCommand) -> BoxFuture<ProviderStatus> {
        let profile = self.profile.clone();
        Box::pin(async move { probe::probe(&profile, command).await })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use s1_protocol::event::{DeltaChannel, StopReason};
    use s1_protocol::item::{ActionCode, ItemBody, ItemStatus};
    use s1_provider::{ApprovalRequest, DriverEvent, SubagentUpdate};
    use serde_json::{Value, json};
    use tokio::sync::mpsc;

    use crate::agy_children::Profile;
    use crate::protocol::{Meter, parse_session_meta, tool_body};
    use crate::session::{Subagents, emit_update, permission_event};

    #[test]
    fn web_search_uses_search_and_keeps_fetch_and_local_search_distinct() {
        let search = tool_body(
            &json!({"kind": "fetch", "title": "Web Search", "rawInput": {"query": "rust tokio"}}),
            "search",
        );
        assert!(matches!(
            search,
            ItemBody::Generic { action: ActionCode::Search, target: Some(query), .. } if query == "rust tokio"
        ));
        for (kind, title, expected) in [
            ("fetch", "Web Fetch", ActionCode::Fetch),
            ("search", "Find in files", ActionCode::Search),
        ] {
            assert_eq!(
                tool_body(&json!({"kind": kind, "title": title}), "tool").action(),
                Some(expected)
            );
        }
    }

    #[test]
    fn replays_standard_plan_updates() {
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::new("", Profile::default());
        for status in ["pending", "in_progress", "completed"] {
            let entries =
                json!([{"content": "Inspect the parser", "status": status, "priority": "medium"}]);
            emit_update(
                &json!({"sessionUpdate": "plan", "entries": entries}),
                &tx,
                &mut tools,
                &mut subagents,
            );
            assert_eq!(
                events.try_recv().unwrap(),
                DriverEvent::Plan {
                    entries: serde_json::from_value(entries).unwrap()
                }
            );
        }
    }

    #[test]
    fn acp_read_uses_only_image_locations() {
        for (kind, path, expected) in [
            ("read", "/workspace/mockup.PNG", true),
            ("read", "note.txt", false),
            ("edit", "mockup.png", false),
        ] {
            let body = tool_body(
                &json!({"kind": kind, "locations": [{"path": path}]}),
                "tool",
            );
            assert_eq!(
                serde_json::to_value(body).unwrap()["viewed_image_path"].as_str(),
                expected.then_some(path)
            );
        }
    }

    #[test]
    fn parses_recorded_dsh_discovery_config_options() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/dsh-discovery.json")).unwrap();
        let meta = parse_session_meta(&fixture["session_new"]);
        assert_eq!(meta.model_config_id.as_deref(), Some("model"));
        assert_eq!(meta.effort_config_id.as_deref(), Some("reasoning_effort"));
        assert_eq!(meta.efforts, vec!["off", "low", "high", "max"]);
        assert_eq!(meta.models.len(), 1);
        assert_eq!(
            meta.models[0].model_id,
            "[\"deepseek-official\",\"deepseek-v4-flash\"]"
        );
        assert_eq!(meta.models[0].name, "deepseek-v4-flash");
        assert!(meta.models[0].is_default);
        assert_eq!(meta.models[0].default_effort.as_deref(), Some("high"));
    }

    #[test]
    fn serializes_the_agents_effort_label_separately_from_its_id() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/dsh-discovery.json")).unwrap();
        let meta = parse_session_meta(&fixture["session_new"]);
        let model = serde_json::to_value(&meta.models[0]).unwrap();
        assert_eq!(model["efforts"][0], "off");
        assert_eq!(model["effort_names"]["off"], "Off");
    }

    #[test]
    fn parses_recorded_agy_discovery_models_and_modes() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/agy-discovery.json")).unwrap();
        let meta = parse_session_meta(&fixture["session_new"]);
        assert!(meta.has_legacy_modes);
        assert!(meta.has_legacy_models);
        assert_eq!(meta.models.len(), 2);
        assert_eq!(meta.models[0].model_id, "gemini-4-neon-high");
        assert!(meta.models[0].is_default);
        assert_eq!(meta.efforts, vec!["low", "medium", "high", "xhigh"]);
    }

    #[test]
    fn usage_updates_and_turn_usage_build_one_context_report() {
        let mut meter = Meter::default();
        assert_eq!(meter.gauge(&json!({"used": 0, "size": 1048576})), None);
        let gauge = meter
            .gauge(&json!({"used": 9655, "size": 1048576}))
            .unwrap();
        assert!(gauge.slices.is_empty());
        let usage = meter.turn(&json!({"inputTokens": 9632, "outputTokens": 23, "cachedReadTokens": 0, "thoughtTokens": 21, "totalTokens": 9655}));
        assert_eq!(usage.context_tokens, Some(9655));
        assert_eq!(usage.context_window, Some(1048576));
        assert_eq!(usage.input_tokens, Some(9632));
        let report = meter.report().unwrap();
        assert_eq!(report.used, 9655);
        assert!(!report.slices.is_empty());
    }

    #[test]
    fn recorded_subagent_mirrors_its_gated_tool_and_approval_into_the_child() {
        let frames: Vec<Value> =
            serde_json::from_str(include_str!("../tests/fixtures/agy-subagent.json")).unwrap();
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::new("", Profile::default());
        for frame in &frames {
            match frame["method"].as_str() {
                Some("session/request_permission") => {
                    let event = permission_event(
                        frame["id"].to_string(),
                        &frame["params"]["toolCall"],
                        &tools,
                        &mut subagents,
                    );
                    let _ = tx.send(event);
                }
                _ => emit_update(&frame["params"]["update"], &tx, &mut tools, &mut subagents),
            }
        }
        subagents.finish(StopReason::EndTurn, &tools, &tx);
        let launch = "call_1943731596960905078";
        let mut seen = Vec::new();
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        let wrapped: Vec<&DriverEvent> = seen
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Subagent {
                    key,
                    update: SubagentUpdate::Event(inner),
                } if key == launch => Some(inner.as_ref()),
                _ => None,
            })
            .collect();
        assert!(seen.iter().any(|event| matches!(
            event,
            DriverEvent::Subagent { key, update: SubagentUpdate::Started { title: Some(title), .. } }
                if key == launch && title == "Command Runner"
        )));
        assert!(wrapped.iter().any(|event| matches!(
            event,
            DriverEvent::Approval(request) if request.tool_key.as_deref().is_some_and(|k| k.ends_with("call_11080732965158502681"))
        )));
        assert!(!seen.iter().any(|event| matches!(
            event,
            DriverEvent::Tool { key, .. } | DriverEvent::Approval(ApprovalRequest { tool_key: Some(key), .. })
                if key.contains(':')
        )));
    }

    #[test]
    fn recorded_edit_finishes_with_the_same_id_and_diff() {
        let updates: Vec<Value> =
            serde_json::from_str(include_str!("../tests/fixtures/agy-edit.json")).unwrap();
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let mut subagents = Subagents::new("", Profile::default());
        for update in &updates {
            emit_update(update, &tx, &mut tools, &mut subagents);
            let DriverEvent::Tool {
                key, status, body, ..
            } = events.try_recv().unwrap()
            else {
                panic!("expected tool")
            };
            assert_eq!(key, updates[0]["toolCallId"].as_str().unwrap());
            if update["status"] == "completed" {
                assert_eq!(status, ItemStatus::Completed);
                assert!(matches!(
                    body,
                    ItemBody::EditDiff {
                        added: 2,
                        removed: 2,
                        ..
                    }
                ));
            }
        }
    }

    #[test]
    fn transcript_follows_a_child_into_its_own_chat_and_settles_it_on_report() {
        let parent = "1b00ccbe-cc3c-4829-8eb6-3b3be8a47ec5";
        let child = "e07f031c-b513-44a4-ab3b-ca9bc53a349d";
        let base = tempfile::tempdir().unwrap();
        let brain = base.path().join("antigravity-cli/brain");
        let system = |id: &str| brain.join(id).join(".system_generated");
        std::fs::create_dir_all(system(parent).join("messages")).unwrap();
        std::fs::create_dir_all(system(parent).join("subagents")).unwrap();
        std::fs::create_dir_all(system(child).join("logs")).unwrap();
        let mut subagents = Subagents::new(parent, Profile::at(vec![base.path().to_path_buf()]));
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut tools = HashMap::new();
        let launch = "call_launch";
        let prompt = "Run ls, create sub-gemini.txt and report back.";
        emit_update(
            &json!({"sessionUpdate": "tool_call", "toolCallId": launch, "name": "invoke_subagent", "status": "in_progress", "kind": "other", "title": "Run invoke_subagent", "rawInput": {"Prompt": prompt, "Role": "Workspace Command Runner", "TypeName": "self"}}),
            &tx,
            &mut tools,
            &mut subagents,
        );
        std::fs::write(
            system(parent).join(format!("subagents/{child}.json")),
            json!({"conversationId": child, "subagentDescriptor": {"typeName": "self", "role": "Workspace Command Runner"}, "state": "SUBAGENT_STATE_ALIVE", "spawnStepIndex": 2}).to_string(),
        )
        .unwrap();
        let command = "ls && printf 'hello' > sub-gemini.txt";
        let gated = format!("{child}:call_9");
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": gated, "name": "run_command", "args": {"CommandLine": command, "WaitMsBeforeAsync": 5000}, "status": "pending", "kind": "execute", "title": command, "rawInput": {"CommandLine": command, "WaitMsBeforeAsync": 5000}});
        emit_update(&call, &tx, &mut tools, &mut subagents);
        let approval = permission_event("7".into(), &call, &tools, &mut subagents);
        let transcript = system(child).join("logs/transcript.jsonl");
        let report = "Created sub-gemini.txt; ls showed fixture.";
        let lines = [
            json!({"step_index": 0, "type": "SYSTEM_MESSAGE", "status": "DONE", "content": format!("<SYSTEM_MESSAGE>\n[Message] sender={parent} content={prompt}\n</SYSTEM_MESSAGE>")}),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE", "thinking": "List first, then write the file.", "tool_calls": [{"name": "run_command", "args": {"CommandLine": serde_json::to_string(command).unwrap(), "WaitMsBeforeAsync": "5000"}}]}),
            json!({"step_index": 2, "type": "GENERIC", "status": "DONE", "content": "Command exited with code 0.\n\nCommand output:\nfixture\n"}),
            json!({"step_index": 3, "type": "PLANNER_RESPONSE", "status": "DONE", "tool_calls": [{"name": "send_message", "args": {"Message": serde_json::to_string(report).unwrap(), "Recipient": serde_json::to_string(parent).unwrap()}}]}),
            json!({"step_index": 4, "type": "GENERIC", "status": "DONE", "content": "Message sent"}),
            json!({"step_index": 5, "type": "PLANNER_RESPONSE", "status": "DONE", "content": "Done. Reported to parent."}),
        ];
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(&transcript, text).unwrap();
        subagents.requests.remove("7");
        let mut done = call.clone();
        done["status"] = json!("completed");
        emit_update(&done, &tx, &mut tools, &mut subagents);
        std::fs::write(
            system(parent).join("messages/m1.json"),
            json!({"id": "m1", "recipient": parent, "sender": child, "content": report})
                .to_string(),
        )
        .unwrap();
        subagents.poll(&tools, &tx);
        let mut seen = vec![approval];
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        let child_tools: HashSet<String> = seen
            .iter()
            .filter_map(|event| match event {
                DriverEvent::Subagent {
                    key,
                    update: SubagentUpdate::Event(inner),
                } if key == launch => match inner.as_ref() {
                    DriverEvent::Tool { key, .. } => Some(key.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(child_tools, HashSet::from([gated]));
        assert!(seen.iter().any(|event| matches!(
            event,
            DriverEvent::Tool {
                key,
                status: ItemStatus::Completed,
                body: ItemBody::Generic { action: ActionCode::Delegate, result: Some(Value::String(text)), .. },
                ..
            } if key == launch && text == report
        )));
        let _ = DeltaChannel::Message;
    }
}
