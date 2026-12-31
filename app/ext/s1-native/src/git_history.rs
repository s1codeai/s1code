use nsh_core::prelude::*;
use s1_client_core::git_history::{self, HistoryEdge, HistoryLane, HistoryLanes, HistoryRow};
use s1_protocol::ThreadId;
use s1_protocol::git_history::{
    GitHistoryCommit, GitHistoryParams, GitHistoryPullRequest, GitHistoryRef, GitHistoryThread,
};
use s1_protocol::ops::GitHistoryGet;

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    FailureCode, GitHistoryRefKind, GitHistorySync, HistoryEdgeKind, PullRequestState,
};
use crate::rpc::{self, fallible};
use crate::workbench::GitCommitView;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct HistoryEdgeView {
    pub from: u32,
    pub to: u32,
    pub color: u32,
    pub kind: HistoryEdgeKind,
}

view_from!(HistoryEdge => HistoryEdgeView { from, to, color, kind });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct HistoryRowView {
    pub column: u32,
    pub columns: u32,
    pub color: u32,
    pub edges: Vec<HistoryEdgeView>,
    pub bottom: Vec<u32>,
}

view_from!(HistoryRow => HistoryRowView { column, columns, color, edges, bottom });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct HistoryLaneView {
    pub sha: String,
    pub color: u32,
}

view_from!(HistoryLane => HistoryLaneView { sha, color });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct HistoryLanesView {
    pub lanes: Vec<HistoryLaneView>,
    pub next_color: u32,
}

view_from!(HistoryLanes => HistoryLanesView { lanes, next_color });

