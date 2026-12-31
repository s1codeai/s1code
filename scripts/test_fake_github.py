from contextlib import contextmanager
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import threading
import unittest
from unittest.mock import patch
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

SCRIPTS = Path(__file__).resolve().parent
FIXTURES = SCRIPTS / "fixtures" / "fake-github"
API = "/repos/s1-test/demo"
PULL = f"{API}/pulls/1"
TOKEN = "s1-test-github-token"
HEAD = "c" * 40
HTTP = build_opener(ProxyHandler({}))
GitHubServer = runpy.run_path(str(SCRIPTS / "fake-github.py"))["GitHubServer"]


class FakeGitHubTest(unittest.TestCase):
    @contextmanager
    def fixture(self):
        with tempfile.TemporaryDirectory() as directory, GitHubServer(Path(directory) / "state.json") as server:
            shutil.copyfile(FIXTURES / "state.json", server.state_path)
            worker = threading.Thread(target=server.serve_forever)
            worker.start()
            try:
                yield server.origin, server.state_path
            finally:
                server.shutdown()
                worker.join(timeout=5)
                self.assertFalse(worker.is_alive())

    @staticmethod
    def request(origin, path, method="GET", payload=None, token=TOKEN):
        data = json.dumps(payload).encode() if payload is not None else None
        request = Request(origin + path, data=data, method=method)
        if token is not None:
            request.add_header("Authorization", f"Bearer {token}")
        with HTTP.open(request, timeout=5) as response:
            return response.read().decode() if response.headers.get_content_type() == "text/plain" else json.load(response)

    def graphql(self, origin, name, **variables):
        return self.request(origin, "/graphql", "POST", {
            "operationName": name, "variables": variables,
        })["data"]

    def assert_http_error(self, code, origin, path, **options):
        with self.assertRaises(HTTPError) as error:
            self.request(origin, path, **options)
        with error.exception as response:
            self.assertEqual(response.code, code)
            return response.headers

    def test_loopback_server_starts_without_a_hostname_lookup(self):
        with patch("socket.getfqdn", side_effect=AssertionError("unexpected hostname lookup")):
            with self.fixture() as (origin, _):
                self.assertEqual(self.request(origin, "/user")["login"], "s1-test")

    def test_rest_and_graphql_share_the_pull_request_and_actions(self):
        with self.fixture() as (origin, state):
            self.assert_http_error(404, origin, PULL)
            self.assertIsNone(self.graphql(origin, "PullRequestCore")["repository"]["pullRequest"])
            pull = self.request(origin, f"{API}/pulls", "POST", {
                "head": "alternate", "base": "main", "title": "Repair parser", "head_sha": HEAD,
            })
            self.assertEqual(pull["number"], 1)
            self.assertEqual(pull["head"]["ref"], "alternate")
            self.assertEqual(self.request(origin, PULL), pull)
            matches = self.request(origin, f"{API}/pulls?state=all&head=s1-test%3Aalternate")
            self.assertEqual(matches, [pull])
            self.assertEqual(self.request(origin, f"{API}/pulls?head=s1-test%3Amain"), [])

            def core(operation="PullRequestCore"):
                return self.graphql(origin, operation)["repository"]["pullRequest"]

            def check():
                return core("PullRequestCheckContexts")["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"][0]

            self.assertEqual(core()["headRefOid"], HEAD)
            self.assertEqual(check()["status"], "IN_PROGRESS")
            self.request(origin, "/_s1/scenario", "POST", {"action": "ci_fail", "head": "alternate"})
            self.assertEqual(check()["conclusion"], "FAILURE")
            jobs = self.request(origin, f"{API}/actions/runs/10/jobs")
            self.assertEqual(jobs["jobs"][0]["conclusion"], "failure")
            self.assertIn("parser regression", self.request(origin, f"{API}/actions/jobs/11/logs"))
            self.request(origin, f"{API}/actions/runs/10/rerun-failed-jobs", "POST")
            self.assertEqual(check()["status"], "IN_PROGRESS")
            self.request(origin, "/_s1/scenario", "POST", {"action": "ci_pass", "head": "alternate"})
            self.assertEqual(check()["conclusion"], "SUCCESS")

            review = self.request(origin, f"{PULL}/reviews", "POST", {"body": "Review the parser."})
            history = self.graphql(origin, "PullRequestCommits", withChecks=True)["repository"]["pullRequest"]
            suite = history["commits"]["nodes"][0]["commit"]["checkSuites"]["nodes"][0]
            attempts = suite["checkRuns"]["nodes"]
            self.assertEqual([run["conclusion"] for run in attempts], ["FAILURE", "SUCCESS"])
            self.assertNotEqual(attempts[0]["id"], attempts[1]["id"])
            self.assertLessEqual(attempts[0]["completedAt"], attempts[1]["startedAt"])
            activity = core("PullRequestActivity")
            self.assertEqual(activity["reviews"]["nodes"][0]["id"], review["node_id"])
            self.assertEqual(activity["reviews"]["nodes"][0]["body"], "Review the parser.")
            issue = self.graphql(origin, "IssueLinkMetadata", number=2)["repository"]["issue"]
            self.assertEqual(self.request(origin, f"{API}/issues/2")["html_url"], issue["url"])
            self.assert_http_error(409, origin, f"{PULL}/merge", method="PUT", payload={"sha": "stale"})
            self.assertEqual(core()["state"], "OPEN")
            self.assertTrue(self.request(origin, f"{PULL}/merge", "PUT", {"sha": HEAD})["merged"])
            self.assertEqual(self.request(origin, PULL)["state"], "closed")
            self.assertEqual(self.request(origin, f"{API}/pulls"), [])
            self.assertEqual(len(self.request(origin, f"{API}/pulls?state=all")), 1)
            self.assertEqual(core()["state"], "MERGED")
            self.assertEqual(json.loads(state.read_text())["values"]["conclusion"], "success")
            self.assertNotIn(TOKEN, state.read_text())

    def test_credentials_and_scripted_failures(self):
        with self.fixture() as (origin, state):
            self.assert_http_error(401, origin, "/user", token=None)
            self.assert_http_error(401, origin, "/user", token="expired")
            self.assertEqual(self.request(origin, "/user")["login"], "s1-test")
            self.assertEqual(self.graphql(origin, "RoutingIdentityViewer")["viewer"]["databaseId"], 123)
            self.assert_http_error(404, origin, "/graphql", method="POST", payload={"operationName": "Unknown"})
            self.assert_http_error(400, origin, "/graphql", method="POST", payload=["invalid"])
            config = json.loads(state.read_text())
            config["routes"]["GET /user"] = {
                "status": 403, "headers": {"Retry-After": 2}, "body": {"message": "Secondary rate limit"},
            }
            state.write_text(json.dumps(config))
            self.assertEqual(self.assert_http_error(403, origin, "/user")["Retry-After"], "2")

    def test_named_scenarios_can_seed_and_reset_a_fixture(self):
        with self.fixture() as (origin, _):
            payload = {"seed": True, "head": "alternate", "base": "main", "title": "Repair parser"}

            def scene(action):
                return self.request(origin, "/_s1/scenario", "POST", {**payload, "action": action}, token=None)

            self.assertEqual(scene("ci_fail")["pull"]["state"], "open")
            self.assertEqual(self.request(origin, f"{API}/actions/runs/10/jobs")["jobs"][0]["conclusion"], "failure")
            self.assertEqual(scene("merge")["pull"]["state"], "merged")
            self.assertEqual(scene("open")["pull"]["state"], "open")
            self.assertIsNone(self.request(origin, f"{API}/actions/runs/10/jobs")["jobs"][0]["conclusion"])

    def test_fake_cli_matches_passive_discovery_and_credential_args(self):
        fake_bin = str(FIXTURES / "bin")
        env = {"PATH": fake_bin}
        cases = [
            (["--version"], "gh version 2.81.0"),
            (["auth", "token", "--hostname", "github.com"], TOKEN),
            (["auth", "token", "--hostname", "github.com", "--user", "s1-test"], TOKEN),
            (["auth", "status", "--json", "hosts"], '"login":"s1-test"'),
        ]
        for args, expected in cases:
            with self.subTest(args=args):
                result = subprocess.run(["gh", *args], env=env, capture_output=True, text=True, timeout=5)
                self.assertEqual(result.returncode, 0)
                self.assertIn(expected, result.stdout)
                if "token" not in args:
                    self.assertNotIn(TOKEN, result.stdout + result.stderr)
        for args, _ in cases[1:]:
            result = subprocess.run(
                ["gh", *args], env={**env, "S1_FAKE_GH_LOGGED_OUT": "1"},
                capture_output=True, text=True, timeout=5,
            )
            self.assertEqual(result.returncode, 1)
            self.assertNotIn(TOKEN, result.stdout + result.stderr)
        with tempfile.TemporaryDirectory() as empty_path:
            with self.assertRaises(FileNotFoundError):
                subprocess.run(["gh", "--version"], env={"PATH": empty_path}, timeout=5)
        unsupported = subprocess.run(["gh", "auth", "login"], env=env, capture_output=True, timeout=5)
        self.assertEqual(unsupported.returncode, 2)


if __name__ == "__main__":
    unittest.main()
