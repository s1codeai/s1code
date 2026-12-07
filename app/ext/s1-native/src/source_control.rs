use nsh_core::prelude::*;
use s1_protocol::ops::{Empty, SourceControlDiscover};
use s1_protocol::source_control::{
    SourceControlDiscoveryFields, SourceControlDiscoveryResult, SourceControlDiscoveryStatus,
};

use crate::codes::{FailureCode, SourceControlAuthStatus};
use crate::rpc::{self, fallible};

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
