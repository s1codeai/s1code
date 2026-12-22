use std::num::NonZeroU32;

use reqwest::Method;
use s1_protocol::pull_request::PullRequestUpdateMethod;
use s1_protocol::pull_request::panel::PullRequestPanelActionResult;
use s1_protocol::pull_request::tools::{
    PullRequestReviewVerdict, ReadPullRequestInput, ReviewLineComment, ReviewLineSide,
    ReviewPullRequestInput,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::merge_message::remove_agent_credits;
use super::{
    Error, Forge, GraphQlRequest, Priority, PullRequest, PullRequestMergeMethod, PullRequestState,
    Repository, RestRequest, State,
};

const MERGE: &str = "mutation MergePullRequest($input: MergePullRequestInput!) {
  mergePullRequest(input: $input) { pullRequest { state isDraft } }
}";
const ENABLE_AUTO: &str =
    "mutation EnablePullRequestAutoMerge($input:EnablePullRequestAutoMergeInput!){
    enablePullRequestAutoMerge(input:$input){ pullRequest {state isDraft} }
}";
const ENQUEUE: &str = "mutation EnqueuePullRequest($input:EnqueuePullRequestInput!){
    enqueuePullRequest(input:$input){ mergeQueueEntry {pullRequest {state isDraft}} }
}";
const UPDATE_BRANCH: &str =
    "mutation UpdatePullRequestBranch($input:UpdatePullRequestBranchInput!){
    updatePullRequestBranch(input:$input){ clientMutationId pullRequest {state} }
}";
const MERGE_MESSAGE: &str = "query PullRequestMergeMessage($owner: String!, $name: String!, $number: Int!, $method: PullRequestMergeMethod!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) { isMergeQueueEnabled headRefOid viewerMergeBodyText(mergeType: $method) }
  }
}";
const READY: &str = "mutation MarkPullRequestReadyForReview($pullRequestId: ID!) {
  markPullRequestReadyForReview(input: { pullRequestId: $pullRequestId }) {
    pullRequest { state isDraft }
  }
}";
const COMMENT: &str = "mutation AddComment($subjectId: ID!, $body: String!) {
  addComment(input: { subjectId: $subjectId, body: $body }) { commentEdge { node { id } } }
}";
const REPLY: &str = "mutation AddReviewThreadReply($threadId: ID!, $body: String!) {
  addPullRequestReviewThreadReply(input: { pullRequestReviewThreadId: $threadId, body: $body }) {
    comment { id }
  }
}";
const RESOLVE: &str = "mutation ResolveReviewThread($threadId: ID!) {
  resolveReviewThread(input: { threadId: $threadId }) { thread { isResolved } }
}";
const UNRESOLVE: &str = "mutation UnresolveReviewThread($threadId: ID!) {
  unresolveReviewThread(input: { threadId: $threadId }) { thread { isResolved } }
}";
const SUBJECT: &str = "query PullRequestSubject($subjectId: ID!) {
  node(id: $subjectId) {
    ... on PullRequestReviewThread { threadPullRequest: pullRequest { id } }
  }
}";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mutation {
    merge_pull_request: Option<ActedPull>,
    enqueue_pull_request: Option<Queued>,
    enable_pull_request_auto_merge: Option<ActedPull>,
    mark_pull_request_ready_for_review: Option<ActedPull>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Queued {
    merge_queue_entry: Option<ActedPull>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActedPull {
    pull_request: Option<ActedState>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActedState {
    state: State,
    is_draft: bool,
}

#[derive(Deserialize)]
struct Subject {
    node: Option<ReviewSubject>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewSubject {
    thread_pull_request: Option<NodeId>,
}

#[derive(Deserialize)]
struct NodeId {
    id: String,
}

#[derive(Default)]
pub(crate) struct MergeOptions {
    pub auto: bool,
    pub method: Option<PullRequestMergeMethod>,
    pub default_method: Option<PullRequestMergeMethod>,
    pub remove_agent_credits: bool,
    pub expected_version: Option<String>,
}

#[derive(Deserialize)]
struct MergeMessage {
    repository: Option<MergeMessageRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeMessageRepository {
    pull_request: Option<MergeMessagePull>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeMessagePull {
    is_merge_queue_enabled: bool,
    head_ref_oid: String,
    viewer_merge_body_text: String,
}

impl Forge {
    pub(crate) async fn action_detail(
        &self,
        repo: &Repository,
        number: NonZeroU32,
    ) -> Result<PullRequest, Error> {
        self.pull_request(
            repo,
            number,
            &ReadPullRequestInput {
                target: Default::default(),
                include: None,
                include_resolved: None,
                cursor: None,
            },
        )
        .await
    }

    pub(super) async fn validate_merge(
        &self,
        repo: &Repository,
        pull: &mut PullRequest,
        expected_version: Option<&str>,
        method: PullRequestMergeMethod,
    ) -> Result<(), Error> {
        let current = self.panel_header(repo, pull).await?;
        if expected_version.is_some_and(|version| current.version.as_deref() != Some(version))
            || !current.merge_methods.contains(&method)
            || !s1_client_core::pull_requests::can_merge(&current)
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    pub(crate) async fn merge_pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        expected_head_sha: &str,
        options: MergeOptions,
    ) -> Result<PullRequestPanelActionResult, Error> {
        if self.native_stack(repo, number).await?.is_some() {
            return Err(Error::Invalid);
        }
        let mut pull = self.action_detail(repo, number).await?;
        if pull.status.state == PullRequestState::Merged {
            return Ok(PullRequestPanelActionResult {
                state: PullRequestState::Merged,
                is_draft: false,
            });
        }
        if pull.status.state != PullRequestState::Open
            || pull.snapshot.is_draft
            || pull.node.head_ref_oid.as_deref() != Some(expected_head_sha)
        {
            return Err(Error::Invalid);
        }
        let method = options
            .method
            .or(options
                .default_method
                .filter(|method| pull.merge_methods.contains(method)))
            .or_else(|| pull.merge_methods.first().copied())
            .ok_or(Error::Forbidden)?;
        if !pull.merge_methods.contains(&method) {
            return Err(Error::Forbidden);
        }
        if options.expected_version.is_some() {
            self.validate_merge(repo, &mut pull, options.expected_version.as_deref(), method)
                .await?;
        }
        let merge_method = match method {
            PullRequestMergeMethod::Merge => "MERGE",
            PullRequestMergeMethod::Squash => "SQUASH",
            PullRequestMergeMethod::Rebase => "REBASE",
            PullRequestMergeMethod::FastForward => return Err(Error::Invalid),
        };
        let queue = pull.node.is_merge_queue_enabled == Some(true);
        if queue && (pull.immediately_mergeable() || !pull.auto_merge_allowed) {
            let answer:Mutation=self.review_query(repo,"EnqueuePullRequest",ENQUEUE,
                json!({"input":{"pullRequestId":pull.node.id.ok_or(Error::Invalid)?,"expectedHeadOid":expected_head_sha}})).await?;
            return acted(
                answer
                    .enqueue_pull_request
                    .and_then(|queued| queued.merge_queue_entry),
            );
        }
        let auto = queue || (options.auto && !pull.immediately_mergeable());
        if auto && !pull.auto_merge_allowed {
            return Err(Error::Forbidden);
        }
        let id = pull.node.id.ok_or(Error::Invalid)?;
        let mut input = json!({
            "pullRequestId": id, "expectedHeadOid": expected_head_sha, "mergeMethod": merge_method
        });
        if !queue
            && options.remove_agent_credits
            && method == PullRequestMergeMethod::Squash
            && let Some(body) = self
                .cleaned_merge_body(repo, number, expected_head_sha)
                .await?
        {
            input["commitBody"] = json!(body);
        }
        let (op, query) = if auto {
            ("EnablePullRequestAutoMerge", ENABLE_AUTO)
        } else {
            ("MergePullRequest", MERGE)
        };
        let answer: Mutation = self
            .review_query(repo, op, query, json!({"input":input}))
            .await?;
        acted(if auto {
            answer.enable_pull_request_auto_merge
        } else {
            answer.merge_pull_request
        })
    }

    pub(crate) async fn update_pull_request_branch(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        expected_head_sha: &str,
        method: PullRequestUpdateMethod,
    ) -> Result<PullRequestPanelActionResult, Error> {
        let pull = self.action_detail(repo, number).await?;
        if pull.head_sha() != Some(expected_head_sha) {
            return Err(Error::Invalid);
        }
        if pull.node.viewer_can_update_branch != Some(true) {
            return Err(Error::Forbidden);
        }
        let method = match method {
            PullRequestUpdateMethod::Merge => "MERGE",
            PullRequestUpdateMethod::Rebase => "REBASE",
        };
        let input = json!({
            "pullRequestId": pull.node.id.as_deref().ok_or(Error::Invalid)?,
            "expectedHeadOid": expected_head_sha,
            "updateMethod": method,
        });
        self.review_mutation(
            repo,
            "UpdatePullRequestBranch",
            UPDATE_BRANCH,
            json!({"input": input}),
        )
        .await?;
        Ok(PullRequestPanelActionResult {
            state: pull.status.state,
            is_draft: pull.snapshot.is_draft,
        })
    }

    async fn cleaned_merge_body(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        expected_head_sha: &str,
    ) -> Result<Option<String>, Error> {
        let result: MergeMessage = self.graphql(
            &repo.host,
            Priority::Interactive,
            &GraphQlRequest {
                query: MERGE_MESSAGE,
                operation_name: "PullRequestMergeMessage",
                variables: json!({"owner": repo.owner, "name": repo.name, "number": number, "method": "SQUASH"}),
            },
        ).await?;
        let pull = result
            .repository
            .and_then(|repo| repo.pull_request)
            .ok_or(Error::Invalid)?;
        if pull.head_ref_oid != expected_head_sha {
            return Err(Error::Invalid);
        }
        if pull.is_merge_queue_enabled {
            return Ok(None);
        }
        let body = remove_agent_credits(&pull.viewer_merge_body_text);
        Ok((body != pull.viewer_merge_body_text).then_some(body))
    }

    pub(crate) async fn mark_pull_request_ready(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        expected_version: Option<&str>,
    ) -> Result<PullRequestPanelActionResult, Error> {
        let mut pull = self.action_detail(repo, number).await?;
        if pull.status.state == PullRequestState::Open && !pull.snapshot.is_draft {
            return Ok(PullRequestPanelActionResult {
                state: PullRequestState::Open,
                is_draft: false,
            });
        }
        if let Some(version) = expected_version
            && self.panel_header(repo, &mut pull).await?.version.as_deref() != Some(version)
        {
            return Err(Error::Invalid);
        }
        if !pull.can_mark_ready() {
            return Err(Error::Forbidden);
        }
        let answer: Mutation = self
            .graphql(
                &repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query: READY,
                    operation_name: "MarkPullRequestReadyForReview",
                    variables: json!({"pullRequestId": pull.node.id.ok_or(Error::Invalid)?}),
                },
            )
            .await?;
        acted(answer.mark_pull_request_ready_for_review)
    }

    pub(crate) async fn pull_request_response_subject(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        thread: Option<&str>,
    ) -> Result<String, Error> {
        let pull_id = self
            .action_detail(repo, number)
            .await?
            .node
            .id
            .ok_or(Error::Invalid)?;
        let Some(thread) = thread else {
            return Ok(pull_id);
        };
        let subject: Subject = self.graphql(
            &repo.host, Priority::Interactive, &GraphQlRequest {
                query: SUBJECT, operation_name: "PullRequestSubject",
                variables: json!({"subjectId": thread, "owner": repo.owner, "name": repo.name, "number": number}),
            },
        ).await?;
        let owner = subject.node.and_then(|node| node.thread_pull_request);
        if owner.is_none_or(|owner| owner.id != pull_id) {
            return Err(Error::Invalid);
        }
        Ok(thread.to_owned())
    }

    pub(crate) async fn comment_on_pull_request(
        &self,
        repo: &Repository,
        subject: &str,
        review_thread: bool,
        body: &str,
    ) -> Result<(), Error> {
        let (query, operation_name, variables) = if review_thread {
            (
                REPLY,
                "AddReviewThreadReply",
                json!({"threadId": subject, "body": body}),
            )
        } else {
            (
                COMMENT,
                "AddComment",
                json!({"subjectId": subject, "body": body}),
            )
        };
        let _: Value = self
            .graphql(
                &repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query,
                    operation_name,
                    variables,
                },
            )
            .await?;
        Ok(())
    }

    pub(crate) async fn set_pull_request_review_resolution(
        &self,
        repo: &Repository,
        thread: &str,
        resolved: bool,
    ) -> Result<(), Error> {
        let (query, operation_name) = if resolved {
            (RESOLVE, "ResolveReviewThread")
        } else {
            (UNRESOLVE, "UnresolveReviewThread")
        };
        let _: Value = self
            .graphql(
                &repo.host,
                Priority::Interactive,
                &GraphQlRequest {
                    query,
                    operation_name,
                    variables: json!({"threadId": thread}),
                },
            )
            .await?;
        Ok(())
    }

    pub(crate) async fn submit_pull_request_review(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        input: ReviewPullRequestInput,
    ) -> Result<(), Error> {
        let pull = self.action_detail(repo, number).await?;
        let expected = input.expected_head_sha.as_deref();
        if (input.verdict == PullRequestReviewVerdict::Approve && expected.is_none())
            || expected.is_some_and(|sha| pull.node.head_ref_oid.as_deref() != Some(sha))
        {
            return Err(Error::Invalid);
        }
        if (input.verdict != PullRequestReviewVerdict::Approve
            && input.body.as_deref().is_none_or(|s| s.trim().is_empty())
            && input.comments.as_ref().is_none_or(Vec::is_empty))
            || input
                .body
                .as_ref()
                .is_some_and(|s| s.chars().count() > 65536)
        {
            return Err(Error::Invalid);
        }
        let event = match input.verdict {
            PullRequestReviewVerdict::Approve => "APPROVE",
            PullRequestReviewVerdict::RequestChanges => "REQUEST_CHANGES",
            PullRequestReviewVerdict::Comment => "COMMENT",
        };
        let comments = input
            .comments
            .unwrap_or_default()
            .into_iter()
            .map(review_line)
            .collect::<Result<Vec<_>, _>>()?;
        let mut payload =
            json!({"event": event, "body": input.body.unwrap_or_default(), "comments": comments});
        if let Some(sha) = expected.or(pull.node.head_ref_oid.as_deref()) {
            payload["commit_id"] = json!(sha);
        }
        let number = number.to_string();
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::POST,
                body: Some(&payload),
                ..RestRequest::get(&[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "pulls",
                    &number,
                    "reviews",
                ])
            },
        )
        .await?;
        Ok(())
    }
}

fn acted(response: Option<ActedPull>) -> Result<PullRequestPanelActionResult, Error> {
    let pull = response
        .and_then(|action| action.pull_request)
        .ok_or(Error::Invalid)?;
    Ok(PullRequestPanelActionResult {
        state: pull.state.into(),
        is_draft: pull.is_draft,
    })
}

fn review_line(comment: ReviewLineComment) -> Result<Value, Error> {
    if !crate::forge::review::valid_text(&comment.body, 65536)
        || !crate::forge::review::valid_text(&comment.path, 4096)
        || comment.start_line.is_some_and(|start| start > comment.line)
    {
        return Err(Error::Invalid);
    }
    let side = match comment.side.unwrap_or(ReviewLineSide::New) {
        ReviewLineSide::New => "RIGHT",
        ReviewLineSide::Old => "LEFT",
    };
    let mut line = json!({
        "path": comment.path, "line": comment.line, "side": side, "body": comment.body,
    });
    if let Some(start) = comment.start_line.filter(|start| *start != comment.line) {
        line["start_line"] = json!(start);
        line["start_side"] = json!(side);
    }
    Ok(line)
}
