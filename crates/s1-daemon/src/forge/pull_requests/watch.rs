use std::borrow::Cow;
use std::num::NonZeroU32;

use s1_protocol::pull_request::tools::{PullRequestReadSection, ReadPullRequestInput};
use s1_protocol::pull_request::{PullRequestState, ThreadPullRequestSnapshot};
use serde::Deserialize;
use serde_json::json;

use super::{
    ActivityCursor, Comment, CommitChecks, Error, Forge, GraphQlRequest, Node, Nodes, Priority,
    PullRequestCheck, Repository, panel, read_status,
};

const REMARK_PAGES: usize = 8;
const THREAD_TAIL_PAGES: usize = 4;
const CHECK_PAGES: usize = 8;
const CHECK_CONTEXTS: &str = "query PullRequestWatchChecks($owner: String!, $name: String!, $head: GitObjectID!, $after: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    object(oid: $head) {
      ... on Commit {
        statusCheckRollup {
          contexts(first: 100, after: $after) {
            pageInfo { hasNextPage endCursor }
            nodes { __typename
              ... on CheckRun { id name status conclusion startedAt completedAt detailsUrl isRequired(pullRequestNumber: $number) }
              ... on StatusContext { id context state targetUrl description isRequired(pullRequestNumber: $number) }
            }
          }
        }
      }
    }
  }
}";
const THREAD_COMMENTS: &str = "query PullRequestWatchThreadComments($id: ID!, $after: String!) {
  node(id: $id) {
    ... on PullRequestReviewThread {
      comments(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes { id body createdAt lastEditedAt author { login } }
      }
    }
  }
}";

#[derive(Deserialize)]
struct ThreadCommentsAnswer {
    node: Option<ThreadComments>,
}

#[derive(Deserialize)]
struct ThreadComments {
    comments: Nodes<Comment>,
}

#[derive(Deserialize)]
struct CheckContextsAnswer {
    repository: Option<CommitRepository>,
}

#[derive(Deserialize)]
struct CommitRepository {
    object: Option<CommitChecks>,
}

pub(crate) struct WatchObservation {
    pub snapshot: ThreadPullRequestSnapshot,
    pub head: Option<String>,
    pub checks: Vec<PullRequestCheck>,
    pub incomplete_checks: bool,
    pub remarks: Option<Vec<WatchRemark>>,
    pub viewer: Option<String>,
}

pub(crate) struct WatchRemark {
    pub id: String,
    pub author: Option<String>,
    pub active_at: String,
    pub body: String,
    pub path: Option<String>,
    pub state: Option<String>,
}

impl Forge {
    pub(crate) async fn watch_observation(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        priority: Priority,
    ) -> Result<WatchObservation, Error> {
        let input = ReadPullRequestInput {
            target: Default::default(),
            include: Some(vec![
                PullRequestReadSection::Threads,
                PullRequestReadSection::Comments,
            ]),
            include_resolved: Some(true),
            cursor: None,
        };
        let mut pull = self.pull_request_at(repo, number, &input, priority).await?;
        let (checks, incomplete_checks) = self
            .watch_checks(repo, number, &mut pull.node, priority)
            .await;
        panel::summarize_checks(&mut pull.snapshot, &checks, incomplete_checks);
        let viewer = pull.viewer.or_else(|| {
            pull.snapshot
                .author
                .as_ref()
                .map(|author| author.login.clone())
        });
        let head = pull.node.head_ref_oid.take();
        let remarks = if pull.snapshot.state == PullRequestState::Open {
            match self
                .watch_remarks(repo, number, pull.node, input, priority)
                .await
            {
                Ok(remarks) => Some(remarks),
                Err(error) => {
                    tracing::debug!(reason = %error.reason(), "could not read all watched pull request remarks");
                    None
                }
            }
        } else {
            None
        };
        Ok(WatchObservation {
            snapshot: pull.snapshot,
            head,
            checks,
            incomplete_checks,
            remarks,
            viewer,
        })
    }

    pub(super) async fn watch_checks(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        node: &mut Node,
        priority: Priority,
    ) -> (Vec<PullRequestCheck>, bool) {
        let Some(mut contexts) = node.check_contexts() else {
            return (Vec::new(), false);
        };
        let mut checks = Vec::new();
        for _ in 0..CHECK_PAGES {
            let next = contexts.cursor();
            let more = contexts.page_info.as_ref().map(|page| page.has_next_page);
            checks.extend(contexts.nodes.into_iter().map(PullRequestCheck::from));
            if more == Some(false) {
                return (checks, false);
            }
            let (Some(after), Some(head)) = (next, node.head_ref_oid.as_ref()) else {
                break;
            };
            match self
                .watch_check_page(repo, number, head, after, priority)
                .await
            {
                Ok(next) => contexts = next,
                Err(error) => {
                    tracing::debug!(reason = %error.reason(), "could not read all watched pull request checks");
                    break;
                }
            }
        }
        (checks, true)
    }

