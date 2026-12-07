use serde::{Deserialize, Serialize};

use crate::source_control::SourceControlProviderKind;

pub mod tools;
use crate::ProjectId;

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
