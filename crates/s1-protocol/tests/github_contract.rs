use s1_protocol::model::GitStatus;
use s1_protocol::ops::{GitPreparePullRequestThread, SourceControlSignInStart};
use s1_protocol::pull_request::tools::{
    ListThreadPullRequestsResult, MergePullRequestInput, MergePullRequestResult,
    ReadPullRequestResult, WatchPullRequestInput,
};
use s1_protocol::pull_request::{
    GitPreparePullRequestThreadInput, GitPreparePullRequestThreadResult, PullRequestActionInput,
    ThreadPullRequestLink,
};
use s1_protocol::source_control::{
    SourceControlDiscoveryResult, SourceControlFailureReason, SourceControlSignInInput,
    SourceControlSignInPrompt,
};
use s1_protocol::{Request, Settings, issue::ThreadIssueLink};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn round_trip<T: DeserializeOwned + Serialize>(wire: Value) -> T {
    let value = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&value).unwrap(), wire);
    value
}

#[test]
fn old_settings_and_git_status_accept_missing_github_fields() {
    let settings: Settings = serde_json::from_value(json!({})).unwrap();
    assert!(settings.github_app_client_id.is_none());
    let mut wire = serde_json::to_value(settings).unwrap();
    assert!(wire.get("github_app_client_id").is_none());
    wire["github_app_client_id"] = json!("Iv23example");
    round_trip::<Settings>(wire);

    let mut status: GitStatus = serde_json::from_value(json!({"dirty_files": 1})).unwrap();
    assert!(status.pr.is_none());
    let pr = json!({
        "number": 4, "title": "Repair parser", "url": "https://github.com/acme/core/pull/4",
        "baseRef": "main", "headRef": "fix/parser", "state": "open", "isDraft": true
    });
    status.pr = serde_json::from_value(pr.clone()).unwrap();
    assert_eq!(serde_json::to_value(status).unwrap()["pr"], pr);
}

#[test]
fn discovery_and_device_code_keep_accounts_and_tokens_distinct() {
    round_trip::<SourceControlDiscoveryResult>(json!({
        "versionControlSystems": [{
            "kind": "git", "implemented": true, "label": "Git", "executable": "git",
            "status": "available", "version": {"_tag": "Some", "value": "2.52.0"},
            "installHint": "Install Git", "detail": {"_tag": "None"}
        }],
        "sourceControlProviders": [{
            "kind": "github", "label": "GitHub", "executable": "gh", "status": "missing",
            "version": {"_tag": "None"}, "installHint": "Install GitHub CLI",
            "detail": {"_tag": "None"}, "appSignIn": true,
            "auth": {"status": "authenticated", "account": {"_tag": "Some", "value": "octocat"},
                "host": {"_tag": "Some", "value": "github.com"}, "detail": {"_tag": "None"},
                "accounts": [{"account": "octocat", "host": "github.com", "active": true,
                    "authenticated": true, "environmentVariable": "GH_TOKEN"}]}
        }]
    }));
    let input =
        round_trip::<SourceControlSignInInput>(json!({"provider": "github", "host": "github.com"}));
    let request = Request::new::<SourceControlSignInStart>("r_sign_in", &input).unwrap();
    assert_eq!(request.op, "sourceControl.signInStart");
    let mut prompt = json!({
        "userCode": "WXYZ-1234", "verificationUri": "https://github.com/login/device", "expiresAt": 720_000
    });
    round_trip::<SourceControlSignInPrompt>(prompt.clone());
    prompt["refreshToken"] = json!("fixture");
    assert!(serde_json::from_value::<SourceControlSignInPrompt>(prompt).is_err());
    round_trip::<SourceControlFailureReason>(json!("rate-limited"));
    assert!(serde_json::from_value::<SourceControlFailureReason>(json!("unavailable")).is_err());
}

