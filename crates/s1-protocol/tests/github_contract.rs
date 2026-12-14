use s1_protocol::issue::tools::IssueLinkInput;
use s1_protocol::model::GitStatus;
use s1_protocol::ops::{GitPreparePullRequestThread, SourceControlSignInStart};
use s1_protocol::pull_request::panel::PullRequestPanelActionRequest;
use s1_protocol::pull_request::tools::{
    ListThreadPullRequestsResult, MergePullRequestInput, MergePullRequestResult,
    PullRequestForgeFailureCode, ReadPullRequestResult, WatchPullRequestInput,
};
use s1_protocol::pull_request::{
    GitPreparePullRequestThreadInput, GitPreparePullRequestThreadResult, PullRequestActionInput,
    ThreadPullRequestLink, checkout_reference,
};
use s1_protocol::source_control::{
    SourceControlDiscoveryResult, SourceControlFailureReason, SourceControlSignInInput,
    SourceControlSignInPrompt,
};
use s1_protocol::{EnvEvent, Request, Settings, issue::ThreadIssueLink};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn round_trip<T: DeserializeOwned + Serialize>(wire: Value) -> T {
    let value = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&value).unwrap(), wire);
    value
}

#[test]
fn recognizes_pull_request_checkout_references_instead_of_running_commands() {
    let url = "https://github.com/acme/demo/pull/42/files?diff=split&w=1";
    for (input, expected) in [
        ("#42".to_owned(), "42"),
        ("gh pr checkout 42".to_owned(), "42"),
        ("rtk gh pr checkout #42".to_owned(), "42"),
        (url.to_owned(), url),
        (format!("gh pr checkout '{url}'"), url),
    ] {
        assert_eq!(checkout_reference(&input).as_deref(), Some(expected));
    }
    for invalid in [
        "#0",
        "#+42",
        "gh pr checkout 42; echo hi",
        "gh pr checkout 42 --force",
        "https://github.com/acme/demo/issues/42",
    ] {
        assert!(checkout_reference(invalid).is_none(), "{invalid}");
    }
}

#[test]
fn linked_watch_and_older_comments_keep_their_complete_targets() {
    use s1_protocol::issue::IssueCommentsRequest;
    use s1_protocol::pull_request::ThreadWatchPullRequestParams;

    round_trip::<ThreadWatchPullRequestParams>(json!({
        "thread_id":"thr_1","host":"github.com","repository":"org/repo","number":4,"watching":false
    }));
    for target in [
        json!({"kind":"thread","thread_id":"thr_1","tracker":"github","host":"github.com","scope":"org/repo","key":"4"}),
        json!({"kind":"project","project_id":"prj_1","host":"github.com","repository":"org/repo","number":4}),
    ] {
        round_trip::<IssueCommentsRequest>(json!({"target":target,"cursor":"cursor"}));
    }
}

#[test]
fn panel_merge_keeps_the_confirmed_head_in_snake_case() {
    round_trip::<PullRequestPanelActionRequest>(json!({
        "thread_id": "thr_1", "host": "github.com", "repository": "acme/core",
        "number": 4, "action": "merge", "method": "squash", "expected_head_sha": "abcdef",
    }));
    round_trip::<PullRequestPanelActionRequest>(json!({
        "thread_id": "thr_1", "host": "github.com", "repository": "acme/core",
        "number": 4, "action": "merge", "method": "squash", "expected_head_sha": "abcdef",
        "expected_version": "reviewed",
    }));
}

