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
    pub title: String,
    pub worktree: bool,
}

view_from!(GitHistoryThread => GitHistoryThreadView { title, worktree });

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
) -> GitHistoryView {
    let params = GitHistoryParams {
        thread_id: ThreadId::from_raw(thread_id),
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
