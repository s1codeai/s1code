use std::collections::BTreeMap;

use futures::{StreamExt, stream::FuturesUnordered};
use nsh_core::prelude::*;
use s1_client_core::{GitActionProgressState, git_actions, usage::merge_usage};
use s1_protocol::checkpoint::{CheckpointRollbackParams, RollbackFailure};
use s1_protocol::context::{ContextFile, ContextReport, ContextSlice, ContextTool};
use s1_protocol::git_action::{
    GitBranchStep, GitCommitStep, GitPushStep, GitRunStackedActionParams, GitRunStackedActionResult,
};
use s1_protocol::ids::{ProjectId, ThreadId, TurnId};
use s1_protocol::model::{ProviderSkill, WorkspaceCatalog, WorkspaceCatalogParams};
use s1_protocol::ops::{
    AgentWorkspaceCatalog, CheckpointRollback, EditorList, EditorOpen, Empty, FilesystemBrowse,
    GitActionInfoGet, GitCommitMessageGenerate, GitCommitsList, GitDiffGet, GitPull, GitRefsList,
    GitRunStackedAction, GitStatusRefresh, GitSummaryGet, ProjectRef, ProjectWorktreeRefsGet,
    ThreadContextGet, UsageBucket, UsageDay, UsageSourceStatus, UsageSummary, UsageSummaryGet,
    UsageSummaryParams, WorkspaceEntriesList, WorkspaceSearchQuery,
};
use s1_protocol::settings::ThreadEnvMode;
use s1_protocol::workbench::{
    DiffStat, EditorInfo, EditorOpenParams, FilesystemBrowseParams, GitCommit,
    GitCommitMessageParams, GitCommitsParams, GitDiff, GitDiffFile, GitDiffParams, GitPullResult,
    GitRef, GitRefs, GitSummary, WorkspaceEntries, WorkspaceEntriesParams, WorkspaceEntry,
    WorkspaceSearch, WorkspaceSearchHit, WorkspaceSearchKind, WorkspaceSearchParams,
    WorkspaceSearchRoot,
};

use crate::actions;
use crate::bridge::{ActionResult, Bridge, view_from};
use crate::codes::{
    ContextKind, DiffScope, EditorKind, EntryKind, FailureCode, GitActionProgressLabel,
    GitFileStatus, GitPullStatus, GitQuickAction, GitStackedAction, RollbackReason, SkillScope,
};
use crate::drafts;
use crate::reads::RecentCatalog;
use crate::rpc::{self, Failure, Fallible, fallible, thread_ref};
use crate::state::with_store;

#[derive(Clone, Debug, JsObject)]
pub struct FolderEntryView {
    pub name: String,
    pub full_path: String,
    pub repository: bool,
}

#[derive(Clone, Debug, Default, JsObject)]
pub struct FolderBrowseView {
    pub parent_path: Option<String>,
    pub entries: Vec<FolderEntryView>,
    pub error: Option<FailureCode>,
    pub reason: Option<String>,
}

impl Fallible for FolderBrowseView {
    fn failed(error: Failure) -> Self {
        Self {
            error: Some(error.code),
            reason: error.text("reason").map(str::to_owned),
            ..Self::default()
        }
    }
}

