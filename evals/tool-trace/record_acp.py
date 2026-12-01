import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

exercise = Path(__file__).resolve().parent
fields = {"toolCallId", "sessionUpdate", "kind", "title", "status", "content", "locations"}


def send(agent, message):
    agent.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
    agent.stdin.flush()


def request(agent, request_id, method, params):
    send(agent, {"id": request_id, "method": method, "params": params})
    for line in agent.stdout:
        message = json.loads(line)
        if "method" not in message:
            if message.get("id") != request_id:
                continue
            if "error" in message:
                raise RuntimeError(message["error"])
            return message["result"]
        if message["method"] == "session/update":
            update = message["params"]["update"]
            if update["sessionUpdate"] in {"tool_call", "tool_call_update"}:
                print(json.dumps({k: v for k, v in update.items() if k in fields}), flush=True)
        elif message["method"] == "session/request_permission":
            params = message["params"]
            print(params["toolCall"]["title"], file=sys.stderr)
            option = next((o for o in params["options"] if o["kind"] == "allow_once"), None)
            outcome = {"outcome": "cancelled"}
            if option and input_from_terminal():
                outcome = {"outcome": "selected", "optionId": option["optionId"]}
            send(agent, {"id": message["id"], "result": {"outcome": outcome}})
        elif "id" in message:
            send(agent, {"id": message["id"], "error": {"code": -32601, "message": "Method not found"}})
    raise RuntimeError("Agent closed its output")


def input_from_terminal():
    print("Allow once? [y/N] ", end="", flush=True, file=sys.stderr)
    return sys.stdin.readline().strip().lower() == "y"


def main():
    with tempfile.TemporaryDirectory(prefix="s1acp-", dir="/tmp") as root:
        cwd = Path(root, "work").resolve()
        shutil.copytree(exercise / "workspace", cwd)
        with subprocess.Popen(["agy", "acp"], cwd=cwd, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as agent:
            try:
                request(agent, 1, "initialize", {"protocolVersion": 1, "clientCapabilities": {}})
                session = request(agent, 2, "session/new", {"cwd": str(cwd), "mcpServers": []})
                prompt = [{"type": "text", "text": (exercise / "prompt.txt").read_text()}]
                request(agent, 3, "session/prompt", {"sessionId": session["sessionId"], "prompt": prompt})
            finally:
                agent.terminate()


if __name__ == "__main__":
    main()
