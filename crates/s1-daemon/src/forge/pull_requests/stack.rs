use std::collections::HashSet;
use std::num::NonZeroU32;
use std::time::Duration;

use reqwest::Method;
use s1_protocol::pull_request::{
    PullRequestMergeMethod, PullRequestStack, PullRequestStackHead, PullRequestStackLayer,
    PullRequestState,
};
use serde::Deserialize;
use serde_json::json;

use super::{Error, Forge, GraphQlRequest, Priority, Repository, RestRequest, Url};

#[derive(Debug, thiserror::Error)]
pub(crate) enum StackError {
    #[error(transparent)]
    Forge(#[from] Error),
    #[error("The stack changed. Refresh it before trying again.")]
    Changed,
    #[error("This operation is not supported for this stack.")]
    Unsupported,
    #[error("You cannot update every branch in this stack.")]
    Permission,
    #[error("GitHub refused the stack merge.")]
    Rejected,
    #[error("The stack merge is still running on GitHub. Check its status before retrying.")]
    Pending,
    #[error("PR #{number} conflicts with the layer below it. {completed} layers were rebased.")]
    Conflict { number: NonZeroU32, completed: u32 },
    #[error("Stack rebase stopped at PR #{number}. {completed} layers were rebased.")]
    Git { number: NonZeroU32, completed: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StackScope {
    Rebase,
    Merge,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StackId {
    Number(u64),
    String(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Branch {
    Ref(String),
    Object {
        #[serde(rename = "ref")]
        name: String,
    },
}

#[derive(Deserialize)]
struct RawStack {
    id: Option<StackId>,
    node_id: Option<String>,
    number: NonZeroU32,
    url: String,
    html_url: Option<String>,
    base: Branch,
    pull_requests: Vec<RawLayer>,
}

#[derive(Deserialize)]
struct RawLayer {
    number: NonZeroU32,
    title: Option<String>,
    draft: Option<bool>,
    state: String,
    merged_at: Option<String>,
    head: RawHead,
}

#[derive(Deserialize)]
struct RawHead {
    #[serde(rename = "ref")]
    branch: String,
    sha: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BranchRepository {
    name_with_owner: String,
    viewer_permission: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BranchAccess {
    head_repository: Option<BranchRepository>,
    maintainer_can_modify: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccessRepository {
    pull_request: Option<BranchAccess>,
}

#[derive(Deserialize)]
struct AccessAnswer {
    repository: Option<AccessRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum MergeStatus {
    Pending,
    Merged,
    Enqueued,
    Failed,
}

#[derive(Deserialize)]
struct MergeAnswer {
    status: MergeStatus,
    details: MergeDetails,
}

#[derive(Deserialize)]
struct MergeDetails {
    uuid: Option<String>,
}

const BRANCH_ACCESS: &str =
    "query PullRequestBranchAccess($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      maintainerCanModify
      headRepository { nameWithOwner viewerPermission }
    }
  }
}";

#[derive(Deserialize)]
struct Neighbors {
    current: Option<super::Node>,
    parents: super::Nodes<super::Node>,
    children: super::Nodes<super::Node>,
}

#[derive(Deserialize)]
struct NeighborsAnswer {
    repository: Option<Neighbors>,
}

impl Forge {
    pub(crate) async fn stack_neighbors(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        base: &str,
        head: &str,
    ) -> Result<Vec<s1_protocol::pull_request::ThreadPullRequestLink>, Error> {
        let query = "query PullRequestNeighbors($owner:String!, $name:String!, $number:Int!, $base:String!, $head:String!) {
            repository(owner:$owner, name:$name) {
                current: pullRequest(number:$number) { ...Layer }
                parents: pullRequests(first:2, states:[OPEN], headRefName:$base) { nodes { ...Layer } }
                children: pullRequests(first:100, states:[OPEN], baseRefName:$head) {
                    pageInfo { hasNextPage } nodes { ...Layer }
                }
            }
        }
        fragment Layer on PullRequest { number title url state isDraft baseRefName headRefName isCrossRepository }";
        let answer: NeighborsAnswer = self.graphql(&repo.host, Priority::Interactive, &GraphQlRequest {
            query, operation_name: "PullRequestNeighbors",
            variables: json!({"owner": repo.owner, "name": repo.name, "number": number, "base":base, "head":head}),
        }).await?;
        let neighbors = answer.repository.ok_or(Error::NotFound)?;
        let current = neighbors.current.ok_or(Error::NotFound)?;
        if current.base_ref_name != base
            || current.head_ref_name != head
            || current.number != number
            || neighbors.children.has_more()
        {
            return Err(Error::Invalid);
        }
        if current.is_cross_repository == Some(true) {
            return Ok(Vec::new());
        }
        let mut links = Vec::new();
        for node in std::iter::once(current)
            .chain(neighbors.parents.nodes)
            .chain(neighbors.children.nodes)
        {
            if node.is_cross_repository != Some(true) {
                links.push(node.status(repo).branch_link().ok_or(Error::Invalid)?);
            }
        }
        Ok(links)
    }

    pub(crate) async fn native_stack(
        &self,
        repo: &Repository,
        number: NonZeroU32,
    ) -> Result<Option<PullRequestStack>, Error> {
        let number_text = number.to_string();
        let bytes = match self
            .rest(
                &repo.host,
                RestRequest {
                    query: &[("pull_request", &number_text)],
                    ..RestRequest::get(&["repos", &repo.owner, &repo.name, "stacks"])
                },
            )
            .await
        {
            Ok(bytes) => bytes,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut matches = serde_json::from_slice::<Vec<RawStack>>(&bytes)
            .map_err(|_| Error::Invalid)?
            .into_iter()
            .filter(|stack| {
                stack
                    .pull_requests
                    .iter()
                    .any(|layer| layer.number == number)
            });
        let Some(stack) = matches.next() else {
            return Ok(None);
        };
        if matches.next().is_some() {
            return Err(Error::Invalid);
        }
        stack.decode(repo).map(Some)
    }

    pub(crate) async fn check_stack_branch_access(
        &self,
        repo: &Repository,
        layers: &[&PullRequestStackLayer],
    ) -> Result<(), StackError> {
        for layer in layers {
            let answer: AccessAnswer = self.graphql(&repo.host, Priority::Interactive, &GraphQlRequest {
                query: BRANCH_ACCESS, operation_name: "PullRequestBranchAccess",
                variables: json!({"owner": repo.owner, "name": repo.name, "number": layer.number}),
            }).await?;
            let Some(access) = answer
                .repository
                .and_then(|repository| repository.pull_request)
            else {
                return Err(StackError::Permission);
            };
            let writable = access.head_repository.is_some_and(|head| {
                head.name_with_owner
                    .eq_ignore_ascii_case(&repo.name_with_owner())
                    && (access.maintainer_can_modify
                        || matches!(
                            head.viewer_permission.as_deref(),
                            Some("WRITE" | "MAINTAIN" | "ADMIN")
                        ))
            });
            if !writable {
                return Err(StackError::Permission);
            }
        }
        Ok(())
    }

    pub(crate) async fn merge_native_stack(
        &self,
        repo: &Repository,
        number: NonZeroU32,
        stack_number: NonZeroU32,
        expected: &[PullRequestStackHead],
        method: PullRequestMergeMethod,
        confirmation: Option<(&str, &str)>,
    ) -> Result<PullRequestState, StackError> {
        let stack = self
            .native_stack(repo, number)
            .await?
            .ok_or(StackError::Changed)?;
        let layers = stack.checked_layers(number, stack_number, expected, StackScope::Merge)?;
        let top = layers.last().ok_or(StackError::Changed)?;
        let sha = top.head_sha.as_deref().ok_or(StackError::Changed)?;
        if method == PullRequestMergeMethod::FastForward {
            return Err(StackError::Unsupported);
        }
        if let Some((version, base)) = confirmation {
            if stack.base != base {
                return Err(StackError::Changed);
            }
            for layer in &layers {
                let mut pull = self.action_detail(repo, layer.number).await?;
                if pull.node.head_ref_oid != layer.head_sha {
                    return Err(StackError::Changed);
                }
                self.validate_merge(
                    repo,
                    &mut pull,
                    (layer.number == number).then_some(version),
                    method,
                )
                .await?;
            }
        }
        let number = number.to_string();
        let path = [
            "repos",
            &repo.owner,
            &repo.name,
            "pulls",
            &number,
            "merge-async",
        ];
        let body = json!({"sha": sha, "merge_method": method.as_str(), "merge_action": "default"});
        let bytes = self
            .rest(
                &repo.host,
                RestRequest {
                    method: Method::PUT,
                    body: Some(&body),
                    ..RestRequest::get(&path)
                },
            )
            .await?;
        self.wait_for_stack_merge(repo, &path, bytes).await
    }

    async fn wait_for_stack_merge(
        &self,
        repo: &Repository,
        path: &[&str],
        mut bytes: Vec<u8>,
    ) -> Result<PullRequestState, StackError> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
        let mut delay = Duration::from_secs(1);
        loop {
            let result: MergeAnswer =
                serde_json::from_slice(&bytes).map_err(|_| StackError::Pending)?;
            match result.status {
                MergeStatus::Merged => return Ok(PullRequestState::Merged),
                MergeStatus::Enqueued => return Ok(PullRequestState::Open),
                MergeStatus::Failed => return Err(StackError::Rejected),
                MergeStatus::Pending => {}
            }
            let Some(uuid) = result.details.uuid.filter(|uuid| !uuid.is_empty()) else {
                return Err(StackError::Pending);
            };
            let poll_at = tokio::time::Instant::now() + delay;
            if poll_at >= deadline {
                return Err(StackError::Pending);
            }
            tokio::time::sleep_until(poll_at).await;
            let mut poll_path = path.to_vec();
            poll_path.push(&uuid);
            bytes = self
                .rest(&repo.host, RestRequest::get(&poll_path))
                .await
                .map_err(|_| StackError::Pending)?;
            delay = (delay * 2).min(Duration::from_secs(10));
        }
    }
}

pub(crate) trait PinnedStack {
    fn checked_layers(
        &self,
        target: NonZeroU32,
        stack_number: NonZeroU32,
        expected: &[PullRequestStackHead],
        scope: StackScope,
    ) -> Result<Vec<&PullRequestStackLayer>, StackError>;
}

impl PinnedStack for PullRequestStack {
    fn checked_layers(
        &self,
        target: NonZeroU32,
        stack_number: NonZeroU32,
        expected: &[PullRequestStackHead],
        scope: StackScope,
    ) -> Result<Vec<&PullRequestStackLayer>, StackError> {
        let index = self
            .layers
            .iter()
            .position(|layer| layer.number == target)
            .ok_or(StackError::Changed)?;
        if self.number != stack_number
            || (scope == StackScope::Rebase && index + 1 != self.layers.len())
        {
            return Err(StackError::Changed);
        }
        let layers: Vec<_> = self.layers[..=index]
            .iter()
            .filter(|layer| layer.state != PullRequestState::Merged)
            .collect();
        if expected.len() != layers.len()
            || layers.iter().zip(expected).any(|(layer, head)| {
                head.number != layer.number
                    || layer.head_sha.as_deref() != Some(head.head_sha.as_str())
            })
        {
            return Err(StackError::Changed);
        }
        if layers.is_empty()
            || layers.iter().any(|layer| {
                layer.state != PullRequestState::Open
                    || (scope == StackScope::Merge && layer.is_draft != Some(false))
            })
            || (scope == StackScope::Merge && self.layers[index].state != PullRequestState::Open)
        {
            return Err(StackError::Unsupported);
        }
        Ok(layers)
    }
}

impl RawStack {
    fn decode(self, repo: &Repository) -> Result<PullRequestStack, Error> {
        let mut seen = HashSet::new();
        let layers = self
            .pull_requests
            .into_iter()
            .map(|raw| {
                if !seen.insert(raw.number) || raw.head.branch.is_empty() {
                    return Err(Error::Invalid);
                }
                let state = if raw.merged_at.is_some() {
                    PullRequestState::Merged
                } else {
                    PullRequestState::parse(&raw.state).ok_or(Error::Invalid)?
                };
                Ok(PullRequestStackLayer {
                    number: raw.number,
                    state,
                    title: raw.title,
                    is_draft: raw.draft,
                    head_branch: raw.head.branch,
                    head_sha: raw.head.sha,
                })
            })
            .collect::<Result<_, _>>()?;
        let id = match self.id {
            Some(StackId::Number(id)) => id.to_string(),
            Some(StackId::String(id)) => id,
            None => self.node_id.unwrap_or_else(|| self.number.to_string()),
        };
        let base = match self.base {
            Branch::Ref(base) | Branch::Object { name: base } => base,
        };
        let api_host = format!("api.{}", repo.host.as_str());
        let url = self
            .html_url
            .as_deref()
            .into_iter()
            .chain([self.url.as_str()])
            .find_map(|value| {
                let url = Url::parse(value).ok()?;
                (url.scheme() == "https"
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.port().is_none()
                    && url
                        .host_str()
                        .is_some_and(|host| host == repo.host.as_str() || host == api_host))
                .then(|| url.to_string())
            })
            .unwrap_or_else(|| {
                format!(
                    "https://{}/{}/stacks/{}",
                    repo.host.as_str(),
                    repo.name_with_owner(),
                    self.number
                )
            });
        Ok(PullRequestStack {
            id,
            number: self.number,
            url,
            base,
            layers,
        })
    }
}
