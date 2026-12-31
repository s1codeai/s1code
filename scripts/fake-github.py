#!/usr/bin/env python3
import argparse
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler
import json
import shlex
from pathlib import Path
from socketserver import TCPServer
from urllib.parse import parse_qs, urlsplit

REPO = "s1-test/demo"
WEB = f"https://github.com/{REPO}"
API = f"/repos/{REPO}"
LOGIN = "s1-test"
TOKEN = "s1-test-github-token"
APP_TOKEN = "s1-test-app-token"
REFRESH_TOKEN = "s1-test-app-refresh"
REFRESHED_APP_TOKEN = "s1-test-app-token-rotated"
JOB = 11
RUN = 10
SHA = "a" * 40
JOB_URL = f"{WEB}/actions/runs/{RUN}/job/{JOB}"
FAILURE_LOG = "Checkout complete\nRun cargo test\nerror: parser regression\n"
PAGE = {"hasNextPage": False, "endCursor": None}


def now():
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def actor(login=LOGIN):
    return {"login": login, "name": None, "avatarUrl": f"https://avatars.invalid/{login}.png"}


def connection(nodes=(), *, last=None):
    page = PAGE if last is None else {"hasPreviousPage": len(nodes) > last}
    return {"nodes": list(nodes if last is None else nodes[-last:]), "totalCount": len(nodes), "pageInfo": page}


def pull_state(pull):
    return "merged" if pull["merged"] else pull["state"]

def repository_info(name):
    return {"full_name": name, "html_url": f"https://github.com/{name}", "ssh_url": f"git@github.com:{name}.git", "default_branch": "main"}


def issue():
    return {
        "id": "I_2", "number": 2, "title": "Investigate the parser regression",
        "body": "The sandbox parser accepts an empty key.", "url": f"{WEB}/issues/2",
        "state": "OPEN", "stateReason": None, "createdAt": "2026-07-01T00:00:00Z",
        "updatedAt": "2026-07-01T00:00:00Z", "closedAt": None,
        "author": actor(), "assignees": connection(), "labels": connection(),
        "comments": connection(), "closedByPullRequestsReferences": connection(), "timelineItems": connection(),
        "viewerCanClose": True, "viewerCanReopen": True, "viewerCanSetStatus": True,
    }


class FixtureError(Exception):
    def __init__(self, status, message):
        self.status = status
        self.message = message