impl From<HistoryLanesView> for HistoryLanes {
    fn from(view: HistoryLanesView) -> Self {
        Self {
            lanes: view
                .lanes
                .into_iter()
                .map(|lane| HistoryLane {
                    sha: lane.sha,
                    color: lane.color,
                })
                .collect(),
            next_color: view.next_color,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitHistoryRefView {
    pub name: String,
    pub kind: GitHistoryRefKind,
    pub current: bool,
}

view_from!(GitHistoryRef => GitHistoryRefView { name, kind, current });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitHistoryThreadView {
    pub thread_id: Option<String>,
    pub title: String,
    pub worktree: bool,
}

view_from!(GitHistoryThread => GitHistoryThreadView { thread_id, title, worktree });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitHistoryPullRequestView {
    pub number: u32,
    pub state: PullRequestState,
    pub draft: bool,
}

view_from!(GitHistoryPullRequest => GitHistoryPullRequestView { number, state, draft });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitHistoryCommitView {
    pub commit: GitCommitView,
    pub message: String,
    pub refs: Vec<GitHistoryRefView>,
    pub threads: Vec<GitHistoryThreadView>,
    pub pull_requests: Vec<GitHistoryPullRequestView>,
    pub sync: Option<GitHistorySync>,
    pub row: HistoryRowView,
}

impl GitHistoryCommitView {
    fn new(commit: GitHistoryCommit, row: HistoryRow) -> Self {
        Self {
            commit: commit.commit.bridge(),
            message: commit.message,
            refs: commit.refs.bridge(),
            threads: commit.threads.bridge(),
            pull_requests: commit.pull_requests.bridge(),
            sync: commit.sync.bridge(),
            row: row.bridge(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitHistoryView {
    pub repo: bool,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty_files: u32,
    pub uncommitted: Option<HistoryRowView>,
    pub commits: Vec<GitHistoryCommitView>,
    pub continuation: HistoryLanesView,
    pub next: Option<String>,
    pub reset: bool,
    pub limited: bool,
    pub error: Option<FailureCode>,
}

fallible!(GitHistoryView);

pub async fn history(
    env_id: &str,
    thread_id: String,
    cursor: Option<String>,
    previous: Option<HistoryLanesView>,
    count: u32,
) -> GitHistoryView {
    let first = page(env_id, &thread_id, cursor, previous).await;
    gather(first, count, |cursor, previous| {
        page(env_id, &thread_id, Some(cursor), Some(previous))
    })
    .await
}

async fn gather<F, Fut>(mut view: GitHistoryView, count: u32, mut fetch: F) -> GitHistoryView
where
    F: FnMut(String, HistoryLanesView) -> Fut,
    Fut: std::future::Future<Output = GitHistoryView>,
{
    while view.error.is_none() && view.commits.len() < count as usize {
        let Some(cursor) = view.next.clone() else {
            break;
        };
        let more = fetch(cursor, view.continuation.clone()).await;
        if more.error.is_some() {
            return more;
        }
        if more.reset {
            break;
        }
        view.commits.extend(more.commits);
        view.continuation = more.continuation;
        view.next = more.next;
        view.limited = more.limited;
    }
    view
}

async fn page(
    env_id: &str,
    thread_id: &str,
    cursor: Option<String>,
    previous: Option<HistoryLanesView>,
) -> GitHistoryView {
    let params = GitHistoryParams {
        thread_id: ThreadId::from_raw(thread_id.to_owned()),
        cursor,
    };
    rpc::read::<GitHistoryGet, _>(env_id, &params, |history| {
        let layout = git_history::layout_history(&history, previous.map(Into::into));
        GitHistoryView {
            repo: history.repo,
            branch: history.branch,
            head: history.head,
            upstream: history.upstream,
            ahead: history.ahead,
            behind: history.behind,
            dirty_files: history.dirty_files,
            uncommitted: layout.uncommitted.bridge(),
            commits: history
                .commits
                .into_iter()
                .zip(layout.rows)
                .map(|(commit, row)| GitHistoryCommitView::new(commit, row))
                .collect(),
            continuation: layout.continuation.bridge(),
            next: history.next,
            reset: history.reset,
            limited: history.limited,
            error: None,
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn commit(sha: &str) -> GitHistoryCommitView {
        GitHistoryCommitView {
            commit: GitCommitView {
                sha: sha.to_owned(),
                short: sha.to_owned(),
                subject: sha.to_owned(),
                author: String::new(),
                time_ms: 0.0,
            },
            message: String::new(),
            refs: Vec::new(),
            threads: Vec::new(),
            pull_requests: Vec::new(),
            sync: None,
            row: HistoryRowView {
                column: 0,
                columns: 1,
                color: 0,
                edges: Vec::new(),
                bottom: Vec::new(),
            },
        }
    }

    fn view(shas: &[&str], next: Option<&str>, color: u32) -> GitHistoryView {
        GitHistoryView {
            repo: true,
            commits: shas.iter().map(|sha| commit(sha)).collect(),
            next: next.map(str::to_owned),
            continuation: HistoryLanesView {
                lanes: Vec::new(),
                next_color: color,
            },
            ..GitHistoryView::default()
        }
    }

    type Calls = Vec<(String, u32)>;

    fn run(
        first: GitHistoryView,
        count: u32,
        pages: Vec<GitHistoryView>,
    ) -> (GitHistoryView, Calls) {
        let calls = RefCell::new(Vec::new());
        let pages = RefCell::new(pages.into_iter());
        let result = futures::executor::block_on(gather(first, count, |cursor, previous| {
            calls.borrow_mut().push((cursor, previous.next_color));
            let next = pages.borrow_mut().next().unwrap_or_default();
            async move { next }
        }));
        (result, calls.into_inner())
    }

    fn shas(view: &GitHistoryView) -> Vec<&str> {
        view.commits
            .iter()
            .map(|item| item.commit.sha.as_str())
            .collect()
    }

    #[test]
    fn a_refresh_reloads_every_page_that_was_on_screen() {
        let (result, calls) = run(
            view(&["a", "b"], Some("2"), 1),
            5,
            vec![
                view(&["c", "d"], Some("4"), 2),
                view(&["e", "f"], Some("6"), 3),
            ],
        );
        assert_eq!(shas(&result), ["a", "b", "c", "d", "e", "f"]);
        assert_eq!(calls, [("2".to_owned(), 1), ("4".to_owned(), 2)]);
        assert_eq!(result.next.as_deref(), Some("6"));
        assert_eq!(result.continuation.next_color, 3);
    }

    #[test]
    fn a_single_page_read_stops_after_the_first_page() {
        let (result, calls) = run(view(&["a", "b"], Some("2"), 1), 0, Vec::new());
        assert_eq!(shas(&result), ["a", "b"]);
        assert!(calls.is_empty());
    }

    #[test]
    fn a_failed_later_page_fails_the_whole_refresh() {
        let failed = GitHistoryView {
            error: Some(FailureCode::RequestTimeout),
            ..GitHistoryView::default()
        };
        let (result, _) = run(view(&["a"], Some("1"), 1), 4, vec![failed]);
        assert_eq!(result.error, Some(FailureCode::RequestTimeout));
        assert!(result.commits.is_empty());
    }

    #[test]
    fn a_history_that_moved_mid_refresh_keeps_the_consistent_pages() {
        let moved = GitHistoryView {
            reset: true,
            ..view(&["x"], Some("1"), 9)
        };
        let (result, _) = run(view(&["a"], Some("1"), 1), 4, vec![moved]);
        assert_eq!(shas(&result), ["a"]);
        assert_eq!(result.next.as_deref(), Some("1"));
    }
}
