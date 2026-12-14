use s1_protocol::forge_list::*;
use s1_protocol::ops::{ForgeIssueGet, ForgeList, ForgePullRequestGet};

use super::*;
use crate::git::process::GitCommand;
use s1_protocol::source_control::SourceControlFailureReason;

pub(super) async fn add_workspace(
    engine: &Engine,
    root: &Path,
    name: &str,
    url: &str,
) -> s1_protocol::ProjectId {
    let path = root.join(name);
    fs::create_dir(&path).unwrap();
    for args in [
        vec!["init", "--quiet"],
        vec!["remote", "add", "origin", url],
    ] {
        GitCommand::new(&path).args(args).run().await.unwrap();
    }
    engine
        .store()
        .create_project(path.to_str().unwrap(), name, None, 0)
        .unwrap()
        .project_id
}

fn filters(kind: ForgeListKind) -> ForgeListFilters {
    ForgeListFilters {
        kind,
        state: ForgeListState::Open,
        involvement: ForgeListInvolvement::All,
        sort: ForgeListSort::Updated,
        query: String::new(),
        project_id: None,
        excluded_projects: Vec::new(),
        host: None,
        draft: None,
        review: None,
        checks: None,
        author: None,
        assignee: None,
        labels: Vec::new(),
    }
}

async fn list(
    engine: &Arc<Engine>,
    filters: ForgeListFilters,
    cursors: Option<ForgeListCursors>,
) -> ForgeListPage {
    let request = Request::new::<ForgeList>("list", &ForgeListInput { filters, cursors }).unwrap();
    let result = crate::rpc::dispatch::handle(engine, &request)
        .await
        .unwrap();
    serde_json::from_value(result).unwrap()
}

