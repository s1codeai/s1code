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

fn send_message(session: &mut Session, id: &str, message: &str) {
    session.on_message(&assistant(json!([{
        "type":"tool_use","id":id,"name":"SendMessage",
        "input":{"to":"a97","summary":"Review again","message":message}
    }])));
}

fn receipt(id: &str, result: Value) -> Value {
    json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id}]},
        "tool_use_result":result})
}

#[test]
fn resumed_agent_survives_the_parent_and_routes_launch_frames_to_the_new_call() {
    use s1_provider::SubagentUpdate;
    let (mut session, mut handle) = session();
    let finish = json!({"type":"result","subtype":"success","is_error":false,"result":"done"});
    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    session.on_message(&assistant(
        json!([{"type":"tool_use","id":"launch","name":"Agent",
        "input":{"description":"Review","run_in_background":false}}]),
    ));
    let initial = json!({"type":"system","subtype":"task_notification","tool_use_id":"launch",
        "task_id":"a97","status":"completed","summary":"First review"});
    session.on_message(&initial);
    session.on_message(&receipt(
        "launch",
        json!({"agentId":"a97","status":"completed"}),
    ));
    session.on_message(&finish);
    assert!(!session.holds_background());
    while handle.events.try_recv().is_ok() {}

    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    send_message(&mut session, "resume", "Check the fix");
    let started = json!({"type":"system","subtype":"task_started","task_type":"local_agent",
        "task_id":"a97","tool_use_id":"resume","is_backgrounded":true,"prompt":"Check the fix"});
    session.on_message(&started);
    session.on_message(&receipt(
        "resume",
        json!({"success":true,"resumedAgentId":"a97"}),
    ));
    session.on_message(&started);
    session.on_message(&finish);
    assert!(session.turn.is_none() && session.holds_background());

    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    send_message(&mut session, "queued", "Also check tests");
    session.on_message(&receipt(
        "queued",
        json!({"success":true,"queuedForAgent":true,"pin":{"id":"a97"}}),
    ));
    session.on_message(&finish);
    session.on_message(&initial);
    assert!(session.holds_background());
    session.on_message(&json!({"type":"assistant","parent_tool_use_id":"launch",
        "message":{"id":"report","content":[{"type":"text","text":"Fixed"}]}}));
    session.on_message(
        &json!({"type":"system","subtype":"task_notification","task_id":"a97",
        "tool_use_id":"resume","status":"completed","summary":"Fixed"}),
    );
    assert!(!session.holds_background());
    let events: Vec<_> = std::iter::from_fn(|| handle.events.try_recv().ok()).collect();
    let updates: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            DriverEvent::Subagent { key, update } => {
                assert_eq!(key, "resume");
                Some(update)
            }
            _ => None,
        })
        .collect();
    let prompts: Vec<_> = updates
        .iter()
        .filter_map(|u| match u {
            SubagentUpdate::Prompt(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(prompts, ["Check the fix", "Also check tests"]);
    assert!(updates.iter().any(|u| matches!(u, SubagentUpdate::Event(e) if matches!(&**e,DriverEvent::Text {delta,..} if delta=="Fixed"))));
    assert!(
        matches!(updates.last(), Some(SubagentUpdate::Event(e)) if matches!(**e,DriverEvent::TurnEnded {stop:StopReason::EndTurn,..}))
    );
}

#[test]
fn a_cold_resume_routes_the_original_agent_tools_and_idle_approvals() {
    use s1_provider::SubagentUpdate;
    let dir = tempfile::tempdir().unwrap();
    let mut config = SessionConfig::new("thread", dir.path(), "claude");
    config.env.insert("CLAUDE_CONFIG_DIR".into(), "cfg".into());
    let meta = dir.path().join("cfg/projects/example/session/subagents");
    std::fs::create_dir_all(&meta).unwrap();
    std::fs::write(
        meta.join("agent-a97.meta.json"),
        r#"{"toolUseId":"launch"}"#,
    )
    .unwrap();
    let (mut handle, events, commands) = DriverHandle::channel();
    let mut session = Session::new(config, events, commands);
    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    send_message(&mut session, "resume", "Please retest");
    session.on_message(
        &json!({"type":"system","subtype":"task_started","task_type":"local_agent",
        "session_id":"session","task_id":"a97","tool_use_id":"resume","is_backgrounded":true}),
    );
    session.on_message(&receipt(
        "resume",
        json!({"success":true,"resumedAgentId":"a97"}),
    ));
    session.on_message(
        &json!({"type":"result","subtype":"success","is_error":false,"result":"waiting"}),
    );
    session.on_message(&json!({"type":"assistant","parent_tool_use_id":"launch",
        "message":{"id":"child","content":[{"type":"tool_use","id":"test","name":"Bash","input":{"command":"cargo test"}}]}}));
    session.on_can_use_tool(
        "ask",
        &json!({"tool_name":"Bash","tool_use_id":"test","input":{"command":"cargo test"}}),
        "",
    );
    let events: Vec<_> = std::iter::from_fn(|| handle.events.try_recv().ok()).collect();
    assert!(events.iter().any(|e|matches!(e,DriverEvent::Subagent{key,update:SubagentUpdate::Resumed {launch_key}} if key=="resume" && launch_key=="launch")));
    assert!(events.iter().any(|e|matches!(e,DriverEvent::Subagent{key,update:SubagentUpdate::Event(inner)} if key=="resume" && matches!(**inner,DriverEvent::Approval(_)))));
    session.on_message(
        &json!({"type":"system","subtype":"task_notification","task_id":"a97","status":"stopped"}),
    );
    assert!(session.pending.is_empty());
    assert!(!session.holds_background());
}

#[test]
fn only_a_confirmed_resume_pins_the_cli_and_stop_releases_it() {
    let (mut session, _handle) = session();
    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    for (id, result) in [
        ("other", json!({"success":true})),
        ("queued", json!({"success":true,"queuedForAgent":true})),
        ("failed", json!({"success":false,"resumedAgentId":"a97"})),
    ] {
        send_message(&mut session, id, "Check it");
        session.on_message(&receipt(id, result));
        assert!(!session.holds_background());
    }
    send_message(&mut session, "sent", "Check it");
    session.on_message(&receipt(
        "sent",
        json!({"success":true,"resumedAgentId":"a97"}),
    ));
    session
        .on_message(&json!({"type":"result","subtype":"success","is_error":false,"result":"done"}));
    assert!(session.holds_background());
    session.on_interrupt();
    assert!(!session.holds_background());
}

#[test]
fn a_background_agent_holds_the_process_until_its_notification() {
    let (mut session, mut handle) = session();
    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    for tool in ["first", "second"] {
        session.on_message(&assistant(json!([{"type":"tool_use","id":tool,"name":"Agent","input":{"description":"Review","prompt":"Check it."}}])));
        session.on_message(&json!({"type":"user","message":{"role":"user","content":[{"tool_use_id":tool,"type":"tool_result","content":"Launched"}]},
            "parent_tool_use_id":null,"tool_use_result":{"isAsync":true,"status":"async_launched"}}));
    }
    session.on_message(
        &json!({"type":"result","subtype":"success","is_error":false,"result":"launched"}),
    );
    assert!(session.turn.is_none() && session.holds_background());
    for (tool, status, stop) in [
        ("first", "failed", StopReason::Failed),
        ("second", "completed", StopReason::EndTurn),
    ] {
        session.on_message(&json!({"type":"system","subtype":"task_notification","task_id":tool,"tool_use_id":tool,"status":status,"summary":"review"}));
        assert_eq!(session.holds_background(), tool == "first");
        assert!(std::iter::from_fn(|| handle.events.try_recv().ok()).any(|e| matches!(e, DriverEvent::Subagent {key, update:s1_provider::SubagentUpdate::Event(event)} if key == tool && matches!(*event, DriverEvent::TurnEnded{stop:actual,..} if actual == stop))));
    }
}

#[tokio::test(start_paused = true)]
async fn background_bash_tails_its_file_after_the_tool_result_and_turn_end() {
    use s1_protocol::item::{ItemBody, ItemStatus};
    let (mut session, mut handle) = session();
    let root = tempfile::tempdir().unwrap();
    session.task_root = root.path().into();
    session.turn = Some(Turn::new(Content::default(), &session.config.cwd));
    session.on_message(&assistant(json!([{"type":"tool_use","name":"Bash","id":"tool","input":{"command":"make","run_in_background":true}}])));
    session.on_message(&json!({"type":"system","subtype":"task_started","task_type":"local_bash","task_id":"build","session_id":"sid","tool_use_id":"tool","is_backgrounded":true}));
    session.on_message(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tool","content":"Running in background"}]},"tool_use_result":{"backgroundTaskId":"build"}}));
    session.on_message(
        &json!({"type":"result","subtype":"success","is_error":false,"result":"launched"}),
    );
    assert!(session.turn.is_none());
    assert!(
        std::iter::from_fn(|| handle.events.try_recv().ok())
            .any(|event| matches!(event, DriverEvent::TurnEnded { .. }))
    );
    let tasks = root.path().join("project/sid/tasks");
    std::fs::create_dir_all(&tasks).unwrap();
    std::fs::write(tasks.join("build.output"), "ready\n").unwrap();
    let chunk = tokio::time::timeout(Duration::from_secs(2), session.internal_rx.recv())
        .await
        .unwrap()
        .unwrap();
    session.on_internal(chunk);
    assert!(matches!(handle.events.try_recv(),Ok(DriverEvent::Tool {
        key, status: ItemStatus::Running, body:ItemBody::ExecCommand {output,..}, ..
    }) if key == "tool" && output.head == "ready\n"));
    std::fs::write(tasks.join("build.output"), "ready\ndone\n").unwrap();
    session.on_message(&json!({"type":"system","subtype":"task_notification","task_id":"build","tool_use_id":"tool","status":"completed"}));
    assert!(session.tails.is_empty());
    assert!(matches!(
        handle.events.try_recv(),
        Ok(DriverEvent::Tool {
            status: ItemStatus::Completed,
            body:ItemBody::ExecCommand { output,.. },
            ..
        }) if output.head == "ready\ndone\n"
    ));
    assert!(
        matches!(handle.events.try_recv(),Ok(DriverEvent::BackgroundTasks(tasks)) if tasks.is_empty())
    );
    session.on_internal(Internal::TailChunk {
        tool_key: "tool".into(),
        chunk: "late".into(),
    });
    assert!(handle.events.try_recv().is_err());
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
    let (mut session, mut handle) = session();
    session.on_message(&assistant(json!([{"type": "text", "text": "late"}])));
    assert!(session.turn.is_none());
    assert!(handle.events.try_recv().is_err());
}

#[test]
fn a_confirmed_scheduled_wakeup_holds_until_cancelled() {
    let (mut session, mut handle) = session();
    let call =
        assistant(json!([{"type":"tool_use","name":"ScheduleWakeup","id":"timer","input":{}}]));
    let result = |at| json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"timer"}]},"tool_use_result":{"scheduledFor":at}});
    session.on_message(&call);
    assert!(!session.holds_background());
    session.on_message(&result(100000));
    assert!(session.holds_background());
    assert!(
        matches!(handle.events.try_recv(), Ok(DriverEvent::BackgroundTasks(tasks)) if tasks.iter().any(|task| task.task_id == "claude-scheduled-wakeup" && task.description.is_none()))
    );
    session.on_message(&call);
    session.on_message(&result(180000));
    assert!(
        matches!(handle.events.try_recv(), Ok(DriverEvent::BackgroundTasks(tasks))
        if tasks.iter().any(|task| task.scheduled_at == Some(180000)))
    );
    session.on_message(&call);
    session.on_message(&result(0));
    assert!(!session.holds_background());
}

