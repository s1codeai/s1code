#!/usr/bin/env python3
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
from urllib.parse import urlsplit


class GitHubHandler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self, status, body):
        data = b"" if status == 204 else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def dispatch(self):
        path = urlsplit(self.path).path
        operation = None
        if path == "/graphql" and self.command == "POST":
            try:
                length = int(self.headers.get("Content-Length", 0))
                if not 0 < length <= 1024 * 1024:
                    raise ValueError
                body = json.loads(self.rfile.read(length))
                operation = body.get("operationName")
            except (ValueError, AttributeError):
                self.respond(400, {"message": "invalid GraphQL request"})
                return

        state_path = self.server.state_path
        state = json.loads(state_path.read_text())
        key = f"{self.command} {path}"
        routes = state["routes"]
        route = routes.get(f"{key} {operation}", routes.get(key))
        if route is None:
            self.respond(404, {"message": "no scripted response"})
            return

        values = state.setdefault("values", {})
        if "set" in route:
            values.update(route["set"])
            temporary = state_path.with_suffix(state_path.suffix + ".tmp")
            temporary.write_text(json.dumps(state, indent=2) + "\n")
            temporary.replace(state_path)
        body = values[route["from"]] if "from" in route else route.get("body")
        self.respond(route.get("status", 200), body)

    do_GET = dispatch
    do_POST = dispatch
    do_PATCH = dispatch
    do_PUT = dispatch
    do_DELETE = dispatch


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("state", type=Path)
    args = parser.parse_args()
    with HTTPServer(("127.0.0.1", 0), GitHubHandler) as server:
        server.state_path = args.state
        print(f"http://127.0.0.1:{server.server_port}", flush=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
