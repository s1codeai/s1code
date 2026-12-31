#!/usr/bin/env python3
import json
import sys
from pathlib import Path

if "--version" in sys.argv:
    print("2.1.345 (Claude Code)")
    sys.exit()

models = json.loads(Path(__file__).with_name("models.json").read_text())
for line in sys.stdin:
    request = json.loads(line)
    if request.get("request", {}).get("subtype") == "initialize":
        response = {"account": {"email": "picker@example.invalid"}, "models": models}
        print(json.dumps({"type": "control_response", "response": {
            "subtype": "success", "request_id": request["request_id"], "response": response,
        }}), flush=True)