#[test]
fn session_crons_only_pin_the_process() {
    let (mut session, mut handle) = session();
    for active in [true, false] {
        let jobs = if active {
            json!([{"id":"cron"}])
        } else {
            json!([])
        };
        let frame = json!({"type":"control_request","request_id":"stop","request":{"subtype":"hook_callback","callback_id":"s1-stop","input":{"hook_event_name":"Stop","session_crons":jobs}}});
        session.on_control_request(&frame, "");
        assert_eq!(session.holds_background(), active);
        assert!(handle.events.try_recv().is_err());
    }
}

#[cfg(unix)]
#[path = "../../tests/support/config.rs"]
mod config;

#[cfg(unix)]
async fn dispatch_until(
    session: &mut Session,
    deadline: Duration,
    done: impl Fn(&Session) -> bool,
) {
    tokio::time::timeout(deadline, async {
        while !done(session) {
            let message = session.internal_rx.recv().await.unwrap();
            assert!(session.on_internal(message) == Flow::Continue);
        }
    })
    .await
    .expect("session did not reach the expected state");
}

#[cfg(unix)]
#[tokio::test]
async fn idle_timer_rearms_for_each_hold_and_releases_the_cli_after_the_last_one() {
    use s1_provider::testing::{Lifelines, WAIT};

    use s1_protocol::task::BackgroundKind::{BackgroundTask, Command, Monitor};
    for (kind, expected) in [
        ("bash", Some((Command, Some("npm start"), false, None))),
        ("monitor", Some((Monitor, Some("tail -f log"), true, None))),
        (
            "timer",
            Some((Command, Some("sleep 5 && date"), true, None)),
        ),
        ("agent", None),
        ("resume", None),
        ("wakeup", Some((BackgroundTask, None, false, Some(1)))),
        ("cron", None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let groups = dir.path().join("groups");
        let _groups = Lifelines::bind(&groups);
        let gate = dir.path().join("gate");
        let release = Lifelines::bind(&gate);
        let mut config = config::config(dir.path(), dir.path(), &groups, None);
        config
            .env
            .insert("FAKE_CLAUDE_GATE".into(), gate.display().to_string());
        let (mut handle, events, commands) = DriverHandle::channel();
        let mut session = Session::new(config, events, commands);
        session.boot().await.unwrap();
        session.on_command(DriverCommand::prompt(format!("hold-{kind}")));
        dispatch_until(&mut session, WAIT, |s| s.turn.is_none()).await;
        assert!(session.holds_background(), "{kind}");
        let reported: Vec<_> = std::iter::from_fn(|| handle.events.try_recv().ok()).collect();
        let published: Vec<_> = reported
            .iter()
            .filter_map(|event| match event {
                DriverEvent::BackgroundTasks(tasks) => Some(tasks),
                _ => None,
            })
            .flatten()
            .collect();
        if let Some((work_kind, command, awaited, scheduled)) = expected {
            let [task] = published.as_slice() else {
                panic!("{kind}: {published:?}")
            };
            assert_eq!(task.kind, work_kind);
            assert_eq!(task.command.as_deref(), command);
            assert_eq!(task.description.as_deref(), command.map(|_| "Job"));
            assert_eq!(task.auto_awaited, awaited);
            assert_eq!(task.scheduled_at, scheduled);
        } else {
            assert!(published.is_empty(), "{kind}");
        }

        let gate = release.next().await;
        tokio::time::pause();
        for _ in 0..2 {
            let epoch = session.idle_epoch;
            dispatch_until(&mut session, IDLE_TIMEOUT * 2, |s| {
                s.idle_epoch > epoch || s.live_process().is_none()
            })
            .await;
            assert!(session.live_process().is_some(), "{kind}");
        }
        tokio::time::resume();
        drop(gate);
        dispatch_until(&mut session, WAIT, |s| !s.holds_background()).await;
        tokio::time::pause();
        dispatch_until(&mut session, IDLE_TIMEOUT * 2, |s| {
            s.live_process().is_none()
        })
        .await;
        tokio::time::resume();
        session.on_command(DriverCommand::prompt("hello"));
        dispatch_until(&mut session, WAIT, |s| s.turn.is_none()).await;
        let stdin = std::fs::read_to_string(dir.path().join("stdin.jsonl")).unwrap();
        let initialized = stdin
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|frame| frame["request"]["subtype"] == "initialize")
            .count();
        assert_eq!(initialized, 2, "{kind}");
        session.shutdown().await;
    }
}

#[test]
fn a_subagent_finished_background_command_leaves_the_idle_list_like_t3() {
    let (mut session, mut handle) = session();
    let listed = |handle: &mut DriverHandle| {
        std::iter::from_fn(|| handle.events.try_recv().ok())
            .filter_map(|event| match event {
                DriverEvent::BackgroundTasks(tasks) => Some(tasks.len()),
                _ => None,
            })
            .last()
    };
    session.on_message(
        &json!({"type":"system","subtype":"background_tasks_changed","tasks":[
        {"task_id":"audit","task_type":"local_agent","description":"Audit"},
        {"task_id":"sub-shell","task_type":"local_bash","description":"npm test"}]}),
    );
    assert_eq!(listed(&mut handle), Some(1));
    session.on_message(
        &json!({"type":"system","subtype":"task_notification","task_id":"sub-shell",
        "status":"completed","owned_by_subagent":true}),
    );
    assert_eq!(listed(&mut handle), Some(0));
    assert!(session.turn.is_none());
}
