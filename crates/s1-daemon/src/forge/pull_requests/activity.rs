use super::{ActivityCursor, Comment, Error, PullRequestReadSection, ReadPullRequestInput};
use crate::engine::Engine;
use s1_protocol::RpcError;
use s1_protocol::review::{
    ActivityInput, PullRequestActivity, ReviewComment, ReviewCommentKind, ReviewSide, ReviewThread,
};

impl Comment {
    fn activity(self, kind: ReviewCommentKind) -> ReviewComment {
        ReviewComment {
            id: self.id,
            kind,
            author: self.author.map(|a| a.login),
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
        let commits = if first {
            self.forge()
                .review_commits(&repo, number)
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
            reactions: node.reaction_groups,
            next_cursor: next.encode().map_err(failure)?,
        })
    }
}
