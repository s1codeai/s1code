use s1_protocol::event::StopReason;
use s1_protocol::ops::SettingsUpdate;
use s1_protocol::settings::SettingsUpdateParams;
use s1_protocol::workstream::weight::{WorkModelChange, WorkReason, WorkRow};

use super::lead::Led;
use super::*;

const MAIN: &str = "the main chat's model";

fn model(id: &str, effort: Option<&str>) -> ModelSelection {
    ModelSelection {
        agent_id: "fake".into(),
        model_id: id.into(),
        options: s1_protocol::model_selection::ModelOptions {
            effort: effort.map(str::to_owned),
            service_tier: None,
        },
    }
}

async fn send_out(p: &Led, extra: Value) -> Value {
    let mut task = json!({ "task": "Measure startup", "role": "research" });
    task.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    call(&p.h, &p.token, "delegate_task", task).await
}

async fn send(p: &Led, chat: &ThreadId, weight: &str) -> Value {
    let message = json!({ "threadId": chat, "message": "Still slow", "weight": weight });
    call(&p.h, &p.token, "s1_thread_send", message).await
}

async fn change(p: &Led, change: WorkstreamChange) {
    let params = WorkstreamUpdateParams {
        thread_id: p.h.thread.thread_id.clone(),
        change,
    };
    ask::<WorkstreamUpdate>(&p.h.engine, &params).await.unwrap();
}

fn stands(p: &Led, chat: &ThreadId) -> (Option<String>, Option<String>, WorkRow, WorkReason) {
    let chat = p.h.engine.store().thread(chat).unwrap();
    let work = chat.project_chat.unwrap().work.unwrap();
    (chat.model_id, chat.effort, work.row, work.reason)
}

fn on(
    model: &str,
    effort: &str,
    row: WorkRow,
    reason: WorkReason,
) -> (Option<String>, Option<String>, WorkRow, WorkReason) {
    let named = (model != MAIN).then(|| model.to_owned());
    (named, Some(effort.into()), row, reason)
}

fn child(sent: &Value) -> ThreadId {
    let id = sent["childThreadId"].as_str();
    ThreadId::from_raw(id.unwrap_or_else(|| panic!("{sent}")))
}

#[tokio::test]
async fn the_weight_of_a_piece_decides_model_and_effort() {
    let p = Led::new().await;
    for (given, effort, row) in [
        (json!({ "weight": "light" }), "medium", WorkRow::Light),
        (json!({}), "high", WorkRow::Standard),
        (json!({ "weight": "heavy" }), "xhigh", WorkRow::Heavy),
        (
            json!({ "weight": "light", "role": "review" }),
            "high",
            WorkRow::Review,
        ),
    ] {
        let sent = send_out(&p, given.clone()).await;
        let expected = on(MAIN, effort, row, WorkReason::MainModel);
        assert_eq!(stands(&p, &child(&sent)), expected, "{given}");
        assert_eq!(sent["work"]["row"], row.as_str(), "{sent}");
    }
    let named = json!({ "weight": "heavy", "target": { "model": "large" } });
    let sent = send_out(&p, named).await;
    let expected = on("large", "xhigh", WorkRow::Heavy, WorkReason::Named);
    assert_eq!(stands(&p, &child(&sent)), expected);
    let options = json!({ "weight": "heavy", "target": { "options": { "effort": "low" } } });
    let sent = send_out(&p, options).await;
    let expected = on(MAIN, "low", WorkRow::Heavy, WorkReason::MainModel);
    assert_eq!(stands(&p, &child(&sent)), expected);
    let unknown = send_out(&p, json!({ "weight": "huge" })).await;
    assert!(unknown["childThreadId"].is_null(), "{unknown}");
}

