use crate::project_clone::ProjectCloneProtocol;
use serde::{Deserialize, Serialize};

crate::string_enum! {
    pub enum SourceControlProviderKind { GitHub => "github" }
}

crate::string_enum! {
    pub enum SourceControlRepositoryVisibility { Private => "private", Public => "public" }
}

crate::string_enum! {
    pub enum SourceControlPublishStatus { Pushed => "pushed", RemoteAdded => "remote_added" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceControlRepositoryInfo {
    pub provider: SourceControlProviderKind,
    pub name_with_owner: String,
    pub url: String,
    pub ssh_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlRepositoryLookupInput {
    pub provider: SourceControlProviderKind,
    pub repository: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlRepositorySearchInput {
    pub provider: SourceControlProviderKind,
    pub query: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceControlRepositoryMatch {
    pub name_with_owner: String,
    pub url: String,
    pub ssh_url: String,
    pub private: bool,
    pub mine: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlRepositorySearchResult {
    pub repositories: Vec<SourceControlRepositoryMatch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlPublishPreviewInput {
    pub repository: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlPublishPreview {
    pub destination: String,
    pub account: String,
    pub environment_variable: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceControlPublishRepositoryInput {
    pub cwd: String,
    pub provider: SourceControlProviderKind,
    pub repository: String,
    pub visibility: SourceControlRepositoryVisibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<ProjectCloneProtocol>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceControlPublishRepositoryResult {
    pub repository: SourceControlRepositoryInfo,
    pub remote_name: String,
    pub remote_url: String,
    pub branch: String,
    pub status: SourceControlPublishStatus,
}

crate::string_enum! {
    pub enum VcsDriverKind { Git => "git" }
}

crate::string_enum! {
    pub enum SourceControlDiscoveryStatus {
        Available => "available",
        Missing => "missing",
    }
}

crate::string_enum! {
    pub enum SourceControlProviderAuthStatus {
        Authenticated => "authenticated",
        Unauthenticated => "unauthenticated",
        Unknown => "unknown",
    }
}

crate::string_enum! {
    pub enum SourceControlFailureReason {
        MissingTool => "missing-tool",
        Unauthenticated => "unauthenticated",
        Forbidden => "forbidden",
        RateLimited => "rate-limited",
        NotFound => "not-found",
        Unreachable => "unreachable",
        Invalid => "invalid",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlProviderInfo {
    pub kind: SourceControlProviderKind,
    pub name: String,
    pub base_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlProviderAccount {
    pub host: String,
    pub account: String,
    pub active: bool,
    pub authenticated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_variable: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlProviderAuth {
    pub status: SourceControlProviderAuthStatus,
    pub account: Option<String>,
    pub host: Option<String>,
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Vec<SourceControlProviderAccount>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlDiscoveryFields {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executable: Option<String>,
    pub status: SourceControlDiscoveryStatus,
    pub version: Option<String>,
    pub install_hint: String,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VcsDiscoveryItem {
    pub kind: VcsDriverKind,
    pub implemented: bool,
    #[serde(flatten)]
    pub probe: SourceControlDiscoveryFields,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlProviderDiscoveryItem {
    pub kind: SourceControlProviderKind,
    #[serde(flatten)]
    pub probe: SourceControlDiscoveryFields,
    pub auth: SourceControlProviderAuth,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_sign_in: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlDiscoveryResult {
    pub version_control_systems: Vec<VcsDiscoveryItem>,
    pub source_control_providers: Vec<SourceControlProviderDiscoveryItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceControlSignInInput {
    pub provider: SourceControlProviderKind,
    pub host: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceControlSignInPrompt {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceControlSignInResult {
    pub account: String,
}

crate::string_enum! {
    pub enum SourceControlSignInFailure {
        Unsupported => "unsupported",
        NotStarted => "not-started",
        Cancelled => "cancelled",
        Denied => "denied",
        Expired => "expired",
        Failed => "failed",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlAppAccessInput {
    pub provider: SourceControlProviderKind,
    pub host: String,
    pub repository: String,
}

crate::string_enum! {
    pub enum SourceControlAppAccessStatus {
        Covered => "covered",
        NotCovered => "not-covered",
        SignedOut => "signed-out",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlAppAccess {
    pub status: SourceControlAppAccessStatus,
}
