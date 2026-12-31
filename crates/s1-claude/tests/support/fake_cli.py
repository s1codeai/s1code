#!/usr/bin/env python3
import json, os, socket, subprocess, sys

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

LIFELINE = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
LIFELINE.connect(os.environ["FAKE_CLAUDE_LIFELINE"])
subprocess.Popen(
    ["/bin/sh", "-c", "trap '' TERM; exec sleep 600"],
    stdin=subprocess.DEVNULL,
    stdout=subprocess.DEVNULL,
    stderr=subprocess.DEVNULL,
    pass_fds=[LIFELINE.fileno()],
)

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

def hold_gate():
    path = os.environ.get("FAKE_CLAUDE_GATE")
    if path:
        gate = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        gate.connect(path)
        gate.recv(1)
        gate.close()
        if os.environ.get("FAKE_CLAUDE_EXIT_ON_RELEASE"):
            sys.exit(3)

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
    elif text in ("meter", "meter-stop"):
        def usage(tokens):
            while True:
                m = read()
                if m["type"] == "control_request" and m["request"]["subtype"] == "get_context_usage":
                    break
            assert m["request"]["detail"] == "summary"
            out({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {"totalTokens": tokens, "maxTokens": 200000, "categories": [{"id": "messages", "tokens": tokens}]}}})
        init()
        stream(0, "msg_meter", ["working"])
        if text == "meter":
            out({"type": "stream_event", "event": {"type": "message_delta", "delta": {}, "usage": {"output_tokens": 40}}, "parent_tool_use_id": None, "session_id": session})
            usage(1000)
            out({"type": "system", "subtype": "compact_boundary", "uuid": "cb", "session_id": session})
            usage(300)
            result("metered")
        else:
            usage(700)
            while True:
                m = read()
                if m["type"] == "control_request" and m["request"]["subtype"] == "interrupt":
                    break
            out({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {}}})
            result("stopped")
    elif text == "ask":
        init()
        ask = {"questions": [{"question": "Which database?", "header": "Storage", "options": [{"label": "SQLite", "description": "Local file"}, {"label": "Postgres"}], "multiSelect": False}]}
        out({"type": "assistant", "message": {"id": "msg_ask", "model": "claude-sonnet-4-6", "content": [{"type": "tool_use", "id": "toolu_ask", "name": "AskUserQuestion", "input": ask}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-ask"})
        out({"type": "control_request", "request_id": "req-ask", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": ask, "tool_use_id": "toolu_ask"}})
        reply = wait_response("req-ask")
        answers = reply.get("updatedInput", {}).get("answers", {})
        out({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_ask", "type": "tool_result", "content": json.dumps(answers), "is_error": False}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "u-ask"})
        result("answered")
    elif text == "hold-resume":
        init()
        message = {"to": "a97", "message": "Review again", "summary": "Review"}
        out({"type": "assistant", "message": {"id": "resume-call", "content": [
            {"type": "tool_use", "id": "send", "name": "SendMessage", "input": message}]}})
        out({"type": "system", "subtype": "task_started", "task_type": "local_agent",
             "task_id": "a97", "tool_use_id": "send", "is_backgrounded": True, "prompt": message["message"]})
        out({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "send"}]},
             "tool_use_result": {"success": True, "resumedAgentId": "a97"}})
        result("resumed")
        hold_gate()
        out({"type": "system", "subtype": "task_notification", "task_id": "a97",
             "tool_use_id": "send", "status": "completed", "summary": "reviewed"})
    elif text == "stop-agents":
        init()
        for name in ("early", "late"):
            out({"type": "assistant", "message": {"id": name, "content": [{"type": "tool_use", "id": name, "name": "Agent", "input": {"description": name, "prompt": "Work."}}]}, "parent_tool_use_id": None})
            if name == "early":
                hold_gate()
            out({"type": "system", "subtype": "task_started", "task_type": "local_agent", "task_id": f"task-{name}", "tool_use_id": name})
        for _ in range(2):
            stop = read()
            while stop.get("request", {}).get("subtype") != "stop_task":
                stop = read()
            task = stop["request"]["task_id"]
            name = task.removeprefix("task-")
            out({"type": "system", "subtype": "task_notification", "task_id": task, "tool_use_id": name, "status": "stopped", "summary": "Stopped"})
            out({"type": "control_response", "response": {"subtype": "success", "request_id": stop["request_id"], "response": {}}})
            out({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": name, "is_error": True, "content": "[Request interrupted by user for tool use]"}]}, "parent_tool_use_id": None, "tool_result_meta": [{"id": name, "non_execution_kind": "interrupted", "call_ended": "task_stopped"}]})
        result("both stopped")
    elif text in ("delegate", "hold-agent"):
        init()
        agent = {"description": "Say pong", "prompt": "Reply with pong.", "subagent_type": "general-purpose"}
        out({"type": "assistant", "message": {"id": "msg_agent", "model": "claude-sonnet-4-6", "content": [{"type": "tool_use", "id": "toolu_agent", "name": "Agent", "input": agent, "caller": {"type": "direct"}}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-agent"})
        out({"type": "system", "subtype": "task_started", "task_id": "a97", "tool_use_id": "toolu_agent", "description": "Say pong", "task_type": "local_agent", "session_id": session})
        out({"type": "user", "message": {"role": "user", "content": [{"tool_use_id": "toolu_agent", "type": "tool_result", "content": [{"type": "text", "text": "Async agent launched successfully."}]}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "u-agent", "tool_use_result": {"isAsync": True, "status": "async_launched", "agentId": "a97", "description": "Say pong", "prompt": "Reply with pong."}})
        out({"type": "assistant", "message": {"id": "msg_child", "model": "claude-haiku-4-5", "content": [{"type": "text", "text": "thinking it over"}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a97", "session_id": session, "uuid": "c-1"})
        result("launched")
        if text == "hold-agent":
            hold_gate()
        out({"type": "assistant", "message": {"id": "msg_child_2", "model": "claude-haiku-4-5", "content": [{"type": "text", "text": "pong"}]}, "parent_tool_use_id": "toolu_agent", "agent_id": "a97", "session_id": session, "uuid": "c-2"})
        out({"type": "system", "subtype": "task_notification", "task_id": "a97", "tool_use_id": "toolu_agent", "status": "completed", "output_file": "", "summary": "pong", "session_id": session})
        if text == "hold-agent":
            continue
        init()
        stream(0, "msg_wake", ["Child ", "said pong"])
        out({"type": "assistant", "message": {"id": "msg_wake", "model": "claude-sonnet-4-6", "content": [{"type": "text", "text": "Child said pong"}]}, "parent_tool_use_id": None, "session_id": session, "uuid": "a-wake"})
        result("Child said pong")
    elif text in ["schedule", "schedule-and-fire", "hold-wakeup"]:
        init()
        out({"type":"assistant","message":{"id":"sched","content":[{"type":"tool_use","id":"timer","name":"ScheduleWakeup","input":{}}]}})
        out({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"timer","content":"scheduled"}]},"tool_use_result":{"scheduledFor":1}})
        result("scheduled")
        if text == "hold-wakeup":
            hold_gate()
            init()
        if text == "schedule-and-fire":
            init()
            stream(0, "awake", ["awake"])
            result("awake")
    elif text == "hold-cron":
        def crons(jobs):
            out({"type":"control_request","request_id":"cron-hook","request":{"subtype":"hook_callback","callback_id":"s1-stop","input":{"hook_event_name":"Stop","session_crons":jobs}}})
        init()
        crons([{"id":"cron"}])
        result("cron started")
        hold_gate()
        crons([])
    elif text in ("hold-bash", "hold-monitor", "hold-timer", "wake-bash", "wake-monitor"):
        init()
        name = "Monitor" if text.endswith("monitor") else "Bash"
        command = "tail -f log" if name == "Monitor" else ("sleep 5 && date" if text == "hold-timer" else "npm start")
        out({"type":"assistant","message":{"id":"tool","content":[{"type":"tool_use","id":"toolu_job","name":name,"input":{"command":command,"run_in_background":True}}]}})
        out({"type":"system","subtype":"task_started","task_id":"job","task_type":"local_bash","tool_use_id":"toolu_job","description":"Job"})
        result("launched")
        if text.startswith("hold-"):
            hold_gate()
        if text != "wake-monitor":
            out({"type":"system","subtype":"task_notification","task_id":"job","tool_use_id":"toolu_job","status":"completed","summary":"done"})
        if text.startswith("wake-"):
            stream(0, "wake", ["awake"])
            while True:
                msg = read()
                if msg is None:
                    sys.exit(0)
                if msg.get("type") == "user":
                    break
                if msg["request"]["subtype"] == "set_model":
                    refused = msg["request"]["model"] == "refused"
                    out({"type":"control_response","response":{"subtype":"error" if refused else "success","request_id":msg["request_id"],"error":"unknown model"}})
            result("steering", {"terminal_reason":"aborted_streaming"})
            out({"type":"command_lifecycle","command_uuid":msg["uuid"],"state":"started"})
            result("steer received")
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
            if m.get("type") == "user":
                hold_gate()
                continue
            if m.get("type") == "control_request" and m["request"].get("subtype") == "interrupt":
                hold_gate()
                out({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {}}})
                out({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["Request interrupted by user"], "session_id": session})
                break
