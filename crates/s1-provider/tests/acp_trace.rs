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
