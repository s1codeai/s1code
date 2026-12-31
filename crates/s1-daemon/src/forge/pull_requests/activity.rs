use super::{ActivityCursor, Comment, Error, PullRequestReadSection, ReadPullRequestInput};
use crate::engine::Engine;
use crate::forge::issues::Connection;
use s1_protocol::RpcError;
use s1_protocol::review::{
    ActivityInput, PullRequestActivity, ReviewComment, ReviewCommentKind, ReviewSide, ReviewThread,
};
use s1_protocol::review::{ReviewCheckRun, ReviewRequestEvent};
use serde::Deserialize;

#[derive(Default)]
pub(in crate::forge) struct Events {
    checks: Vec<ReviewCheckRun>,
    requests: Vec<ReviewRequestEvent>,
    truncated: bool,
}

#[derive(Deserialize)]
enum RequestKind {
    ReviewRequestedEvent,
    ReviewRequestRemovedEvent,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Request {
    #[serde(rename = "__typename")]
    kind: RequestKind,
    id: String,
    created_at: String,
    actor: Option<super::Actor>,
    #[serde(flatten)]
    target: super::review::Requested,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Suite {
    id: String,
    check_runs: Option<Connection<Run>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    id: String,
    name: String,
    status: super::CheckState,
    conclusion: Option<super::CheckState>,
    started_at: Option<String>,
    completed_at: Option<String>,
    details_url: Option<String>,
}

impl Events {
    pub(super) fn requests(&mut self, events: Connection<Request>) {
        self.truncated |= events.has_previous();
        self.requests
            .extend(events.nodes().map(|event| ReviewRequestEvent {
                id: event.id,
                actor: event.actor.map(|a| a.login),
                reviewer: event.target.login().map(str::to_owned),
                created_at: event.created_at,
                requested: matches!(event.kind, RequestKind::ReviewRequestedEvent),
            }));
    }

    pub(super) fn checks(&mut self, head: &str, suites: Connection<Suite>) {
        self.truncated |= suites.has_previous();
        for suite in suites.nodes() {
            let Some(runs) = suite.check_runs else {
                continue;
            };
            self.truncated |= runs.has_previous();
            self.checks.extend(runs.nodes().map(|run| ReviewCheckRun {
                id: run.id,
                head_sha: Some(head.to_owned()),
                suite_id: suite.id.clone(),
                name: run.name,
                status: run.conclusion.unwrap_or(run.status).into(),
                started_at: run.started_at,
                completed_at: run.completed_at,
                url: run.details_url,
            }));
        }
    }
}

impl Comment {
    fn activity(self, kind: ReviewCommentKind) -> ReviewComment {
        let (author, avatar_url) = self
            .author
            .map(|actor| (actor.login, actor.avatar_url))
            .unzip();
        ReviewComment {
            id: self.id,
            kind,
            author,
            avatar_url: avatar_url.flatten(),
            body: self.body,
            created_at: self.created_at.or(self.submitted_at).unwrap_or_default(),
            review_state: self.state,
            commit_sha: self.commit.map(|c| c.oid),
            reactions: self.reaction_groups,
        }
    }
}

impl super::ReviewThread {
    fn activity(self) -> Result<ReviewThread, Error> {
        let side = match self.diff_side.as_deref() {
            Some("LEFT") => ReviewSide::Left,
            Some("RIGHT") | None => ReviewSide::Right,
            Some(_) => return Err(Error::Invalid),
        };
        let truncated = self.comments.as_ref().is_some_and(super::Nodes::has_more);
        let comments = self
            .comments
            .into_iter()
            .flat_map(|c| c.nodes)
            .map(|c| c.activity(ReviewCommentKind::ReviewComment))
            .collect();
        Ok(ReviewThread {
            id: self.id,
            path: self.path,
            line: self.line.map(|n| n.get()),
            side,
            resolved: self.is_resolved,
            outdated: self.is_outdated,
            comments,
            truncated,
        })
    }
}

impl Engine {
    pub(crate) async fn pull_request_activity(
        &self,
        input: ActivityInput,
    ) -> Result<PullRequestActivity, RpcError> {
        let repo = self.forge_list_repository(&input.target).await?;
        let number = input.target.number;
        let failure = |error: Error| error.rpc("activity");
        let first = input.cursor.is_none();
        let cursor = ActivityCursor::read(input.cursor.as_deref()).map_err(failure)?;
        let mut node = self
            .forge()
            .pull_request(
                &repo,
                number,
                &ReadPullRequestInput {
                    target: Default::default(),
                    include: Some(vec![
                        PullRequestReadSection::Comments,
                        PullRequestReadSection::Threads,
                    ]),
                    include_resolved: Some(true),
                    cursor: input.cursor,
                },
            )
            .await
            .map_err(failure)?
            .node;
        let mut events = Events::default();
        let commits = if first {
            self.forge()
                .review_commits(&repo, number, Some(&mut events))
                .await
                .map_err(failure)?
        } else {
            Vec::new()
        };
        if let Some(cursor) = cursor {
            if cursor.threads.is_none() {
                node.review_threads = None;
            }
            if cursor.comments.is_none() {
                node.comments = None;
            }
            if cursor.reviews.is_none() {
                node.reviews = None;
            }
        }
        let next = ActivityCursor {
            threads: node.review_threads.as_ref().and_then(super::Nodes::cursor),
            comments: node.comments.as_ref().and_then(super::Nodes::cursor),
            reviews: node.reviews.as_ref().and_then(super::Nodes::cursor),
        };
        let mut comments: Vec<_> = node
            .comments
            .into_iter()
            .flat_map(|c| c.nodes)
            .map(|c| c.activity(ReviewCommentKind::IssueComment))
            .chain(
                node.reviews
                    .into_iter()
                    .flat_map(|r| r.nodes)
                    .map(|c| c.activity(ReviewCommentKind::Review)),
            )
            .collect();
        comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        let threads = node
            .review_threads
            .into_iter()
            .flat_map(|t| t.nodes)
            .map(super::ReviewThread::activity)
            .collect::<Result<_, _>>()
            .map_err(failure)?;
        Ok(PullRequestActivity {
            comments,
            threads,
            commits,
            check_runs: events.checks,
            review_requests: events.requests,
            events_truncated: events.truncated,
            reactions: node.reaction_groups,
            next_cursor: next.encode().map_err(failure)?,
        })
    }
}
