use serde::{Deserialize, Serialize};

crate::string_enum! {
    pub enum SourceControlProviderKind { GitHub => "github" }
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
#[serde(rename_all = "camelCase")]
pub struct SourceControlProviderInfo {
    pub kind: SourceControlProviderKind,
    pub name: String,
    pub base_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(tag = "_tag")]
pub enum DiscoveryValue<T> {
    Some { value: T },
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceControlProviderAuth {
    pub status: SourceControlProviderAuthStatus,
    pub account: DiscoveryValue<String>,
    pub host: DiscoveryValue<String>,
    pub detail: DiscoveryValue<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Vec<SourceControlProviderAccount>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceControlDiscoveryFields {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executable: Option<String>,
    pub status: SourceControlDiscoveryStatus,
    pub version: DiscoveryValue<String>,
    pub install_hint: String,
    pub detail: DiscoveryValue<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VcsDiscoveryItem {
    pub kind: VcsDriverKind,
    pub implemented: bool,
    #[serde(flatten)]
    pub probe: SourceControlDiscoveryFields,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceControlProviderDiscoveryItem {
    pub kind: SourceControlProviderKind,
    #[serde(flatten)]
    pub probe: SourceControlDiscoveryFields,
    pub auth: SourceControlProviderAuth,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_sign_in: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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
