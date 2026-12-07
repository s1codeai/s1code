use serde::{Deserialize, Serialize};

use crate::source_control::SourceControlProviderKind;
use crate::{ProjectId, ThreadId};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThreadIssueKey {
    pub tracker: SourceControlProviderKind,
    pub host: String,
    pub scope: String,
    pub key: String,
}

crate::string_enum! {
    pub enum ThreadIssueLinkSource {
        Manual => "manual",
        Agent => "agent",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadIssueLink {
    #[serde(flatten)]
    pub key: ThreadIssueKey,
    pub project_id: ProjectId,
    pub url: String,
    pub source: ThreadIssueLinkSource,
    pub linked_at: String,
    pub display_key: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueTargetInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueLinkInput {
    #[serde(flatten)]
    pub target: IssueTargetInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetIssueStateInput {
    #[serde(flatten)]
    pub target: IssueTargetInput,
    pub state: String,
}
