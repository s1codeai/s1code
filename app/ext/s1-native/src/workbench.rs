use s1_protocol::Op;
use s1_protocol::checkpoint::{CheckpointRollbackParams, RollbackFailure};
use s1_protocol::ids::{ProjectId, ThreadId, TurnId};
use s1_protocol::model::WorkspaceCatalogParams;
use s1_protocol::ops::{
    AgentWorkspaceCatalog, CheckpointRollback, EditorList, EditorOpen, Empty, GitCommitsList,
    GitDiffGet, GitRefsList, GitStatusRefresh, GitSummaryGet, ProjectRef, ProjectWorktreeRefsGet,
    ThreadContextGet, ThreadRef, UsageSummaryGet, UsageSummaryParams, WorkspaceEntriesList,
    WorkspaceSearchQuery,
};
use s1_protocol::workbench::{
    DiffStat, EditorOpenParams, GitCommitsParams, GitDiffParams, WorkspaceEntriesParams,
    WorkspaceSearchKind, WorkspaceSearchParams, WorkspaceSearchRoot,
};

use crate::codes::EditorKind;
use crate::failure::{ActionResult, FailureCode};
use crate::session;
use crate::views::{
    ContextFileView, ContextReportView, ContextSliceView, ContextToolView, DiffStatView,
    EditorView, EditorsView, GitCommitView, GitCommitsView, GitDiffFileView, GitDiffOptions,
    GitDiffView, GitRefView, GitRefsView, GitSummaryView, ProviderSkillView, RollbackView,
    SearchHitView, SlashCommandView, UsageBucketView, UsageDayView, UsageSessionsView,
    UsageSummaryView, WorkspaceCatalogView, WorkspaceEntriesView, WorkspaceEntryView,
    WorkspaceSearchView, WorktreeOptionsView,
};

pub trait Fallible: Default {
    fn set_error(&mut self, code: FailureCode);
}

macro_rules! fallible {
    ($($view:ty),+ $(,)?) => {
        $(impl Fallible for $view {
            fn set_error(&mut self, code: FailureCode) {
                self.error = Some(code);
            }
        })+
    };
}

fallible!(
    UsageSummaryView,
    ContextReportView,
    RollbackView,
    GitSummaryView,
    GitDiffView,
    GitRefsView,
    GitCommitsView,
    WorkspaceEntriesView,
    WorkspaceSearchView,
    WorkspaceCatalogView,
    EditorsView,
);

pub fn failed<V: Fallible>(code: FailureCode) -> V {
    let mut view = V::default();
    view.set_error(code);
    view
}

async fn request<O: Op, V: Fallible>(params: O::Params, map: impl FnOnce(O::Output) -> V) -> V {
    let Some(session) = session::current() else {
        return failed(FailureCode::Disconnected);
    };
    match session.request::<O>(&params).await {
        Ok(output) => map(output),
        Err(error) => failed(error.code.into()),
    }
}

fn thread_ref(thread_id: String) -> ThreadRef {
    ThreadRef {
        thread_id: ThreadId::from_raw(thread_id),
    }
}

fn stat(stat: DiffStat) -> DiffStatView {
    DiffStatView {
        files: stat.files,
        additions: stat.additions,
        deletions: stat.deletions,
    }
}

pub async fn usage_summary(
    since: f64,
    history_since: Option<f64>,
    bucket_starts: Vec<f64>,
    history_starts: Vec<f64>,
) -> UsageSummaryView {
    request::<UsageSummaryGet, _>(
        UsageSummaryParams {
            since: since as i64,
            history_since: history_since.map(|at| at as i64),
            bucket_starts: bucket_starts.into_iter().map(|at| at as i64).collect(),
            history_starts: history_starts.into_iter().map(|at| at as i64).collect(),
        },
        |summary| UsageSummaryView {
            buckets: summary
                .buckets
                .into_iter()
                .map(|b| UsageBucketView {
                    agent_id: b.agent_id,
                    model_id: b.model_id,
                    hour: b.hour as f64,
                    start: b.start.map(|at| at as f64),
                    turns: b.turns as f64,
                    input_tokens: b.input_tokens as f64,
                    output_tokens: b.output_tokens as f64,
                    stream_ms: b.stream_ms as f64,
                    stream_tokens: b.stream_tokens as f64,
                    cost_usd: b.cost_nanos.map(|value| value as f64 / 1e9),
                    priced_turns: b.priced_turns as f64,
                    cache_read_tokens: b.cache_read_tokens as f64,
                    cache_write_tokens: b.cache_write_tokens as f64,
                    timed_turns: b.timed_turns as f64,
                    cache_savings_usd: b.cache_savings_nanos.map(|value| value as f64 / 1e9),
                    unrated_cache_reads: b.unrated_cache_reads as f64,
                })
                .collect(),
            history: summary
                .history
                .into_iter()
                .map(|day| UsageDayView {
                    day: day.day as f64,
                    start: day.start.map(|at| at as f64),
                    tokens: day.tokens as f64,
                    turns: day.turns as f64,
                    cost_usd: day.cost_nanos.map(|value| value as f64 / 1e9),
                    priced_turns: day.priced_turns as f64,
                })
                .collect(),
            sessions: summary
                .sessions
                .into_iter()
                .map(|(agent_id, count)| UsageSessionsView {
                    agent_id,
                    count: count as f64,
                })
                .collect(),
            error: None,
        },
    )
    .await
}

