from http.server import HTTPServer
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import threading
import unittest
from urllib.error import HTTPError
from urllib.request import Request, urlopen

SCRIPTS = Path(__file__).resolve().parent
FIXTURES = SCRIPTS / "fixtures" / "fake-github"
PULL = "/repos/s1-test/demo/pulls/1"


class FakeGitHubTest(unittest.TestCase):
    def test_http_routes_and_fake_cli_auth(self):
        handler = runpy.run_path(str(SCRIPTS / "fake-github.py"))["GitHubHandler"]
        with tempfile.TemporaryDirectory() as directory:
            state = Path(directory) / "state.json"
            shutil.copyfile(FIXTURES / "state.json", state)
            with HTTPServer(("127.0.0.1", 0), handler) as server:
                server.state_path = state
                origin = f"http://127.0.0.1:{server.server_port}"
                worker = threading.Thread(target=server.serve_forever)
                worker.start()
                try:
                    self.assertEqual(self.request(origin, PULL)["state"], "open")
                    graphql = self.request(origin, "/graphql", "POST", {"operationName": "PullRequest"})
                    self.assertEqual(graphql["data"]["repository"]["pullRequest"]["number"], 1)
                    with self.assertRaises(HTTPError) as error:
                        self.request(origin, "/graphql", "POST", {"operationName": "Unknown"})
                    self.assertEqual(error.exception.code, 404)
                    error.exception.close()
                    self.assertEqual(self.request(origin, PULL + "/merge", "PUT"), {"merged": True})
                    merged = {"number": 1, "state": "closed", "merged": True}
                    self.assertEqual(self.request(origin, PULL), merged)
                finally:
                    server.shutdown()
                    worker.join(timeout=5)
                self.assertFalse(worker.is_alive())
            self.assertEqual(json.loads(state.read_text())["values"]["pull"], merged)

        env = {"PATH": str(FIXTURES / "bin")}
        for command, expected in [("token", "s1-test-github-token"), ("status", "Logged in")]:
            with self.subTest(command=command):
                args = ["gh", "auth", command]
                result = subprocess.run(args, env=env, capture_output=True, text=True, timeout=5)
                self.assertEqual(result.returncode, 0)
                self.assertIn(expected, result.stdout + result.stderr)
                result = subprocess.run(
                    args, env={**env, "S1_FAKE_GH_LOGGED_OUT": "1"},
                    capture_output=True, text=True, timeout=5,
                )
                self.assertEqual(result.returncode, 1)
                self.assertIn("No fake GitHub login", result.stderr)

    @staticmethod
    def request(origin, path, method="GET", payload=None):
        data = json.dumps(payload).encode() if payload is not None else None
        request = Request(origin + path, data=data, method=method)
        with urlopen(request, timeout=5) as response:
            return json.load(response)
