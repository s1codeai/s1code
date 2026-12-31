use std::collections::BTreeSet;
use std::num::NonZeroU32;

use s1_protocol::pull_request::panel::{
    PullRequestPanel, PullRequestPanelCommit, PullRequestPanelReview, PullRequestPanelTab,
};
use s1_protocol::pull_request::tools::{PullRequestReadSection, ReadPullRequestInput};
use s1_protocol::pull_request::{
    PullRequestCheck, PullRequestChecksState, ThreadPullRequestSnapshot,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::activity::{Events, Request, Suite};
use super::{
    ActivityCursor, Error, Forge, GraphQlRequest, Nodes, Priority, Repository, check_counts,
    conversation, untimed,
};
use crate::forge::issues::Connection;

const COMMITS: &str =
    "query PullRequestCommits($owner: String!, $name: String!, $number: Int!, $cursor: String,
      $withChecks: Boolean!, $withRequests: Boolean!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      timelineItems(last: 100, itemTypes: [REVIEW_REQUESTED_EVENT, REVIEW_REQUEST_REMOVED_EVENT]) @include(if: $withRequests) {
        pageInfo { hasPreviousPage }
        nodes { __typename
          ... on ReviewRequestedEvent { id createdAt actor { login } requestedReviewer { ...Reviewer } }
          ... on ReviewRequestRemovedEvent { id createdAt actor { login } requestedReviewer { ...Reviewer } }
        }
      }
      commits(first: 50, after: $cursor) {
        pageInfo { endCursor hasNextPage }
        nodes { commit {
          oid messageHeadline committedDate author { name user { login } }
          checkSuites(last: 10) @include(if: $withChecks) {
            pageInfo { hasPreviousPage }
            nodes { id checkRuns(last: 100, filterBy: {checkType: ALL}) {
              pageInfo { hasPreviousPage }
              nodes { id name status conclusion startedAt completedAt detailsUrl }
            } }
          }
        } }
      }
    }
  }
}
fragment Reviewer on RequestedReviewer {
  ... on User { login }
  ... on Bot { login }
  ... on Team { combinedSlug }
  ... on Mannequin { login }
}";

