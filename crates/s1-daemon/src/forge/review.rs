use reqwest::Method;
use s1_protocol::forge_list::{ForgeListKind, ForgeListTarget};
use s1_protocol::review::*;
use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};

use super::issues::IssueLocation;
use super::pull_requests::{MergeOptions, Repository};
use super::{Error, Forge, GraphQlRequest, Priority, RestRequest};
use crate::engine::Engine;

mod candidates;
mod files;
mod guide;
pub(super) mod reactions;
mod timeline;

pub(crate) use candidates::Candidates;
pub(super) use candidates::Label;

pub(super) fn labels(
    rows: impl Iterator<Item = Label>,
) -> (Vec<String>, std::collections::BTreeMap<String, String>) {
    let mut colors = std::collections::BTreeMap::new();
    let names = rows
        .map(|label| {
            if let Some(color) = label.color {
                colors.insert(label.name.clone(), color);
            }
            label.name
        })
        .collect();
    (names, colors)
}

pub(crate) enum PullChange {
    RunAction(RunAction),
    Update(PullRequestUpdate),
    Comment(PullRequestComment),
    SubmitReview(SubmitReview),
    ReplyToThread(ThreadReply),
    SetThreadResolution(ThreadResolution),
    SetReaction(SetReaction),
    RequestReviewers(RequestReviewers),
    SetLabels(SetLabels),
    SetFilesViewed(SetFilesViewed),
}

pub(crate) enum IssueChange {
    Comment(IssueCommentInput),
    Update(IssueUpdate),
    SetState(IssueSetState),
    SetReaction(SetReaction),
}

pub(super) fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max
}

pub(super) fn valid_names(values: &[String], limit: usize) -> bool {
    values.len() <= limit && values.iter().all(|name| valid_text(name, 256))
}

fn failure(error: Error) -> RpcError {
    error.rpc("review")
}

impl Engine {
    pub(crate) async fn review_threads(
        &self,
        target: ForgeListTarget,
        kind: ForgeListKind,
    ) -> Result<ForgeLinkedThreads, RpcError> {
        self.forge_list_repository(&target).await?;
        let threads = self.store().threads()?;
        let threads = s1_client_core::forge_list::all_linked_threads(threads.iter(), target, kind)
            .into_iter()
            .map(|(t, url)| ForgeLinkedThread {
                thread_id: t.thread_id.clone(),
                project_id: t.project_id.clone(),
                title: t.title.clone(),
                archived: t.archived,
                url,
            })
            .collect();
        Ok(ForgeLinkedThreads { threads })
    }

    pub(crate) async fn write_pull<T>(
        &self,
        input: PullRequestWrite<T>,
        change: fn(T) -> PullChange,
    ) -> Result<(), RpcError> {
        let target = input.target;
        let _write = self
            .reserve_pull_request(&target.host, &target.repository, target.number)
            .await;
        let repo = self.forge_list_repository(&target).await?;
        let forge = self.forge();
        let number = target.number;
        let expected = input.expected_head_sha;
        if !valid_text(&expected, 64) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let pull = forge.action_detail(&repo, number).await.map_err(failure)?;
        if pull.head_sha() != Some(&expected) {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "head_changed"));
        }
        let git = self.settings().git;
        let options = MergeOptions {
            default_method: git
                .project_default_merge_method(&target.project_id)
                .method(),
            remove_agent_credits: git.project_removes_agent_credits(&target.project_id),
            ..Default::default()
        };
        let result = Box::pin(forge.apply_change(&repo, &pull, change(input.change), options))
            .await
            .map_err(failure)?;
        self.invalidate_branch_pull_request(&repo, &pull.snapshot.head_branch);
        if let Some(result) = result {
            self.publish_pull_request_action(&repo.identity(number).key, result, None);
        }
        Ok(())
    }

    pub(crate) async fn write_issue<T>(
        &self,
        input: IssueWrite<T>,
        change: fn(T) -> IssueChange,
    ) -> Result<(), RpcError> {
        let location = IssueLocation {
            repo: self.forge_list_repository(&input.target).await?,
            number: input.target.number,
        };
        let forge = self.forge();
        match change(input.change) {
            IssueChange::Comment(input) => {
                if !valid_text(&input.body, 65536) {
                    return Err(ErrorCode::InvalidParams.into());
                }
                forge
                    .comment_on_issue(&location, &input.body)
                    .await
                    .map_err(failure)
            }
            IssueChange::Update(input) => {
                forge.update_issue(&location, input).await.map_err(failure)
            }
            IssueChange::SetState(input) => forge
                .set_issue_state(&location, input.state.trim())
                .await
                .map_err(crate::issues::IssueError::from)
                .map_err(Into::into),
            IssueChange::SetReaction(input) => {
                let id = forge.issue_id(&location).await.map_err(failure)?;
                forge
                    .set_reaction(&location.repo, &id, false, input)
                    .await
                    .map_err(failure)
            }
        }
    }
}

impl Forge {
    async fn update_issue(
        &self,
        location: &IssueLocation,
        input: IssueUpdate,
    ) -> Result<(), Error> {
        let repo = &location.repo;
        if input.title.as_ref().is_some_and(|s| !valid_text(s, 1024))
            || input
                .body
                .as_ref()
                .is_some_and(|s| s.chars().count() > 65536)
            || input.labels.as_ref().is_some_and(|v| !valid_names(v, 50))
            || input
                .assignees
                .as_ref()
                .is_some_and(|v| !valid_names(v, 25))
        {
            return Err(Error::Invalid);
        }
        let mut body = serde_json::to_value(&input).map_err(|_| Error::Invalid)?;
        let fields = body.as_object_mut().ok_or(Error::Invalid)?;
        fields.retain(|_, v| !v.is_null());
        if fields.is_empty() {
            return Err(Error::Invalid);
        }
        self.issue_id(location).await?;
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::PATCH,
                body: Some(&body),
                ..RestRequest::get(&[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "issues",
                    &location.number.to_string(),
                ])
            },
        )
        .await?;
        Ok(())
    }

    pub(super) async fn review_query<T: serde::de::DeserializeOwned>(
        &self,
        repo: &Repository,
        operation_name: &str,
        query: &str,
        variables: Value,
    ) -> Result<T, Error> {
        self.graphql(
            &repo.host,
            Priority::Interactive,
            &GraphQlRequest {
                query,
                operation_name,
                variables,
            },
        )
        .await
    }

    pub(super) async fn review_mutation(
        &self,
        repo: &Repository,
        operation: &str,
        query: &str,
        variables: Value,
    ) -> Result<(), Error> {
        let result: Value = self.review_query(repo, operation, query, variables).await?;
        if !result
            .as_object()
            .is_some_and(|v| v.values().any(Value::is_object))
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

fn variables(repo: &Repository, target: &ForgeListTarget) -> Value {
    json!({"owner":repo.owner,"name":repo.name,"number":target.number})
}
