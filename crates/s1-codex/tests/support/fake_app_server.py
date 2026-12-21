#!/usr/bin/env python3
import json
import os
import socket
import sys

LOG_PATH = os.environ.get("FAKE_LOG")
LOG = open(LOG_PATH, "a", buffering=1) if LOG_PATH else None
LIFELINE = None
if os.environ.get("FAKE_LIFELINE"):
    LIFELINE = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    LIFELINE.connect(os.environ["FAKE_LIFELINE"])
    LIFELINE.setblocking(False)


def record(kind, payload):
    if LOG:
        LOG.write(json.dumps({"kind": kind, "payload": payload}) + "\n")
    if LIFELINE:
        try:
            LIFELINE.send(b".")
        except OSError:
            pass


record(
    "spawn",
    {
        "argv": sys.argv[1:],
        "pid": os.getpid(),
        "originator": os.environ.get("CODEX_INTERNAL_ORIGINATOR_OVERRIDE"),
        "codex_home": os.environ.get("CODEX_HOME"),
        "mise": os.environ.get("MISE_OFFLINE"),
    },
)

state = {"counter": 0, "server_request": 0, "archived_ok": False}
waiting = {}


def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()


def notify(method, params):
    send({"method": method, "params": params})


def next_id(prefix):
    state["counter"] += 1
    return "%s-%d" % (prefix, state["counter"])


def thread_obj(thread_id):
    return {"id": thread_id, "createdAt": 1, "updatedAt": 1, "model": None, "turns": []}


def turn_obj(turn_id, status="inProgress", started=None, error=None):
    return {
        "id": turn_id,
        "items": [],
        "itemsView": "notLoaded",
        "status": status,
        "error": error,
        "startedAt": started,
        "completedAt": None if status == "inProgress" else 2,
        "durationMs": None,
    }


def finish(thread_id, turn_id, status="completed", error=None):
    notify("turn/completed", {"threadId": thread_id, "turn": turn_obj(turn_id, status, 1, error)})


def agent_message(thread_id, turn_id, item_id, text):
    base = {"threadId": thread_id, "turnId": turn_id}
    item = {"type": "agentMessage", "id": item_id, "text": "", "phase": "final_answer",
            "memoryCitation": None, "delivery": None, "questions": None}
    notify("item/started", dict(base, item=item, startedAtMs=1))
    words = text.split(" ")
    for index, word in enumerate(words):
        piece = word if index == 0 else " " + word
        notify("item/agentMessage/delta", dict(base, itemId=item_id, delta=piece))
    done = dict(item, text=text)
    notify("item/completed", dict(base, item=done, completedAtMs=2))


