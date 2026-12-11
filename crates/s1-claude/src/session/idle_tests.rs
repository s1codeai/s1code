use serde_json::{Value, json};

use super::*;

fn session() -> (Session, DriverHandle) {
    let (handle, events, commands) = DriverHandle::channel();
    let config = SessionConfig::new("thread-1", std::env::temp_dir(), "claude");
    (Session::new(config, events, commands), handle)
}

fn assistant(content: Value) -> Value {
    json!({"type": "assistant", "message": {"id": "msg", "content": content}, "parent_tool_use_id": null})
}

#[test]
fn a_background_agent_holds_the_process_until_its_notification() {
    let (mut session, _handle) = session();
    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    let agent = json!({"description": "Say pong", "prompt": "Reply with pong."});
    session.on_message(&assistant(json!([
        {"type": "tool_use", "id": "toolu_agent", "name": "Agent", "input": agent}
    ])));
    session.on_message(&json!({
        "type": "user",
        "message": {"role": "user", "content": [{"tool_use_id": "toolu_agent", "type": "tool_result", "content": [{"type": "text", "text": "Async agent launched successfully."}]}]},
        "parent_tool_use_id": null,
        "tool_use_result": {"isAsync": true, "status": "async_launched"}
    }));
    session.on_message(
        &json!({"type": "result", "subtype": "success", "is_error": false, "result": "launched"}),
    );
    assert!(session.turn.is_none());
    assert!(session.holds_background());
    session.on_message(&json!({
        "type": "system", "subtype": "task_notification", "task_id": "a97",
        "tool_use_id": "toolu_agent", "status": "completed", "summary": "pong"
    }));
    assert!(!session.holds_background());
}

#[test]
fn a_background_command_holds_the_process_while_it_is_listed() {
    let (mut session, _handle) = session();
    session.on_message(&json!({
        "type": "system", "subtype": "background_tasks_changed",
        "tasks": [{"task_id": "b1", "task_type": "local_bash", "description": "Watch CI"}]
    }));
    assert!(session.holds_background());
    session
        .on_message(&json!({"type": "system", "subtype": "background_tasks_changed", "tasks": []}));
    assert!(!session.holds_background());
}

#[test]
fn root_output_without_a_live_process_opens_no_wake() {
    let (mut session, _handle) = session();
    session.on_message(&assistant(json!([{"type": "text", "text": "late"}])));
    assert!(session.turn.is_none());
}
