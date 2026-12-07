use serde::{Deserialize, Serialize};

use crate::ids::{ProjectId, ThreadId, TurnId};
use crate::string_enum;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffStat {
    pub files: u32,
    pub additions: u32,
    pub deletions: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSummary {
    pub repo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    #[serde(default)]
    pub ahead: u32,
    #[serde(default)]
    pub behind: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    #[serde(default)]
    pub against_base: DiffStat,
    #[serde(default)]
    pub uncommitted: DiffStat,
}

string_enum! {
    pub enum DiffScope {
        Base => "base",
        Uncommitted => "uncommitted",
        Commit => "commit",
        Turn => "turn",
        Thread => "thread",
    }
}

string_enum! {
    pub enum GitFileStatus {
        Added => "added",
        Modified => "modified",
        Deleted => "deleted",
        Renamed => "renamed",
        Untracked => "untracked",
        Conflicted => "conflicted",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffParams {
    pub thread_id: ThreadId,
    pub scope: DiffScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    #[serde(default)]
    pub ignore_whitespace: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffFile {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: GitFileStatus,
    pub additions: u32,
    pub deletions: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub too_large: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiff {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    pub files: Vec<GitDiffFile>,
    pub patch: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRef {
    pub name: String,
    pub remote: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_base: Option<String>,
    pub branches: Vec<GitRef>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectWorktreeRefs {
    pub repository: bool,
    #[serde(default)]
    pub has_remote: bool,
    #[serde(default)]
    pub default_remote: bool,
    pub current_branch: Option<String>,
    pub worktree_paths: Vec<String>,
    #[serde(default)]
    pub worktree_aliases: std::collections::BTreeMap<String, String>,
    pub refs: GitRefs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitsParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommit {
    pub sha: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub time_ms: i64,
}

string_enum! {
    pub enum EntryKind {
        File => "file",
        Dir => "dir",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceEntriesParams {
    pub thread_id: ThreadId,
    #[serde(default)]
    pub dir: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceEntry {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignored: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<GitFileStatus>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed_inside: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceEntries {
    pub root: String,
    pub dir: String,
    pub entries: Vec<WorkspaceEntry>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceSearchRoot {
    ThreadId(ThreadId),
    ProjectId(ProjectId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceSearchKind {
    #[default]
    Paths,
    Files,
    Skills,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSearchParams {
    #[serde(flatten)]
    pub root: WorkspaceSearchRoot,
    #[serde(default)]
    pub kind: WorkspaceSearchKind,
    pub query: String,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSearchHit {
    pub path: String,
    pub kind: EntryKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSearch {
    pub entries: Vec<WorkspaceSearchHit>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

string_enum! {
    pub enum EditorKind {
        Cursor => "cursor",
        Vscode => "vscode",
        Zed => "zed",
        Windsurf => "windsurf",
        Xcode => "xcode",
        Sublime => "sublime",
        Intellij => "intellij",
        Finder => "finder",
        Terminal => "terminal",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorInfo {
    pub id: String,
    pub kind: EditorKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorOpenParams {
    pub thread_id: ThreadId,
    pub editor: EditorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadForkParams {
    pub parent_thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_params_default_optional_fields() {
        let params: GitDiffParams = serde_json::from_value(serde_json::json!({
            "thread_id": "thr_1", "scope": "uncommitted"
        }))
        .unwrap();
        assert_eq!(params.scope, DiffScope::Uncommitted);
        assert!(!params.ignore_whitespace);
        assert!(params.path.is_none());
        assert!(params.turn_id.is_none());
    }

    #[test]
    fn existing_workspace_search_requests_still_search_all_paths() {
        let params: WorkspaceSearchParams = serde_json::from_value(serde_json::json!({
            "thread_id": "thr_1", "query": "readme", "limit": 20
        }))
        .unwrap();
        assert_eq!(
            params.root,
            WorkspaceSearchRoot::ThreadId(ThreadId::from_raw("thr_1"))
        );
        assert_eq!(params.kind, WorkspaceSearchKind::Paths);
    }

    #[test]
    fn entries_dir_defaults_to_root() {
        let params: WorkspaceEntriesParams =
            serde_json::from_value(serde_json::json!({ "thread_id": "thr_1" })).unwrap();
        assert_eq!(params.dir, "");
    }

    #[test]
    fn codes_use_snake_case_wire_names() {
        assert_eq!(
            serde_json::to_value(GitFileStatus::Untracked).unwrap(),
            "untracked"
        );
        assert_eq!(serde_json::to_value(EditorKind::Vscode).unwrap(), "vscode");
        assert_eq!(serde_json::to_value(EntryKind::Dir).unwrap(), "dir");
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitActionInfo {
    pub repo: bool,
    pub branch: Option<String>,
    pub dirty_files: u32,
    pub ahead: u32,
    pub behind: u32,
    pub has_upstream: bool,
    pub has_remote: bool,
    pub is_default_branch: bool,
    pub ahead_of_default: u32,
    pub can_generate: bool,
    pub merging: bool,
    #[serde(default)]
    pub unresolved_conflicts: bool,
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    pub message: String,
    pub file_paths: Vec<String>,
    #[serde(default)]
    pub expected_branch: Option<String>,
    #[serde(default)]
    pub confirm_default: bool,
    #[serde(default)]
    pub feature_branch: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitResult {
    pub branch: String,
    pub commit_sha: String,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitMessageParams {
    pub thread_id: ThreadId,
    pub file_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitMessage {
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPushParams {
    pub thread_id: ThreadId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    #[serde(default)]
    pub expected_branch: Option<String>,
    #[serde(default)]
    pub confirm_default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_destination: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitPushStatus {
    Pushed,
    SkippedUpToDate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPushResult {
    pub status: GitPushStatus,
    pub branch: String,
    pub upstream_branch: Option<String>,
    pub set_upstream: bool,
    pub stdout: String,
    pub stderr: String,
}