#[tokio::test]
async fn a_row_of_the_project_beats_the_row_of_the_machine() {
    let p = Led::new().await;
    let params = SettingsUpdateParams {
        work_model: Some(WorkModelChange {
            row: WorkRow::Heavy,
            model: Some(model("large", None)),
        }),
        ..SettingsUpdateParams::default()
    };
    ask::<SettingsUpdate>(&p.h.engine, &params).await.unwrap();
    let sent = send_out(&p, json!({ "weight": "heavy" })).await;
    let expected = on("large", "xhigh", WorkRow::Heavy, WorkReason::MachineRow);
    assert_eq!(stands(&p, &child(&sent)), expected);

    let own = WorkModelChange {
        row: WorkRow::Heavy,
        model: Some(model("small", Some("low"))),
    };
    change(&p, WorkstreamChange::WorkModel(own)).await;
    let sent = send_out(&p, json!({ "weight": "heavy" })).await;
    let expected = on("small", "low", WorkRow::Heavy, WorkReason::ProjectRow);
    assert_eq!(stands(&p, &child(&sent)), expected);
}

#[tokio::test]
async fn a_chat_is_raised_for_the_next_message() {
    let mut p = Led::new().await;
    let stronger = WorkModelChange {
        row: WorkRow::Stronger,
        model: Some(model("large", None)),
    };
    change(&p, WorkstreamChange::WorkModel(stronger)).await;
    let chat = child(&send_out(&p, json!({})).await);
    let mut session = p.next_chat().await;

    let same = send(&p, &chat, "standard").await;
    assert!(same["weightNote"].is_string(), "{same}");
    assert_eq!(same["delivery"], "steered");
    let raised = send(&p, &chat, "heavy").await;
    assert_eq!(raised["delivery"], "queued", "{raised}");
    assert_eq!(
        raised["work"],
        json!({ "row": "heavy", "reason": "raised" })
    );
    session.end(StopReason::EndTurn, None);
    let wanted = on(MAIN, "xhigh", WorkRow::Heavy, WorkReason::Raised);
    let id = chat.clone();
    p.until(|store| store.thread(&id).unwrap().effort.as_deref() == Some("xhigh"))
        .await;
    assert_eq!(stands(&p, &chat), wanted);
    session.prompted().await;

    let moved = send(&p, &chat, "heavy").await;
    assert_eq!(moved["work"]["row"], "stronger", "{moved}");
    let top = send(&p, &chat, "heavy").await;
    assert!(top["work"].is_null(), "{top}");
    assert!(top["weightNote"].is_string(), "{top}");
    session.end(StopReason::EndTurn, None);
    p.until(|store| store.thread(&id).unwrap().model_id.as_deref() == Some("large"))
        .await;
    let wanted = on("large", "xhigh", WorkRow::Stronger, WorkReason::Raised);
    assert_eq!(stands(&p, &chat), wanted);
}

#[tokio::test]
async fn the_lead_changes_the_table_when_the_user_says_so() {
    let p = Led::new().await;
    let table = async |arguments: Value| call(&p.h, &p.token, "project_models", arguments).await;
    let row = |table: &Value, name: &str| {
        let rows = table["rows"]
            .as_array()
            .unwrap_or_else(|| panic!("{table}"));
        rows.iter().find(|row| row["row"] == name).cloned()
    };
    let shown = table(json!({})).await;
    assert_eq!(row(&shown, "review").unwrap()["from"], "main_model");
    assert!(row(&shown, "stronger").is_none(), "{shown}");

    let set = json!({ "row": "review", "model": "large", "effort": "medium" });
    let review = json!({
        "row": "review", "providerInstanceId": "fake", "model": "large", "effort": "medium",
        "from": "project_row",
    });
    assert_eq!(row(&table(set).await, "review"), Some(review));
    let sent = send_out(&p, json!({ "role": "review" })).await;
    let expected = on("large", "medium", WorkRow::Review, WorkReason::ProjectRow);
    assert_eq!(stands(&p, &child(&sent)), expected);

    let back = table(json!({ "row": "review", "reset": true })).await;
    assert_eq!(row(&back, "review").unwrap()["from"], "main_model");
    for refused in [
        json!({ "model": "large" }),
        json!({ "row": "heavy" }),
        json!({ "row": "heavy", "model": "nope" }),
        json!({ "row": "heavy", "model": "large", "effort": "huge" }),
        json!({ "row": "heavy", "model": "large", "reset": true }),
    ] {
        let reply = table(refused.clone()).await;
        assert!(reply["rows"].is_null(), "{refused}: {reply}");
    }
}