#[derive(Deserialize)]
struct CommitsAnswer {
    repository: Option<CommitRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitRepository {
    pull_request: Option<CommitList>,
}

#[derive(Deserialize)]
struct CommitList {
    #[serde(rename = "timelineItems")]
    requests: Option<Connection<Request>>,
    commits: Nodes<CommitNode>,
}

#[derive(Deserialize)]
struct CommitNode {
    commit: CommitDetail,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitDetail {
    oid: String,
    message_headline: String,
    committed_date: String,
    author: Option<CommitAuthor>,
    check_suites: Option<Connection<Suite>>,
}

#[derive(Deserialize)]
struct CommitAuthor {
    name: Option<String>,
    user: Option<CommitUser>,
}

#[derive(Deserialize)]
struct CommitUser {
    login: String,
}

fn panel_input(tab: PullRequestPanelTab, cursor: Option<&str>) -> ReadPullRequestInput {
    let reviews = tab == PullRequestPanelTab::Reviews;
    ReadPullRequestInput {
        target: Default::default(),
        include: reviews.then(|| {
            vec![
                PullRequestReadSection::Threads,
                PullRequestReadSection::Comments,
            ]
        }),
        include_resolved: Some(true),
        cursor: cursor.filter(|_| reviews).map(str::to_owned),
    }
}

impl Forge {
    pub(super) async fn panel_header(
        &self,
        repo: &Repository,
        detail: &mut super::PullRequest,
    ) -> Result<PullRequestPanel, Error> {
        let number = detail.status.number;
        let head = detail.node.head_ref_oid.clone();
        let matches_head = detail
            .node
            .commits
            .as_ref()
            .and_then(|c| c.nodes.last())
            .is_some_and(|entry| entry.commit.oid.is_some() && entry.commit.oid == head);
        let (checks, incomplete) = if matches_head {
            self.watch_checks(repo, number, &mut detail.node, Priority::Interactive)
                .await
        } else {
            (Vec::new(), true)
        };
        let complete = !incomplete;
        let can_mark_ready = matches_head && detail.can_mark_ready();
        let platform_allows_merge = detail
            .node
            .merge_state_status
            .as_deref()
            .map(|value| matches!(value, "CLEAN" | "UNSTABLE"));
        let mut snapshot = detail.snapshot.clone();
        summarize_checks(&mut snapshot, &checks, !complete);
        let facts = serde_json::to_vec(&(
            &detail.status,
            &head,
            &detail.node.merge_state_status,
            detail.node.is_in_merge_queue,
            can_mark_ready,
            &detail.merge_methods,
            untimed(&checks),
            complete,
            snapshot.review_decision,
            snapshot.mergeability,
            &detail.viewer,
        ))
        .map_err(|_| Error::Invalid)?;
        Ok(PullRequestPanel {
            permissions: Some(detail.permissions()?),
            snapshot,
            body: None,
            head_sha: head,
            merge_methods: detail.merge_methods.clone(),
            can_mark_ready,
            checks,
            checks_complete: Some(complete),
            platform_allows_merge,
            in_merge_queue: detail.node.is_in_merge_queue,
            can_wait_to_merge: Some(detail.can_wait_to_merge()),
            can_update_branch: detail.node.viewer_can_update_branch,
            update_required: detail
                .node
                .merge_state_status
                .as_deref()
                .map(|value| value == "BEHIND"),
            behind_by: detail.behind_by(),
            commit_count: detail
                .node
                .commits
                .as_ref()
                .and_then(|commits| commits.total_count),
            unresolved_threads: detail.unresolved_threads(),
            version: Some(format!("{:x}", Sha256::digest(facts))),
            patch: None,
            commits: Vec::new(),
            reviews: Vec::new(),
            next_cursor: None,
        })
    }

    pub(crate) async fn pull_request_panel(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        tab: PullRequestPanelTab,
        cursor: Option<&str>,
    ) -> Result<PullRequestPanel, Error> {
        let mut detail = self
            .pull_request(repo, number, &panel_input(tab, cursor))
            .await?;
        let header = self.panel_header(repo, &mut detail);
        match tab {
            PullRequestPanelTab::Changes => {
                let (mut panel, diff) = tokio::try_join!(
                    header,
                    self.pull_request_diff(repo, number, cursor, super::DiffFor::Panel)
                )?;
                panel.patch = Some(diff.patch);
                panel.next_cursor = diff.next_cursor;
                Ok(panel)
            }
            PullRequestPanelTab::Description => {
                let mut panel = header.await?;
                panel.body = detail.node.body;
                Ok(panel)
            }
            PullRequestPanelTab::Commits => {
                let (mut panel, (commits, next)) = tokio::try_join!(
                    header,
                    self.pull_request_commits(repo, number, cursor, None)
                )?;
                panel.commits = commits
                    .into_iter()
                    .map(|c| PullRequestPanelCommit {
                        sha: c.sha,
                        title: c.title,
                        author: c.author,
                    })
                    .collect();
                panel.next_cursor = next;
                Ok(panel)
            }
            PullRequestPanelTab::Checks => header.await,
            PullRequestPanelTab::Reviews => {
                let mut panel = header.await?;
                if let Some(activity) = conversation(
                    &mut detail.node,
                    &BTreeSet::from(["threads", "comments"]),
                    true,
                    ActivityCursor::read(cursor)?.as_ref(),
                )? {
                    panel.next_cursor = activity.next_cursor;
                    panel
                        .reviews
                        .extend(activity.comments.into_iter().flatten().map(|comment| {
                            PullRequestPanelReview {
                                id: comment.id,
                                author: comment.comment.author,
                                body: comment.comment.body,
                                created_at: comment.comment.created_at,
                                state: comment.review_state,
                                path: comment.path,
                                line: None,
                            }
                        }));
                    panel
                        .reviews
                        .extend(
                            activity
                                .review_threads
                                .into_iter()
                                .flatten()
                                .flat_map(|thread| {
                                    thread.comments.into_iter().enumerate().map(
                                        move |(index, comment)| PullRequestPanelReview {
                                            id: format!("{}:{index}", thread.id),
                                            author: comment.author,
                                            body: comment.body,
                                            created_at: comment.created_at,
                                            state: None,
                                            path: Some(thread.path.clone()),
                                            line: thread.line.map(NonZeroU32::get),
                                        },
                                    )
                                }),
                        );
                    panel
                        .reviews
                        .sort_by(|a, b| a.created_at.cmp(&b.created_at));
                }
                Ok(panel)
            }
        }
    }

