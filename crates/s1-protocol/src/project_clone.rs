use serde::{Deserialize, Serialize};

use crate::model::ProjectTrackedFolder;
use crate::source_control::{SourceControlProviderKind, SourceControlRepositoryInfo};
use crate::{ProjectId, RpcError, Timestamp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectCloneProtocol {
    Auto,
    Ssh,
    Https,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCloneToolInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<SourceControlProviderKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
    pub destination_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<ProjectCloneProtocol>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracked_folders: Vec<ProjectTrackedFolder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCloneToolResult {
    pub cwd: String,
    pub remote_url: String,
    pub repository: Option<SourceControlRepositoryInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCloneStartParams {
    pub project_id: ProjectId,
    pub title: String,
    pub created_at: Timestamp,
    pub remote_url: String,
    pub destination_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<ProjectCloneProtocol>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracked_folders: Vec<ProjectTrackedFolder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCloneStartResult {
    pub project_id: ProjectId,
    pub cwd: String,
    pub remote_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCloneActionParams {
    pub project_id: ProjectId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCloneActionResult {
    pub applied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectCloneStage {
    Connecting,
    Counting,
    Receiving,
    Resolving,
    Checkout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectClonePhase {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCloneSnapshot {
    pub project_id: ProjectId,
    pub remote_url: String,
    pub destination_path: String,
    pub phase: ProjectClonePhase,
    pub stage: ProjectCloneStage,
    pub percent: Option<u8>,
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stalled: Option<bool>,
    pub error: Option<RpcError>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    pub sequence: u64,
}