pub async fn context(thread_id: String) -> ContextReportView {
    request::<ThreadContextGet, _>(thread_ref(thread_id), |c| match c.report {
        None => ContextReportView::default(),
        Some(r) => ContextReportView {
            available: true,
            used: r.used as f64,
            window: r.window as f64,
            model: r.model,
            slices: r
                .slices
                .into_iter()
                .map(|s| ContextSliceView {
                    kind: s.kind.into(),
                    tokens: s.tokens as f64,
                })
                .collect(),
            mcp_tools: r
                .mcp_tools
                .into_iter()
                .map(|t| ContextToolView {
                    name: t.name,
                    server: t.server,
                    tokens: t.tokens as f64,
                    loaded: t.loaded,
                })
                .collect(),
            memory_files: r
                .memory_files
                .into_iter()
                .map(|f| ContextFileView {
                    path: f.path,
                    tokens: f.tokens as f64,
                })
                .collect(),
            updated_at: r.updated_at as f64,
            error: None,
        },
    })
    .await
}

pub async fn rollback(thread_id: String, turn_id: String, restore_files: bool) -> RollbackView {
    let Some(session) = session::current() else {
        return failed(FailureCode::Disconnected);
    };
    let params = CheckpointRollbackParams {
        thread_id: ThreadId::from_raw(thread_id.clone()),
        turn_id: TurnId::from_raw(turn_id),
        restore_files,
    };
    match session.request::<CheckpointRollback>(&params).await {
        Ok(output) => {
            let draft = s1_client_core::draft::Draft::from_message(
                output.prompt.clone().unwrap_or_default(),
                output.context,
            );
            crate::client::replace_draft(thread_id, draft);
            RollbackView {
                prompt: output.prompt,
                ..RollbackView::default()
            }
        }
        Err(error) => {
            let text = |key: &str| error.params.get(key).and_then(|v| v.as_str());
            RollbackView {
                reason: text("reason")
                    .and_then(RollbackFailure::parse)
                    .map(Into::into),
                backup: text("backup").map(str::to_owned),
                error: Some(error.code.into()),
                ..RollbackView::default()
            }
        }
    }
}

pub async fn project_worktree_options(project_id: String) -> Option<WorktreeOptionsView> {
    let session = session::current()?;
    let project_id = ProjectId::from_raw(project_id);
    let refs = session
        .request::<ProjectWorktreeRefsGet>(&ProjectRef {
            project_id: project_id.clone(),
        })
        .await
        .ok()?;
    crate::state::with_store(|store| {
        let options = s1_client_core::workspace::worktree_options(store.env(), &project_id, &refs);
        let (previous_path, previous_branch) = options.previous.map_or((None, None), |previous| {
            (Some(previous.path), previous.branch)
        });
        let view = |branch: &s1_protocol::workbench::GitRef| GitRefView {
            name: branch.name.clone(),
            remote: branch.remote,
        };
        WorktreeOptionsView {
            repository: options.available,
            has_remote: refs.has_remote,
            prefer_worktree: options.prefer_worktree,
            start_from_origin: options.start_from_origin,
            base_ref: options.base_ref.as_ref().map(view),
            branches: refs.refs.branches.iter().map(view).collect(),
            previous_path,
            previous_branch,
        }
    })
}

pub async fn refresh_git_status(thread_id: String) {
    if let Some(session) = session::current() {
        let _ = session
            .request::<GitStatusRefresh>(&thread_ref(thread_id))
            .await;
    }
}

pub async fn summary(thread_id: String) -> GitSummaryView {
    request::<GitSummaryGet, _>(thread_ref(thread_id), |s| GitSummaryView {
        repo: s.repo,
        branch: s.branch,
        upstream: s.upstream,
        ahead: s.ahead,
        behind: s.behind,
        base_ref: s.base_ref,
        against_base: stat(s.against_base),
        uncommitted: stat(s.uncommitted),
        error: None,
    })
    .await
}

