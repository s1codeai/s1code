use s1_protocol::item::ItemStatus;
use s1_provider::diff::line_diff;
use serde_json::Value;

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