class Repository:
    def __init__(self, values):
        self.values = values

    @property
    def pull(self):
        return self.values.get("pull")

    @property
    def conclusion(self):
        return self.values.get("conclusion")

    def require_pull(self):
        if self.pull is None:
            raise FixtureError(404, "Pull request not found")
        return self.pull

    def create(self, payload):
        head, base = payload.get("head"), payload.get("base")
        title = payload.get("title")
        owner = LOGIN
        if isinstance(head, str) and ":" in head:
            owner, head = head.split(":", 1)
        if not all(isinstance(v, str) and v.strip() for v in (head, base, title)) or head == base:
            raise FixtureError(422, "A pull request needs a title and different head and base refs")
        if self.pull is not None:
            raise FixtureError(422, "A pull request already exists for this fixture")
        at = now()
        sha = payload.get("head_sha", SHA)
        self.values.update(conclusion=None, reviews=[], threads=[], comments=[], comment_counter=0,
                           requests=[], review_events=[], check_runs=[], pull={
            "id": 1, "node_id": "PR_1", "number": 1, "title": title,
            "body": payload.get("body", ""), "html_url": f"{WEB}/pull/1",
            "state": "open", "draft": payload.get("draft", False), "merged": False,
            "created_at": at, "updated_at": at, "closed_at": None, "merged_at": None,
            "merge_commit_sha": None, "user": {"id": 123, "login": LOGIN},
            "head": {"ref": head, "sha": sha, "repo": {"full_name": f"{owner}/demo"}, "user": {"login": owner}},
            "base": {"ref": base, "sha": SHA, "repo": {"full_name": REPO}},
        })
        return self.pull

    def merge(self, expected_sha=None):
        pull = self.require_pull()
        if expected_sha is not None and expected_sha != pull["head"]["sha"]:
            raise FixtureError(409, "Head branch was modified")
        if not pull["merged"]:
            at = now()
            pull.update(
                state="closed", merged=True, closed_at=at, merged_at=at,
                updated_at=at, merge_commit_sha="b" * 40,
            )
        return {"sha": pull["merge_commit_sha"], "merged": True, "message": "Pull Request successfully merged"}

    def review(self, body, event="COMMENT", comments=()):
        self.require_pull()
        if not isinstance(body, str) or not (body.strip() or comments or event == "APPROVE"):
            raise FixtureError(422, "Review body is required")
        state = {"COMMENT": "COMMENTED", "APPROVE": "APPROVED", "REQUEST_CHANGES": "CHANGES_REQUESTED"}.get(event)
        if state is None:
            raise FixtureError(422, "Review event is invalid")
        reviews = self.values["reviews"]
        number = len(reviews) + 1
        at = now()
        self.pull["updated_at"] = at
        review = {
            "id": f"PRR_{number}", "body": body, "state": state, "submittedAt": at,
            "lastEditedAt": None, "url": f"{WEB}/pull/1#pullrequestreview-{number}",
            "isMinimized": False, "author": actor("s1-reviewer"),
        }
        reviews.append(review)
        for comment in comments:
            self.values.setdefault("threads", []).append({
                "id": f"PRRT_{number}_{len(self.values.get('threads', []))}", "path": comment["path"],
                "line": comment["line"], "isResolved": False, "isOutdated": False,
                "comments": connection([self.comment(comment["body"])]),
            })
        return review

    def comment(self, body):
        self.require_pull()
        if not isinstance(body, str) or not body.strip():
            raise FixtureError(422, "Comment body is required")
        number = self.values.get("comment_counter", 0) + 1
        self.values["comment_counter"] = number
        return {"id": f"PRC_{number}", "author": actor(), "body": body, "createdAt": now()}

    def thread(self, thread_id):
        return next((thread for thread in self.values.get("threads", []) if thread["id"] == thread_id), None)

    def set_check(self, conclusion):
        pull = self.require_pull()
        self.values["conclusion"] = conclusion
        pull["updated_at"] = now()
        runs = self.values.setdefault("check_runs", [])
        if runs and runs[-1]["status"] == "IN_PROGRESS":
            start = runs.pop()["startedAt"]
        else:
            start = pull["updated_at"] if runs else pull["created_at"]
        runs.append(self.checks()["nodes"][0] | {"id": f"CR_{len(runs) + 1}", "startedAt": start})

    def checks(self):
        conclusion = self.conclusion
        state = conclusion.upper() if conclusion else "IN_PROGRESS"
        return connection([{
            "__typename": "CheckRun", "name": "build", "status": "COMPLETED" if conclusion else "IN_PROGRESS",
            "conclusion": conclusion.upper() if conclusion else None,
            "startedAt": self.pull["created_at"],
            "completedAt": self.pull["updated_at"] if conclusion else None,
            "detailsUrl": JOB_URL, "isRequired": True,
            "checkSuite": {"workflowRun": {
                "event": "push", "runNumber": 1, "workflow": {"id": "W_build", "name": "build"},
            }},
        }]) | {"checkRunCountsByState": [{"state": state, "count": 1}], "statusContextCountsByState": []}

    def merge_state(self):
        if self.conclusion != "success":
            return "BLOCKED"
        return "BEHIND" if self.values.get("behind") else "CLEAN"

    def update_branch(self, payload):
        pull = self.require_pull()
        if payload["expectedHeadOid"] != pull["head"]["sha"]:
            raise FixtureError(422, "Head branch was modified")
        pull["head"]["sha"] = "c" * 40
        self.values.update(behind=0, conclusion=None, updated_with=payload["updateMethod"])
        return {"updatePullRequestBranch": {"clientMutationId": None, "pullRequest": {"state": "OPEN"}}}

    def graphql_pull(self, number=1):
        pull = self.pull
        if pull is not None and number != pull["number"]:
            stacks = self.stacks_for(number)
            if not stacks:
                return None
            stack = stacks[0]
            layer = next(layer for layer in stack["pull_requests"] if layer["number"] == number)
            base = stack["base"]
            pull = pull | layer | {
                "node_id": f"PR_{number}", "html_url": f"{WEB}/pull/{number}",
                "base": {"ref": base if isinstance(base, str) else base["ref"]},
                "body": None, "merged": layer.get("merged_at") is not None,
                "merged_at": layer.get("merged_at"), "closed_at": None,
            }
        if pull is None:
            return None
        return {
            "id": pull["node_id"], "number": pull["number"], "title": pull["title"],
            "body": pull["body"], "url": pull["html_url"], "state": pull_state(pull).upper(),
            "isDraft": pull["draft"], "mergeable": "MERGEABLE",
            "mergeStateStatus": self.merge_state(),
            "reviewDecision": self.values.get("review_decision"), "additions": 1, "deletions": 0, "changedFiles": 1,
            "createdAt": pull["created_at"], "updatedAt": pull["updated_at"],
            "closedAt": pull["closed_at"], "mergedAt": pull["merged_at"],
            "mergeCommit": {"oid": pull["merge_commit_sha"]} if pull["merged"] else None,
            "mergedBy": actor() if pull["merged"] else None, "author": actor(),
            "headRefName": pull["head"]["ref"], "baseRefName": pull["base"]["ref"],
            "headRefOid": pull["head"]["sha"], "isCrossRepository": self.values.get("fork", False),
            "maintainerCanModify": pull.get("maintainer_can_modify", True),
            "headRepositoryOwner": {"login": LOGIN}, "headRepository": {"id": "R_1", "nameWithOwner": REPO, "viewerPermission": "WRITE", "defaultBranchRef": {"name": "main"}},
            "headRef": {"id": "REF_demo", "target": {"oid": pull["head"]["sha"]}}, "baseRef": {"compare": {"behindBy": self.values.get("behind", 0)}},
            "viewerCanUpdate": True, "viewerDidAuthor": not self.values.get("other_author", False), "viewerCanUpdateBranch": True,
            "isInMergeQueue": self.values.get("queued") is not None, "isMergeQueueEnabled": self.values.get("merge_queue", False),
            "autoMergeRequest": self.values.get("auto"), "reviewRequests": connection(self.values.get("requests", [])),
            "labels": connection([{"name": label} for label in self.values.get("labels", [])]),
            "reactionGroups": self.values.get("reactions", {}).get("PR_1", []),
            "totalCommentsCount": len(self.values.get("comments", [])) + sum(
                len(thread["comments"]["nodes"]) for thread in self.values.get("threads", [])),
            "comments": connection(self.values.get("comments", [])), "reviews": connection(self.values["reviews"]),
            "reviewThreads": connection(self.values.get("threads", [])), "mergeQueueRemovals": {"filteredCount": 0},
            "commits": connection([{"commit": {
                "id": "C_1", "oid": pull["head"]["sha"], "messageHeadline": "Update parser",
                "committedDate": pull["created_at"], "parents": {"totalCount": 1}, "authors": connection(),
                "statusCheckRollup": {"contexts": self.checks()},
            }}]),
        }

    def graphql(self, operation, variables):
        if operation in {"RoutingIdentityViewer", "IssueViewer"}:
            return {"viewer": {"databaseId": 123, **actor()}}
        owner, name = REPO.split("/")
        if (variables.get("owner", owner), variables.get("name", name)) != (owner, name):
            return {"repository": None}
        pull = self.graphql_pull(variables.get("number", 1))
        if operation == "PullRequestMergeMessage":
            if variables.get("method") != "SQUASH":
                raise FixtureError(422, "Expected squash merge preview")
            return {"repository": {"pullRequest": {
                "isMergeQueueEnabled": self.values.get("merge_queue", False),
                "headRefOid": pull["headRefOid"],
                "viewerMergeBodyText": self.values.get("merge_message", pull["body"]),
            }}}
        if operation == "PullRequestNeighbors":
            related = self.values.get("related_pulls", [])
            return {"repository": {"current": pull,
                "parents": connection([p for p in related if p["headRefName"] == variables["base"]]),
                "children": connection([p for p in related if p["baseRefName"] == variables["head"]])}}
        if operation == "PullRequestBranchAccess":
            stacks = self.stacks_for(variables["number"])
            access = {"headRepository": {"nameWithOwner": REPO, "viewerPermission": "WRITE"},
                      "maintainerCanModify": False}
            return {"repository": {"pullRequest": access if stacks else None}}
        if operation == "PullRequestCommits" and pull:
            if variables.get("withRequests"):
                pull["timelineItems"] = connection(self.values.get("review_events", []), last=100)
            if variables.get("withChecks"):
                runs = self.values.get("check_runs") or [self.checks()["nodes"][0] | {"id": "CR_1"}]
                commit = pull["commits"]["nodes"][0]["commit"]
                commit["checkSuites"] = connection([{"id": "CS_1", "checkRuns": connection(runs, last=100)}], last=10)
        if operation in {"PullRequest", "PullRequestCore", "PullRequestByNumber", "PullRequestSummary",
                         "PullRequestPreview", "PullRequestCheckContexts", "PullRequestActivity",
                         "PullRequestWatchFingerprint", "PullRequestNodeId", "ReviewThreads", "PullRequestCommits"}:
            return {"viewer": actor(), "repository": {
                "mergeCommitAllowed": True, "squashMergeAllowed": True, "rebaseMergeAllowed": True,
                "autoMergeAllowed": True, "viewerPermission": "WRITE", "pullRequest": pull,
            }}
        if operation == "PullRequestSearch" and variables["rows"] > self.values.get("pull_search_limit", 100):
            raise FixtureError(502, "Too many pull request rollups for one search")
        if operation in {"PullRequestSearch", "PullRequestListNumber"}:
            row = None if pull is None else {"__typename": "PullRequest", **pull}
            if row:
                row["listCommits"] = connection([{"commit": {
                    "statusCheckRollup": {"state": self.conclusion.upper() if self.conclusion else "PENDING"},
                }}])
            if operation == "PullRequestListNumber":
                return {"viewer": actor(), "repository": {"pullRequest": row}}
            return {"viewer": actor(), "search": self.search_catalog(variables, [row] if row else [])}
        if operation in {"PullRequestsByHead", "PullRequestHeads"}:
            matching = pull and pull["headRefName"] == variables.get("head", pull["headRefName"])
            return {"repository": {"pullRequests": connection([pull] if matching else [])}}
        if operation == "IssueComments":
            value = self.require_issue(variables["number"])
            page = value.get("olderComments", {}).get(variables["before"])
            if not page:
                raise FixtureError(422, "Unknown issue comment cursor")
            return {"repository": {"issue": {"comments": page}}}
        if operation == "IssueParentRepository":
            parent = self.values.get("issue_parent")
            return {"repository": {"parent": {"nameWithOwner": parent} if parent else None}}
        if operation in {"IssueSearch", "IssueSearchWithStatus"}:
            return {"viewer": actor(), "search": self.search_issues(variables)}
        if operation in {"IssueLinkMetadata", "IssueNodeId", "IssueDetail", "IssueDetailWithStatus", "IssueStatuses", "IssueCollections"}:
            value = self.get_issue(variables.get("number", 2))
            repository = {"issue": value}
            if operation in {"IssueDetailWithStatus", "IssueStatuses"}:
                repository["planningStatuses"] = connection(self.values.get("issue_statuses", []))
            elif value is not None:
                repository["issue"] = {
                    key: field for key, field in value.items() if key not in {"status", "viewerCanSetStatus"}
                }
            return {"repository": repository}
        if operation == "SetIssueStatus":
            status = next((candidate for candidate in self.values.get("issue_statuses", [])
                           if candidate["id"] == variables.get("statusId")), None)
            if status is None:
                raise FixtureError(422, "Issue status not found")
            issue_id = variables.get("issueId", "")
            value = self.require_issue(int(issue_id.split("_")[-1]))
            self.move_issue(value, status["category"]["state"], status["category"].get("stateReason"))
            value["status"] = status
            return {"setIssueStatus": {"clientMutationId": None}}
        if operation == "ForgeFilterCandidates":
            field, rows = next((field, rows) for kind, field, rows in [
                ("authors", "mentionableUsers", [actor("guest")]),
                ("assignees", "assignableUsers", [actor("other")]),
                ("labels", "labels", [{"name": "bug", "color": "cc0000"}]),
            ] if variables[kind])
            return {"repository": {field: connection(rows)}}
        if operation == "ForgeCandidates":
            return {"repository": {"pullRequest": pull if variables["pull"] else None,
                    "assignableUsers": connection([actor("other")]), "labels": connection([{"name": "bug"}])}}
        if operation == "IssueTimeline":
            value = self.require_issue(variables["number"])
            events = [{"__typename": "ClosedEvent", "id": "E1", "actor": actor(), "createdAt": now()}] if value["state"] == "CLOSED" else []
            return {"viewer": actor(), "repository": {"viewerPermission": "WRITE", "issue": {
                "viewerCanUpdate": True, "locked": False, "timelineItems": connection(events),
                "reactionGroups": self.values.get("reactions", {}).get(value["id"], []),
            }}}
        if operation == "ConvertPullRequestToDraft":
            self.require_pull()["draft"] = True
            return {"convertPullRequestToDraft": {"pullRequest": self.graphql_pull()}}
        if operation == "EnqueuePullRequest":
            self.values["queued"] = variables["input"]["expectedHeadOid"]
            return {"enqueuePullRequest": {"mergeQueueEntry": {"pullRequest": self.graphql_pull()}}}
        if operation == "DequeuePullRequest":
            self.values["queued"] = None
            return {"dequeuePullRequest": {"clientMutationId": None}}
        if operation == "UpdatePullRequestBranch":
            return self.update_branch(variables["input"])
        if operation == "DeletePullRequestBranch":
            self.values["deleted"] = variables["input"]
            return {"updateRefs": {"clientMutationId": None}}
        if operation == "EnablePullRequestAutoMerge":
            mutation = variables["input"]
            if mutation["expectedHeadOid"] != self.require_pull()["head"]["sha"]:
                raise FixtureError(409, "Head changed")
            self.values["auto"] = {"mergeMethod": mutation["mergeMethod"]}
            return {"enablePullRequestAutoMerge": {"pullRequest": self.graphql_pull()}}
        if operation == "DisablePullRequestAutoMerge":
            self.values["auto"] = None
            return {"disablePullRequestAutoMerge": {"pullRequest": self.graphql_pull()}}
        if operation == "SetFileViewed":
            results = {}
            for i in range((len(variables) - 1) // 2):
                self.values.setdefault("viewed", {})[variables[f"path{i}"]] = variables[f"viewed{i}"]
                results[f"file{i}"] = {"clientMutationId": None}
            return results
        if operation == "PullRequestFilesViewed":
            viewed = self.values.get("viewed", {})
            files = [{"path": name, "viewerViewedState": "VIEWED" if viewed.get(name) else "UNVIEWED"}
                     for name in ["src/parser.rs", "src/lib.rs"]]
            return {"repository": {"pullRequest": {"files": connection(files)}}}
        if operation == "ReactionSubject":
            return {"node": None}
        if operation in {"AddReaction", "RemoveReaction"}:
            groups = self.values.setdefault("reactions", {})
            group = {"content": variables["content"], "viewerHasReacted": True, "reactors": connection([actor()])}
            groups[variables["subject"]] = [group] if operation == "AddReaction" else []
            return {"reaction": {"clientMutationId": None}}
        if operation == "MergePullRequest":
            mutation = variables.get("input", {})
            if not isinstance(mutation, dict):
                raise FixtureError(400, "invalid merge input")
            self.merge(mutation.get("expectedHeadOid"))
            self.values["merge_input"] = mutation
            return {"mergePullRequest": {"pullRequest": self.graphql_pull()}}
        if operation == "MarkPullRequestReadyForReview":
            self.require_pull()["draft"] = False
            return {"markPullRequestReadyForReview": {"pullRequest": self.graphql_pull()}}
        if operation == "AddComment":
            comment = self.comment(variables.get("body"))
            self.values.setdefault("comments", []).append(comment)
            return {"addComment": {"commentEdge": {"node": comment}}}
        if operation == "PullRequestSubject":
            thread = self.thread(variables.get("subjectId"))
            return {"node": {"threadPullRequest": {"id": self.require_pull()["node_id"]}} if thread else None}
        if operation in {"AddReviewThreadReply", "ResolveReviewThread", "UnresolveReviewThread"}:
            thread = self.thread(variables.get("threadId"))
            if thread is None:
                raise FixtureError(404, "Review thread not found")
            if operation == "AddReviewThreadReply":
                comment = self.comment(variables.get("body"))
                thread["comments"]["nodes"].append(comment)
                return {"addPullRequestReviewThreadReply": {"comment": comment}}
            resolved = operation == "ResolveReviewThread"
            thread["isResolved"] = resolved
            key = "resolveReviewThread" if resolved else "unresolveReviewThread"
            return {key: {"thread": {"isResolved": resolved}}}
        raise FixtureError(404, "no scripted response")

    def scenario(self, payload):
        action = payload.get("action")
        if action not in {"open", "ci_fail", "ci_pass", "review", "issue", "merge"}:
            raise FixtureError(400, "unknown fixture scenario")
        seed = payload.get("seed") is True
        head = payload.get("head")
        if seed and action in {"open", "ci_fail"} and self.pull and (
            self.pull["merged"] and self.pull["head"]["ref"] == head
        ):
            self.values["pull"] = None
        if self.pull is None and (action == "open" or seed):
            self.create(payload)
        if action != "issue":
            pull = self.require_pull()
            if pull["head"]["ref"] != head:
                raise FixtureError(409, "The fixture pull request is for another branch")
        if action == "ci_fail":
            self.set_check("failure")
        elif action == "ci_pass":
            self.set_check("success")
        elif action == "review":
            self.review("The empty-key test needs a fix.")
        elif action == "merge":
            self.merge()
        matching = self.pull and self.pull["head"]["ref"] == head
        return {
            "pull": self.status() if matching else None,
            "issue": {"url": issue()["url"]} if action == "issue" else None,
        }

    def status(self):
        pull = self.pull
        if pull is None:
            return None
        return {
            "number": pull["number"], "title": pull["title"], "url": pull["html_url"],
            "base_ref": pull["base"]["ref"], "head_ref": pull["head"]["ref"],
            "state": pull_state(pull), "is_draft": pull["draft"], "updated_at": pull["updated_at"],
        }

    def stacks_for(self, number):
        matching = []
        for stack in self.values.get("stacks", []):
            if any(layer["number"] == number for layer in stack["pull_requests"]):
                layers = [self.pull if self.pull and layer["number"] == self.pull["number"] else layer
                          for layer in stack["pull_requests"]]
                matching.append(stack | {"pull_requests": layers})
        return matching

    def get_issue(self, number):
        return self.values.get("issues", {}).get(str(number), issue() if number == 2 else None)

    def require_issue(self, number):
        value = self.get_issue(number)
        if value is None:
            raise FixtureError(404, "Issue not found")
        self.values.setdefault("issues", {})[str(number)] = value
        return value

    def search_issues(self, variables):
        by_number = {"2": issue()} | self.values.get("issues", {})
        return self.search_catalog(variables, [
            {"__typename": "Issue", "listCreatedAt": value.get("createdAt", value["updatedAt"]), **value}
            for value in by_number.values()
        ])

    def search_catalog(self, variables, rows):
        terms = shlex.split(variables["q"])
        scopes = [term[5:] for term in terms if term.startswith("repo:")] or [REPO]
        catalog = []
        for scope in scopes:
            mode = self.values.get("catalog_failures", {}).get(scope)
            if mode:
                raise FixtureError(mode, "Fixture repository cannot be read")
            values = rows if scope.lower() == REPO else self.values.get("catalog_rows", {}).get(scope, [])
            catalog.extend({**value, "repository": {"nameWithOwner": scope}} for value in values)
        rows = catalog
        state = next((term[3:].upper() for term in terms[2:] if term in {"is:open", "is:closed", "is:merged"}), None)
        draft = next((term[6:] == "true" for term in terms if term.startswith("draft:")), None)
        qualifiers = dict(term.split(":", 1) for term in terms[2:] if ":" in term)
        number = next((int(term) for term in terms[2:] if term.isdigit()), None) if "in" in qualifiers else None
        words = [term.casefold() for term in terms[2:] if ":" not in term and number is None]

        def matches(value):
            if state is not None and value["state"] != state:
                return False
            if draft is not None and value.get("isDraft") != draft:
                return False
            if number is not None and value["number"] != number:
                return False
            if not all(word in (value["title"] + " " + (value.get("body") or "")).casefold() for word in words):
                return False
            if "author" in qualifiers and (value.get("author") or {}).get("login") != qualifiers["author"].replace("@me", LOGIN):
                return False
            if "review-requested" in qualifiers and not value.get("teamRequested"):
                reviewers = value.get("reviewRequests", connection())["nodes"]
                if not any((r.get("requestedReviewer") or {}).get("login") == LOGIN for r in reviewers):
                    return False
            if "label" in qualifiers and qualifiers["label"] not in [label["name"] for label in value.get("labels", connection())["nodes"]]:
                return False
            if "assignee" in qualifiers and qualifiers["assignee"].replace("@me", LOGIN) not in [actor["login"] for actor in value.get("assignees", connection())["nodes"]]:
                return False
            return True

        matching = [value for value in rows if matches(value)]
        key = "createdAt" if qualifiers.get("sort") == "created-desc" else "updatedAt"
        matching.sort(key=lambda value: value[key], reverse=True)
        start = int(variables["cursor"] or 0)
        end = min(start + variables["rows"], len(matching))
        return connection(matching[start:end]) | {
            "pageInfo": {"hasNextPage": end < len(matching), "endCursor": str(end)},
        }

    def move_issue(self, value, state, reason):
        value.update(state=state, stateReason=reason, updatedAt=now(),
                     closedAt=now() if state == "CLOSED" else None)

    def issues_rest(self, method, path, body):
        if method == "POST" and path == f"{API}/issues":
            values = self.values.setdefault("issues", {})
            number = max(map(int, ["2", *values])) + 1
            at = now()
            value = issue() | {
                "id": f"I_{number}", "number": number, "url": f"{WEB}/issues/{number}",
                "title": body["title"], "body": body["body"], "createdAt": at, "updatedAt": at,
                "labels": connection([{"name": name} for name in body["labels"]]),
                "assignees": connection([actor(login) for login in body["assignees"]]),
            }
            values[str(number)] = value
            return 201, value | {"html_url": value["url"], "url": f"https://api.github.com{API}/issues/{number}"}
        parts = path.removeprefix(f"{API}/issues/").split("/")
        if not parts[0].isdecimal():
            raise FixtureError(404, "Issue not found")
        number = int(parts[0])
        if method == "GET" and len(parts) == 1 and (value := self.get_issue(number)) is not None:
            return 200, value | {"html_url": value["url"]}
        if method == "PATCH" and len(parts) == 1:
            value = self.require_issue(number)
            if "state" not in body:
                for key in ("title", "body"):
                    if key in body:
                        value[key] = body[key]
                if "labels" in body:
                    value["labels"] = connection([{"name": name} for name in body["labels"]])
                if "assignees" in body:
                    value["assignees"] = connection([actor(login) for login in body["assignees"]])
                return 200, value
            state = body["state"].upper()
            reason = body.get("state_reason", "reopened" if state == "OPEN" else "completed").upper()
            self.move_issue(value, state, reason)
            value.pop("status", None)
            return 200, value
        if method == "POST" and parts[1:] == ["comments"]:
            value = self.require_issue(number)
            comments = value["comments"]["nodes"]
            comment = {"id": f"IC_{len(comments) + 1}", "author": actor(),
                       "body": body["body"], "createdAt": now()}
            value["comments"] = connection(comments + [comment])
            return 201, comment
        raise FixtureError(404, "Issue not found")

    def merge_stack(self, number, body):
        stacks = self.stacks_for(number)
        if not stacks:
            raise FixtureError(404, "Stack not found")
        layers = stacks[0]["pull_requests"]
        index = next(index for index, layer in enumerate(layers) if layer["number"] == number)
        if layers[index]["head"]["sha"] != body.get("sha"):
            raise FixtureError(409, "Head branch was modified")
        for layer in layers[:index + 1]:
            if layer is self.pull:
                self.merge()
            else:
                layer.update(state="closed", merged_at=now())
        return {"status": "merged", "details": {}}

    def rest(self, method, path, query, body):
        if method == "GET" and path == "/user":
            return 200, {"id": 123, "login": LOGIN, "name": None}
        if method == "GET" and path == f"{API}/stacks":
            number = query.get("pull_request", [""])[0]
            return 200, self.stacks_for(int(number)) if number.isdecimal() else []
        if method == "PUT" and path.startswith(f"{API}/pulls/") and path.endswith("/merge-async"):
            number = path.split("/")[-2]
            if number.isdecimal():
                return 200, self.merge_stack(int(number), body)
        if method == "GET" and path.startswith("/repos/") and len(path.split("/")) == 4:
            name = path.removeprefix("/repos/")
            repository = self.values.get("repositories", {}).get(name)
            if repository is not None:
                return 200, repository
            if name == REPO:
                return 200, repository_info(REPO)
            raise FixtureError(404, "Repository not found")
        if method == "POST" and (path == "/user/repos" or path.startswith("/orgs/") and path.endswith("/repos")):
            owner = LOGIN if path == "/user/repos" else path.split("/")[2]
            name = body.get("name")
            if not isinstance(name, str) or not name.strip():
                raise FixtureError(422, "Repository needs a name")
            full_name = f"{owner}/{name}"
            repos = self.values.setdefault("repositories", {})
            if full_name in repos or full_name == REPO:
                raise FixtureError(422, "Repository already exists")
            repo = repository_info(full_name)
            repo["private"] = body.get("private", False)
            repos[full_name] = repo
            return 201, repo
        if path == f"{API}/pulls":
            if method == "POST":
                return 201, self.create(body)
            if method == "GET":
                pull = self.pull
                head = query.get("head", [None])[0]
                state = query.get("state", ["open"])[0]
                if pull and state in ("all", pull["state"]) and (
                    head is None or head == f"{pull['head']['user']['login']}:{pull['head']['ref']}"
                ):
                    return 200, [pull]
                return 200, []
        if method == "GET" and path == f"{API}/pulls/1":
            return 200, self.require_pull()
        if method == "GET" and path in {f"{API}/pulls/1/files", f"{API}/commits/{SHA}"}:
            files = [{"filename": "src/parser.rs", "status": "modified", "additions": 1, "deletions": 1,
                      "patch": "@@ -1 +1 @@\n-old\n+new\n"}]
            return 200, files if path.endswith("/files") else {"files": files}
        if path == f"{API}/pulls/1/requested_reviewers" and method in {"POST", "DELETE"}:
            users = [{"requestedReviewer": actor(login)} for login in body["reviewers"]]
            teams = [{"requestedReviewer": {"combinedSlug": f"s1-test/{slug}"}} for slug in body["team_reviewers"]]
            events = self.values.setdefault("review_events", [])
            kind = "ReviewRequestedEvent" if method == "POST" else "ReviewRequestRemovedEvent"
            for request in users + teams:
                events.append({"__typename": kind, "id": f"RR_{len(events)}", "actor": actor(), "createdAt": now(), **request})
            self.values["requests"] = users + teams if method == "POST" else []
            return 200, self.require_pull()
        if path == f"{API}/issues/1/labels" and method == "POST":
            self.values["labels"] = body["labels"]
            return 200, []
        if path.startswith(f"{API}/issues/1/labels/") and method == "DELETE":
            self.values["labels"].remove(path.split("/")[-1])
            return 200, []
        if method == "PATCH" and path == f"{API}/pulls/1":
            pull = self.require_pull()
            for key in ("title", "body", "state", "maintainer_can_modify"):
                if key in body:
                    pull[key] = body[key]
            pull["updated_at"] = now()
            return 200, pull
        if method == "PUT" and path == f"{API}/pulls/1/merge":
            return 200, self.merge(body.get("sha"))
        if method == "POST" and path == f"{API}/pulls/1/reviews":
            if body.get("commit_id", self.require_pull()["head"]["sha"]) != self.pull["head"]["sha"]:
                raise FixtureError(409, "Pull request head changed")
            review = self.review(body.get("body"), body.get("event", "COMMENT"), body.get("comments", []))
            return 200, {
                "id": len(self.values["reviews"]), "node_id": review["id"], "body": review["body"],
                "state": review["state"], "submitted_at": review["submittedAt"],
                "html_url": review["url"], "user": {"login": review["author"]["login"]},
            }
        if path == f"{API}/issues" or path.startswith(f"{API}/issues/"):
            return self.issues_rest(method, path, body)
        return self.actions(method, path)

    def actions(self, method, path):
        if method == "GET" and path == f"{API}/actions/jobs/{JOB}":
            self.require_pull()
            return 200, {"id": JOB, "run_id": RUN, "conclusion": self.conclusion}
        if method == "GET" and path == f"{API}/actions/runs/{RUN}/jobs":
            self.require_pull()
            return 200, {"total_count": 1, "jobs": [{
                "id": JOB, "run_id": RUN, "name": "build", "conclusion": self.conclusion,
                "status": "completed" if self.conclusion else "in_progress", "html_url": JOB_URL,
            }]}
        if method == "GET" and path == f"{API}/actions/jobs/{JOB}/logs":
            self.require_pull()
            return 200, FAILURE_LOG if self.conclusion == "failure" else "Build completed\n"
        if method == "POST" and path == f"{API}/actions/runs/{RUN}/rerun-failed-jobs":
            self.set_check(None)
            return 201, {}
        if method == "POST" and path == f"{API}/actions/jobs/{JOB}/rerun":
            self.set_check(None)
            return 201, {}
        raise FixtureError(404, "no scripted response")


class GitHubHandler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self, status, body, headers=None):
        data = b"" if status in {204, 304} else (
            body.encode() if isinstance(body, str) else json.dumps(body).encode()
        )
        self.send_response(status)
        self.send_header("Content-Type", "text/plain" if isinstance(body, str) else "application/json")
        for key, value in (headers or {}).items():
            self.send_header(key, str(value))
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def payload(self):
        try:
            length = int(self.headers.get("Content-Length", 0))
            if not 0 <= length <= 1024 * 1024:
                raise ValueError
            data = self.rfile.read(length) if length else b""
            if urlsplit(self.path).path.startswith("/login/") and self.headers.get_content_type() == "application/x-www-form-urlencoded":
                return {key: values[-1] for key, values in parse_qs(data.decode()).items()}
            body = json.loads(data) if data else {}
            if not isinstance(body, dict):
                raise ValueError
            return body
        except ValueError:
            raise FixtureError(400, "invalid request body") from None

    def dispatch(self):
        url = urlsplit(self.path)
        state_path = self.server.state_path
        state = json.loads(state_path.read_text())
        values = state.setdefault("values", {})
        before = json.dumps(state)
        try:
            status, body, headers = self.reply(url, state.get("routes", {}), Repository(values))
        except FixtureError as error:
            self.respond(error.status, {"message": error.message})
            return
        if json.dumps(state) != before:
            temporary = state_path.with_suffix(state_path.suffix + ".tmp")
            temporary.write_text(json.dumps(state, indent=2) + "\n")
            temporary.replace(state_path)
        self.respond(status, body, headers)

    def reply(self, url, routes, repo):
        payload = self.payload()
        key = f"{self.command} {url.path}"
        if url.path.startswith("/_s1/job-log/"):
            if self.headers.get("Authorization") or self.headers.get("Cookie"):
                raise FixtureError(403, "Log storage must not receive credentials")
            repo.values["log_downloads"] = repo.values.get("log_downloads", 0) + 1
        operation = payload.get("operationName") if url.path == "/graphql" else None
        route = routes.get(f"{key} {operation}", routes.get(key))
        if route is not None:
            if "query" in route and parse_qs(url.query) != route["query"]:
                raise FixtureError(422, "Unexpected fixture query")
            repo.values.update(route.get("set", {}))
            body = repo.values[route["from"]] if "from" in route else route.get("body")
            return route.get("status", 200), body, route.get("headers")
        if key == "POST /_s1/scenario":
            return 200, repo.scenario(payload), None
        auth = self.headers.get("Authorization")
        flow = repo.values.get("device_flow")
        if flow is not None:
            if key in {"POST /login/device/code", "POST /login/oauth/access_token"}:
                if auth is not None or not payload.get("client_id"):
                    raise FixtureError(400, "invalid device request")
                return 200, self.device_flow(flow, key, payload), None
            if auth in {f"Bearer {APP_TOKEN}", f"Bearer {REFRESHED_APP_TOKEN}"}:
                return self.app_reply(key, repo)
        if auth != f"Bearer {TOKEN}":
            raise FixtureError(401, "Bad credentials")
        if key == "POST /graphql":
            variables = payload.get("variables", {})
            if not isinstance(operation, str) or not isinstance(variables, dict):
                raise FixtureError(400, "invalid GraphQL request")
            if operation in {"IssueSearch", "IssueSearchWithStatus"} and repo.values.get("exercise_issue_retry"):
                if variables.get("cursor") and not repo.values.get("failed_older_issues"):
                    repo.values["failed_older_issues"] = True
                    return 502, {"message": "Fixture next page failed"}, None
                if variables.get("cursor") and not repo.values.get("exercised_list_refresh"):
                    repo.values["exercised_list_refresh"] = True
                    repo.values["fail_list_refresh"] = True
                if not variables.get("cursor") and repo.values.get("fail_list_refresh"):
                    del repo.values["fail_list_refresh"]
                    return 502, {"message": "Fixture list refresh failed"}, None
            if operation == "IssueComments" and repo.values.get("exercise_issue_retry"):
                repo.values["fail_issue_refresh"] = variables.get("number")
            if operation in {"IssueDetail", "IssueDetailWithStatus"} and "fail_issue_refresh" in repo.values \
                    and variables.get("number") == repo.values["fail_issue_refresh"]:
                del repo.values["fail_issue_refresh"]
                return 422, {"message": "Fixture refresh failure"}, None
            if operation in {"PullRequestSearch", "IssueSearch", "IssueSearchWithStatus"} \
                    and "fixture-error" in shlex.split(variables.get("q", "")) \
                    and not repo.values.get("catalog_failed"):
                repo.values["catalog_failed"] = True
                return 422, {"message": "Fixture search failed"}, None
            return 200, {"data": repo.graphql(operation, variables)}, None
        if key == f"GET {API}/pulls/1" and self.headers.get("Accept") == "application/vnd.github.diff":
            repo.require_pull()
            diff = "diff --git a/src/parser.rs b/src/parser.rs\n--- a/src/parser.rs\n+++ b/src/parser.rs\n@@ -1 +1 @@\n-old\n+new\n"
            return 200, diff, None
        status, body = repo.rest(self.command, url.path, parse_qs(url.query), payload)
        return status, body, None

    def device_flow(self, flow, key, payload):
        if key == "POST /login/device/code":
            return {"device_code": "s1-private-device-code", "user_code": "TEST-4321",
                    "verification_uri": "https://github.com/login/device", "expires_in": 600, "interval": 1}
        if payload.get("grant_type") == "refresh_token":
            if payload.get("refresh_token") != REFRESH_TOKEN:
                return {"error": "bad_refresh_token"}
            flow["refreshes"] = flow.get("refreshes", 0) + 1
            return {"access_token": REFRESHED_APP_TOKEN, "expires_in": 3600,
                    "refresh_token": REFRESH_TOKEN, "refresh_token_expires_in": 86400}
        if payload.get("grant_type") != "urn:ietf:params:oauth:grant-type:device_code" \
                or payload.get("device_code") != "s1-private-device-code":
            return {"error": "incorrect_device_code"}
        if flow["mode"] != "approved":
            return {"error": flow["mode"]}
        return {"access_token": APP_TOKEN, "expires_in": flow.get("expires_in", 3600),
                "refresh_token": REFRESH_TOKEN, "refresh_token_expires_in": 86400}

    def app_reply(self, key, repo):
        if key == "GET /user":
            return 200, {"login": "s1-app-account"}, None
        if key == "GET /user/installations":
            return 200, {"installations": [
                {"id": 1, "repository_selection": "all", "account": {"login": "s1-all"}},
                {"id": 2, "repository_selection": "selected", "account": {"login": LOGIN}},
            ]}, None
        if key == "GET /user/installations/2/repositories":
            return 200, {"repositories": [{"full_name": "s1-test/app-covered"}]}, None
        if key == "GET /repos/s1-test/app-covered":
            return 200, repository_info("s1-test/app-covered"), None
        if key == f"GET {API}":
            raise FixtureError(403, "Resource not accessible by integration")
        if key == "POST /user/repos" or key.endswith("/repos"):
            raise FixtureError(403, "App cannot create repositories")
        raise FixtureError(404, "Repository not found")

    do_GET = dispatch
    do_POST = dispatch
    do_PATCH = dispatch
    do_PUT = dispatch
    do_DELETE = dispatch


class GitHubServer(TCPServer):
    def __init__(self, state_path):
        super().__init__(("127.0.0.1", 0), GitHubHandler)
        self.state_path = state_path
        host, port = self.server_address
        self.origin = f"http://{host}:{port}"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("state", type=Path)
    args = parser.parse_args()
    with GitHubServer(args.state) as server:
        print(server.origin, flush=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