def token_usage(thread_id, turn_id, total_in, total_out, last_in, last_out):
    def breakdown(i, o):
        return {"totalTokens": i + o, "inputTokens": i, "cachedInputTokens": i // 2,
                "cacheWriteInputTokens": i // 10, "outputTokens": o, "reasoningOutputTokens": 0}
    notify("thread/tokenUsage/updated", {
        "threadId": thread_id, "turnId": turn_id,
        "tokenUsage": {"total": breakdown(total_in, total_out), "last": breakdown(last_in, last_out),
                       "modelContextWindow": 258400},
    })


def command_item(item_id, status, output=None, exit_code=None):
    return {"type": "commandExecution", "id": item_id, "pluginId": None, "scriptPath": None,
            "command": "/bin/zsh -lc 'echo hello'", "cwd": "/tmp/fake", "processId": "4242",
            "source": "unifiedExecStartup", "status": status, "commandActions": [],
            "aggregatedOutput": output, "exitCode": exit_code,
            "durationMs": 7 if status == "completed" else None}


def server_request(method, params, continuation):
    request_id = state["server_request"]
    state["server_request"] += 1
    waiting[request_id] = continuation
    send({"id": request_id, "method": method, "params": params})
    return request_id


def approval_params(thread_id, turn_id, item_id):
    return {"kind": "command", "threadId": thread_id, "turnId": turn_id, "itemId": item_id,
            "startedAtMs": 1, "environmentId": "local", "reason": "Run echo?",
            "command": "/bin/zsh -lc 'echo hello'", "cwd": "/tmp/fake", "commandActions": []}


def after_approval(thread_id, turn_id, item_id, result):
    base = {"threadId": thread_id, "turnId": turn_id}
    decision = result.get("decision")
    if decision in ("accept", "acceptForSession"):
        notify("item/commandExecution/outputDelta", dict(base, itemId=item_id, delta="hello\n"))
        notify("item/completed", dict(base, item=command_item(item_id, "completed", "hello\n", 0),
                                      completedAtMs=3))
    else:
        notify("item/completed", dict(base, item=command_item(item_id, "declined"), completedAtMs=3))
    token_usage(thread_id, turn_id, 100, 10, 100, 10)
    agent_message(thread_id, turn_id, "msg-final-" + turn_id, "done")
    token_usage(thread_id, turn_id, 150, 15, 50, 5)
    finish(thread_id, turn_id)


def scenario(thread_id, turn_id, prompt):
    base = {"threadId": thread_id, "turnId": turn_id}
    if prompt == "crash":
        sys.stderr.write("starting\nerror: boom\n")
        sys.stderr.flush()
        sys.exit(3)
    notify("turn/started", {"threadId": thread_id, "turn": turn_obj(turn_id, started=1)})
    if prompt == "approve":
        notify("item/reasoning/summaryTextDelta", dict(base, itemId="rs-" + turn_id, delta="**Plan**", summaryIndex=0))
        notify("item/completed", dict(base, item={"type": "reasoning", "id": "rs-" + turn_id,
                                                  "summary": ["**Plan**"], "content": []}, completedAtMs=1))
        item_id = "exec-" + turn_id
        notify("item/started", dict(base, item=command_item(item_id, "inProgress"), startedAtMs=1))
        server_request("item/commandExecution/requestApproval", approval_params(thread_id, turn_id, item_id),
                       lambda result: after_approval(thread_id, turn_id, item_id, result))
    elif prompt == "background":
        state["background_turn"] = turn_id
        state["live"] = ["4242", "4243"]
        for item_id, pid in [("one", "4242"), ("two", "4243"), ("gone", "4244")]:
            item = dict(command_item(item_id, "inProgress", ""), processId=pid, description=item_id)
            notify("item/started", dict(base, item=item))
        finish(thread_id, turn_id)
        notify("item/commandExecution/outputDelta", dict(base, itemId="one", delta="ready\n"))
    elif prompt == "finish-one":
        state["live"].remove("4242")
        notify("item/completed", dict(base, turnId=state["background_turn"],
                                      item=command_item("one", "completed", "", 0)))
        finish(thread_id, turn_id)
    elif prompt == "withdraw":
        item_id = "exec-" + turn_id
        notify("item/started", dict(base, item=command_item(item_id, "inProgress"), startedAtMs=1))
        request_id = server_request("item/commandExecution/requestApproval",
                                    approval_params(thread_id, turn_id, item_id), lambda result: None)
        notify("serverRequest/resolved", {"threadId": thread_id, "requestId": request_id})
        notify("item/completed", dict(base, item=command_item(item_id, "declined"), completedAtMs=3))
        finish(thread_id, turn_id)
    elif prompt in ("subagent", "subagent-approve", "background-child", "background-child-completes",
                    "background-child-fails", "resume-child", "resume-approve", "resume-background",
                    "resume-interrupted"):
        child, child_turn = "child-" + turn_id, "child-turn-" + turn_id
        resumed = prompt.startswith("resume-")
        if resumed:
            child = "existing-child"
        child_base = {"threadId": child, "turnId": child_turn}
        activity = {"type": "subAgentActivity", "agentThreadId": child, "agentPath": "/root/say_hello"}
        started = dict(activity, id="call-" + turn_id, kind="interacted" if resumed else "started", model="gpt-child")
        if not resumed:
            notify("item/started", dict(base, item=started, startedAtMs=1))
        notify("item/completed", dict(base, item=started, completedAtMs=1))
        if prompt == "resume-interrupted":
            finish(thread_id, turn_id)
            notify("item/completed", dict(base, item=dict(activity, id="cancel", kind="interrupted")))
            return
        notify("turn/started", {"threadId": child, "turn": turn_obj(child_turn, started=1)})
        if resumed:
            reply = dict(activity, id="reply", agentThreadId=thread_id, agentPath="/root", kind="interacted")
            notify("item/completed", dict(child_base, item=reply, completedAtMs=1))
        ask = {"type": "userMessage", "id": "ask-" + child_turn, "clientId": None,
               "content": [{"type": "text", "text": "say hello", "text_elements": []}]}
        notify("item/started", dict(child_base, item=ask, startedAtMs=1))
        notify("item/completed", dict(child_base, item=ask, completedAtMs=1))
        notify("item/started", dict(child_base, item=command_item("child-exec", "inProgress"), startedAtMs=1))

        def finish_child(result=None):
            approved = result is None or result.get("decision") in ("accept", "acceptForSession")
            status = "completed" if approved else "declined"
            notify("item/completed", dict(child_base, item=command_item("child-exec", status, "hello\n", 0),
                                          completedAtMs=2))
            agent_message(child, child_turn, "msg-" + child_turn, "Hello.")
            finish(child, child_turn)
            notify("thread/closed", {"threadId": child})
            if prompt == "resume-approve":
                return
            done = dict(activity, id="subagent-completed-" + child_turn, kind="completed")
            notify("item/completed", dict(base, item=done, completedAtMs=2))
            agent_message(thread_id, turn_id, "msg-" + turn_id, "child said Hello.")
            finish(thread_id, turn_id)

        if prompt.startswith("background-child") or prompt == "resume-background":
            finish(thread_id, turn_id)
            if prompt == "background-child-completes":
                agent_message(child, child_turn, "late-reply", "Hello.")
                finish(child, child_turn)
            elif prompt == "background-child-fails":
                finish(child, child_turn, "failed", {"message":"Child failed"})
        elif prompt in ("subagent-approve", "resume-approve"):
            server_request("item/commandExecution/requestApproval",
                           approval_params(child, child_turn, "child-exec"), finish_child)
            if prompt == "resume-approve":
                finish(thread_id, turn_id)
        else:
            finish_child()
    elif prompt == "ask-async":
        state["async_turn"] = (thread_id, turn_id)
        item = {"type": "agentMessage", "id": "call_ef60", "text": "Which color?\n- Red\n- Blue",
                "phase": "final_answer", "memoryCitation": None, "delivery": "async",
                "questions": [{"title": "Which color?", "options": ["Red", "Blue"]}]}
        notify("item/started", dict(base, item=item, startedAtMs=1))
        notify("item/completed", dict(base, item=item, completedAtMs=1))
        sleep = {"type": "sleep", "id": "call_sleep", "durationMs": 60000, "startedAtMs": 1, "completedAtMs": None}
        notify("item/started", dict(base, item=sleep, startedAtMs=1))
    elif prompt == "hang":
        notify("item/started", dict(base, item=command_item("exec-" + turn_id, "inProgress"), startedAtMs=1))
    elif prompt == "fail":
        notify("error", dict(base, willRetry=False, error={
            "message": "unexpected status 401 Unauthorized", "codexErrorInfo": "unauthorized",
            "additionalDetails": "Your session expired. Sign in again.", "misalignment": None}))
        finish(thread_id, turn_id, "failed", {"message": "unexpected status 401 Unauthorized",
                                              "codexErrorInfo": "unauthorized", "additionalDetails": None})
    else:
        agent_message(thread_id, turn_id, "msg-" + turn_id, "reply " + thread_id)
        finish(thread_id, turn_id)


def handle(message):
    method = message.get("method")
    message_id = message.get("id")
    if method is None:
        continuation = waiting.pop(message_id, None)
        record("response", message)
        if continuation:
            continuation(message.get("result") or {})
        return
    if message_id is None:
        return
    params = message.get("params") or {}

    def reply(result):
        send({"id": message_id, "result": result})

    def fail(code, text):
        send({"id": message_id, "error": {"code": code, "message": text}})

    if method == "initialize":
        reply({"userAgent": "fake_codex/0.172.0 (Test; arm64) test", "codexHome": "/tmp/fake",
               "platformFamily": "unix", "platformOs": "macos"})
    elif method == "account/login/start":
        kind = params["type"]
        if kind == "apiKey":
            if params["apiKey"] != "fixture-key":
                return fail(-32602, "Invalid key")
            return reply({"type": kind})
        if kind == "chatgpt":
            result = {"authUrl": "https://auth.openai.com/oauth/authorize?state=fixture"}
        elif kind == "chatgptDeviceCode":
            result = {"verificationUrl": "https://auth.openai.com/codex/device", "userCode": "TEST-1234"}
        else:
            return fail(-32602, "Invalid mode")
        notify("account/login/completed", {"loginId": "fixture-login", "success": True})
        reply(dict(result, type=kind, loginId="fixture-login"))
    elif method == "account/login/cancel":
        reply({"status": "canceled"})
    elif method == "account/read":
        reply({"account": {"type": "chatgpt", "email": None, "planType": "plus", "workspaceName": None},
               "userId": None, "requiresOpenaiAuth": True, "workspaceRouting": None})
    elif method == "model/list":
        reply({"data": [{"model": "o9-mini", "isDefault": False}, {"model": "gpt-6-luna", "isDefault": True}],
               "nextCursor": None})
    elif method == "config/read":
        config = json.loads(os.environ.get("FAKE_CONFIG", "{}"))
        reply({"config": config, "origins": {}})
    elif method == "account/rateLimits/read":
        reply({"rateLimits": {"limitId": "other", "primary": {"usedPercent": 95}},
               "rateLimitsByLimitId": {"codex": {"limitId": "codex", "planType": "pro",
                                                  "primary": {"usedPercent": 17, "windowDurationMins": 300}}}})
    elif method == "thread/start":
        reply({"thread": thread_obj(next_id("thr")), "model": params.get("model")})
    elif method == "thread/resume":
        thread_id = params.get("threadId")
        if thread_id == "missing":
            fail(-32600, "thread not found: missing")
        elif thread_id == "busy":
            fail(-32600, "thread busy already has an active writer")
        elif thread_id == "archived" and not state["archived_ok"]:
            fail(-32600, "session archived is archived; run `codex unarchive archived`")
        else:
            reply({"thread": thread_obj(thread_id), "model": params.get("model")})
    elif method == "thread/turns/list":
        turns = ["turn-3", "turn-2", "turn-1"]
        start = int(params.get("cursor") or 0)
        page = turns[start:start + 2]
        more = start + 2 < len(turns)
        reply({"data": [{"id": turn} for turn in page], "nextCursor": str(start + 2) if more else None})
    elif method == "thread/revert":
        reply({"thread": thread_obj(params.get("threadId"))})
    elif method == "thread/unarchive":
        state["archived_ok"] = True
        reply({})
    elif method == "turn/start":
        thread_id = params["threadId"]
        turn_id = next_id("turn")
        inputs = params.get("input") or []
        prompt = inputs[0]["text"] if inputs else ""
        if prompt == "early":
            notify("turn/started", {"threadId": thread_id, "turn": turn_obj(turn_id, started=1)})
            agent_message(thread_id, turn_id, "msg-" + turn_id, "early bird")
            finish(thread_id, turn_id)
            reply({"turn": turn_obj(turn_id)})
            return
        reply({"turn": turn_obj(turn_id)})
        scenario(thread_id, turn_id, prompt)
    elif method == "thread/compact/start":
        thread_id = params["threadId"]
        turn_id = next_id("turn")
        reply({})
        notify("turn/started", {"threadId": thread_id, "turn": turn_obj(turn_id, started=1)})
        base = {"threadId": thread_id, "turnId": turn_id}
        item = {"type": "contextCompaction", "id": "compact-" + turn_id}
        notify("item/started", dict(base, item=item, startedAtMs=1))
        notify("item/completed", dict(base, item=item, completedAtMs=2))
        finish(thread_id, turn_id)
    elif method == "turn/steer" and state.get("async_turn"):
        thread_id, turn_id = state.pop("async_turn")
        reply({"turnId": turn_id})
        base = {"threadId": thread_id, "turnId": turn_id}
        text = params["input"][0]["text"]
        sleep = {"type": "sleep", "id": "call_sleep", "durationMs": 60000, "startedAtMs": 1, "completedAtMs": 2}
        notify("item/completed", dict(base, item=sleep, completedAtMs=2))
        answer = {"type": "userMessage", "id": "answer", "clientId": None,
                  "content": [{"type": "text", "text": text, "text_elements": []}]}
        notify("item/started", dict(base, item=answer, startedAtMs=2))
        notify("item/completed", dict(base, item=answer, completedAtMs=2))
        agent_message(thread_id, turn_id, "msg-" + turn_id, "Blue")
        finish(thread_id, turn_id)
    elif method == "turn/interrupt":
        reply({})
        finish(params["threadId"], params["turnId"], "interrupted")
    elif method == "thread/backgroundTerminals/list":
        ids = state.get("live", [])
        start = int(params.get("cursor") or 0)
        reply({"data": [{"processId": pid} for pid in ids[start:start + 1]],
               "nextCursor": str(start + 1) if start + 1 < len(ids) else None})
    elif method == "thread/backgroundTerminals/terminate":
        if params["processId"] in state.get("live", []):
            state["live"].remove(params["processId"])
        reply({"terminated": True})
    elif method == "thread/unsubscribe":
        reply({"status": "unsubscribed"})
        notify("thread/closed", {"threadId": params.get("threadId")})
    else:
        fail(-32601, "Method not found: " + method)


for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    parsed = json.loads(raw)
    record("recv", parsed)
    handle(parsed)