pub async fn browse_folders(env_id: &str, partial_path: String) -> FolderBrowseView {
    let params = FilesystemBrowseParams {
        partial_path,
        cwd: None,
    };
    rpc::read::<FilesystemBrowse, _>(env_id, &params, |result| FolderBrowseView {
        parent_path: Some(result.parent_path),
        entries: result
            .entries
            .into_iter()
            .map(|entry| FolderEntryView {
                name: entry.name,
                full_path: entry.full_path,
                repository: entry.repository,
            })
            .collect(),
        ..Default::default()
    })
    .await
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorktreeOptionsView {
    pub repository: bool,
    pub has_remote: bool,
    pub prefer_worktree: bool,
    pub start_from_origin: bool,
    pub base_ref: Option<GitRefView>,
    pub branches: Vec<GitRefView>,
    pub previous_path: Option<String>,
    pub previous_branch: Option<String>,
    pub current_branch: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct DiffStatView {
    pub files: u32,
    pub additions: u32,
    pub deletions: u32,
}

view_from!(DiffStat => DiffStatView { files, additions, deletions });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitSummaryView {
    pub repo: bool,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub base_ref: Option<String>,
    pub against_base: DiffStatView,
    pub uncommitted: DiffStatView,
    pub error: Option<FailureCode>,
}

view_from!(GitSummary => GitSummaryView {
    repo,
    branch,
    upstream,
    ahead,
    behind,
    base_ref,
    against_base,
    uncommitted,
    ..Default::default()
});

#[derive(Debug, Clone, JsObject)]
pub struct GitDiffOptions {
    pub scope: DiffScope,
    pub base: Option<String>,
    pub commit: Option<String>,
    pub turn_id: Option<String>,
    pub ignore_whitespace: bool,
    pub stat_only: Option<bool>,
    pub path: Option<String>,
    pub cache_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct GitDiffFileView {
    pub path: String,
    pub old_path: Option<String>,
    pub status: GitFileStatus,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
    pub too_large: bool,
}

view_from!(GitDiffFile => GitDiffFileView {
    path,
    old_path,
    status,
    additions,
    deletions,
    binary,
    too_large,
});

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitDiffView {
    pub base_ref: Option<String>,
    pub files: Vec<GitDiffFileView>,
    pub patch: String,
    pub truncated: bool,
    pub error: Option<FailureCode>,
    pub invalid_ref: Option<String>,
    pub loaded_at: Option<f64>,
}

view_from!(GitDiff => GitDiffView {
    base_ref,
    files,
    patch,
    truncated,
    ..Default::default()
});

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct RollbackView {
    pub prompt: Option<String>,
    pub reason: Option<RollbackReason>,
    pub backup: Option<String>,
    pub error: Option<FailureCode>,
}

impl Fallible for RollbackView {
    fn failed(failure: Failure) -> Self {
        Self {
            reason: failure
                .text("reason")
                .and_then(RollbackFailure::parse)
                .map(Into::into),
            backup: failure.text("backup").map(str::to_owned),
            error: Some(failure.code),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitRefView {
    pub name: String,
    pub remote: bool,
}

view_from!(GitRef => GitRefView { name, remote });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitRefsView {
    pub default_base: Option<String>,
    pub branches: Vec<GitRefView>,
    pub error: Option<FailureCode>,
}

view_from!(GitRefs => GitRefsView {
    default_base,
    branches,
    ..Default::default()
});

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitCommitView {
    pub sha: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub time_ms: f64,
}

view_from!(GitCommit => GitCommitView { sha, short, subject, author, time_ms });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct GitCommitsView {
    pub commits: Vec<GitCommitView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceEntryView {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub ignored: bool,
    pub git: Option<GitFileStatus>,
    pub changed_inside: bool,
    pub size_bytes: Option<f64>,
    pub binary: bool,
}

view_from!(WorkspaceEntry => WorkspaceEntryView {
    name,
    path,
    kind,
    ignored,
    git,
    changed_inside,
    size_bytes,
    binary,
});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ContextSliceView {
    pub kind: ContextKind,
    pub tokens: f64,
}

view_from!(ContextSlice => ContextSliceView { kind, tokens });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ContextToolView {
    pub name: String,
    pub server: Option<String>,
    pub tokens: f64,
    pub loaded: bool,
}

view_from!(ContextTool => ContextToolView { name, server, tokens, loaded });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ContextFileView {
    pub path: String,
    pub tokens: f64,
}

view_from!(ContextFile => ContextFileView { path, tokens });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct UsageBucketView {
    pub agent_id: String,
    pub model_id: Option<String>,
    pub hour: f64,
    pub start: Option<f64>,
    pub turns: f64,
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub stream_ms: f64,
    pub stream_tokens: f64,
    pub cost_usd: Option<f64>,
    pub priced_turns: f64,
    pub cache_read_tokens: f64,
    pub cache_write_tokens: f64,
    pub timed_turns: f64,
    pub cache_savings_usd: Option<f64>,
    pub unrated_cache_reads: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageDayView {
    pub day: f64,
    pub start: Option<f64>,
    pub tokens: f64,
    pub turns: f64,
    pub cost_usd: Option<f64>,
    pub priced_turns: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageSessionsView {
    pub agent_id: String,
    pub count: f64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct UsageSummaryView {
    pub buckets: Vec<UsageBucketView>,
    pub history: Vec<UsageDayView>,
    pub sessions: Vec<UsageSessionsView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum UsageStatus {
    Loading,
    Offline,
    Error,
    Ready,
    Partial,
    UpdateRequired,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageMachineView {
    pub env_id: String,
    pub status: UsageStatus,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageDuplicateView {
    pub env_id: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UsageView {
    pub summary: Option<UsageSummaryView>,
    pub machines: Vec<UsageMachineView>,
    pub duplicate_sources: Vec<UsageDuplicateView>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ContextReportView {
    pub available: bool,
    pub used: f64,
    pub window: f64,
    pub model: Option<String>,
    pub slices: Vec<ContextSliceView>,
    pub mcp_tools: Vec<ContextToolView>,
    pub memory_files: Vec<ContextFileView>,
    pub updated_at: f64,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkspaceEntriesView {
    pub root: String,
    pub dir: String,
    pub entries: Vec<WorkspaceEntryView>,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}

view_from!(WorkspaceEntries => WorkspaceEntriesView {
    root,
    dir,
    entries,
    truncated,
    ..Default::default()
});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SearchHitView {
    pub path: String,
    pub kind: EntryKind,
}

view_from!(WorkspaceSearchHit => SearchHitView { path, kind });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkspaceSearchView {
    pub entries: Vec<SearchHitView>,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}

view_from!(WorkspaceSearch => WorkspaceSearchView {
    entries,
    truncated,
    ..Default::default()
});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SlashCommandView {
    pub name: String,
    pub description: Option<String>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProviderSkillView {
    pub name: String,
    pub description: Option<String>,
    pub scope: Option<SkillScope>,
    pub invoke: String,
}

view_from!(ProviderSkill => ProviderSkillView { name, description, scope, invoke });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkspaceCatalogView {
    pub agent_id: String,
    pub can_delegate: bool,
    pub cwd: String,
    pub commands: Vec<SlashCommandView>,
    pub skills: Vec<ProviderSkillView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EditorView {
    pub id: String,
    pub kind: EditorKind,
}

view_from!(EditorInfo => EditorView { id, kind });

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct EditorsView {
    pub editors: Vec<EditorView>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitActionInfoView {
    pub can_commit: bool,
    pub can_push: bool,
    pub can_create_pr: bool,
    pub can_publish: bool,
    pub can_pull: bool,
    pub repo: bool,
    pub has_remote: bool,
    pub behind: bool,
    pub action: GitQuickAction,
    pub branch: Option<String>,
    pub is_default_branch: bool,
    pub can_generate: bool,
    pub merging: bool,
    pub unresolved_conflicts: bool,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitStackedActionOptions {
    pub action_id: String,
    pub cwd: String,
    pub project_id: String,
    pub action: GitStackedAction,
    pub commit_message: Option<String>,
    pub file_paths: Option<Vec<String>>,
    pub expected_branch: Option<String>,
    pub confirm_default: bool,
    pub confirm_destination: Option<String>,
    pub feature_branch: bool,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitHookProgressView {
    pub name: String,
    pub running: bool,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitActionProgressView {
    pub action_id: String,
    pub label: Option<GitActionProgressLabel>,
    pub lines: Vec<String>,
    pub hooks: Vec<GitHookProgressView>,
    pub running: bool,
}

impl From<&GitActionProgressState> for GitActionProgressView {
    fn from(value: &GitActionProgressState) -> Self {
        Self {
            action_id: value.action_id.clone(),
            label: value.label.map(Into::into),
            lines: value.lines.iter().cloned().collect(),
            hooks: value
                .hooks
                .iter()
                .map(|hook| GitHookProgressView {
                    name: hook.name.clone(),
                    running: hook.running,
                    exit_code: hook.exit_code,
                })
                .collect(),
            running: value.running,
        }
    }
}

#[derive(Debug, Clone, Default, JsObject)]
pub struct GitActionView {
    pub pull: Option<GitPullResultView>,
    pub pr: Option<GitPrResultView>,
    pub hook_name: Option<String>,
    pub remote_ref: Option<String>,
    pub upstream_branch: Option<String>,
    pub ok: bool,
    pub code: Option<FailureCode>,
    pub reason: Option<String>,
    pub branch: Option<String>,
    pub commit_sha: Option<String>,
    pub committed_branch: Option<String>,
    pub message: Option<String>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitPrResultView {
    pub url: String,
    pub number: u32,
    pub title: String,
    pub created: bool,
}

#[derive(Debug, Clone, JsObject)]
pub struct GitPullResultView {
    pub status: GitPullStatus,
    pub ref_name: String,
    pub upstream_ref: Option<String>,
}

view_from!(GitPullResult => GitPullResultView { status, ref_name, upstream_ref });

#[derive(Debug, Clone, JsObject)]
pub struct GitAutoPullView {
    pub project_id: String,
    pub result: GitPullResultView,
}

impl Fallible for GitActionView {
    fn failed(failure: Failure) -> Self {
        let text = |key: &str| failure.text(key).map(str::to_owned);
        Self {
            code: Some(failure.code),
            reason: text("reason"),
            hook_name: text("hook_name"),
            remote_ref: text("remote_ref"),
            branch: text("branch"),
            commit_sha: text("commit_sha"),
            committed_branch: text("committed_branch"),
            stdout: text("stdout").unwrap_or_default(),
            stderr: text("stderr").unwrap_or_default(),
            ..Self::default()
        }
    }
}

fallible!(
    ContextReportView,
    GitSummaryView,
    GitRefsView,
    GitCommitsView,
    WorkspaceEntriesView,
    WorkspaceSearchView,
    WorkspaceCatalogView,
    EditorsView,
);

fn usd(nanos: u64) -> f64 {
    nanos as f64 / 1e9
}

fn usage_bucket(b: UsageBucket) -> UsageBucketView {
    UsageBucketView {
        agent_id: b.agent_id,
        model_id: b.model_id,
        hour: b.hour as f64,
        start: b.start.bridge(),
        turns: b.turns as f64,
        input_tokens: b.input_tokens as f64,
        output_tokens: b.output_tokens as f64,
        stream_ms: b.stream_ms as f64,
        stream_tokens: b.stream_tokens as f64,
        cost_usd: b.cost_nanos.map(usd),
        priced_turns: b.priced_turns as f64,
        cache_read_tokens: b.cache_read_tokens as f64,
        cache_write_tokens: b.cache_write_tokens as f64,
        timed_turns: b.timed_turns as f64,
        cache_savings_usd: b.cache_savings_nanos.map(|value| value as f64 / 1e9),
        unrated_cache_reads: b.unrated_cache_reads as f64,
    }
}

fn usage_day(day: UsageDay) -> UsageDayView {
    UsageDayView {
        day: day.day as f64,
        start: day.start.bridge(),
        tokens: day.tokens as f64,
        turns: day.turns as f64,
        cost_usd: day.cost_nanos.map(usd),
        priced_turns: day.priced_turns as f64,
    }
}

fn usage_view(summary: UsageSummary) -> UsageSummaryView {
    UsageSummaryView {
        buckets: summary.buckets.into_iter().map(usage_bucket).collect(),
        history: summary.history.into_iter().map(usage_day).collect(),
        sessions: summary
            .sessions
            .into_iter()
            .map(|(agent_id, count)| UsageSessionsView {
                agent_id,
                count: count as f64,
            })
            .collect(),
    }
}

enum UsageReport {
    Waiting,
    Failed(FailureCode),
    Answered(UsageSummary),
}

fn usage_view_for(reports: &BTreeMap<String, UsageReport>, allow_legacy: bool) -> UsageView {
    let answered = reports.iter().filter_map(|(env, report)| match report {
        UsageReport::Answered(summary) => Some((env.as_str(), summary)),
        UsageReport::Failed(_) | UsageReport::Waiting => None,
    });
    let count = answered.clone().count();
    let merged = merge_usage(answered, allow_legacy);
    UsageView {
        summary: (count > merged.incompatible.len()).then(|| usage_view(merged.summary)),
        machines: reports
            .iter()
            .map(|(env_id, report)| {
                let status = match report {
                    UsageReport::Waiting => UsageStatus::Loading,
                    UsageReport::Failed(
                        FailureCode::Disconnected | FailureCode::UnknownEnvironment,
                    ) => UsageStatus::Offline,
                    UsageReport::Failed(_) => UsageStatus::Error,
                    UsageReport::Answered(_) if merged.incompatible.contains(env_id) => {
                        UsageStatus::UpdateRequired
                    }
                    UsageReport::Answered(summary)
                        if summary.sources.as_ref().is_some_and(|sources| {
                            sources
                                .logs
                                .iter()
                                .any(|source| source.status != UsageSourceStatus::Ok)
                        }) =>
                    {
                        UsageStatus::Partial
                    }
                    UsageReport::Answered(_) => UsageStatus::Ready,
                };
                UsageMachineView {
                    env_id: env_id.clone(),
                    status,
                }
            })
            .collect(),
        duplicate_sources: merged
            .duplicate_sources
            .into_iter()
            .map(|(env_id, path)| UsageDuplicateView { env_id, path })
            .collect(),
    }
}

pub async fn usage_summary(
    mut env_ids: Vec<String>,
    since: f64,
    history_since: Option<f64>,
    bucket_starts: Vec<f64>,
    history_starts: Vec<f64>,
    progress: Callback<UsageView>,
) -> UsageView {
    env_ids.sort_unstable();
    env_ids.dedup();
    let allow_legacy = env_ids.len() == 1;
    let params = UsageSummaryParams {
        since: since as i64,
        history_since: history_since.map(|at| at as i64),
        bucket_starts: bucket_starts.into_iter().map(|at| at as i64).collect(),
        history_starts: history_starts.into_iter().map(|at| at as i64).collect(),
        by_source: true,
    };
    let mut reports = BTreeMap::new();
    let mut pending = FuturesUnordered::new();
    for env in env_ids {
        match rpc::session(&env) {
            Ok(session) => {
                reports.insert(env.clone(), UsageReport::Waiting);
                let params = &params;
                pending
                    .push(async move { (env, session.request::<UsageSummaryGet>(params).await) });
            }
            Err(failure) => {
                reports.insert(env, UsageReport::Failed(failure.code));
            }
        }
    }
    while !pending.is_empty() {
        progress.post(usage_view_for(&reports, allow_legacy));
        if let Some((env, result)) = pending.next().await {
            reports.insert(
                env,
                match result {
                    Ok(summary) => UsageReport::Answered(summary),
                    Err(error) => UsageReport::Failed(error.code.into()),
                },
            );
        }
    }
    usage_view_for(&reports, allow_legacy)
}

fn context_report(report: ContextReport) -> ContextReportView {
    ContextReportView {
        available: true,
        used: report.used as f64,
        window: report.window as f64,
        model: report.model,
        slices: report.slices.bridge(),
        mcp_tools: report.mcp_tools.bridge(),
        memory_files: report.memory_files.bridge(),
        updated_at: report.updated_at as f64,
        error: None,
    }
}

pub async fn context(env_id: &str, thread_id: String) -> ContextReportView {
    rpc::read::<ThreadContextGet, _>(env_id, &thread_ref(thread_id), |context| {
        context
            .report
            .map_or_else(ContextReportView::default, context_report)
    })
    .await
}

pub async fn rollback(
    env_id: &str,
    thread_id: String,
    turn_id: String,
    restore_files: bool,
) -> RollbackView {
    let params = CheckpointRollbackParams {
        thread_id: ThreadId::from_raw(thread_id.clone()),
        turn_id: TurnId::from_raw(turn_id),
        restore_files,
    };
    rpc::read::<CheckpointRollback, _>(env_id, &params, |output| {
        drafts::replace_from_message(
            drafts::key(env_id, &thread_id),
            output.prompt.clone().unwrap_or_default(),
            output.context,
        );
        RollbackView {
            prompt: output.prompt,
            ..RollbackView::default()
        }
    })
    .await
}

pub async fn project_worktree_options(
    env_id: &str,
    project_id: String,
) -> Option<WorktreeOptionsView> {
    let params = ProjectRef {
        project_id: ProjectId::from_raw(project_id.clone()),
    };
    let refs = rpc::call::<ProjectWorktreeRefsGet>(env_id, &params)
        .await
        .ok()?;
    crate::live::with_live(env_id, |live| {
        live.store.learn_refs(params.project_id, refs)
    })?;
    known_worktree_options(env_id, project_id)
}

pub fn known_worktree_options(env_id: &str, project_id: String) -> Option<WorktreeOptionsView> {
    with_store(env_id, |store| {
        let (options, refs) = store.worktree_options(&ProjectId::from_raw(project_id))?;
        let (previous_path, previous_branch) = options.previous.map_or((None, None), |previous| {
            (Some(previous.path), previous.branch)
        });
        Some(WorktreeOptionsView {
            repository: options.available,
            has_remote: refs.has_remote,
            prefer_worktree: options.prefer_worktree,
            start_from_origin: options.start_from_origin,
            base_ref: options.base_ref.bridge(),
            branches: refs.refs.branches.clone().bridge(),
            previous_path,
            previous_branch,
            current_branch: refs.current_branch.clone(),
        })
    })?
}

pub fn starts_in_checkout(env_id: &str, project: &ProjectId) -> bool {
    with_store(env_id, |store| {
        let launch = store.env().settings().project_worktree_launch(project);
        launch.mode != Some(ThreadEnvMode::Worktree)
    })
    .unwrap_or_default()
}

pub async fn refresh_git_status(env_id: &str, thread_id: String) {
    let _ = rpc::call::<GitStatusRefresh>(env_id, &thread_ref(thread_id)).await;
}

pub async fn summary(env_id: &str, thread_id: String) -> GitSummaryView {
    rpc::read::<GitSummaryGet, _>(env_id, &thread_ref(thread_id), GitSummaryView::from).await
}

pub async fn diff(env_id: &str, thread_id: String, options: GitDiffOptions) -> GitDiffView {
    let params = GitDiffParams {
        thread_id: ThreadId::from_raw(thread_id),
        scope: options.scope.into(),
        base: options.base.filter(|b| !b.is_empty()),
        commit: options.commit.filter(|c| !c.is_empty()),
        turn_id: options
            .turn_id
            .filter(|t| !t.is_empty())
            .map(TurnId::from_raw),
        ignore_whitespace: options.ignore_whitespace,
        stat_only: options.stat_only.unwrap_or_default(),
        path: options.path.filter(|p| !p.is_empty()),
    };
    let env = env_id.to_owned();
    let fetch = async move {
        match rpc::call::<GitDiffGet>(&env, &params).await {
            Ok(diff) => GitDiffView {
                loaded_at: Some(nsh_core::time::unix_ms()),
                ..GitDiffView::from(diff)
            },
            Err(error) => GitDiffView {
                error: Some(error.code),
                invalid_ref: error.text("ref").map(str::to_owned),
                ..GitDiffView::default()
            },
        }
    };
    match options.cache_key {
        Some(key) => crate::reads::load_diff(env_id.to_owned(), key, fetch).await,
        None => fetch.await,
    }
}

pub async fn refs(env_id: &str, thread_id: String) -> GitRefsView {
    rpc::read::<GitRefsList, _>(env_id, &thread_ref(thread_id), GitRefsView::from).await
}

pub async fn commits(env_id: &str, thread_id: String, base: Option<String>) -> GitCommitsView {
    let params = GitCommitsParams {
        thread_id: ThreadId::from_raw(thread_id),
        base: base.filter(|b| !b.is_empty()),
    };
    rpc::read::<GitCommitsList, _>(env_id, &params, |list| GitCommitsView {
        commits: list.bridge(),
        error: None,
    })
    .await
}

pub async fn entries(
    env_id: &str,
    thread_id: String,
    dir: String,
    key: String,
) -> WorkspaceEntriesView {
    let params = WorkspaceEntriesParams {
        thread_id: ThreadId::from_raw(thread_id),
        dir,
    };
    crate::reads::checked::<WorkspaceEntriesList, _>(
        &crate::reads::DIRECTORIES,
        Some(key),
        env_id,
        params,
        |result| {
            result
                .map(WorkspaceEntriesView::from)
                .unwrap_or_else(rpc::Fallible::failed)
        },
        |view| view.error.is_none().then_some(1),
    )
    .await
}

pub fn search_root(project_id: String, thread_id: Option<String>) -> WorkspaceSearchRoot {
    match thread_id {
        Some(id) => WorkspaceSearchRoot::ThreadId(ThreadId::from_raw(id)),
        None => WorkspaceSearchRoot::ProjectId(ProjectId::from_raw(project_id)),
    }
}

pub async fn search(
    env_id: &str,
    root: WorkspaceSearchRoot,
    query: String,
    limit: u32,
    kind: WorkspaceSearchKind,
) -> WorkspaceSearchView {
    let params = WorkspaceSearchParams {
        root,
        kind,
        query,
        limit,
    };
    rpc::read::<WorkspaceSearchQuery, _>(env_id, &params, WorkspaceSearchView::from).await
}

fn catalog_view(catalog: WorkspaceCatalog) -> WorkspaceCatalogView {
    WorkspaceCatalogView {
        agent_id: catalog.agent_id,
        can_delegate: catalog.can_delegate,
        cwd: catalog.cwd,
        commands: catalog
            .catalog
            .slash_commands
            .into_iter()
            .map(|command| SlashCommandView {
                name: command.name,
                description: command.description,
                hint: command.input.map(|input| input.hint),
            })
            .collect(),
        skills: catalog.catalog.skills.bridge(),
        error: None,
    }
}

fn catalog_key(env_id: &str, agent_id: &str, root: &WorkspaceSearchRoot) -> Option<String> {
    with_store(env_id, |store| {
        let (project, checkout) = match root {
            WorkspaceSearchRoot::ProjectId(id) => (id, None),
            WorkspaceSearchRoot::ThreadId(id) => {
                let thread = store.env().thread(id)?;
                if thread.worktree_removed || thread.worktree_setup.is_some() {
                    return None;
                }
                (&thread.project_id, thread.worktree_path.as_deref())
            }
        };
        Some(serde_json::json!([env_id, project, checkout, agent_id]).to_string())
    })
    .flatten()
}

pub fn recent_catalog(
    env_id: &str,
    agent_id: &str,
    root: &WorkspaceSearchRoot,
) -> Option<RecentCatalog> {
    catalog_key(env_id, agent_id, root).and_then(RecentCatalog::get)
}

pub async fn workspace_catalog(
    env_id: &str,
    agent_id: String,
    root: WorkspaceSearchRoot,
) -> WorkspaceCatalogView {
    let key = catalog_key(env_id, &agent_id, &root);
    let env_id = env_id.to_owned();
    let params = WorkspaceCatalogParams { agent_id, root };
    crate::reads::catalog(env_id.clone(), key, async move {
        rpc::read::<AgentWorkspaceCatalog, _>(&env_id, &params, catalog_view).await
    })
    .await
}

pub async fn editors(env_id: &str) -> EditorsView {
    rpc::read::<EditorList, _>(env_id, &Empty {}, |list| EditorsView {
        editors: list.bridge(),
        error: None,
    })
    .await
}

pub async fn open_editor(
    env_id: &str,
    thread_id: String,
    editor: EditorKind,
    path: Option<String>,
    line: Option<u32>,
) -> ActionResult {
    let params = EditorOpenParams {
        thread_id: ThreadId::from_raw(thread_id),
        editor: editor.into(),
        path: path.filter(|p| !p.is_empty()),
        line,
    };
    actions::done_without_detail(rpc::call::<EditorOpen>(env_id, &params).await)
}

pub async fn git_action_info(env_id: &str, thread_id: String) -> Option<GitActionInfoView> {
    let info = rpc::call::<GitActionInfoGet>(env_id, &thread_ref(thread_id))
        .await
        .ok()?;
    Some(GitActionInfoView {
        action: git_actions::resolve_quick_action(&info).into(),
        can_commit: git_actions::can_commit(&info),
        can_push: git_actions::can_push(&info),
        can_create_pr: git_actions::can_create_pr(&info),
        can_publish: git_actions::can_publish(&info),
        can_pull: git_actions::can_pull(&info),
        repo: info.repo,
        has_remote: info.has_remote,
        behind: info.behind > 0,
        branch: info.branch,
        is_default_branch: info.is_default_branch,
        can_generate: info.can_generate,
        merging: info.merging,
        unresolved_conflicts: info.unresolved_conflicts,
    })
}

pub async fn git_run_stacked_action(
    env_id: &str,
    thread_id: String,
    options: GitStackedActionOptions,
) -> GitActionView {
    let params = GitRunStackedActionParams {
        action_id: options.action_id,
        cwd: options.cwd,
        project_id: Some(ProjectId::from_raw(options.project_id)),
        thread_id: Some(ThreadId::from_raw(thread_id)),
        action: options.action.into(),
        commit_message: options.commit_message,
        file_paths: options.file_paths,
        expected_branch: options.expected_branch,
        confirm_default: options.confirm_default,
        confirm_destination: options.confirm_destination,
        feature_branch: options.feature_branch.then_some(true),
    };
    rpc::read::<GitRunStackedAction, _>(env_id, &params, stacked_action_view).await
}

fn stacked_action_view(result: GitRunStackedActionResult) -> GitActionView {
    use s1_protocol::git_action::GitPrStep;
    let pr = match result.pr {
        GitPrStep::Created {
            url, number, title, ..
        } => Some(GitPrResultView {
            url,
            number: number.get(),
            title,
            created: true,
        }),
        GitPrStep::OpenedExisting {
            url, number, title, ..
        } => Some(GitPrResultView {
            url,
            number: number.get(),
            title,
            created: false,
        }),
        GitPrStep::SkippedNotRequested => None,
    };
    let branch = match result.branch {
        GitBranchStep::Created { name } => Some(name),
        GitBranchStep::SkippedNotRequested => None,
    };
    let (commit_sha, message) = match result.commit {
        GitCommitStep::Created {
            commit_sha,
            subject,
        } => (Some(commit_sha), Some(subject)),
        GitCommitStep::SkippedNotRequested | GitCommitStep::SkippedNoChanges => (None, None),
    };
    let (branch, upstream_branch) = match result.push {
        GitPushStep::Pushed {
            branch,
            upstream_branch,
            ..
        }
        | GitPushStep::SkippedUpToDate {
            branch,
            upstream_branch,
        } => (Some(branch), upstream_branch),
        GitPushStep::SkippedNotRequested => (branch, None),
    };
    GitActionView {
        ok: true,
        branch,
        commit_sha,
        message,
        pr,
        upstream_branch,
        ..Default::default()
    }
}

pub async fn git_commit_message(
    env_id: &str,
    thread_id: String,
    file_paths: Vec<String>,
) -> GitActionView {
    let params = GitCommitMessageParams {
        thread_id: ThreadId::from_raw(thread_id),
        file_paths,
    };
    rpc::read::<GitCommitMessageGenerate, _>(env_id, &params, |result| GitActionView {
        ok: true,
        message: Some(result.message),
        ..Default::default()
    })
    .await
}

pub async fn git_pull(env_id: &str, thread_id: String) -> GitActionView {
    rpc::read::<GitPull, _>(env_id, &thread_ref(thread_id), |result| GitActionView {
        ok: true,
        pull: Some(result.into()),
        ..Default::default()
    })
    .await
}

#[cfg(test)]
mod tests {
    use s1_protocol::{ErrorCode, RpcError};

    use super::*;

    #[test]
    fn git_action_failures_surface_the_daemon_details() {
        let error = RpcError::new(ErrorCode::Internal)
            .with("reason", "default_branch")
            .with("branch", "main")
            .with("stderr", "rejected");
        let view = GitActionView::failed(error.into());
        assert!(!view.ok);
        assert_eq!(view.code, Some(FailureCode::Internal));
        assert_eq!(view.reason.as_deref(), Some("default_branch"));
        assert_eq!(view.branch.as_deref(), Some("main"));
        assert_eq!(view.stderr, "rejected");
        assert_eq!(view.stdout, "");
    }

    #[test]
    fn rollback_failures_keep_their_reason_and_backup() {
        let error = RpcError::new(ErrorCode::RollbackFailed)
            .with("reason", "shared-workspace")
            .with("backup", "refs/s1/backup/1");
        let view = RollbackView::failed(error.into());
        assert_eq!(view.error, Some(FailureCode::RollbackFailed));
        assert_eq!(view.reason, Some(RollbackReason::SharedWorkspace));
        assert_eq!(view.backup.as_deref(), Some("refs/s1/backup/1"));
    }

    #[test]
    fn copied_views_convert_ids_counts_and_nested_lists() {
        let diff = GitDiff {
            base_ref: Some("main".into()),
            files: vec![GitDiffFile {
                path: "a.rs".into(),
                old_path: None,
                status: s1_protocol::workbench::GitFileStatus::Modified,
                additions: 2,
                deletions: 1,
                binary: false,
                too_large: false,
            }],
            patch: "@@".into(),
            truncated: true,
        };
        let view = GitDiffView::from(diff);
        assert_eq!(view.files[0].status, GitFileStatus::Modified);
        assert_eq!(view.files[0].additions, 2);
        assert!(view.truncated && view.error.is_none());
        let commit = GitCommit {
            sha: "abc".into(),
            short: "a".into(),
            subject: "s".into(),
            author: "me".into(),
            time_ms: 1_700_000_000_000,
        };
        assert_eq!(GitCommitView::from(commit).time_ms, 1_700_000_000_000.0);
    }
}