pub async fn diff(thread_id: String, options: GitDiffOptions) -> GitDiffView {
    let params = GitDiffParams {
        thread_id: ThreadId::from_raw(thread_id),
        scope: options.scope.into(),
        base: options.base.filter(|b| !b.is_empty()),
        commit: options.commit.filter(|c| !c.is_empty()),
        turn_id: options
            .turn_id
            .filter(|t| !t.is_empty())
            .map(s1_protocol::ids::TurnId::from_raw),
        ignore_whitespace: options.ignore_whitespace,
        path: options.path.filter(|p| !p.is_empty()),
    };
    request::<GitDiffGet, _>(params, |d| GitDiffView {
        base_ref: d.base_ref,
        files: d
            .files
            .into_iter()
            .map(|f| GitDiffFileView {
                path: f.path,
                old_path: f.old_path,
                status: f.status.into(),
                additions: f.additions,
                deletions: f.deletions,
                binary: f.binary,
                too_large: f.too_large,
            })
            .collect(),
        patch: d.patch,
        truncated: d.truncated,
        error: None,
    })
    .await
}

pub async fn refs(thread_id: String) -> GitRefsView {
    request::<GitRefsList, _>(thread_ref(thread_id), |r| GitRefsView {
        default_base: r.default_base,
        branches: r
            .branches
            .into_iter()
            .map(|b| GitRefView {
                name: b.name,
                remote: b.remote,
            })
            .collect(),
        error: None,
    })
    .await
}

pub async fn commits(thread_id: String, base: Option<String>) -> GitCommitsView {
    let params = GitCommitsParams {
        thread_id: ThreadId::from_raw(thread_id),
        base: base.filter(|b| !b.is_empty()),
    };
    request::<GitCommitsList, _>(params, |list| GitCommitsView {
        commits: list
            .into_iter()
            .map(|c| GitCommitView {
                sha: c.sha,
                short: c.short,
                subject: c.subject,
                author: c.author,
                time_ms: c.time_ms as f64,
            })
            .collect(),
        error: None,
    })
    .await
}

pub async fn entries(thread_id: String, dir: String) -> WorkspaceEntriesView {
    let params = WorkspaceEntriesParams {
        thread_id: ThreadId::from_raw(thread_id),
        dir,
    };
    request::<WorkspaceEntriesList, _>(params, |e| WorkspaceEntriesView {
        root: e.root,
        dir: e.dir,
        entries: e
            .entries
            .into_iter()
            .map(|entry| WorkspaceEntryView {
                name: entry.name,
                path: entry.path,
                kind: entry.kind.into(),
                ignored: entry.ignored,
                git: entry.git.map(Into::into),
                changed_inside: entry.changed_inside,
                size_bytes: entry.size_bytes.map(|size| size as f64),
                binary: entry.binary,
            })
            .collect(),
        truncated: e.truncated,
        error: None,
    })
    .await
}

pub async fn search(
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
    request::<WorkspaceSearchQuery, _>(params, |s| WorkspaceSearchView {
        entries: s
            .entries
            .into_iter()
            .map(|hit| SearchHitView {
                path: hit.path,
                kind: hit.kind.into(),
            })
            .collect(),
        truncated: s.truncated,
        error: None,
    })
    .await
}

pub async fn workspace_catalog(
    agent_id: String,
    root: WorkspaceSearchRoot,
) -> WorkspaceCatalogView {
    request::<AgentWorkspaceCatalog, _>(WorkspaceCatalogParams { agent_id, root }, |c| {
        WorkspaceCatalogView {
            agent_id: c.agent_id,
            cwd: c.cwd,
            commands: c
                .catalog
                .slash_commands
                .into_iter()
                .map(|command| SlashCommandView {
                    name: command.name,
                    description: command.description,
                    hint: command.input.map(|input| input.hint),
                })
                .collect(),
            skills: c
                .catalog
                .skills
                .into_iter()
                .map(|skill| ProviderSkillView {
                    name: skill.name,
                    description: skill.description,
                    scope: skill.scope.map(Into::into),
                    invoke: skill.invoke,
                })
                .collect(),
            error: None,
        }
    })
    .await
}

pub async fn editors() -> EditorsView {
    request::<EditorList, _>(Empty {}, |list| EditorsView {
        editors: list
            .into_iter()
            .map(|editor| EditorView {
                id: editor.id,
                kind: editor.kind.into(),
            })
            .collect(),
        error: None,
    })
    .await
}

