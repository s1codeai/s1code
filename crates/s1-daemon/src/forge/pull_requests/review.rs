use s1_protocol::pull_request::panel::PullRequestPanelActionResult;
use s1_protocol::pull_request::tools::{
    PullRequestReviewVerdict, PullRequestUpdateState, ReviewPullRequestInput,
};
use s1_protocol::review::{PullRequestUpdate, ReviewAction, ReviewPermissions, RunAction};
use serde::Deserialize;
use serde_json::json;

use super::{
    Error, Forge, MergeOptions, PullRequest, PullRequestMergeMethod, PullRequestState, Repository,
};
use crate::forge::review::{PullChange, valid_names, valid_text};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HeadRepository {
    id: Option<String>,
    viewer_permission: Option<String>,
    default_branch_ref: Option<super::DefaultRef>,
}
#[derive(Deserialize)]
pub(super) struct HeadRef {
    target: Option<Oid>,
}
#[derive(Deserialize)]
pub(super) struct Oid {
    pub(super) oid: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::forge) struct Requested {
    requested_reviewer: Option<Reviewer>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reviewer {
    login: Option<String>,
    combined_slug: Option<String>,
}

impl Requested {
    pub(in crate::forge) fn login(&self) -> Option<&str> {
        let reviewer = self.requested_reviewer.as_ref()?;
        reviewer
            .login
            .as_deref()
            .or(reviewer.combined_slug.as_deref())
    }
}

pub(super) fn can_write(permission: Option<&str>) -> bool {
    matches!(permission, Some("WRITE" | "MAINTAIN" | "ADMIN"))
}

impl PullRequest {
    pub(in crate::forge) fn head_sha(&self) -> Option<&str> {
        self.node.head_ref_oid.as_deref()
    }

    pub(super) fn permissions(&self) -> Result<ReviewPermissions, Error> {
        let node = &self.node;
        let author = node.viewer_did_author == Some(true);
        let open = self.status.state == PullRequestState::Open;
        let head = node.head_repository.as_ref();
        let auto_merge_method = node
            .auto_merge_request
            .as_ref()
            .and_then(|v| v["mergeMethod"].as_str())
            .map(|m| PullRequestMergeMethod::parse(&m.to_ascii_lowercase()).ok_or(Error::Invalid))
            .transpose()?;
        let reviewers = node
            .requests
            .iter()
            .flat_map(|r| &r.nodes)
            .filter_map(Requested::login)
            .map(str::to_owned)
            .collect();
        let (labels, label_colors) = crate::forge::review::labels(
            node.review_labels
                .iter()
                .flat_map(|c| c.nodes.iter().cloned()),
        );
        Ok(ReviewPermissions {
            viewer: self.viewer.clone(),
            can_edit: node.viewer_can_update == Some(true),
            can_edit_maintainers: author && node.is_cross_repository == Some(true) && open,
            can_request_reviewers: self.can_write,
            can_label: self.can_triage,
            can_resolve: self.can_write || author,
            can_approve: open && !node.is_draft && !author,
            can_delete_branch: !open
                && head.is_some_and(|repo| can_write(repo.viewer_permission.as_deref()))
                && node.head_ref.is_some(),
            can_enable_auto_merge: self.can_write
                && self.auto_merge_allowed
                && open
                && !node.is_draft
                && !self.immediately_mergeable(),
            auto_merge_enabled: node.auto_merge_request.is_some()
                || node.is_in_merge_queue == Some(true),
            auto_merge_method,
            maintainer_can_modify: node.maintainer_can_modify,
            labels,
            label_colors,
            reviewers,
        })
    }

    pub(super) fn can_wait_to_merge(&self) -> bool {
        self.can_write
            && self.status.state == PullRequestState::Open
            && !self.snapshot.is_draft
            && self.node.is_in_merge_queue != Some(true)
            && !self.merge_methods.is_empty()
    }

    pub(super) fn behind_by(&self) -> Option<u32> {
        let base = self.node.base_ref.as_ref()?;
        base.compare.as_ref().map(|compare| compare.behind_by)
    }

    pub(super) fn unresolved_threads(&self) -> Option<u32> {
        let threads = self.node.review_threads.as_ref()?;
        let open = threads.nodes.iter().filter(|thread| !thread.is_resolved);
        Some(u32::try_from(open.count()).unwrap_or(u32::MAX))
    }

    pub(super) fn immediately_mergeable(&self) -> bool {
        matches!(
            self.node.merge_state_status.as_deref(),
            Some("CLEAN" | "HAS_HOOKS" | "UNSTABLE")
        )
    }
}

impl Forge {
    pub(in crate::forge) async fn apply_change(
        &self,
        repo: &Repository,
        pull: &PullRequest,
        change: PullChange,
        options: MergeOptions,
    ) -> Result<Option<PullRequestPanelActionResult>, Error> {
        let number = pull.status.number;
        let id = pull.node.id.as_deref().ok_or(Error::Invalid)?;
        let permissions = pull.permissions()?;
        match change {
            PullChange::RunAction(input) => {
                return self.run_action(repo, pull, input, options).await;
            }
            PullChange::Update(input) => self.update_pull(repo, pull, input, &permissions).await?,
            PullChange::Comment(input) => {
                if !valid_text(&input.body, 65536) {
                    return Err(Error::Invalid);
                }
                if input.state.is_some() && !permissions.can_edit {
                    return Err(Error::Forbidden);
                }
                self.comment_on_pull_request(repo, id, false, &input.body)
                    .await?;
                if let Some(state) = input.state {
                    let latest = self.action_detail(repo, number).await?;
                    if latest.head_sha() != pull.head_sha() {
                        return Err(Error::Invalid);
                    }
                    return self.change_state(repo, &latest, state).await.map(Some);
                }
            }
            PullChange::SubmitReview(input) => {
                self.submit_review(repo, pull, input, &permissions).await?
            }
            PullChange::ReplyToThread(input) => {
                if !valid_text(&input.body, 65536) {
                    return Err(Error::Invalid);
                }
                let subject = self
                    .pull_request_response_subject(repo, number, Some(&input.thread_id))
                    .await?;
                self.comment_on_pull_request(repo, &subject, true, &input.body)
                    .await?;
            }
            PullChange::SetThreadResolution(input) => {
                if !permissions.can_resolve {
                    return Err(Error::Forbidden);
                }
                let subject = self
                    .pull_request_response_subject(repo, number, Some(&input.thread_id))
                    .await?;
                self.set_pull_request_review_resolution(repo, &subject, input.resolved)
                    .await?;
            }
            PullChange::SetReaction(input) => self.set_reaction(repo, id, true, input).await?,
            PullChange::RequestReviewers(input) => {
                if !permissions.can_request_reviewers {
                    return Err(Error::Forbidden);
                }
                if input.reviewers.is_empty() || !valid_names(&input.reviewers, 25) {
                    return Err(Error::Invalid);
                }
                self.request_pull_request_reviewers(
                    repo,
                    number,
                    &input.reviewers,
                    input.requested,
                )
                .await?;
            }
            PullChange::SetLabels(input) => {
                if !permissions.can_label {
                    return Err(Error::Forbidden);
                }
                if input.labels.is_empty() || !valid_names(&input.labels, 25) {
                    return Err(Error::Invalid);
                }
                if input.applied {
                    self.add_pull_request_labels(repo, number, &input.labels)
                        .await?;
                } else {
                    for label in input.labels {
                        self.remove_pull_request_label(repo, number, &label).await?;
                    }
                }
            }
            PullChange::SetFilesViewed(input) => self.set_viewed(repo, id, input).await?,
        }
        Ok(None)
    }

    async fn submit_review(
        &self,
        repo: &Repository,
        pull: &PullRequest,
        input: s1_protocol::review::SubmitReview,
        permissions: &ReviewPermissions,
    ) -> Result<(), Error> {
        let number = pull.status.number;
        if input.verdict != PullRequestReviewVerdict::Comment && !permissions.can_approve {
            return Err(Error::Forbidden);
        }
        self.submit_pull_request_review(
            repo,
            number,
            ReviewPullRequestInput {
                target: Default::default(),
                verdict: input.verdict,
                expected_head_sha: pull.head_sha().map(str::to_owned),
                body: Some(input.body),
                comments: Some(input.comments),
            },
        )
        .await
    }

    async fn update_pull(
        &self,
        repo: &Repository,
        pull: &PullRequest,
        input: PullRequestUpdate,
        permissions: &ReviewPermissions,
    ) -> Result<(), Error> {
        let words = input.title.is_some() || input.body.is_some();
        if (!words && input.maintainer_can_modify.is_none())
            || input.title.as_deref().is_some_and(|t| !valid_text(t, 1024))
            || input
                .body
                .as_ref()
                .is_some_and(|s| s.chars().count() > 65536)
        {
            return Err(Error::Invalid);
        }
        if (words && !permissions.can_edit)
            || (input.maintainer_can_modify.is_some() && !permissions.can_edit_maintainers)
        {
            return Err(Error::Forbidden);
        }
        self.edit_pull_request(
            repo,
            pull.status.number,
            input.title.as_deref(),
            input.body.as_deref(),
            None,
            input.maintainer_can_modify,
        )
        .await
    }

    async fn change_state(
        &self,
        repo: &Repository,
        pull: &PullRequest,
        state: PullRequestUpdateState,
    ) -> Result<PullRequestPanelActionResult, Error> {
        if pull.status.state == PullRequestState::Merged
            || pull.node.viewer_can_update != Some(true)
        {
            return Err(Error::Forbidden);
        }
        self.edit_pull_request(repo, pull.status.number, None, None, Some(state), None)
            .await?;
        let state = match state {
            PullRequestUpdateState::Open => PullRequestState::Open,
            PullRequestUpdateState::Closed => PullRequestState::Closed,
        };
        Ok(PullRequestPanelActionResult {
            state,
            is_draft: pull.snapshot.is_draft,
        })
    }

    async fn run_action(
        &self,
        repo: &Repository,
        pull: &PullRequest,
        input: RunAction,
        mut options: MergeOptions,
    ) -> Result<Option<PullRequestPanelActionResult>, Error> {
        let number = pull.status.number;
        let id = pull.node.id.as_deref().ok_or(Error::Invalid)?;
        let result = match input.action {
            ReviewAction::Merge | ReviewAction::EnableAutoMerge => {
                options.auto = input.action == ReviewAction::EnableAutoMerge;
                options.method = input.merge_method;
                options.expected_version = input.expected_version;
                self.merge_pull_request(
                    repo,
                    number,
                    pull.head_sha().ok_or(Error::Invalid)?,
                    options,
                )
                .await?
            }
            ReviewAction::DisableAutoMerge => {
                if !pull.can_write {
                    return Err(Error::Forbidden);
                }
                let (op, query) = if pull.node.is_in_merge_queue == Some(true) {
                    (
                        "DequeuePullRequest",
                        "mutation DequeuePullRequest($id:ID!){dequeuePullRequest(input:{id:$id}){clientMutationId}}",
                    )
                } else {
                    (
                        "DisablePullRequestAutoMerge",
                        "mutation DisablePullRequestAutoMerge($id:ID!){disablePullRequestAutoMerge(input:{pullRequestId:$id}){clientMutationId}}",
                    )
                };
                self.review_mutation(repo, op, query, json!({"id":id}))
                    .await?;
                return Ok(None);
            }
            ReviewAction::Ready => self.mark_pull_request_ready(repo, number, None).await?,
            ReviewAction::Draft => {
                if pull.node.viewer_can_update != Some(true)
                    || pull.status.state != PullRequestState::Open
                {
                    return Err(Error::Forbidden);
                }
                self.draft_pull_request(repo, number).await?;
                PullRequestPanelActionResult {
                    state: PullRequestState::Open,
                    is_draft: true,
                }
            }
            ReviewAction::Close => {
                self.change_state(repo, pull, PullRequestUpdateState::Closed)
                    .await?
            }
            ReviewAction::Reopen => {
                self.change_state(repo, pull, PullRequestUpdateState::Open)
                    .await?
            }
            ReviewAction::DeleteBranch => {
                self.delete_source_branch(repo, pull).await?;
                return Ok(None);
            }
        };
        Ok(Some(result))
    }

    pub(crate) async fn delete_merged_branch(
        &self,
        repo: &Repository,
        number: std::num::NonZeroU32,
    ) -> Result<(), Error> {
        let pull = self.action_detail(repo, number).await?;
        self.delete_source_branch(repo, &pull).await
    }

    async fn delete_source_branch(
        &self,
        repo: &Repository,
        pull: &PullRequest,
    ) -> Result<(), Error> {
        let node = &pull.node;
        let source = node.head_repository.as_ref().ok_or(Error::Invalid)?;
        let default = source.default_branch_ref.as_ref().ok_or(Error::Invalid)?;
        if !pull.permissions()?.can_delete_branch
            || node.head_ref_name == node.base_ref_name
            || node.head_ref_name == default.name
        {
            return Err(Error::Forbidden);
        }
        let sha = pull.head_sha().ok_or(Error::Invalid)?;
        if node
            .head_ref
            .as_ref()
            .and_then(|r| r.target.as_ref())
            .is_none_or(|t| t.oid != sha)
        {
            return Err(Error::Invalid);
        }
        let id = source.id.as_deref().ok_or(Error::Invalid)?;
        let input = json!({"repositoryId":id,"refUpdates":[{"name":format!("refs/heads/{}",node.head_ref_name),"beforeOid":sha,"afterOid":"0".repeat(40)}]});
        self.review_mutation(repo,"DeletePullRequestBranch","mutation DeletePullRequestBranch($input:UpdateRefsInput!){updateRefs(input:$input){clientMutationId}}",json!({"input":input})).await
    }
}
