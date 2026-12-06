use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use s1_claude::ClaudeProvider;
use s1_protocol::event::{DeltaChannel, StopReason};
use s1_protocol::item::{ActionCode, ItemBody, ItemStatus, Question, QuestionOption};
use s1_protocol::permission::{Decision, PermissionMode};
use s1_provider::shell_env::inherited;
use s1_provider::{
    ApprovalRequest, DriverCommand, DriverEvent, DriverHandle, SessionConfig, SubagentUpdate,
};
use serde_json::Value;

const FAKE_CLAUDE: &str = r##"#!/usr/bin/env python3
import json, os, subprocess, sys

LOG = os.environ["FAKE_CLAUDE_LOG"]
ARGV = sys.argv[1:]

def log(name, obj):
    with open(os.path.join(LOG, name), "a") as f:
        f.write(json.dumps(obj) + "\n")

def fd_open(n):
    try:
        os.fstat(n)
        return True
    except OSError:
        return False

def group_members():
    try:
        out = subprocess.run(["ps", "-A", "-o", "pgid="], capture_output=True, text=True).stdout
        return len([l for l in out.split() if l.strip() == str(os.getpgrp())]) - 1
    except Exception:
        return -1

log("spawns.jsonl", {
    "argv": ARGV,
    "cwd": os.getcwd(),
    "pid": os.getpid(),
    "pgid": os.getpgrp(),
    "fd3": fd_open(3),
    "fd4": fd_open(4),
    "group": group_members(),
    "entrypoint": os.environ.get("CLAUDE_CODE_ENTRYPOINT"),
    "sdk": os.environ.get("CLAUDE_AGENT_SDK_VERSION"),
    "reads_state": os.environ.get("CLAUDE_CODE_SDK_READS_SESSION_STATE"),
    "nonblocking": os.environ.get("MCP_CONNECTION_NONBLOCKING"),
    "claudecode": os.environ.get("CLAUDECODE"),
})

