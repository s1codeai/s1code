use serde::{Deserialize, Deserializer, Serialize};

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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stat_only: bool,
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

string_enum! {
    pub enum VcsRefKind {
        All => "all",
        Local => "local",
        Remote => "remote",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VcsListRefsParams {
    #[serde(flatten)]
    pub checkout: WorkspaceSearchRoot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_matching_remote_refs: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_kind: Option<VcsRefKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_ref_page_limit"
    )]
    pub limit: Option<u32>,
}

pub const VCS_LIST_REFS_MAX_LIMIT: u32 = 200;

fn deserialize_ref_page_limit<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u32>, D::Error> {
    let limit = Option::<u32>::deserialize(deserializer)?;
    if limit.is_some_and(|value| !(1..=VCS_LIST_REFS_MAX_LIMIT).contains(&value)) {
        return Err(serde::de::Error::custom(format_args!(
            "ref page limit must be between 1 and {VCS_LIST_REFS_MAX_LIMIT}"
        )));
    }
    Ok(limit)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VcsRef {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_remote: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_ref: Option<String>,
    pub current: bool,
    pub is_default: bool,
    pub worktree_path: Option<String>,
}

pub fn fold_ref(name: &str) -> String {
    name.to_lowercase().replace('ς', "σ")
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VcsListRefsResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_at_repository_root: Option<bool>,
    pub refs: Vec<VcsRef>,
    pub is_repo: bool,
    pub has_primary_remote: bool,
    pub next_cursor: Option<u32>,
    pub total_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VcsSwitchRefParams {
    #[serde(flatten)]
    pub checkout: WorkspaceSearchRoot,
    pub ref_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VcsSwitchRefResult {
    pub ref_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadSelectBranchParams {
    pub thread_id: ThreadId,
    pub ref_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VcsCreateRefParams {
    #[serde(flatten)]
    pub checkout: WorkspaceSearchRoot,
    pub ref_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch_ref: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VcsCreateRefResult {
    pub ref_name: String,
}

string_enum! {
    pub enum VcsRefFailure {
        BranchAlreadyExists => "branch_already_exists",
        BranchCheckedOutInWorktree => "branch_checked_out_in_worktree",
        CheckoutWouldOverwriteChanges => "checkout_would_overwrite_changes",
        CommandFailed => "command_failed",
        ConfigLocked => "config_locked",
        InvalidRefName => "invalid_ref_name",
        RefNameConflict => "ref_name_conflict",
        RefNotFound => "ref_not_found",
    }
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
#[serde(rename_all = "camelCase")]
pub struct FilesystemBrowseParams {
    pub partial_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesystemBrowseEntry {
    pub name: String,
    pub full_path: String,
    pub repository: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesystemBrowseResult {
    pub parent_path: String,
    pub entries: Vec<FilesystemBrowseEntry>,
}

crate::string_enum! {
    pub enum FilesystemBrowseFailure {
        WindowsPathUnsupported => "windows_path_unsupported",
        CurrentProjectRequired => "current_project_required",
        ReadDirectoryFailed => "read_directory_failed",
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitActionInfo {
    pub repo: bool,
    pub branch: Option<String>,
    pub dirty_files: u32,
    pub ahead: u32,
    pub behind: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub behind_base: bool,
    pub has_upstream: bool,
    pub has_remote: bool,
    pub is_default_branch: bool,
    pub ahead_of_default: u32,
    pub can_generate: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_create_pr: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub branch_pr_absent: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pr_merged: bool,
    pub merging: bool,
    #[serde(default)]
    pub unresolved_conflicts: bool,
    pub busy: bool,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitPullStatus {
    Pulled,
    SkippedUpToDate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPullResult {
    pub status: GitPullStatus,
    pub ref_name: String,
    pub upstream_ref: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    fn round_trip<T: DeserializeOwned + Serialize>(value: Value) -> T {
        let decoded = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), value);
        decoded
    }

    #[test]
    fn vcs_ref_requests_round_trip_with_checkout_ids() {
        let list = round_trip::<VcsListRefsParams>(json!({
            "project_id": "prj_1",
            "query": "feature",
            "cursor": 20,
            "include_matching_remote_refs": true,
            "ref_kind": "remote",
            "refresh": true,
            "limit": 200
        }));
        assert_eq!(
            list.checkout,
            WorkspaceSearchRoot::ProjectId(ProjectId::from_raw("prj_1"))
        );
        assert_eq!(list.ref_kind, Some(VcsRefKind::Remote));
        round_trip::<VcsListRefsParams>(json!({ "thread_id": "thr_1" }));
        round_trip::<VcsSwitchRefParams>(json!({
            "thread_id": "thr_1", "ref_name": "origin/feature"
        }));
        round_trip::<VcsCreateRefParams>(json!({
            "project_id": "prj_1", "ref_name": "feature", "switch_ref": true
        }));
    }

    #[test]
    fn vcs_ref_requests_require_one_checkout_id_and_a_valid_page_size() {
        for value in [
            json!({}),
            json!({ "thread_id": "thr_1", "project_id": "prj_1" }),
            json!({ "project_id": "prj_1", "cwd": "/elsewhere" }),
            json!({ "project_id": "prj_1", "limit": 0 }),
            json!({ "project_id": "prj_1", "limit": 201 }),
            json!({ "project_id": "prj_1", "ref_kind": "tag" }),
        ] {
            assert!(
                serde_json::from_value::<VcsListRefsParams>(value.clone()).is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn vcs_ref_results_round_trip_with_worktrees_and_upstreams() {
        round_trip::<VcsListRefsResult>(json!({
            "is_at_repository_root": true,
            "refs": [
                {
                    "name": "main",
                    "current": true,
                    "is_default": true,
                    "upstream_ref": "refs/remotes/origin/main",
                    "worktree_path": "/repo"
                },
                {
                    "name": "origin/feature",
                    "is_remote": true,
                    "remote_name": "origin",
                    "current": false,
                    "is_default": false,
                    "worktree_path": null
                }
            ],
            "is_repo": true,
            "has_primary_remote": true,
            "next_cursor": 2,
            "total_count": 3
        }));
        round_trip::<VcsSwitchRefResult>(json!({ "ref_name": null }));
        round_trip::<VcsCreateRefResult>(json!({ "ref_name": "feature" }));
    }

    #[test]
    fn pull_results_round_trip_for_both_statuses() {
        for (status, upstream_ref) in [
            ("pulled", Some("origin/main")),
            ("skipped_up_to_date", None),
        ] {
            round_trip::<GitPullResult>(json!({
                "status": status, "ref_name": "main", "upstream_ref": upstream_ref
            }));
        }
    }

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
