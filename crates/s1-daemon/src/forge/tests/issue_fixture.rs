use super::*;
use crate::forge::issues::IssueLocation;

#[tokio::test]
async fn issue_status_preview_falls_back_only_when_github_refuses_the_fields() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let forge = Forge::new(fake_path(temp.path()), Clock::default(), None);
    forge
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();
    let issue = IssueLocation::parse("https://github.com/s1-test/demo/issues/2").unwrap();
    let seed = |update: &dyn Fn(&mut Value)| {
        let mut data: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        update(&mut data);
        fs::write(&state, serde_json::to_vec(&data).unwrap()).unwrap();
    };
    seed(&|data| {
        data["values"]["issue_statuses"] = json!([{
            "id":"S_1", "name":"In progress",
            "category":{"key":"open","state":"OPEN","stateReason":null}
        }]);
    });
    forge.set_issue_state(&issue, "In progress").await.unwrap();
    let (_, found) = forge.issue_detail(&issue).await.unwrap();
    assert_eq!(found.summary.state.name, "In progress");
    assert_eq!(found.states.len(), 1);

    seed(&|data| {
        data["values"]["issues"]["2"]
            .as_object_mut()
            .unwrap()
            .remove("status");
        let refusal = json!({"status":200,"body":{"errors":[{"message":"Field 'planningStatuses' doesn't exist on type 'Repository'"}]}});
        data["routes"] = json!({
            "POST /graphql IssueDetailWithStatus": refusal,
            "POST /graphql IssueStatuses": refusal,
        });
    });
    let (_, found) = forge.issue_detail(&issue).await.unwrap();
    assert_eq!(found.summary.state.name, "Open");
    assert_eq!(found.states.len(), 4);
    forge.set_issue_state(&issue, "Completed").await.unwrap();
    let (_, found) = forge.issue_detail(&issue).await.unwrap();
    assert_eq!(
        found.summary.state.close_reason.as_deref(),
        Some("completed")
    );
}