    async fn watch_check_page(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        head: &str,
        after: String,
        priority: Priority,
    ) -> Result<Nodes<super::Check>, Error> {
        let mut variables =
            json!({"owner": repo.owner, "name": repo.name, "head": head, "after": after});
        let query = if repo.host.cloud() {
            variables["number"] = json!(number);
            Cow::Borrowed(CHECK_CONTEXTS)
        } else {
            Cow::Owned(
                CHECK_CONTEXTS
                    .replace(", $number: Int!", "")
                    .replace("isRequired(pullRequestNumber: $number)", ""),
            )
        };
        let answer: CheckContextsAnswer = self
            .graphql(
                &repo.host,
                priority,
                &GraphQlRequest {
                    query: &query,
                    operation_name: "PullRequestWatchChecks",
                    variables,
                },
            )
            .await?;
        Ok(answer
            .repository
            .and_then(|repo| repo.object)
            .and_then(|commit| commit.status_check_rollup)
            .ok_or(Error::Invalid)?
            .contexts)
    }

    async fn watch_remarks(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        mut node: Node,
        mut input: ReadPullRequestInput,
        priority: Priority,
    ) -> Result<Vec<WatchRemark>, Error> {
        let mut remarks = Vec::new();
        let mut cursor: Option<ActivityCursor> = None;
        for _ in 0..REMARK_PAGES {
            let comments = page_cursor(
                node.comments.take(),
                cursor.as_ref().is_none_or(|c| c.comments.is_some()),
                &mut remarks,
            )?;
            let reviews = page_cursor(
                node.reviews.take(),
                cursor.as_ref().is_none_or(|c| c.reviews.is_some()),
                &mut remarks,
            )?;
            let threads = if cursor.as_ref().is_none_or(|c| c.threads.is_some()) {
                let threads = node.review_threads.take().ok_or(Error::Invalid)?;
                let next = next_cursor(&threads)?;
                for thread in threads.nodes {
                    let page = thread.comments.ok_or(Error::Invalid)?;
                    self.watch_thread_remarks(
                        repo,
                        &thread.id,
                        &thread.path,
                        page,
                        priority,
                        &mut remarks,
                    )
                    .await?;
                }
                next
            } else {
                None
            };
            if comments.is_none() && reviews.is_none() && threads.is_none() {
                return Ok(remarks);
            }
            let next = ActivityCursor {
                comments,
                reviews,
                threads,
            };
            let json = serde_json::to_string(&next).map_err(|_| Error::Invalid)?;
            input.cursor = Some(format!("conversation:{json}"));
            cursor = Some(next);
            node = self
                .pull_request_at(repo, number, &input, priority)
                .await?
                .node;
            if read_status(&node) != PullRequestState::Open {
                return Err(Error::Invalid);
            }
        }
        Err(Error::Invalid)
    }

    async fn watch_thread_remarks(
        &self,
        repo: &Repository,
        id: &str,
        path: &str,
        mut page: Nodes<Comment>,
        priority: Priority,
        remarks: &mut Vec<WatchRemark>,
    ) -> Result<(), Error> {
        for _ in 0..THREAD_TAIL_PAGES {
            let next = next_cursor(&page)?;
            append(remarks, page, Some(path))?;
            let Some(after) = next else { return Ok(()) };
            let answer: ThreadCommentsAnswer = self
                .graphql(
                    &repo.host,
                    priority,
                    &GraphQlRequest {
                        query: THREAD_COMMENTS,
                        operation_name: "PullRequestWatchThreadComments",
                        variables: json!({"id": id, "after": after}),
                    },
                )
                .await?;
            page = answer.node.ok_or(Error::NotFound)?.comments;
        }
        Err(Error::Invalid)
    }
}

fn next_cursor<T>(page: &Nodes<T>) -> Result<Option<String>, Error> {
    if page.has_more() {
        page.cursor().map(Some).ok_or(Error::Invalid)
    } else {
        Ok(None)
    }
}

fn page_cursor(
    page: Option<Nodes<Comment>>,
    wanted: bool,
    remarks: &mut Vec<WatchRemark>,
) -> Result<Option<String>, Error> {
    if !wanted {
        return Ok(None);
    }
    let page = page.ok_or(Error::Invalid)?;
    let next = next_cursor(&page)?;
    append(remarks, page, None)?;
    Ok(next)
}

fn append(
    remarks: &mut Vec<WatchRemark>,
    page: Nodes<Comment>,
    path: Option<&str>,
) -> Result<(), Error> {
    for comment in page.nodes {
        let Some(active_at) = comment
            .last_edited_at
            .or(comment.created_at)
            .or(comment.submitted_at)
        else {
            if comment.state.as_deref() == Some("PENDING") {
                continue;
            }
            return Err(Error::Invalid);
        };
        remarks.push(WatchRemark {
            id: comment.id,
            author: comment.author.map(|author| author.login),
            active_at,
            body: comment.body,
            path: path.map(str::to_owned),
            state: comment.state,
        });
    }
    Ok(())
}