#[test]
fn old_settings_and_git_status_accept_missing_github_fields() {
    let settings: Settings = serde_json::from_value(json!({})).unwrap();
    assert_eq!(
        settings.github_app.client_id.as_deref(),
        Some("Iv23liifBn8pOz93g7qj")
    );
    let mut wire = serde_json::to_value(settings).unwrap();
    assert!(wire.get("github_app_client_id").is_none());
    wire["github_app_client_id"] = json!("Iv23example");
    round_trip::<Settings>(wire.clone());
    round_trip::<EnvEvent>(json!({"type": "settings_changed", "settings": wire}));
    wire["github_app_client_id"] = Value::Null;
    assert!(round_trip::<Settings>(wire).github_app.client_id.is_none());

    let mut status: GitStatus = serde_json::from_value(json!({"dirty_files": 1})).unwrap();
    assert!(status.pr.is_none());
    let pr = json!({
        "number": 4, "title": "Repair parser", "url": "https://github.com/acme/core/pull/4",
        "base_ref": "main", "head_ref": "fix/parser", "state": "open", "is_draft": true
    });
    status.pr = serde_json::from_value(pr.clone()).unwrap();
    assert_eq!(serde_json::to_value(status).unwrap()["pr"], pr);
}

#[test]
fn discovery_and_device_code_keep_accounts_and_tokens_distinct() {
    round_trip::<SourceControlDiscoveryResult>(json!({
        "version_control_systems": [{
            "kind": "git", "implemented": true, "label": "Git", "executable": "git",
            "status": "available", "version": "2.52.0",
            "install_hint": "Install Git", "detail": null
        }],
        "source_control_providers": [{
            "kind": "github", "label": "GitHub", "executable": "gh", "status": "missing",
            "version": null, "install_hint": "Install GitHub CLI",
            "detail": null, "app_sign_in": true,
            "auth": {"status": "authenticated", "account": "octocat",
                "host": "github.com", "detail": null,
                "accounts": [{"account": "octocat", "host": "github.com", "active": true,
                    "authenticated": true, "environment_variable": "GH_TOKEN"}]}
        }]
    }));
    let legacy_option = json!({
        "version_control_systems": [{
            "kind": "git", "implemented": true, "label": "Git", "status": "available",
            "version": {"_tag": "Some", "value": "2.52.0"}, "install_hint": "Install Git", "detail": null
        }],
        "source_control_providers": []
    });
    assert!(serde_json::from_value::<SourceControlDiscoveryResult>(legacy_option).is_err());
    let input =
        round_trip::<SourceControlSignInInput>(json!({"provider": "github", "host": "github.com"}));
    let request = Request::new::<SourceControlSignInStart>("r_sign_in", &input).unwrap();
    assert_eq!(request.op, "sourceControl.signInStart");
    let mut prompt = json!({
        "user_code": "WXYZ-1234", "verification_uri": "https://github.com/login/device", "expires_at": 720_000
    });
    round_trip::<SourceControlSignInPrompt>(prompt.clone());
    prompt["refresh_token"] = json!("fixture");
    assert!(serde_json::from_value::<SourceControlSignInPrompt>(prompt).is_err());
    round_trip::<SourceControlFailureReason>(json!("rate-limited"));
    assert!(serde_json::from_value::<SourceControlFailureReason>(json!("unavailable")).is_err());
}

