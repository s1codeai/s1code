use std::num::NonZeroU32;

use reqwest::Method;
use s1_protocol::pull_request::tools::PullRequestUpdateState;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Error, Forge, GraphQlRequest, Priority, Repository, RestRequest};

pub(crate) struct NewPullRequest<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub head_owner: &'a str,
    pub head_branch: &'a str,
    pub base_branch: &'a str,
    pub draft: bool,
}

#[derive(Deserialize)]
struct Branch {
    #[serde(rename = "ref")]
    name: String,
}

#[derive(Deserialize)]
pub(crate) struct OpenPullRequest {
    pub number: NonZeroU32,
    pub title: String,
    base: Branch,
    head: Branch,
}

impl OpenPullRequest {
    pub(crate) fn base_branch(&self) -> &str {
        &self.base.name
    }

    pub(crate) fn head_branch(&self) -> &str {
        &self.head.name
    }
}

impl Forge {
    pub(crate) async fn open_pull_request_for_head(
        &self,
        repo: &Repository,
        owner: &str,
        branch: &str,
    ) -> Result<Option<OpenPullRequest>, Error> {
        let selector = format!("{owner}:{branch}");
        let path = ["repos", &repo.owner, &repo.name, "pulls"];
        let answer = self
            .rest(
                &repo.host,
                RestRequest {
                    query: &[("state", "open"), ("head", &selector), ("per_page", "1")],
                    ..RestRequest::get(&path)
                },
            )
            .await?;
        let entries: Vec<OpenPullRequest> =
            serde_json::from_slice(&answer).map_err(|_| Error::Unreachable)?;
        Ok(entries
            .into_iter()
            .find(|entry| entry.head_branch() == branch))
    }

    pub(crate) async fn create_pull_request(
        &self,
        repo: &Repository,
        request: NewPullRequest<'_>,
    ) -> Result<OpenPullRequest, Error> {
        let answer = self
            .rest(
                &repo.host,
                RestRequest {
                    method: Method::POST,
                    path: &["repos", &repo.owner, &repo.name, "pulls"],
                    query: &[],
                    body: Some(&json!({
                        "title": request.title,
                        "body": request.body,
                        "head": format!("{}:{}", request.head_owner, request.head_branch),
                        "base": request.base_branch,
                        "draft": request.draft,
                    })),
                    priority: Priority::Interactive,
                },
            )
            .await?;
        serde_json::from_slice(&answer).map_err(|_| Error::Unreachable)
    }

    pub(crate) async fn close_pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
    ) -> Result<(), Error> {
        self.edit_pull_request(
            repo,
            number,
            None,
            None,
            Some(PullRequestUpdateState::Closed),
        )
        .await
    }

    pub(crate) async fn edit_pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        title: Option<&str>,
        body: Option<&str>,
        state: Option<PullRequestUpdateState>,
    ) -> Result<(), Error> {
        let fields: serde_json::Map<String, Value> = [
            ("title", title),
            ("body", body),
            ("state", state.map(|state| state.as_str())),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key.into(), json!(value))))
        .collect();
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::PATCH,
                path: &[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "pulls",
                    &number.to_string(),
                ],
                query: &[],
                body: Some(&Value::Object(fields)),
                priority: Priority::Interactive,
            },
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn add_pull_request_labels(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        labels: &[String],
    ) -> Result<(), Error> {
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::POST,
                path: &[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "issues",
                    &number.to_string(),
                    "labels",
                ],
                query: &[],
                body: Some(&json!({ "labels": labels })),
                priority: Priority::Interactive,
            },
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn remove_pull_request_label(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        label: &str,
    ) -> Result<(), Error> {
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::DELETE,
                path: &[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "issues",
                    &number.to_string(),
                    "labels",
                    label,
                ],
                query: &[],
                body: None,
                priority: Priority::Interactive,
            },
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn request_pull_request_reviewers(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        reviewers: &[String],
    ) -> Result<(), Error> {
        let mut users = Vec::new();
        let mut teams = Vec::new();
        for reviewer in reviewers {
            match reviewer.split_once('/') {
                Some((owner, team))
                    if owner.eq_ignore_ascii_case(&repo.owner) && !team.is_empty() =>
                {
                    teams.push(team)
                }
                Some(_) => return Err(Error::Invalid),
                None => users.push(reviewer.as_str()),
            }
        }
        self.rest(
            &repo.host,
            RestRequest {
                method: Method::POST,
                path: &[
                    "repos",
                    &repo.owner,
                    &repo.name,
                    "pulls",
                    &number.to_string(),
                    "requested_reviewers",
                ],
                query: &[],
                body: Some(&json!({ "reviewers": users, "team_reviewers": teams })),
                priority: Priority::Interactive,
            },
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn draft_pull_request(
        &self,
        repo: &Repository,
        number: NonZeroU32,
    ) -> Result<(), Error> {
        let pull = self.action_detail(repo, number).await?;
        if pull.snapshot.is_draft {
            return Ok(());
        }
        let id = pull.node.id.ok_or(Error::Invalid)?;
        let _: serde_json::Value = self.graphql(&repo.host, Priority::Interactive, &GraphQlRequest {
            query: "mutation ConvertPullRequestToDraft($id: ID!) { convertPullRequestToDraft(input: {pullRequestId: $id}) { pullRequest { id } } }",
            operation_name: "ConvertPullRequestToDraft",
            variables: json!({ "id": id }),
        }).await?;
        Ok(())
    }
}
