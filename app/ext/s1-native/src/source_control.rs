use nsh_core::prelude::*;
use s1_protocol::ops::{
    Empty, ProjectCreateNew, ProjectCreateNewParams, SourceControlDiscover,
    SourceControlLookupRepository, SourceControlPublishRepository,
};
use s1_protocol::source_control::{
    SourceControlDiscoveryFields, SourceControlDiscoveryResult, SourceControlDiscoveryStatus,
    SourceControlProviderKind, SourceControlPublishRepositoryInput, SourceControlRepositoryInfo,
    SourceControlRepositoryLookupInput,
};

use crate::codes::{
    CloneProtocol, FailureCode, RepositoryPublishStatus, RepositoryVisibility,
    SourceControlAuthStatus,
};
use crate::rpc::{self, Failure, Fallible, fallible};

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SourceControlToolView {
    pub installed: bool,
    pub version: Option<String>,
}

impl From<SourceControlDiscoveryFields> for SourceControlToolView {
    fn from(probe: SourceControlDiscoveryFields) -> Self {
        Self {
            installed: probe.status == SourceControlDiscoveryStatus::Available,
            version: probe.version,
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SourceControlGitHubView {
    pub cli: SourceControlToolView,
    pub auth: SourceControlAuthStatus,
    pub account: Option<String>,
    pub host: Option<String>,
    pub environment_variable: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SourceControlDiscoveryView {
    pub git: Option<SourceControlToolView>,
    pub github: Option<SourceControlGitHubView>,
    pub error: Option<FailureCode>,
}

fallible!(SourceControlDiscoveryView);

impl From<SourceControlDiscoveryResult> for SourceControlDiscoveryView {
    fn from(result: SourceControlDiscoveryResult) -> Self {
        Self {
            git: result
                .version_control_systems
                .into_iter()
                .next()
                .map(|item| item.probe.into()),
            github: result
                .source_control_providers
                .into_iter()
                .next()
                .map(|item| SourceControlGitHubView {
                    cli: item.probe.into(),
                    auth: item.auth.status.into(),
                    account: item.auth.account,
                    host: item.auth.host,
                    environment_variable: item
                        .auth
                        .detail
                        .filter(|detail| matches!(detail.as_str(), "GH_TOKEN" | "GITHUB_TOKEN")),
                }),
            error: None,
        }
    }
}

pub async fn discover(env_id: &str) -> SourceControlDiscoveryView {
    rpc::read::<SourceControlDiscover, _>(env_id, &Empty {}, SourceControlDiscoveryView::from).await
}

#[derive(Clone, Debug, JsObject)]
pub struct RepositoryView {
    pub name_with_owner: String,
    pub url: String,
    pub ssh_url: String,
}

impl From<SourceControlRepositoryInfo> for RepositoryView {
    fn from(repository: SourceControlRepositoryInfo) -> Self {
        Self {
            name_with_owner: repository.name_with_owner,
            url: repository.url,
            ssh_url: repository.ssh_url,
        }
    }
}

#[derive(Clone, Debug, Default, JsObject)]
pub struct RepositoryLookupView {
    pub repository: Option<RepositoryView>,
    pub error: Option<FailureCode>,
    pub reason: Option<String>,
}

impl Fallible for RepositoryLookupView {
    fn failed(error: Failure) -> Self {
        Self {
            error: Some(error.code),
            reason: error.text("reason").map(str::to_owned),
            ..Self::default()
        }
    }
}

pub async fn lookup(env_id: &str, repository: String) -> RepositoryLookupView {
    let input = SourceControlRepositoryLookupInput {
        provider: SourceControlProviderKind::GitHub,
        repository,
        cwd: None,
    };
    rpc::read::<SourceControlLookupRepository, _>(env_id, &input, |repo| RepositoryLookupView {
        repository: Some(repo.into()),
        ..Default::default()
    })
    .await
}

#[derive(Clone, Debug, Default, JsObject)]
pub struct NewProjectView {
    pub project_id: Option<String>,
    pub workspace_root: Option<String>,
    pub commit_error: Option<FailureCode>,
    pub commit_reason: Option<String>,
    pub error: Option<FailureCode>,
}

fallible!(NewProjectView);

pub async fn create_project(env_id: &str, name: String) -> NewProjectView {
    rpc::read::<ProjectCreateNew, _>(env_id, &ProjectCreateNewParams { name }, |project| {
        let failure = project.commit_error.map(Failure::from);
        NewProjectView {
            project_id: Some(project.project_id.to_string()),
            workspace_root: Some(project.workspace_root),
            commit_error: failure.as_ref().map(|error| error.code),
            commit_reason: failure
                .as_ref()
                .and_then(|error| error.text("reason").map(str::to_owned)),
            error: None,
        }
    })
    .await
}

#[derive(Clone, Debug, JsObject)]
pub struct PublishRepositoryOptions {
    pub repository: String,
    pub visibility: RepositoryVisibility,
    pub remote_name: Option<String>,
    pub protocol: CloneProtocol,
}

#[derive(Clone, Debug, Default, JsObject)]
pub struct PublishRepositoryView {
    pub repository: Option<RepositoryView>,
    pub status: Option<RepositoryPublishStatus>,
    pub remote_name: Option<String>,
    pub remote_url: Option<String>,
    pub branch: Option<String>,
    pub error: Option<FailureCode>,
    pub reason: Option<String>,
}

impl Fallible for PublishRepositoryView {
    fn failed(error: Failure) -> Self {
        Self {
            error: Some(error.code),
            reason: error.text("reason").map(str::to_owned),
            remote_name: error.text("remote_name").map(str::to_owned),
            remote_url: error.text("remote_url").map(str::to_owned),
            ..Self::default()
        }
    }
}

pub async fn publish(
    env_id: &str,
    cwd: String,
    options: PublishRepositoryOptions,
) -> PublishRepositoryView {
    let input = SourceControlPublishRepositoryInput {
        cwd,
        provider: SourceControlProviderKind::GitHub,
        repository: options.repository,
        visibility: options.visibility.into(),
        remote_name: options.remote_name,
        protocol: Some(options.protocol.into()),
    };
    rpc::read::<SourceControlPublishRepository, _>(env_id, &input, |result| PublishRepositoryView {
        repository: Some(result.repository.into()),
        status: Some(result.status.into()),
        remote_name: Some(result.remote_name),
        remote_url: Some(result.remote_url),
        branch: Some(result.branch),
        ..Default::default()
    })
    .await
}
