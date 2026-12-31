use std::path::Path;

use s1_protocol::issue::tools::{IssueTargetInput, IssueToolIdentity};
use s1_protocol::issue::{
    IssueCommentsPage, IssueCommentsRequest, IssueCommentsTarget, IssueDetail,
    LinkThreadIssueParams, SetThreadIssueStateParams, ThreadIssueKey, ThreadIssueLink,
    ThreadIssueLinkSource, ThreadIssueRef,
};
use s1_protocol::{ErrorCode, ProjectId, RpcError, ThreadId};

use crate::engine::Engine;
use crate::forge::Error;
use crate::forge::issues::{IssueLocation, IssueMetadata, SetStateError};
use crate::forge::pull_requests::{Repository, timestamp};
use crate::store::StoreError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum IssueError {
    #[error(transparent)]
    Forge(#[from] Error),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    State(#[from] SetStateError),
    #[error("This is not a recognised GitHub issue URL.")]
    InvalidUrl,
    #[error("Pass either url or key.")]
    MissingTarget,
    #[error("Use a GitHub issue number as the key.")]
    InvalidKey,
    #[error("The project was not found or has no GitHub issue tracker for that repository.")]
    MissingTracker,
    #[error("The issue is outside the project's repositories and is read-only.")]
    ReadOnly,
    #[error("This issue is not linked to the thread.")]
    NotLinked,
    #[error("The thread is archived.")]
    Archived,
}

impl From<IssueError> for RpcError {
    fn from(error: IssueError) -> Self {
        let detail = |code, reason| RpcError::new(code).with("reason", reason);
        match error {
            IssueError::Forge(error) | IssueError::State(SetStateError::Forge(error)) => {
                error.rpc("issue")
            }
            IssueError::Store(error) => Self::internal(error),
            IssueError::State(SetStateError::UnknownState(_)) => {
                detail(ErrorCode::InvalidParams, "issue_state")
            }
            IssueError::State(SetStateError::ClosedReason) => {
                detail(ErrorCode::InvalidParams, "issue_closed_reason")
            }
            IssueError::InvalidUrl | IssueError::MissingTarget | IssueError::InvalidKey => {
                detail(ErrorCode::InvalidParams, "issue_reference")
            }
            IssueError::MissingTracker => detail(ErrorCode::NotFound, "issue_tracker"),
            IssueError::NotLinked => detail(ErrorCode::NotFound, "issue_link"),
            IssueError::ReadOnly => detail(ErrorCode::InvalidParams, "issue_read_only"),
            IssueError::Archived => detail(ErrorCode::InvalidParams, "archived"),
        }
    }
}

pub(crate) struct ResolvedIssue {
    pub project_id: ProjectId,
    pub location: IssueLocation,
    pub url: Option<String>,
    pub writable: bool,
}

impl ResolvedIssue {
    pub fn require_writable(&self) -> Result<(), IssueError> {
        self.writable.then_some(()).ok_or(IssueError::ReadOnly)
    }

    pub fn identity(&self) -> IssueToolIdentity {
        IssueToolIdentity {
            project_id: self.project_id.clone(),
            key: self.location.key(),
            url: self.url.clone(),
        }
    }

    pub fn checked_url(&self, url: &str) -> Result<String, IssueError> {
        let found = IssueLocation::parse(url).ok_or(Error::Invalid)?;
        if found.key().matches(&self.location.key()) {
            Ok(url.trim().to_owned())
        } else {
            Err(Error::Invalid.into())
        }
    }
}

fn same_repo(left: &Repository, right: &Repository) -> bool {
    left.host == right.host
        && left.owner.eq_ignore_ascii_case(&right.owner)
        && left.name.eq_ignore_ascii_case(&right.name)
}

impl Engine {
    async fn project_issue_repository(
        &self,
        id: &ProjectId,
    ) -> Result<Option<Repository>, IssueError> {
        let project = match self.store().project(id) {
            Ok(project) => project,
            Err(StoreError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if project.is_scratch() {
            return Ok(None);
        }
        Ok(self
            .git_at(Path::new(&project.workspace_root))
            .github_repository()
            .await)
    }

    pub(crate) async fn issue_scopes(&self, id: &ProjectId) -> Result<Vec<Repository>, IssueError> {
        let repo = self
            .project_issue_repository(id)
            .await?
            .ok_or(IssueError::MissingTracker)?;
        let parent = self.forge().issue_parent(&repo).await?;
        let mut scopes = vec![repo];
        if let Some(parent) = parent.filter(|parent| !same_repo(parent, &scopes[0])) {
            scopes.push(parent);
        }
        Ok(scopes)
    }

    async fn issue_url_project(
        &self,
        wanted: &Repository,
        preferred: &ProjectId,
    ) -> Result<(ProjectId, bool), IssueError> {
        let mut projects = self.store().projects()?;
        projects.sort_by_key(|project| project.project_id != *preferred);
        let mut candidates = Vec::new();
        for project in projects.into_iter().filter(|project| !project.is_scratch()) {
            let git = self.git_at(Path::new(&project.workspace_root));
            let Some(repo) = git
                .github_repository()
                .await
                .filter(|repo| repo.host == wanted.host)
            else {
                continue;
            };
            if same_repo(&repo, wanted) {
                return Ok((project.project_id, true));
            }
            candidates.push((project.project_id, repo));
        }
        for (project, repo) in &candidates {
            let parent = match self.forge().issue_parent(repo).await {
                Ok(parent) => parent,
                Err(Error::NotFound) => None,
                Err(error) => return Err(error.into()),
            };
            if parent
                .as_ref()
                .is_some_and(|parent| same_repo(parent, wanted))
            {
                return Ok((project.clone(), true));
            }
        }
        let (project, _) = candidates
            .into_iter()
            .next()
            .ok_or(IssueError::MissingTracker)?;
        Ok((project, false))
    }

    pub(crate) async fn resolve_issue(
        &self,
        input: IssueTargetInput,
        fallback: &ProjectId,
    ) -> Result<ResolvedIssue, IssueError> {
        let preferred = input.project_id.as_ref().unwrap_or(fallback);
        if let Some(url) = input.url {
            let location = IssueLocation::parse(&url).ok_or(IssueError::InvalidUrl)?;
            let (project_id, writable) = self.issue_url_project(&location.repo, preferred).await?;
            return Ok(ResolvedIssue {
                project_id,
                location,
                url: Some(url.trim().to_owned()),
                writable,
            });
        }
        let key = input.key.ok_or(IssueError::MissingTarget)?;
        let repo = self
            .project_issue_repository(preferred)
            .await?
            .ok_or(IssueError::MissingTracker)?;
        let location = IssueLocation::new(repo, key.trim()).ok_or(IssueError::InvalidKey)?;
        Ok(ResolvedIssue {
            project_id: preferred.clone(),
            location,
            url: None,
            writable: true,
        })
    }

    pub(crate) async fn link_issue(
        &self,
        thread: &ThreadId,
        target: &mut ResolvedIssue,
        source: ThreadIssueLinkSource,
    ) -> Result<bool, IssueError> {
        let IssueMetadata { number, title, url } =
            self.forge().issue_metadata(&target.location).await?;
        let url = target.checked_url(&url)?;
        if number != target.location.number {
            return Err(Error::Invalid.into());
        }
        let link = ThreadIssueLink {
            key: target.location.key(),
            project_id: target.project_id.clone(),
            url: target.url.clone().unwrap_or(url),
            source,
            linked_at: timestamp(self.clock().now_ms()),
            display_key: format!("#{number}"),
            title,
        };
        target.url = Some(link.url.clone());
        let (result, changed) = self.store().update_issues(thread, |thread| {
            if thread.archived {
                return Err(IssueError::Archived);
            }
            if thread
                .issues
                .iter()
                .any(|existing| existing.key.matches(&link.key))
            {
                return Ok(true);
            }
            thread.issues.push(link);
            Ok(false)
        })?;
        if let Some(thread) = changed {
            self.hub().thread_upserted(&thread);
        }
        result
    }

    pub(crate) fn unlink_issue(
        &self,
        thread: &ThreadId,
        key: &ThreadIssueKey,
    ) -> Result<Option<String>, IssueError> {
        let (result, changed) = self.store().update_issues(thread, |thread| {
            if thread.archived {
                return Err(IssueError::Archived);
            }
            let index = thread
                .issues
                .iter()
                .position(|existing| existing.key.matches(key));
            Ok(index.map(|index| thread.issues.remove(index).url))
        })?;
        if let Some(thread) = changed {
            self.hub().thread_upserted(&thread);
        }
        result
    }

    pub(crate) async fn link_thread_issue(
        &self,
        params: LinkThreadIssueParams,
    ) -> Result<(), IssueError> {
        let thread = self.store().thread(&params.thread_id)?;
        if thread.archived {
            return Err(IssueError::Archived);
        }
        let mut target = self
            .resolve_issue(
                IssueTargetInput {
                    url: Some(params.url),
                    ..Default::default()
                },
                &thread.project_id,
            )
            .await?;
        if !target.writable && target.project_id != thread.project_id {
            return Err(IssueError::MissingTracker);
        }
        self.link_issue(
            &thread.thread_id,
            &mut target,
            ThreadIssueLinkSource::Manual,
        )
        .await?;
        Ok(())
    }

    async fn linked_issue(
        &self,
        target: &ThreadIssueRef,
        writing: bool,
    ) -> Result<ResolvedIssue, IssueError> {
        let thread = self.store().thread(&target.thread_id)?;
        if writing && thread.archived {
            return Err(IssueError::Archived);
        }
        let link = thread
            .issues
            .into_iter()
            .find(|link| link.key.matches(&target.key))
            .ok_or(IssueError::NotLinked)?;
        self.resolve_issue(
            IssueTargetInput {
                url: Some(link.url),
                project_id: Some(link.project_id),
                key: None,
            },
            &thread.project_id,
        )
        .await
    }

    pub(crate) async fn thread_issue_detail(
        &self,
        target: ThreadIssueRef,
    ) -> Result<Box<IssueDetail>, IssueError> {
        let issue = self.linked_issue(&target, false).await?;
        let (url, mut detail) = self.forge().issue_detail(&issue.location).await?;
        issue.checked_url(&url)?;
        detail.can_set_state &= issue.writable;
        Ok(Box::new(detail))
    }

    pub(crate) async fn issue_comments(
        &self,
        request: IssueCommentsRequest,
    ) -> Result<IssueCommentsPage, RpcError> {
        if request.cursor.trim().is_empty() || request.cursor.len() > 4096 {
            return Err(ErrorCode::InvalidParams.into());
        }
        let location = match request.target {
            IssueCommentsTarget::Thread(target) => {
                self.linked_issue(&target, false).await?.location
            }
            IssueCommentsTarget::Project(target) => IssueLocation {
                repo: self.forge_list_repository(&target).await?,
                number: target.number,
            },
        };
        self.forge()
            .issue_comments(&location, &request.cursor)
            .await
            .map_err(|error| error.rpc("issue"))
    }

    pub(crate) async fn set_thread_issue_state(
        &self,
        params: SetThreadIssueStateParams,
    ) -> Result<(), IssueError> {
        let issue = self.linked_issue(&params.target, true).await?;
        issue.require_writable()?;
        self.forge()
            .set_issue_state(&issue.location, params.state.trim())
            .await?;
        Ok(())
    }
}