#[test]
fn pr_link_keeps_watch_cursor_and_distinguishes_null_from_absent() {
    let mut link = json!({
        "host": "github.com", "repository": "acme/core", "number": 4,
        "url": "https://github.com/acme/core/pull/4", "source": "manual",
        "linked_at": "2026-12-07T01:00:00Z",
        "snapshot": {
            "state": "open", "title": "Fix parser", "head_branch": "fix/parser", "base_branch": "main",
            "is_draft": false, "updated_at": null, "synced_at": "2026-12-07T01:00:00Z",
            "author": {"login": "octocat", "name": null, "avatar_url": null}, "closed_at": null, "merged_at": null,
            "review_decision": null, "checks_state": "pending"
        },
        "stack": {"kind": "native", "id": "stack_1", "number": 1, "url": "https://github.com/acme/core/pull/4",
            "base": "main", "layers": [{"number": 4, "head_branch": "fix/parser", "state": "open", "head_sha": "abc"}]},
        "watch": {
            "started_at": "2026-12-07T01:00:00Z", "head_sha": "abc", "failed_checks": ["build"],
            "passed": false, "passed_checks": [], "remarks_through": "2026-12-07T01:10:00Z",
            "remark_ids": ["review-1"], "conflicting": false, "wakes": 1,
            "checks_awaited_since": null, "until": "merged"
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
    round_trip::<IssueLinkInput>(json!({
        "url": "https://github.com/acme/core/issues/5", "projectId": "prj_a", "threadId": "thr_a"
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
fn pr_forge_reasons_map_to_t3_diagnostic_codes() {
    use SourceControlFailureReason as Reason;

    let cases = [
        (None, "PullRequestForgeError"),
        (Some(Reason::MissingTool), "PullRequestForgeToolMissing"),
        (
            Some(Reason::Unauthenticated),
            "PullRequestForgeUnauthenticated",
        ),
        (Some(Reason::Forbidden), "PullRequestForgeForbidden"),
        (Some(Reason::RateLimited), "PullRequestForgeRateLimited"),
        (Some(Reason::NotFound), "PullRequestForgeNotFound"),
        (Some(Reason::Unreachable), "PullRequestForgeUnreachable"),
        (Some(Reason::Invalid), "PullRequestForgeInvalid"),
    ];
    for (reason, expected) in cases {
        assert_eq!(PullRequestForgeFailureCode::from(reason).as_str(), expected);
    }
}

#[test]
fn checkout_and_issue_use_client_wire_shapes() {
    round_trip::<PullRequestActionInput>(json!({
        "project_id": "prj_a", "repository": "acme/core", "number": 5,
        "action": "update-branch", "update_method": "rebase", "stack_number": 2,
        "expected_stack_heads": [{"number": 4, "head_sha": "abc"}, {"number": 5, "head_sha": "def"}]
    }));
    let input = round_trip::<GitPreparePullRequestThreadInput>(json!({
        "cwd": "/repo", "reference": "#4", "mode": "worktree", "thread_id": "thr_a"
    }));
    let request = Request::new::<GitPreparePullRequestThread>("r_pr_thread", &input).unwrap();
    assert_eq!(request.op, "git.preparePullRequestThread");
    let result: GitPreparePullRequestThreadResult = serde_json::from_value(json!({
        "pull_request": {
            "number": 4, "title": "Fix parser", "url": "https://github.com/acme/core/pull/4",
            "base_branch": "main", "head_branch": "fix/parser", "state": "open"
        },
        "branch": "fix/parser", "worktree_path": null
    }))
    .unwrap();
    assert!(result.is_on_pull_request_head);

    let mut link = json!({
        "tracker": "github", "host": "github.com", "scope": "acme/core", "key": "5",
        "project_id": "prj_a", "url": "https://github.com/acme/core/issues/5",
        "linked_at": "2026-12-07T01:00:00Z", "display_key": "#5", "title": "Parser bug"
    });
    let legacy: ThreadIssueLink = serde_json::from_value(link.clone()).unwrap();
    link["source"] = json!("manual");
    assert_eq!(legacy, round_trip::<ThreadIssueLink>(link.clone()));
    link["source"] = json!("agent");
    round_trip::<ThreadIssueLink>(link.clone());
    link["source"] = json!("created");
    assert!(serde_json::from_value::<ThreadIssueLink>(link).is_err());
}

#[test]
fn pull_request_activity_keeps_check_runs_and_review_requests_optional() {
    use s1_protocol::review::PullRequestActivity;
    let mut page =
        json!({"comments":[],"threads":[],"commits":[],"reactions":[],"next_cursor":null});
    round_trip::<PullRequestActivity>(page.clone());
    page["check_runs"] = json!([{
        "id":"run","suite_id":"suite","name":"lint","status":"success","url":null,
        "started_at":"2026-12-07T01:00:00Z","completed_at":"2026-12-07T01:10:00Z"
    }]);
    page["review_requests"] = json!([{
        "id":"request","actor":"dev","reviewer":"acme/core","requested":true,
        "created_at":"2026-12-07T01:05:00Z"
    }]);
    round_trip::<PullRequestActivity>(page.clone());
    page["check_runs"][0]["status"] = json!("unknown");
    assert!(serde_json::from_value::<PullRequestActivity>(page).is_err());
}
