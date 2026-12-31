use nsh_core::prelude::*;
use s1_protocol::model::ProjectTrackedFolder;
use s1_protocol::ops::{
    Empty, ProjectCreateNew, ProjectCreateNewParams, SourceControlAppAccessGet,
    SourceControlDiscover, SourceControlLookupRepository, SourceControlPublishPreviewGet,
    SourceControlPublishRepository, SourceControlSearchRepositories, SourceControlSignInCancel,
    SourceControlSignInStart, SourceControlSignInWait, SourceControlSignOut,
};
use s1_protocol::source_control::{
    SourceControlAppAccessInput, SourceControlDiscoveryFields, SourceControlDiscoveryResult,
    SourceControlDiscoveryStatus, SourceControlProviderKind, SourceControlPublishPreviewInput,
    SourceControlPublishRepositoryInput, SourceControlRepositoryInfo,
    SourceControlRepositoryLookupInput, SourceControlRepositoryMatch,
    SourceControlRepositorySearchInput, SourceControlSignInFailure, SourceControlSignInInput,
};

use crate::codes::{
    AppAccessStatus, AppSignInFailure, CloneProtocol, FailureCode, RepositoryPublishStatus,
    RepositoryVisibility, SourceControlAuthStatus,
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
    pub app_sign_in: bool,
    pub app_session: bool,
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
                    app_sign_in: item.app_sign_in == Some(true),
                    app_session: item.auth.detail.as_deref() == Some("app-sign-in"),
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
pub struct AppDevicePromptView {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_at: f64,
}

#[derive(Clone, Debug, Default, JsObject)]
pub struct AppSignInView {
    pub prompt: Option<AppDevicePromptView>,
    pub account: Option<String>,
    pub error: Option<FailureCode>,
    pub reason: Option<AppSignInFailure>,
}

impl Fallible for AppSignInView {
    fn failed(failure: Failure) -> Self {
        Self {
            error: Some(failure.code),
            reason: failure
                .text("reason")
                .and_then(SourceControlSignInFailure::parse)
                .map(Into::into),
            ..Self::default()
        }
    }
}

fn sign_in_input() -> SourceControlSignInInput {
    SourceControlSignInInput {
        provider: SourceControlProviderKind::GitHub,
        host: "github.com".to_owned(),
    }
}

pub async fn start_app_sign_in(env_id: &str) -> AppSignInView {
    rpc::read::<SourceControlSignInStart, _>(env_id, &sign_in_input(), |prompt| AppSignInView {
        prompt: Some(AppDevicePromptView {
            user_code: prompt.user_code,
            verification_uri: prompt.verification_uri,
            expires_at: prompt.expires_at as f64,
        }),
        ..AppSignInView::default()
    })
    .await
}

pub async fn wait_app_sign_in(env_id: &str) -> AppSignInView {
    rpc::read::<SourceControlSignInWait, _>(env_id, &sign_in_input(), |result| {
        crate::reads::reset(env_id);
        AppSignInView {
            account: Some(result.account),
            ..AppSignInView::default()
        }
    })
    .await
}

pub async fn cancel_app_sign_in(env_id: &str, sign_out: bool) -> crate::bridge::ActionResult {
    let input = sign_in_input();
    if sign_out {
        let result = crate::actions::perform::<SourceControlSignOut>(env_id, &input).await;
        crate::reads::reset(env_id);
        result
    } else {
        crate::actions::perform::<SourceControlSignInCancel>(env_id, &input).await
    }
}

pub async fn app_access(env_id: &str, repository: String) -> Option<AppAccessStatus> {
    let input = sign_in_input();
    rpc::call::<SourceControlAppAccessGet>(
        env_id,
        &SourceControlAppAccessInput {
            provider: input.provider,
            host: input.host,
            repository,
        },
    )
    .await
    .ok()
    .map(|value| value.status.into())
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

#[derive(Clone, Debug, JsObject)]
pub struct RepositoryMatchView {
    pub name_with_owner: String,
    pub url: String,
    pub ssh_url: String,
    pub private: bool,
    pub mine: bool,
}

impl From<SourceControlRepositoryMatch> for RepositoryMatchView {
    fn from(repository: SourceControlRepositoryMatch) -> Self {
        Self {
            name_with_owner: repository.name_with_owner,
            url: repository.url,
            ssh_url: repository.ssh_url,
            private: repository.private,
            mine: repository.mine,
        }
    }
}

#[derive(Clone, Debug, Default, JsObject)]
pub struct RepositorySearchView {
    pub repositories: Vec<RepositoryMatchView>,
    pub error: Option<FailureCode>,
    pub reason: Option<String>,
}

impl Fallible for RepositorySearchView {
    fn failed(error: Failure) -> Self {
        Self {
            error: Some(error.code),
            reason: error.text("reason").map(str::to_owned),
            ..Self::default()
        }
    }
}

pub async fn search_repositories(env_id: &str, query: String) -> RepositorySearchView {
    let input = SourceControlRepositorySearchInput {
        provider: SourceControlProviderKind::GitHub,
        query,
    };
    rpc::read::<SourceControlSearchRepositories, _>(env_id, &input, |result| RepositorySearchView {
        repositories: result
            .repositories
            .into_iter()
            .map(RepositoryMatchView::from)
            .collect(),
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
    pub reason: Option<String>,
}

impl Fallible for NewProjectView {
    fn failed(error: Failure) -> Self {
        Self {
            error: Some(error.code),
            reason: error.text("reason").map(str::to_owned),
            ..Self::default()
        }
    }
}

pub async fn create_project(
    env_id: &str,
    name: String,
    path: Option<String>,
    tracked_folders: Vec<ProjectTrackedFolder>,
) -> NewProjectView {
    rpc::read::<ProjectCreateNew, _>(
        env_id,
        &ProjectCreateNewParams {
            name,
            path,
            tracked_folders,
        },
        |project| {
            let failure = project.commit_error.map(Failure::from);
            NewProjectView {
                project_id: Some(project.project_id.to_string()),
                workspace_root: Some(project.workspace_root),
                commit_error: failure.as_ref().map(|error| error.code),
                commit_reason: failure
                    .as_ref()
                    .and_then(|error| error.text("reason").map(str::to_owned)),
                ..Default::default()
            }
        },
    )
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
pub struct PublishPreviewView {
    pub destination: Option<String>,
    pub account: Option<String>,
    pub environment_variable: Option<String>,
    pub error: Option<FailureCode>,
    pub reason: Option<String>,
}

impl Fallible for PublishPreviewView {
    fn failed(error: Failure) -> Self {
        Self {
            error: Some(error.code),
            reason: error.text("reason").map(str::to_owned),
            ..Self::default()
        }
    }
}

pub async fn publish_preview(env_id: &str, repository: String) -> PublishPreviewView {
    let input = SourceControlPublishPreviewInput { repository };
    rpc::read::<SourceControlPublishPreviewGet, _>(env_id, &input, |result| PublishPreviewView {
        destination: Some(result.destination),
        account: Some(result.account),
        environment_variable: result.environment_variable,
        ..Default::default()
    })
    .await
}

#[derive(Clone, Debug, Default, JsObject)]
pub struct PublishRepositoryView {
    pub repository: Option<RepositoryView>,
    pub repository_url: Option<String>,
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
            repository_url: error.text("repository_url").map(str::to_owned),
            branch: error.text("branch").map(str::to_owned),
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
