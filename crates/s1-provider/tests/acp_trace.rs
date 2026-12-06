use s1_protocol::item::ItemStatus;
use s1_provider::diff::line_diff;
use serde_json::Value;

use s1_provider::driver::{DriverCommand, DriverEvent, Provider, SessionConfig};
use s1_provider::{Env, acp::AgyProvider};

#[tokio::test]
#[ignore = "requires a signed-in agy CLI"]
async fn local_agy_completes_a_turn_in_a_temporary_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let provider = AgyProvider;
    let config = SessionConfig {
        thread_key: "agy-smoke".into(),
        cwd: dir.path().canonicalize().unwrap(),
        env: std::env::vars().collect::<Env>(),
        program: "agy".into(),
        args: vec![],
        mode: s1_protocol::permission::PermissionMode::ApprovalRequired,
        resume: None,
        resume_at: None,
        model: None,
        effort: None,
        service_tier: None,
        title: None,
        client_name: "s1code".into(),
        client_version: "0".into(),
        mcp: None,
        instructions: vec![],
        interaction_mode: Default::default(),
        auto_compact: true,
    };
    let mut handle = provider.start(config).await.unwrap();
    assert!(handle.send(DriverCommand::prompt(
        "Reply with exactly OK. Do not use tools."
    )));
    let mut reply = String::new();
    tokio::time::timeout(std::time::Duration::from_secs(90), async {
        while let Some(event) = handle.events.recv().await {
            match event {
                DriverEvent::Text {
                    channel: s1_protocol::event::DeltaChannel::Message,
                    delta,
                    ..
                } => reply.push_str(&delta),
                DriverEvent::TurnEnded { stop, failure, .. } => {
                    assert_eq!(stop, s1_protocol::event::StopReason::EndTurn, "{failure:?}");
                    break;
                }
                DriverEvent::Approval(request) => {
                    handle.send(DriverCommand::Answer {
                        request_key: request.request_key,
                        decision: s1_protocol::permission::Decision::Deny,
                    });
                }
                DriverEvent::Exited { detail } => panic!("{detail}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    assert!(reply.contains("OK"), "{reply}");
}

async fn agy_turn(handle: &mut s1_provider::DriverHandle, text: &str) -> Vec<DriverEvent> {
    assert!(handle.send(DriverCommand::prompt(text)));
    let mut seen = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(300), async {
        while let Some(event) = handle.events.recv().await {
            println!("{event:?}");
            if let DriverEvent::Approval(request) = &event {
                handle.send(DriverCommand::Answer {
                    request_key: request.request_key.clone(),
                    decision: s1_protocol::permission::Decision::Deny,
                });
            }
            if let DriverEvent::Exited { detail } = &event {
                panic!("{detail}");
            }
            let end = matches!(event, DriverEvent::TurnEnded { .. });
            seen.push(event);
            if end {
                break;
            }
        }
    })
    .await
    .unwrap();
    seen
}

#[tokio::test]
#[ignore = "requires a signed-in agy CLI"]
async fn local_agy_runs_the_compact_command() {
    let dir = tempfile::tempdir().unwrap();
    let config = SessionConfig {
        thread_key: "agy-compact".into(),
        cwd: dir.path().canonicalize().unwrap(),
        env: std::env::vars().collect::<Env>(),
        program: "agy".into(),
        args: vec![],
        mode: s1_protocol::permission::PermissionMode::ApprovalRequired,
        resume: None,
        resume_at: None,
        model: None,
        effort: None,
        service_tier: None,
        title: None,
        client_name: "s1code".into(),
        client_version: "0".into(),
        mcp: None,
        instructions: vec![],
        interaction_mode: Default::default(),
        auto_compact: true,
    };
    let mut handle = AgyProvider.start(config).await.unwrap();
    agy_turn(&mut handle, "Reply with exactly OK. Do not use tools.").await;
    let events = agy_turn(&mut handle, "/compact").await;
    assert!(
        events.iter().any(|event| matches!(
            event,
            DriverEvent::Tool { body: s1_protocol::item::ItemBody::Generic { tool, .. }, .. } if tool == "context_compaction"
        )),
        "no compaction row: {events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, DriverEvent::Text { .. }))
    );
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: s1_protocol::event::StopReason::EndTurn,
            failure: None,
            ..
        })
    ));
    let after = agy_turn(&mut handle, "Reply with exactly OK. Do not use tools.").await;
    assert!(matches!(
        after.last(),
        Some(DriverEvent::TurnEnded {
            stop: s1_protocol::event::StopReason::EndTurn,
            ..
        })
    ));
}

#[test]
fn recorded_acp_edit_has_one_identity_and_a_line_diff() {
    let updates: Vec<Value> = serde_json::from_str(include_str!("fixtures/agy-edit.json")).unwrap();
    let id = &updates[0]["toolCallId"];
    let statuses: Vec<_> = updates
        .iter()
        .map(|u| {
            assert_eq!(&u["toolCallId"], id);
            assert_eq!(u["kind"], "edit");
            match u["status"].as_str().unwrap() {
                "pending" => ItemStatus::Pending,
                "in_progress" => ItemStatus::Running,
                "completed" => ItemStatus::Completed,
                other => panic!("unexpected status {other}"),
            }
        })
        .collect();
    assert_eq!(
        statuses,
        [
            ItemStatus::Running,
            ItemStatus::Pending,
            ItemStatus::Running,
            ItemStatus::Completed
        ]
    );
    let last = updates.last().unwrap();
    let diff = &last["content"][0];
    assert_eq!(diff["type"], "diff");
    assert_eq!(diff["path"], last["locations"][0]["path"]);
    let summary = line_diff(
        diff["oldText"].as_str().unwrap(),
        diff["newText"].as_str().unwrap(),
    );
    assert_eq!((summary.added, summary.removed), (2, 2));
}