#[test]
fn pr_link_keeps_watch_cursor_and_distinguishes_null_from_absent() {
    let mut link = json!({
        "host": "github.com", "repository": "acme/core", "number": 4,
        "url": "https://github.com/acme/core/pull/4", "source": "manual",
        "linkedAt": "2026-12-07T01:00:00Z", "snapshot": null, "stack": null,
        "watch": {
            "startedAt": "2026-12-07T01:00:00Z", "headSha": "abc", "failedChecks": ["build"],
            "passed": false, "passedChecks": [], "remarksThrough": "2026-12-07T01:10:00Z",
            "remarkIds": ["review-1"], "conflicting": false, "wakes": 1,
            "checksAwaitedSince": null, "until": "merged"
        }
    });
    let decoded = round_trip::<ThreadPullRequestLink>(link.clone());
    let watch = decoded.watch.unwrap();
    assert_eq!(watch.checks_awaited_since, Some(None));
    assert_eq!(watch.merge_queue_removal_id, None);
    link["number"] = json!(0);
    assert!(serde_json::from_value::<ThreadPullRequestLink>(link).is_err());
}

#[test]
fn tool_targets_are_flat_and_unknown_state_stays_null() {
    round_trip::<WatchPullRequestInput>(json!({
        "environmentId": "env_a", "threadId": "thr_a", "repository": "acme/core", "number": 4,
        "url": "https://forge.example/change/4", "until": "merged"
    }));
    round_trip::<MergePullRequestInput>(
        json!({"number": 4, "expectedHeadSha": "abc", "method": "squash"}),
    );
    round_trip::<MergePullRequestResult>(json!({
        "host": "github.com", "repository": "acme/core", "number": 4,
        "url": "https://github.com/acme/core/pull/4", "state": null
    }));
    round_trip::<ListThreadPullRequestsResult>(json!({
        "pullRequests": [{
            "host": "github.com", "repository": "acme/core", "number": 4,
            "url": "https://github.com/acme/core/pull/4", "source": "agent", "watching": false,
            "state": null, "title": null, "headBranch": null, "baseBranch": null, "isDraft": null, "stack": null
        }],
        "chains": [], "nextCursor": null
    }));
    round_trip::<ReadPullRequestResult>(json!({
        "host": "github.com", "repository": "acme/core", "number": 4,
        "url": "https://github.com/acme/core/pull/4", "title": "Fix parser", "state": "open",
        "isDraft": false, "author": null, "headBranch": "fix/parser", "baseBranch": "main", "headSha": "abc",
        "mergeability": "unknown", "behindBy": null, "autoMergeEnabled": null,
        "checks": {"passed": 0, "pending": 1, "failed": []}, "unresolvedThreads": 0
    }));
}

#[test]
fn checkout_and_issue_keep_their_t3_wire_shapes() {
    round_trip::<PullRequestActionInput>(json!({
        "projectId": "prj_a", "repository": "acme/core", "number": 5,
        "action": "update-branch", "updateMethod": "rebase", "stackNumber": 2,
        "expectedStackHeads": [{"number": 4, "headSha": "abc"}, {"number": 5, "headSha": "def"}]
    }));
    let input = round_trip::<GitPreparePullRequestThreadInput>(json!({
        "cwd": "/repo", "reference": "#4", "mode": "worktree", "threadId": "thr_a"
    }));
    let request = Request::new::<GitPreparePullRequestThread>("r_pr_thread", &input).unwrap();
    assert_eq!(request.op, "git.preparePullRequestThread");
    let result: GitPreparePullRequestThreadResult = serde_json::from_value(json!({
        "pullRequest": {
            "number": 4, "title": "Fix parser", "url": "https://github.com/acme/core/pull/4",
            "baseBranch": "main", "headBranch": "fix/parser", "state": "open"
        },
        "branch": "fix/parser", "worktreePath": null
    }))
    .unwrap();
    assert!(result.is_on_pull_request_head);

    round_trip::<ThreadIssueLink>(json!({
        "tracker": "github", "host": "github.com", "scope": "acme/core", "key": "5",
        "projectId": "prj_a", "url": "https://github.com/acme/core/issues/5",
        "source": "manual", "linkedAt": "2026-12-07T01:00:00Z", "displayKey": "#5", "title": "Parser bug"
    }));
}