#[tokio::test]
async fn forge_listing_reads_registered_github_workspaces_and_retries_partial_errors() {
    let temp = tempfile::tempdir().unwrap();
    let (_server, address, state) = fixture(temp.path()).await;
    let engine = Engine::new(
        Arc::new(Store::open(&temp.path().join("daemon.db")).unwrap()),
        Arc::new(Launcher::new(
            AgentRegistry::empty(),
            fake_path(temp.path()),
        )),
        "forge-list-test",
    );
    engine
        .forge()
        .test_transport
        .set((address, crate::http::loopback().build().unwrap()))
        .unwrap();

    let input = filters(ForgeListKind::Issues);
    let empty = list(&engine, input.clone(), None).await;
    assert_eq!(empty.project_count, 0);
    assert!(empty.repositories.is_empty());
    add_workspace(
        &engine,
        temp.path(),
        "elsewhere",
        "https://gitlab.com/s1-test/demo.git",
    )
    .await;
    let unsupported = list(&engine, input.clone(), None).await;
    assert_eq!(unsupported.project_count, 1);
    assert!(unsupported.repositories.is_empty());

    let demo = add_workspace(
        &engine,
        temp.path(),
        "demo",
        "git@github.com:s1-test/demo.git",
    )
    .await;
    add_workspace(
        &engine,
        temp.path(),
        "duplicate",
        "https://github.com/s1-test/DEMO.git",
    )
    .await;
    let second = add_workspace(
        &engine,
        temp.path(),
        "second",
        "https://github.com/s1-test/second.git",
    )
    .await;
    let mut stored: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    stored["values"]["catalog_rows"] = json!({"s1-test/second": [{
        "__typename": "Issue", "number": 14, "title": "Document setup",
        "url": "https://github.com/s1-test/second/issues/14", "state": "OPEN",
        "listCreatedAt": "2026-11-07T00:00:00Z", "updatedAt": "2026-11-07T00:00:00Z",
        "labels": {"nodes": [{"name": "documentation", "color": "0075ca"}]},
        "assignees": {"nodes": [{"login": "maintainer"}]}, "comments": {"totalCount": 7}
    }]});
    stored["values"]["catalog_failures"] = json!({"s1-test/second": 401});
    fs::write(&state, serde_json::to_vec(&stored).unwrap()).unwrap();

    let partial = list(&engine, input.clone(), None).await;
    assert_eq!(partial.repositories.len(), 3);
    assert_eq!(partial.entries.len(), 1);
    assert_eq!(partial.failures[0].repository.project_id, second);
    assert_eq!(
        partial.failures[0].reason,
        SourceControlFailureReason::Unauthenticated
    );
    stored["values"]["catalog_failures"] = json!({});
    stored["values"]["pull_search_limit"] = json!(99);
    fs::write(&state, serde_json::to_vec(&stored).unwrap()).unwrap();
    let retry = list(&engine, input.clone(), None).await;
    assert_eq!(retry.entries.len(), 2);
    assert!(retry.failures.is_empty());

    let match_label = list(
        &engine,
        ForgeListFilters {
            query: "label:documentation".into(),
            ..input.clone()
        },
        None,
    )
    .await;
    assert_eq!(match_label.entries.len(), 1);
    assert_eq!(match_label.entries[0].repository.project_id, second);
    let item = serde_json::to_value(&match_label.entries[0].item).unwrap();
    let summary = &item["value"]["summary"];
    assert_eq!(summary["assignees"], json!(["maintainer"]));
    assert_eq!(summary["comment_count"], 7);
    assert_eq!(summary["label_colors"]["documentation"], "0075ca");

    let target = ForgeListTarget {
        project_id: demo,
        host: String::from("github.com"),
        repository: String::from("s1-test/demo"),
        number: std::num::NonZeroU32::new(2).unwrap(),
    };
    let request = Request::new::<ForgeIssueGet>("read-issue", &target).unwrap();
    let issue = crate::rpc::dispatch::handle(&engine, &request)
        .await
        .unwrap();
    assert_eq!(issue["title"], "Investigate the parser regression");
    let invalid = Request::new::<ForgeIssueGet>(
        "wrong-repository",
        &ForgeListTarget {
            project_id: second.clone(),
            ..target.clone()
        },
    )
    .unwrap();
    assert!(
        crate::rpc::dispatch::handle(&engine, &invalid)
            .await
            .is_err()
    );

    let host = GitHubHost::parse("github.com").unwrap();
    open_fixture_pull(engine.forge(), &host, true).await;
    let mut stored: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    let rows: Vec<_> = (1..=501).map(|n| json!({
        "__typename":"PullRequest","number":n,"title":"Other","isDraft":true,"state":"OPEN",
        "url":format!("https://github.com/s1-test/second/pull/{n}"),"baseRefName":"main","headRefName":"feature",
        "createdAt":"2025-01-01","updatedAt":"2025-01-01","author":{"login":"other"},
        "listCommits":{"nodes":[]},"totalCommentsCount":5,"labels":{"nodes":[{"name":"bug","color":"cc0000"}]},"reviewRequests":{"nodes":[]},
        "teamRequested":n==501
    })).collect();
    stored["values"]["catalog_rows"] = json!({"s1-test/second":rows});
    fs::write(&state, serde_json::to_vec(&stored).unwrap()).unwrap();
    let pull = filters(ForgeListKind::PullRequests);
    let open = list(&engine, pull.clone(), None).await;
    assert_eq!(open.viewers["github.com"], "s1-test");
    assert_eq!(open.entries.len(), 100);
    assert!(open.entries.iter().any(|e|matches!(&e.item,ForgeListItem::PullRequest(p) if !p.requested_viewer && p.head_sha.as_deref()==Some(&"a".repeat(40)))));

    assert_eq!(open.next_cursors.len(), 1);
    assert!(open.entries.iter().any(|entry| matches!(&entry.item,ForgeListItem::PullRequest(pr) if pr.requested_viewer && pr.identity.key.number.get()==501 && entry.repository.project_id == second)));
    let mut cursors = open.next_cursors.clone();
    for size in [99, 99, 99, 99, 5] {
        assert!(!cursors.is_empty());
        let next = list(&engine, pull.clone(), Some(cursors)).await;
        assert_eq!(next.entries.len(), size);
        cursors = next.next_cursors;
    }
    assert!(cursors.is_empty());
    assert!(
        matches!(&open.entries[0].item, ForgeListItem::PullRequest(pr) if pr.snapshot.is_draft)
    );
    let reviewing = list(
        &engine,
        ForgeListFilters {
            involvement: ForgeListInvolvement::Reviewing,
            ..pull.clone()
        },
        None,
    )
    .await;
    assert_eq!(reviewing.entries.len(), 1);
    let row = serde_json::to_value(&reviewing.entries[0].item).unwrap();
    assert_eq!(row["value"]["label_colors"]["bug"], "cc0000");
    assert_eq!(row["value"]["snapshot"]["comment_count"], 5);
    assert!(
        matches!(&reviewing.entries[0].item,ForgeListItem::PullRequest(pr) if pr.identity.key.number.get()==501)
    );
    let hidden = list(
        &engine,
        ForgeListFilters {
            draft: Some(false),
            ..pull
        },
        None,
    )
    .await;
    assert!(hidden.entries.is_empty());
    let request = Request::new::<ForgePullRequestGet>(
        "read-pr",
        &ForgePullRequestInput {
            tab: PullRequestPanelTab::Checks,
            cursor: None,
            target: ForgeListTarget {
                number: std::num::NonZeroU32::MIN,
                ..target
            },
        },
    )
    .unwrap();
    let checks = crate::rpc::dispatch::handle(&engine, &request)
        .await
        .unwrap();
    assert_eq!(checks["checks"][0]["name"], "build");
}