pub async fn open_editor(
    thread_id: String,
    editor: EditorKind,
    path: Option<String>,
    line: Option<u32>,
) -> ActionResult {
    let Some(session) = session::current() else {
        return ActionResult::failed(FailureCode::Disconnected);
    };
    let params = EditorOpenParams {
        thread_id: ThreadId::from_raw(thread_id),
        editor: editor.into(),
        path: path.filter(|p| !p.is_empty()),
        line,
    };
    match session.request::<EditorOpen>(&params).await {
        Ok(_) => ActionResult::ok(),
        Err(error) => ActionResult::failed(error.code),
    }
}

fn git_action_error(error: s1_protocol::RpcError) -> crate::views::GitActionView {
    let text = |key: &str| {
        error
            .params
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    crate::views::GitActionView {
        code: Some(error.code.into()),
        reason: text("reason"),
        remote_ref: text("remote_ref"),
        branch: text("branch"),
        commit_sha: text("commit_sha"),
        stdout: text("stdout").unwrap_or_default(),
        stderr: text("stderr").unwrap_or_default(),
        ..Default::default()
    }
}

async fn git_action<O: Op>(
    params: O::Params,
    map: impl FnOnce(O::Output) -> crate::views::GitActionView,
) -> crate::views::GitActionView {
    match session::current() {
        Some(session) => match session.request::<O>(&params).await {
            Ok(result) => map(result),
            Err(error) => git_action_error(error),
        },
        None => git_action_error(s1_protocol::ErrorCode::Disconnected.into()),
    }
}

pub async fn git_action_info(thread_id: String) -> Option<crate::views::GitActionInfoView> {
    let info = session::current()?
        .request::<s1_protocol::ops::GitActionInfoGet>(&thread_ref(thread_id))
        .await
        .ok()?;
    Some(crate::views::GitActionInfoView {
        action: s1_client_core::git_actions::resolve_quick_action(&info).into(),
        can_commit: s1_client_core::git_actions::can_commit(&info),
        can_push: s1_client_core::git_actions::can_push(&info),
        repo: info.repo,
        branch: info.branch,
        is_default_branch: info.is_default_branch,
        can_generate: info.can_generate,
        merging: info.merging,
        unresolved_conflicts: info.unresolved_conflicts,
    })
}

pub async fn git_commit(
    thread_id: String,
    options: crate::views::GitCommitOptions,
) -> crate::views::GitActionView {
    let params = s1_protocol::workbench::GitCommitParams {
        thread_id: ThreadId::from_raw(thread_id),
        message: options.message,
        file_paths: options.file_paths,
        expected_branch: options.expected_branch,
        confirm_default: options.confirm_default,
        feature_branch: options.feature_branch,
    };
    git_action::<s1_protocol::ops::GitCommitCreate>(params, |result| crate::views::GitActionView {
        ok: true,
        branch: Some(result.branch),
        commit_sha: Some(result.commit_sha),
        stdout: result.stdout,
        stderr: result.stderr,
        ..Default::default()
    })
    .await
}

pub async fn git_commit_message(
    thread_id: String,
    file_paths: Vec<String>,
) -> crate::views::GitActionView {
    git_action::<s1_protocol::ops::GitCommitMessageGenerate>(
        s1_protocol::workbench::GitCommitMessageParams {
            thread_id: ThreadId::from_raw(thread_id),
            file_paths,
        },
        |result| crate::views::GitActionView {
            ok: true,
            message: Some(result.message),
            ..Default::default()
        },
    )
    .await
}

pub async fn git_pull(thread_id: String) -> crate::views::GitActionView {
    git_action::<s1_protocol::ops::GitPull>(thread_ref(thread_id), |_| {
        crate::views::GitActionView {
            ok: true,
            ..Default::default()
        }
    })
    .await
}

pub async fn git_push(
    thread_id: String,
    expected_branch: Option<String>,
    confirm_default: bool,
    confirm_destination: Option<String>,
) -> crate::views::GitActionView {
    let params = s1_protocol::workbench::GitPushParams {
        thread_id: ThreadId::from_raw(thread_id),
        expected_branch,
        confirm_default,
        confirm_destination,
    };
    git_action::<s1_protocol::ops::GitPush>(params, |result| crate::views::GitActionView {
        ok: true,
        branch: Some(result.branch),
        upstream_branch: result.upstream_branch,
        stdout: result.stdout,
        stderr: result.stderr,
        ..Default::default()
    })
    .await
}
