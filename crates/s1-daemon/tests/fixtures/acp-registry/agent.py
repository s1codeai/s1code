#!/usr/bin/env python3
import json
import sys

if "--version" in sys.argv:
    print("1.0.0")
    sys.exit(0)

for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if "id" not in message:
        continue
    if method == "initialize":
        result = {
            "protocolVersion": 1,
            "agentInfo": {"name": "Registry Fixture", "version": "1.0.0"},
            "agentCapabilities": {},
            "authMethods": [],
        }
    elif method == "session/new":
        result = {
            "sessionId": "registry-fixture",
            "models": {"currentModelId": "fixture", "availableModels": [{"modelId": "fixture", "name": "Fixture Model"}]},
        }
        if "--picker" in sys.argv:
            result["configOptions"] = [{
                "id": "depth",
                "name": "Reasoning",
                "category": "thought_level",
                "type": "select",
                "currentValue": "low",
                "options": [
                    {"value": "low", "name": "Low"},
                    {"value": "deliberate", "name": "Think longer", "description": "Spend more time on difficult tasks."},
                ],
            }]
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