def out(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

session = None
for a in ARGV:
    if a.startswith("--session-id=") or a.startswith("--resume="):
        session = a.split("=", 1)[1]
if "--resume=missing-session" in ARGV:
    out({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["No conversation found with session ID: missing-session"], "session_id": "missing-session"})
    sys.stderr.write("No conversation found with session ID: missing-session\n")
    sys.exit(1)

LAST = [""]

def read():
    line = sys.stdin.readline()
    if not line:
        return None
    LAST[0] = line.rstrip("\n")
    with open(os.path.join(LOG, "stdin.jsonl"), "a") as f:
        f.write(LAST[0] + "\n")
    return json.loads(line)

def init():
    out({"type": "system", "subtype": "init", "session_id": session, "permissionMode": "default", "cwd": os.getcwd()})

def result(text, extra=None):
    frame = {"type": "result", "subtype": "success", "is_error": False, "result": text, "session_id": session, "uuid": "res-" + text, "usage": {"input_tokens": 3, "cache_read_input_tokens": 7, "output_tokens": 5}}
    if extra:
        frame.update(extra)
    out(frame)

def wait_response(request_id):
    while True:
        msg = read()
        if msg is None:
            sys.exit(0)
        if msg.get("type") == "control_response" and msg["response"].get("request_id") == request_id:
            with open(os.path.join(LOG, "responses.jsonl"), "a") as f:
                f.write(LAST[0] + "\n")
            return msg["response"].get("response", {})

def stream(index, msg_id, text):
    out({"type": "stream_event", "event": {"type": "message_start", "message": {"id": msg_id, "usage": {}}}, "parent_tool_use_id": None, "session_id": session})
    out({"type": "stream_event", "event": {"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}}, "parent_tool_use_id": None, "session_id": session})
    for part in text:
        out({"type": "stream_event", "event": {"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": part}}, "parent_tool_use_id": None, "session_id": session})

def tool_turn(request_id, cancel):
    init()
    tool_input = {"command": "echo hi", "description": "say hi"}
    out({"type": "assistant", "message": {"id": "msg_tool", "model": "claude-sonnet-4-6", "content": [{"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": tool_input}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-tool"})
    out({"type": "control_request", "request_id": request_id, "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": tool_input, "permission_suggestions": [{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "echo:*"}], "behavior": "allow", "destination": "localSettings"}], "display_name": "Bash", "tool_use_id": "toolu_1"}})
    if cancel:
        out({"type": "control_cancel_request", "request_id": request_id})
    decision = wait_response(request_id)
    if decision.get("behavior") == "allow":
        out({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_1", "type": "tool_result", "content": "hi", "is_error": False}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "u-tool", "tool_use_result": {"stdout": "hi\n", "stderr": "", "interrupted": False, "isImage": False, "noOutputExpected": False}})
        out({"type": "assistant", "message": {"id": "msg_done", "model": "claude-sonnet-4-6", "content": [{"type": "text", "text": "done"}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-done"})
        result("done")
    else:
        out({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": decision.get("message", ""), "is_error": True, "tool_use_id": "toolu_1"}]}, "parent_tool_use_id": None, "session_id": session, "tool_use_result": "Error: " + decision.get("message", "")})
        result("stopped")

while True:
    msg = read()
    if msg is None:
        sys.exit(0)
    kind = msg.get("type")
    if kind == "control_request":
        subtype = msg["request"].get("subtype")
        if subtype == "initialize":
            out({"type": "control_response", "response": {"subtype": "success", "request_id": msg["request_id"], "response": {"commands": [], "models": [], "account": {"email": "t@example.com"}}}})
        else:
            out({"type": "control_response", "response": {"subtype": "success", "request_id": msg["request_id"], "response": {}}})
        continue
    if kind != "user":
        continue
    text = msg["message"]["content"]
    if text == "hello":
        init()
        stream(0, "msg_1", ["Hel", "lo"])
        out({"type": "assistant", "message": {"id": "msg_1", "model": "claude-sonnet-4-6", "content": [{"type": "text", "text": "Hello"}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-hello"})
        out({"type": "stream_event", "event": {"type": "content_block_stop", "index": 0}, "parent_tool_use_id": None, "session_id": session})
        result("Hello")
    elif text == "run":
        tool_turn("req-1", False)
    elif text == "cancel":
        tool_turn("req-2", True)
    elif text == "ask":
        init()
        ask = {"questions": [{"question": "Which database?", "header": "Storage", "options": [{"label": "SQLite", "description": "Local file"}, {"label": "Postgres"}], "multiSelect": False}]}
        out({"type": "assistant", "message": {"id": "msg_ask", "model": "claude-sonnet-4-6", "content": [{"type": "tool_use", "id": "toolu_ask", "name": "AskUserQuestion", "input": ask}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-ask"})
        out({"type": "control_request", "request_id": "req-ask", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": ask, "tool_use_id": "toolu_ask"}})
        reply = wait_response("req-ask")
        answers = reply.get("updatedInput", {}).get("answers", {})
        out({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_ask", "type": "tool_result", "content": json.dumps(answers), "is_error": False}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "u-ask"})
        result("answered")
    elif text == "delegate":
        init()
        agent = {"description": "Say pong", "prompt": "Reply with pong.", "subagent_type": "general-purpose"}
        out({"type": "assistant", "message": {"id": "msg_agent", "model": "claude-sonnet-4-6", "content": [{"type": "tool_use", "id": "toolu_agent", "name": "Agent", "input": agent, "caller": {"type": "direct"}}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-agent"})
        out({"type": "system", "subtype": "task_started", "task_id": "a97", "tool_use_id": "toolu_agent", "description": "Say pong", "task_type": "local_agent", "session_id": session})
        out({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_agent", "type": "tool_result", "content": [{"type": "text", "text": "Async agent launched successfully."}]}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "u-agent", "tool_use_result": {"isAsync": True, "status": "async_launched", "agentId": "a97", "description": "Say pong", "prompt": "Reply with pong."}})
        out({"type": "assistant", "message": {"id": "msg_child", "model": "claude-haiku-4-5", "content": [{"type": "text", "text": "thinking it over"}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a97", "session_id": session, "uuid": "c-1"})
        result("launched")
        out({"type": "assistant", "message": {"id": "msg_child_2", "model": "claude-haiku-4-5", "content": [{"type": "text", "text": "pong"}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a97", "session_id": session, "uuid": "c-2"})
        out({"type": "system", "subtype": "task_notification", "task_id": "a97", "tool_use_id": "toolu_agent", "status": "completed", "output_file": "", "summary": "pong", "session_id": session})
    elif text == "delegate-sync":
        init()
        agent = {"description": "List files", "prompt": "Run ls.", "subagent_type": "general-purpose"}
        out({"type": "assistant", "message": {"id": "msg_agent", "model": "claude-sonnet-4-6", "content": [{"type": "tool_use", "id": "toolu_agent", "name": "Agent", "input": agent}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-agent"})
        sub_input = {"command": "ls", "description": "List files"}
        out({"type": "assistant", "message": {"id": "msg_sub", "model": "claude-sonnet-4-6", "content": [{"type": "tool_use", "id": "toolu_sub", "name": "Bash", "input": sub_input}]}, "parent_tool_use_id": "toolu_agent", "session_id": session, "uuid": "c-tool"})
        out({"type": "control_request", "request_id": "req-sub", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": sub_input, "display_name": "Bash", "tool_use_id": "toolu_sub"}})
        wait_response("req-sub")
        out({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_sub", "type": "tool_result", "content": "a.txt", "is_error": False}]}, "parent_tool_use_id": "toolu_agent", "session_id": session, "uuid": "c-result", "tool_use_result": {"stdout": "a.txt\n", "stderr": "", "interrupted": False}})
        out({"type": "system", "subtype": "task_notification", "task_id": "a1", "tool_use_id": "toolu_agent", "status": "completed", "summary": "files: a.txt", "session_id": session})
        out({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_agent", "type": "tool_result", "content": [{"type": "text", "text": "[Subagent hand-back] files: a.txt"}]}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "u-agent", "tool_use_result": {"status": "completed", "prompt": "Run ls.", "content": [{"type": "text", "text": "files: a.txt"}]}})
        out({"type": "assistant", "message": {"id": "msg_done", "model": "claude-sonnet-4-6", "content": [{"type": "text", "text": "It found a.txt"}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-done"})
        result("It found a.txt")
    elif text == "wait":
        init()
        stream(0, "msg_wait", ["working"])
        while True:
            m = read()
            if m is None:
                sys.exit(0)
            if m.get("type") == "control_request" and m["request"].get("subtype") == "interrupt":
                out({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {}}})
                out({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["Request interrupted by user"], "session_id": session})
                break
"##;

static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| install_script("fake-claude", FAKE_CLAUDE));

fn install_script(name: &str, contents: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(name);
    let current = std::fs::read_to_string(&path).ok();
    let executable =
        std::fs::metadata(&path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0);
    if current.as_deref() == Some(contents) && executable {
        return path;
    }
    let staging = dir.join(format!("{name}.{}", std::process::id()));
    std::fs::write(&staging, contents).unwrap();
    std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::rename(&staging, &path).unwrap();
    path
}

struct Harness {
    _dir: tempfile::TempDir,
    logs: PathBuf,
    work: PathBuf,
    script: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        Self {
            _dir: dir,
            logs,
            work,
            script: PROGRAM.clone(),
        }
    }

    fn config(&self, resume: Option<&str>) -> SessionConfig {
        let mut env = inherited();
        env.insert("FAKE_CLAUDE_LOG".into(), self.logs.display().to_string());
        env.insert("CLAUDECODE".into(), "1".into());
        env.remove("MCP_CONNECTION_NONBLOCKING");
        SessionConfig {
            thread_key: "thread-1".into(),
            cwd: self.work.clone(),
            env,
            program: self.script.display().to_string(),
            args: Vec::new(),
            effort: None,
            service_tier: None,
            mode: PermissionMode::ApprovalRequired,
            resume: resume.map(str::to_owned),
            resume_at: None,
            model: None,
            title: Some("Fake thread".into()),
            client_name: "s1code".into(),
            client_version: "0.1.0".into(),
            mcp: None,
            instructions: Vec::new(),
            interaction_mode: Default::default(),
            auto_compact: true,
        }
    }

    fn log(&self, name: &str) -> Vec<Value> {
        std::fs::read_to_string(self.logs.join(name))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn raw_log(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.logs.join(name))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

async fn next(handle: &mut DriverHandle) -> DriverEvent {
    tokio::time::timeout(Duration::from_secs(15), handle.events.recv())
        .await
        .expect("driver event in time")
        .expect("driver still alive")
}

async fn until<F: Fn(&DriverEvent) -> bool>(
    handle: &mut DriverHandle,
    stop: F,
) -> Vec<DriverEvent> {
    let mut events = Vec::new();
    loop {
        let event = next(handle).await;
        let done = stop(&event);
        events.push(event);
        if done {
            return events;
        }
    }
}

fn turn_ended(event: &DriverEvent) -> bool {
    matches!(event, DriverEvent::TurnEnded { .. })
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap()
}

async fn shutdown(mut handle: DriverHandle) {
    handle.send(DriverCommand::Shutdown);
    let closed = tokio::time::timeout(Duration::from_secs(15), async {
        while handle.events.recv().await.is_some() {}
    })
    .await;
    assert!(closed.is_ok(), "event channel closes after shutdown");
}

fn group_alive(pgid: i32) -> bool {
    nix::sys::signal::killpg(nix::unistd::Pid::from_raw(pgid), None).is_ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn drives_a_fake_cli_through_text_approval_interrupt_and_mode_change() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");

    let DriverEvent::Ready { native_id } = next(&mut handle).await else {
        panic!("first event is Ready");
    };
    assert_eq!(native_id.len(), 36);

    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 1);
    let spawn = &spawns[0];
    let argv: Vec<String> = serde_json::from_value(spawn["argv"].clone()).unwrap();
    assert_eq!(
        &argv[..5],
        &[
            "--output-format",
            "stream-json",
            "--verbose",
            "--input-format",
            "stream-json"
        ]
    );
    assert!(argv.contains(&format!("--session-id={native_id}")));
    assert!(argv.contains(&"--permission-mode=default".to_owned()));
    assert!(argv.contains(&"--permission-prompt-tool=stdio".to_owned()));
    assert!(argv.contains(&format!("--add-dir={}", harness.work.display())));
    assert_eq!(
        canonical(Path::new(spawn["cwd"].as_str().unwrap())),
        canonical(&harness.work)
    );
    assert_eq!(spawn["pid"], spawn["pgid"]);
    assert_eq!(spawn["fd3"], false);
    assert_eq!(spawn["fd4"], false);
    assert!(
        spawn["group"].as_i64().unwrap() >= 2,
        "watcher shares the group"
    );
    assert_eq!(spawn["entrypoint"], "s1code");
    assert_eq!(spawn["sdk"], "0.3.321");
    assert_eq!(spawn["reads_state"], "1");
    assert_eq!(spawn["claudecode"], Value::Null);
    assert_eq!(spawn["nonblocking"], Value::Null);
    let first_pgid = spawn["pgid"].as_i64().unwrap() as i32;

    let stdin = harness.raw_log("stdin.jsonl");
    let init: Value = serde_json::from_str(&stdin[0]).unwrap();
    assert_eq!(init["type"], "control_request");
    assert_eq!(
        init["request"],
        serde_json::json!({"subtype": "initialize", "title": "Fake thread", "promptSuggestions": false})
    );

    handle.send(DriverCommand::prompt("hello"));
    let events = until(&mut handle, turn_ended).await;
    let deltas: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            DriverEvent::Text {
                channel: DeltaChannel::Message,
                delta,
                ..
            } => Some(delta.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec!["Hel", "lo"]);
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { key, text: Some(t), .. } if key == "msg_1:text:0" && t == "Hello"
    )));
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            failure: None,
            ..
        })
    ));
    let prompt: Value = serde_json::from_str(&harness.raw_log("stdin.jsonl")[1]).unwrap();
    assert_eq!(prompt["type"], "user");
    assert_eq!(
        prompt["message"],
        serde_json::json!({"role": "user", "content": "hello"})
    );
    assert_eq!(prompt["parent_tool_use_id"], Value::Null);
    assert_eq!(prompt["uuid"].as_str().unwrap().len(), 36);

    handle.send(DriverCommand::prompt("run"));
    let events = until(&mut handle, |e| matches!(e, DriverEvent::Approval(_))).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool { key, status: ItemStatus::Running, body: ItemBody::ExecCommand { command, .. }, .. }
            if key == "toolu_1" && command == "echo hi"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool {
            status: ItemStatus::Pending,
            ..
        }
    )));
    let Some(DriverEvent::Approval(approval)) = events.last() else {
        unreachable!()
    };
    assert_eq!(approval.request_key, "req-1");
    assert_eq!(approval.tool_key.as_deref(), Some("toolu_1"));
    assert_eq!(approval.action, ActionCode::Execute);
    assert_eq!(approval.command.as_deref(), Some("echo hi"));
    assert!(approval.offers_session);
    assert!(!approval.always_ask);

    handle.send(DriverCommand::Answer {
        request_key: "req-1".into(),
        decision: Decision::AllowOnce,
    });
    let events = until(&mut handle, turn_ended).await;
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool { status: ItemStatus::Completed, body: ItemBody::ExecCommand { output, exit_code: Some(0), .. }, .. }
            if output.head == "hi\n"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::TextDone { text: Some(t), .. } if t == "done"
    )));
    assert_eq!(
        harness.raw_log("responses.jsonl")[0],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-1","response":{"behavior":"allow","updatedInput":{"command":"echo hi","description":"say hi"},"toolUseID":"toolu_1","decisionClassification":"user_temporary"}}}"#
    );

    handle.send(DriverCommand::prompt("wait"));
    until(
        &mut handle,
        |e| matches!(e, DriverEvent::Text { delta, .. } if delta == "working"),
    )
    .await;
    handle.send(DriverCommand::Interrupt);
    let events = until(&mut handle, turn_ended).await;
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::Cancelled,
            failure: None,
            ..
        })
    ));
    let interrupt: Vec<Value> = harness
        .log("stdin.jsonl")
        .into_iter()
        .filter(|m| m["request"]["subtype"] == "interrupt")
        .collect();
    assert_eq!(interrupt.len(), 1);
    assert_eq!(
        interrupt[0]["request"],
        serde_json::json!({"subtype": "interrupt"})
    );

    for _ in 0..50 {
        if !group_alive(first_pgid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!group_alive(first_pgid), "closed CLI group is gone");

    handle.send(DriverCommand::SetMode(PermissionMode::FullAccess));
    handle.send(DriverCommand::prompt("hello"));
    let events = until(&mut handle, turn_ended).await;
    assert!(matches!(
        events.last(),
        Some(DriverEvent::TurnEnded {
            stop: StopReason::EndTurn,
            ..
        })
    ));
    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 2);
    let argv: Vec<String> = serde_json::from_value(spawns[1]["argv"].clone()).unwrap();
    assert!(argv.contains(&format!("--resume={native_id}")));
    assert!(!argv.iter().any(|a| a.starts_with("--session-id")));
    assert!(argv.contains(&"--permission-mode=bypassPermissions".to_owned()));
    assert!(argv.contains(&"--allow-dangerously-skip-permissions".to_owned()));
    assert_eq!(spawns[1]["nonblocking"], "0");
    let second_pgid = spawns[1]["pgid"].as_i64().unwrap() as i32;

    shutdown(handle).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!group_alive(second_pgid), "shutdown kills the CLI group");
}

#[tokio::test(flavor = "multi_thread")]
async fn prompt_during_an_interrupt_is_rejected_not_dropped() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    next(&mut handle).await;
    handle.send(DriverCommand::Prompt {
        wake: false,
        text: "wait".into(),
        attachments: Vec::new(),
    });
    until(
        &mut handle,
        |e| matches!(e, DriverEvent::Text { delta, .. } if delta == "working"),
    )
    .await;
    handle.send(DriverCommand::Interrupt);
    handle.send(DriverCommand::Prompt {
        wake: false,
        text: "late".into(),
        attachments: Vec::new(),
    });
    let events = until(&mut handle, turn_ended).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DriverEvent::SteerRejected { text, .. } if text == "late")),
        "{events:?}"
    );
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn withdrawn_approval_is_answered_with_the_cancel_body() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("cancel"));
    let events = until(&mut handle, turn_ended).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, DriverEvent::Approval(a) if a.request_key == "req-2"))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::ApprovalWithdrawn { request_key } if request_key == "req-2"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        DriverEvent::Tool {
            status: ItemStatus::Failed,
            ..
        }
    )));
    assert_eq!(
        harness.raw_log("responses.jsonl")[0],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-2","response":{"behavior":"deny","message":"User cancelled tool execution.","toolUseID":"toolu_1","decisionClassification":"user_reject","interrupt":true}}}"#
    );
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_user_question_round_trips_the_answers() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("ask"));
    let events = until(&mut handle, |e| matches!(e, DriverEvent::Question { .. })).await;
    let Some(DriverEvent::Question {
        request_key,
        questions,
        ..
    }) = events.last()
    else {
        panic!("question event");
    };
    assert_eq!(request_key, "req-ask");
    assert_eq!(
        questions,
        &vec![Question {
            id: "Which database?".into(),
            header: "Storage".into(),
            question: "Which database?".into(),
            options: vec![
                QuestionOption {
                    label: "SQLite".into(),
                    description: "Local file".into(),
                },
                QuestionOption {
                    label: "Postgres".into(),
                    description: "Postgres".into(),
                },
            ],
            multi_select: false,
        }]
    );
    handle.send(DriverCommand::AnswerQuestion {
        request_key: request_key.clone(),
        answers: [("Which database?".to_owned(), vec!["SQLite".to_owned()])].into(),
    });
    until(&mut handle, turn_ended).await;
    let response = &harness.log("responses.jsonl")[0]["response"]["response"];
    assert_eq!(response["behavior"], "allow");
    assert_eq!(response["toolUseID"], "toolu_ask");
    assert_eq!(
        response["updatedInput"]["answers"]["Which database?"],
        "SQLite"
    );
    assert_eq!(
        response["updatedInput"]["questions"][0]["header"],
        "Storage"
    );
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_resume_falls_back_to_a_fresh_session() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(Some("missing-session")))
        .await
        .expect("start");
    let DriverEvent::ResumeFailed { detail } = next(&mut handle).await else {
        panic!("resume failure is reported first");
    };
    assert_eq!(
        detail,
        "No conversation found with session ID: missing-session"
    );
    let DriverEvent::Ready { native_id } = next(&mut handle).await else {
        panic!("fresh session is ready");
    };
    assert_ne!(native_id, "missing-session");
    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 2);
    let first: Vec<String> = serde_json::from_value(spawns[0]["argv"].clone()).unwrap();
    assert!(first.contains(&"--resume=missing-session".to_owned()));
    assert_eq!(spawns[0]["nonblocking"], "0");
    let second: Vec<String> = serde_json::from_value(spawns[1]["argv"].clone()).unwrap();
    assert!(second.contains(&format!("--session-id={native_id}")));
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_program_is_not_installed() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    config.program = "claude-binary-that-does-not-exist".into();
    let error = ClaudeProvider::new().start(config).await.err().unwrap();
    assert!(
        matches!(error, s1_provider::StartError::NotInstalled(_)),
        "{error:?}"
    );
}

fn child_ended(event: &DriverEvent) -> bool {
    matches!(
        event,
        DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. }
            if matches!(**inner, DriverEvent::TurnEnded { .. })
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn background_agent_mirrors_into_a_subagent_that_outlives_the_turn() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("delegate"));
    let turn = until(&mut handle, turn_ended).await;
    let started = turn.iter().position(|e| {
        matches!(
            e,
            DriverEvent::Subagent { key, update: SubagentUpdate::Started { title: Some(title), .. } }
                if key == "toolu_agent" && title == "Say pong"
        )
    });
    let tool = turn.iter().position(|e| {
        matches!(e, DriverEvent::Tool { key, body: ItemBody::Generic { action: ActionCode::Delegate, .. }, .. } if key == "toolu_agent")
    });
    assert!(tool.is_some() && tool < started, "{turn:?}");
    assert!(turn.iter().any(|e| matches!(
        e,
        DriverEvent::Subagent { update: SubagentUpdate::Prompt(prompt), .. } if prompt == "Reply with pong."
    )));
    assert!(!turn.iter().any(child_ended), "{turn:?}");
    assert!(!turn.iter().any(|e| matches!(
        e,
        DriverEvent::Text { delta, .. } if delta.contains("thinking it over")
    )));
    let after = until(&mut handle, child_ended).await;
    assert!(
        after
            .iter()
            .all(|e| matches!(e, DriverEvent::Subagent { key, .. } if key == "toolu_agent")),
        "{after:?}"
    );
    assert!(after.iter().any(|e| matches!(
        e,
        DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. }
            if matches!(&**inner, DriverEvent::TextDone { text: Some(t), .. } if t == "pong")
    )));
    assert!(matches!(
        after.last(),
        Some(DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. })
            if matches!(**inner, DriverEvent::TurnEnded { stop: StopReason::EndTurn, .. })
    ));
    shutdown(handle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_tool_approval_is_asked_in_the_child_and_its_reply_closes_the_child() {
    let harness = Harness::new();
    let mut handle = ClaudeProvider::new()
        .start(harness.config(None))
        .await
        .expect("start");
    assert!(matches!(next(&mut handle).await, DriverEvent::Ready { .. }));
    handle.send(DriverCommand::prompt("delegate-sync"));
    let asked = until(&mut handle, |e| {
        matches!(e, DriverEvent::Subagent { update: SubagentUpdate::Event(inner), .. } if matches!(**inner, DriverEvent::Approval(_)))
    })
    .await;
    assert!(
        !asked.iter().any(|e| matches!(e, DriverEvent::Tool { key, .. } | DriverEvent::Approval(ApprovalRequest { tool_key: Some(key), .. }) if key == "toolu_sub")),
        "{asked:?}"
    );
    let Some(DriverEvent::Subagent {
        key,
        update: SubagentUpdate::Event(inner),
    }) = asked.last()
    else {
        panic!("{asked:?}")
    };
    let DriverEvent::Approval(request) = &**inner else {
        panic!("{inner:?}")
    };
    assert_eq!(key, "toolu_agent");
    assert_eq!(request.tool_key.as_deref(), Some("toolu_sub"));
    assert!(asked.iter().any(|e| matches!(
        e,
        DriverEvent::Subagent { key, update: SubagentUpdate::Event(inner) }
            if key == "toolu_agent" && matches!(&**inner, DriverEvent::Tool { key, status: ItemStatus::Pending, .. } if key == "toolu_sub")
    )));
    handle.send(DriverCommand::Answer {
        request_key: request.request_key.clone(),
        decision: Decision::AllowOnce,
    });
    let rest = until(&mut handle, turn_ended).await;
    let child: Vec<&DriverEvent> = rest
        .iter()
        .filter_map(|e| match e {
            DriverEvent::Subagent {
                update: SubagentUpdate::Event(inner),
                ..
            } => Some(&**inner),
            _ => None,
        })
        .collect();
    assert!(child.iter().any(|e| matches!(e, DriverEvent::Tool { key, status: ItemStatus::Completed, .. } if key == "toolu_sub")));
    let reply = child
        .iter()
        .position(
            |e| matches!(e, DriverEvent::TextDone { text: Some(t), .. } if t == "files: a.txt"),
        )
        .expect("child reply");
    let ended = child
        .iter()
        .position(|e| {
            matches!(
                e,
                DriverEvent::TurnEnded {
                    stop: StopReason::EndTurn,
                    ..
                }
            )
        })
        .expect("child ended");
    assert!(reply < ended, "{child:?}");
    shutdown(handle).await;
}

#[tokio::test]
async fn a_resume_point_pins_the_session_head_like_t3() {
    let harness = Harness::new();
    let mut config = harness.config(Some("11111111-2222-4333-8444-555555555555"));
    config.resume_at = Some("assistant-uuid-1".into());
    let mut handle = ClaudeProvider::new().start(config).await.expect("start");
    let DriverEvent::Ready { .. } = next(&mut handle).await else {
        panic!("first event is Ready");
    };
    let spawns = harness.log("spawns.jsonl");
    let argv: Vec<String> = serde_json::from_value(spawns[0]["argv"].clone()).unwrap();
    let resume = argv
        .iter()
        .position(|arg| arg == "--resume=11111111-2222-4333-8444-555555555555");
    let at = argv
        .iter()
        .position(|arg| arg == "--resume-session-at=assistant-uuid-1");
    assert!(resume.is_some());
    assert_eq!(at, resume.map(|index| index + 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn service_tier_is_applied_on_launch_and_cleared_on_resume() {
    let harness = Harness::new();
    let mut config = harness.config(None);
    config.service_tier = Some("fast".into());
    let mut handle = ClaudeProvider::new().start(config).await.unwrap();

    let DriverEvent::Ready { native_id } = next(&mut handle).await else {
        panic!("first event is Ready");
    };
    handle.send(DriverCommand::prompt("hello"));
    until(&mut handle, turn_ended).await;
    handle.send(DriverCommand::Configure(s1_provider::TurnOptions {
        service_tier: Some("default".into()),
        ..Default::default()
    }));
    handle.send(DriverCommand::prompt("hello"));
    until(&mut handle, turn_ended).await;

    let spawns = harness.log("spawns.jsonl");
    assert_eq!(spawns.len(), 2);
    let settings = |index: usize| {
        let args: Vec<String> = serde_json::from_value(spawns[index]["argv"].clone()).unwrap();
        let value = &args[args.iter().position(|arg| arg == "--settings").unwrap() + 1];
        serde_json::from_str::<Value>(value).unwrap()
    };
    assert_eq!(settings(0)["fastMode"], true);
    assert_eq!(settings(1)["fastMode"], false);
    assert!(
        spawns[1]["argv"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(format!("--resume={native_id}")))
    );
    shutdown(handle).await;
}