    pub(in crate::forge) async fn review_commits(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        mut events: Option<&mut Events>,
    ) -> Result<Vec<s1_protocol::review::ReviewCommit>, Error> {
        let mut all = Vec::new();
        let mut after = None;
        for _ in 0..50 {
            let (page, next) = self
                .pull_request_commits(repo, number, after.as_deref(), events.as_deref_mut())
                .await?;
            all.extend(page);
            if next.is_none() {
                return Ok(all);
            }
            if next == after {
                return Err(Error::Invalid);
            }
            after = next;
        }
        Err(Error::Invalid)
    }

    async fn pull_request_commits(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        cursor: Option<&str>,
        events: Option<&mut Events>,
    ) -> Result<(Vec<s1_protocol::review::ReviewCommit>, Option<String>), Error> {
        let answer: CommitsAnswer = self.graphql(&repo.host, Priority::Interactive, &GraphQlRequest {
            query: COMMITS, operation_name: "PullRequestCommits",
            variables: json!({"owner": repo.owner, "name": repo.name, "number": number, "cursor": cursor,
                "withChecks":events.is_some(), "withRequests":events.is_some() && cursor.is_none()}),
        }).await?;
        let pull = answer
            .repository
            .and_then(|repository| repository.pull_request)
            .ok_or(Error::NotFound)?;
        let mut commits = pull.commits;
        if let Some(events) = events {
            if cursor.is_none()
                && let Some(requests) = pull.requests
            {
                events.requests(requests);
            }
            for node in &mut commits.nodes {
                if let Some(suites) = node.commit.check_suites.take() {
                    events.checks(&node.commit.oid, suites);
                }
            }
        }
        let next = commits.cursor();
        let commits = commits
            .nodes
            .into_iter()
            .map(|node| s1_protocol::review::ReviewCommit {
                committed_at: node.commit.committed_date,
                sha: node.commit.oid,
                title: node.commit.message_headline,
                author: node
                    .commit
                    .author
                    .and_then(|author| author.user.map(|user| user.login).or(author.name)),
            })
            .collect();
        Ok((commits, next))
    }
}

pub(super) fn summarize_checks(
    snapshot: &mut ThreadPullRequestSnapshot,
    checks: &[PullRequestCheck],
    incomplete: bool,
) {
    let mut statuses = Vec::new();
    for check in checks {
        if !statuses.contains(&check.status) {
            statuses.push(check.status);
        }
    }
    snapshot.check_statuses = Some(statuses);
    snapshot.checks_state = checks_state(checks, incomplete);
}

fn checks_state(checks: &[PullRequestCheck], incomplete: bool) -> Option<PullRequestChecksState> {
    let counts = check_counts(checks, incomplete);
    if !counts.failed.is_empty() {
        Some(PullRequestChecksState::Failing)
    } else if counts.pending > 0 || incomplete {
        Some(PullRequestChecksState::Pending)
    } else if counts.passed > 0 {
        Some(PullRequestChecksState::Passing)
    } else {
        None
    }
}
