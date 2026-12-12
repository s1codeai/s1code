use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use s1_protocol::platform::canonicalize;
use s1_protocol::workbench::{
    ThreadSelectBranchParams, VcsCreateRefParams, VcsCreateRefResult, VcsListRefsParams,
    VcsListRefsResult, VcsRef, VcsRefFailure, VcsRefKind, VcsSwitchRefParams, VcsSwitchRefResult,
    WorkspaceSearchRoot,
};
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::OwnedMutexGuard;

use crate::engine::Engine;
use crate::sync::LockExt;
use crate::worktree::{directory::real_location, registration};

use super::process::{GitCommand, GitProcessError};
use super::{Git, LISTING_MAX_OUTPUT_BYTES, RemoteLookup, git_failed, thread_status};

const HEADS: &str = "refs/heads/";
const REMOTES: &str = "refs/remotes/";
const REF_PAGE_SIZE: u32 = 100;
const SNAPSHOT_CAPACITY: usize = 64;
const SNAPSHOT_TTL: Duration = Duration::from_secs(120);
const CONFIG_RETRIES: u8 = 10;

#[derive(Clone)]
struct RefRecord {
    full_name: String,
    last_commit: i64,
    symbolic: bool,
    upstream: Option<String>,
}

impl RefRecord {
    fn parse(row: &str) -> Option<Self> {
        let mut fields = row.split('\t');
        let full_name = fields.next()?.to_owned();
        let last_commit = fields.next()?.parse().unwrap_or(0);
        let symbolic = !fields.next()?.is_empty();
        let upstream = fields.next()?;
        Some(Self {
            full_name,
            last_commit,
            symbolic,
            upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
        })
    }

    fn entry(&self, view: &RefView<'_>) -> Option<VcsRef> {
        if self.symbolic {
            return None;
        }
        if let Some(name) = self.full_name.strip_prefix(HEADS) {
            let current = Some(name) == view.current;
            return Some(VcsRef {
                name: name.to_owned(),
                is_remote: Some(false),
                remote_name: None,
                upstream_ref: self.upstream.clone(),
                current,
                is_default: view.default.is_some_and(|(_, branch)| name == branch),
                worktree_path: if current {
                    Some(view.root.to_string_lossy().into_owned())
                } else {
                    view.occupied.get(self.full_name.as_str()).cloned()
                },
            });
        }
        let name = self.full_name.strip_prefix(REMOTES)?;
        let remote = remote_name(name, view.remotes);
        let is_default = view.default.is_some_and(|(primary, branch)| {
            remote.is_some_and(|remote| {
                primary == remote && remote_branch(name, remote) == Some(branch)
            })
        });
        Some(VcsRef {
            name: name.to_owned(),
            is_remote: Some(true),
            remote_name: remote.map(str::to_owned),
            upstream_ref: None,
            current: false,
            is_default,
            worktree_path: None,
        })
    }
}

struct RefView<'a> {
    root: &'a Path,
    current: Option<&'a str>,
    default: Option<(&'a str, &'a str)>,
    remotes: &'a [String],
    occupied: HashMap<&'a str, String>,
}

struct Snapshot {
    read_at: Instant,
    refs: Arc<[RefRecord]>,
}

#[derive(Default)]
pub(crate) struct RefSnapshots(Mutex<HashMap<PathBuf, Snapshot>>);

impl RefSnapshots {
    fn get(&self, common: &Path) -> Option<Arc<[RefRecord]>> {
        self.0
            .locked()
            .get(common)
            .filter(|snapshot| snapshot.read_at.elapsed() < SNAPSHOT_TTL)
            .map(|snapshot| Arc::clone(&snapshot.refs))
    }

    fn store(&self, common: &Path, refs: Arc<[RefRecord]>) {
        let mut entries = self.0.locked();
        entries.retain(|_, snapshot| snapshot.read_at.elapsed() < SNAPSHOT_TTL);
        if entries.len() >= SNAPSHOT_CAPACITY
            && !entries.contains_key(common)
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, snapshot)| snapshot.read_at)
                .map(|(path, _)| path.clone())
        {
            entries.remove(&oldest);
        }
        entries.insert(
            common.to_owned(),
            Snapshot {
                read_at: Instant::now(),
                refs,
            },
        );
    }

    pub(super) fn invalidate(&self, common: &Path) {
        self.0.locked().remove(common);
    }
}

fn remote_branch<'a>(name: &'a str, remote: &str) -> Option<&'a str> {
    name.strip_prefix(remote)?
        .strip_prefix('/')
        .filter(|branch| !branch.is_empty())
}

fn remote_name<'a>(name: &str, remotes: &'a [String]) -> Option<&'a str> {
    remotes
        .iter()
        .map(String::as_str)
        .filter(|remote| remote_branch(name, remote).is_some())
        .max_by_key(|remote| remote.len())
}

fn fold(name: &str) -> String {
    name.to_lowercase().replace('ς', "σ")
}

fn ref_query(query: Option<&str>) -> Result<Option<String>, RpcError> {
    query
        .map(|query| {
            let query = query.trim_ascii();
            if query.is_empty() || query.encode_utf16().count() > 4_096 {
                return Err(ErrorCode::InvalidParams.into());
            }
            Ok(fold(query))
        })
        .transpose()
}

fn visible_refs(
    refs: &[RefRecord],
    view: &RefView<'_>,
    kind: VcsRefKind,
    include_matching: bool,
    query: Option<&str>,
) -> Vec<VcsRef> {
    let local_names: HashSet<_> = refs
        .iter()
        .filter(|entry| !entry.symbolic)
        .filter_map(|entry| entry.full_name.strip_prefix(HEADS))
        .collect();
    let mut visible: Vec<_> = refs
        .iter()
        .filter_map(|record| {
            let entry = record.entry(view)?;
            let remote = entry.is_remote == Some(true);
            let matches_kind = match kind {
                VcsRefKind::All => true,
                VcsRefKind::Local => !remote,
                VcsRefKind::Remote => remote,
            };
            let hidden = remote
                && !include_matching
                && (kind != VcsRefKind::Remote && local_names.contains(entry.name.as_str())
                    || entry.remote_name.as_deref() == Some("origin")
                        && remote_branch(&entry.name, "origin")
                            .is_some_and(|name| local_names.contains(name)));
            let folded = fold(&entry.name);
            (matches_kind && !hidden && query.is_none_or(|query| folded.contains(query)))
                .then_some((entry, record.last_commit, folded))
        })
        .collect();
    visible.sort_by(
        |(left, left_commit, left_name), (right, right_commit, right_name)| {
            right
                .current
                .cmp(&left.current)
                .then(right.is_default.cmp(&left.is_default))
                .then(left.is_remote.cmp(&right.is_remote))
                .then(right_commit.cmp(left_commit))
                .then(left_name.cmp(right_name))
                .then(left.name.cmp(&right.name))
        },
    );
    visible.into_iter().map(|(entry, _, _)| entry).collect()
}

enum SwitchTarget {
    Local(String),
    Git(String),
}

impl Git {
    pub(super) async fn ref_worktree_root(&self) -> Result<Option<PathBuf>, RpcError> {
        let args = ["rev-parse", "--show-toplevel"];
        let result = self.command(&args).allow_non_zero_exit().run().await;
        match result {
            Ok(output) if output.success() => {
                canonicalize(output.stdout_text().trim_end_matches('\n'))
                    .map(Some)
                    .map_err(|_| git_failed(&args))
            }
            Ok(output)
                if output.stderr_text().lines().any(|line| {
                    line.starts_with("fatal: not a git repository")
                        || line.starts_with("fatal: gitfile does not point to a valid repository")
                        || line == "fatal: this operation must be run in a work tree"
                }) =>
            {
                Ok(None)
            }
            Err(GitProcessError::MissingCwd) => Ok(None),
            Ok(_) | Err(_) => Err(git_failed(&args)),
        }
    }

    pub(super) async fn ref_common_dir(&self) -> Result<PathBuf, RpcError> {
        let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let dir = self.line(&args).await.ok_or_else(|| git_failed(&args))?;
        canonicalize(&dir).map_err(|_| git_failed(&args))
    }

    async fn ref_records(&self, patterns: &[&str]) -> Result<Vec<RefRecord>, RpcError> {
        let mut args = [
            "for-each-ref",
            "--format=%(refname)%09%(committerdate:unix)%09%(symref)%09%(upstream)",
        ]
        .to_vec();
        args.extend_from_slice(patterns);
        let output = self
            .run(
                &args,
                self.command(&args)
                    .timeout(Duration::from_secs(30))
                    .max_output_bytes(LISTING_MAX_OUTPUT_BYTES),
            )
            .await?;
        if output.stdout_truncated {
            return Err(git_failed(&args));
        }
        output
            .stdout_text()
            .lines()
            .map(|row| RefRecord::parse(row).ok_or_else(|| git_failed(&args)))
            .collect()
    }

    async fn ref_remotes(&self) -> Result<Vec<String>, RpcError> {
        let bytes = self.stdout(&["remote"]).await?;
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .map(str::to_owned)
            .collect())
    }

    async fn ref_default(&self, remotes: &[String]) -> Option<(String, String)> {
        if let Some(branch) = self.remote_default("origin", RemoteLookup::LocalRefs).await {
            return Some(("origin".into(), branch));
        }
        let first = remotes
            .first()
            .filter(|_| !remotes.iter().any(|remote| remote == "origin"))?;
        self.remote_default(first, RemoteLookup::LocalRefs)
            .await
            .map(|branch| (first.clone(), branch))
    }

    async fn branch_checkout(&self, full_ref: &str) -> Result<Option<PathBuf>, RpcError> {
        let registered = registration::registered(&self.root)
            .await
            .map_err(|_| git_failed(&["worktree"]))?;
        Ok(registered
            .iter()
            .find(|entry| !entry.prunable && entry.branch.as_deref() == Some(full_ref))
            .and_then(|entry| canonicalize(&entry.path).ok()))
    }

    async fn selected_ref_is_default(
        &self,
        name: &str,
        full_local_ref: &str,
    ) -> Result<bool, RpcError> {
        let remotes = self.ref_remotes().await?;
        let Some((remote, default)) = self.ref_default(&remotes).await else {
            return Ok(false);
        };
        if name == default {
            return Ok(true);
        }
        Ok(remote_branch(name, &remote) == Some(default.as_str())
            && !self
                .ref_records(&[full_local_ref])
                .await?
                .iter()
                .any(|record| record.full_name == full_local_ref))
    }

    async fn prepare_ref_switch(&self, name: &str) -> Result<SwitchTarget, RpcError> {
        let refs = self.ref_records(&[HEADS, REMOTES]).await?;
        if refs
            .iter()
            .any(|record| record.full_name.strip_prefix(HEADS) == Some(name))
        {
            return Ok(SwitchTarget::Local(name.to_owned()));
        }
        let remote_ref = format!("{REMOTES}{name}");
        if !refs.iter().any(|record| record.full_name == remote_ref) {
            return Ok(SwitchTarget::Git(name.to_owned()));
        }
        if let Some(tracking) = refs.iter().find_map(|record| {
            record
                .full_name
                .strip_prefix(HEADS)
                .filter(|_| record.upstream.as_deref() == Some(remote_ref.as_str()))
        }) {
            return Ok(SwitchTarget::Local(validate_ref_name(tracking)?.to_owned()));
        }
        let remotes = self.ref_remotes().await?;
        let candidate = remote_name(name, &remotes)
            .and_then(|remote| remote_branch(name, remote))
            .or_else(|| name.split_once('/').map(|(_, branch)| branch))
            .ok_or_else(|| ref_error(VcsRefFailure::RefNotFound))?;
        let candidate = validate_ref_name(candidate)?;
        self.create_tracking_ref(candidate, &remote_ref).await?;
        Ok(SwitchTarget::Local(candidate.to_owned()))
    }

    async fn create_tracking_ref(&self, name: &str, upstream: &str) -> Result<(), RpcError> {
        let oid = self
            .resolve(upstream)
            .await
            .map_err(|_| ref_error(VcsRefFailure::RefNotFound))?;
        self.run_ref_branch(&["branch", "--no-track", "--", name, &oid])
            .await?;
        let upstream_arg = format!("--set-upstream-to={upstream}");
        let mut retries = 0;
        loop {
            match self
                .run_ref_branch(&["branch", &upstream_arg, "--", name])
                .await
            {
                Ok(()) => return Ok(()),
                Err(error)
                    if error.reason == VcsRefFailure::ConfigLocked && retries < CONFIG_RETRIES =>
                {
                    retries += 1;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(error) => {
                    if let Err(cleanup) = self.clear_untracked_ref(name, &oid).await {
                        tracing::warn!(%cleanup, "could not clear incomplete tracking ref");
                    }
                    return Err(error.into());
                }
            }
        }
    }

    async fn clear_untracked_ref(&self, name: &str, oid: &str) -> Result<(), RpcError> {
        let full = format!("{HEADS}{name}");
        let records = self.ref_records(&[&full]).await?;
        let registrations = registration::registered(&self.root)
            .await
            .map_err(|_| git_failed(&["worktree"]))?;
        if records
            .iter()
            .any(|ref_record| ref_record.full_name == full && ref_record.upstream.is_none())
            && !registrations
                .iter()
                .any(|worktree| worktree.branch.as_deref() == Some(full.as_str()))
        {
            self.run_ref_branch(&["update-ref", "--no-deref", "-d", &full, oid])
                .await?;
        }
        Ok(())
    }

    async fn run_ref_branch(&self, args: &[&str]) -> Result<(), RefCommandError> {
        ref_mutation(args[0], self.command(args).timeout(Duration::from_secs(10))).await
    }

    async fn switch_ref(&self, target: SwitchTarget) -> Result<VcsSwitchRefResult, RpcError> {
        let command = match &target {
            SwitchTarget::Local(name) => self.command(&["checkout", "--no-guess", name, "--"]),
            SwitchTarget::Git(name) => self.command(&["checkout", name, "--"]),
        };
        ref_mutation("checkout", command.unbounded()).await?;
        Ok(VcsSwitchRefResult {
            ref_name: self.checked_out_branch().await?,
        })
    }
}

fn validate_ref_name(name: &str) -> Result<&str, RpcError> {
    let name = name.trim_ascii();
    if name.is_empty() || name.starts_with('-') || name.contains('\0') {
        return Err(ref_error(VcsRefFailure::InvalidRefName));
    }
    Ok(name)
}

fn ref_error(reason: VcsRefFailure) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("reason", reason.as_str())
}

#[derive(Debug, thiserror::Error)]
#[error("{reason}")]
struct RefCommandError {
    reason: VcsRefFailure,
    exit_code: Option<i32>,
}

impl From<RefCommandError> for RpcError {
    fn from(error: RefCommandError) -> Self {
        let reason = ref_error(error.reason);
        match error.exit_code {
            Some(code) => reason.with("exit_code", code),
            None => reason,
        }
    }
}

async fn ref_mutation(operation: &str, command: GitCommand) -> Result<(), RefCommandError> {
    let result = command
        .without_credential_prompts()
        .env("SSH_ASKPASS_REQUIRE", "never")
        .allow_non_zero_exit()
        .run()
        .await
        .map_err(|error| {
            tracing::warn!(operation, %error, "could not run Git ref command");
            RefCommandError {
                reason: VcsRefFailure::CommandFailed,
                exit_code: None,
            }
        })?;
    if result.success() {
        return Ok(());
    }
    Err(RefCommandError {
        reason: ref_failure(&result.stderr_text()),
        exit_code: Some(result.code),
    })
}

fn ref_failure(stderr: &str) -> VcsRefFailure {
    for line in stderr
        .lines()
        .filter(|line| line.starts_with("error:") || line.starts_with("fatal:"))
    {
        if line.contains("would be overwritten by checkout") {
            return VcsRefFailure::CheckoutWouldOverwriteChanges;
        }
        if line.contains("is already used by worktree at")
            || line.contains("is already checked out at")
        {
            return VcsRefFailure::BranchCheckedOutInWorktree;
        }
        if line.contains("a branch named ") && line.ends_with(" already exists") {
            return VcsRefFailure::BranchAlreadyExists;
        }
        if line.contains("exists; cannot create 'refs/") {
            return VcsRefFailure::RefNameConflict;
        }
        if line.contains("could not lock config file ") && line.ends_with(": File exists") {
            return VcsRefFailure::ConfigLocked;
        }
        if line.contains("not a valid branch name") {
            return VcsRefFailure::InvalidRefName;
        }
        if line.starts_with("fatal: invalid reference: ")
            || line.contains("not a valid object name")
        {
            return VcsRefFailure::RefNotFound;
        }
    }
    VcsRefFailure::CommandFailed
}

pub(super) struct RefLease {
    pub(super) git: Git,
    pub(super) common: PathBuf,
    common_lock: Option<Arc<tokio::sync::Mutex<()>>>,
    _directory: OwnedMutexGuard<()>,
    _worktree: Option<OwnedMutexGuard<()>>,
}

impl RefLease {
    pub(super) async fn lock_common(&self) -> Option<OwnedMutexGuard<()>> {
        match &self.common_lock {
            Some(lock) => Some(lock.clone().lock_owned().await),
            None => None,
        }
    }
}

impl Engine {
    fn ref_source(&self, checkout: &WorkspaceSearchRoot) -> Result<Option<PathBuf>, RpcError> {
        let project = match checkout {
            WorkspaceSearchRoot::ThreadId(id) => self.store().thread(id)?.project_id,
            WorkspaceSearchRoot::ProjectId(id) => id.clone(),
        };
        if self.store().project(&project)?.is_scratch() {
            return Ok(None);
        }
        let root = self.search_root(checkout.clone())?;
        Ok(Some(real_location(&root).unwrap_or(root)))
    }

    async fn cached_refs(
        &self,
        git: &Git,
        common: &Path,
        refresh: bool,
    ) -> Result<Arc<[RefRecord]>, RpcError> {
        let _lease = self.checkout_lock(common).lock_owned().await;
        if !refresh && let Some(snapshot) = self.ref_snapshots.get(common) {
            return Ok(snapshot);
        }
        let refs = Arc::from(git.ref_records(&[HEADS, REMOTES]).await?);
        self.ref_snapshots.store(common, Arc::clone(&refs));
        Ok(refs)
    }

    pub(crate) async fn vcs_list_refs(
        &self,
        params: VcsListRefsParams,
    ) -> Result<VcsListRefsResult, RpcError> {
        let query = ref_query(params.query.as_deref())?;
        let Some(directory) = self.ref_source(&params.checkout)? else {
            return Ok(VcsListRefsResult::default());
        };
        let git = self.git_at(&directory);
        let Some(root) = git.ref_worktree_root().await? else {
            return Ok(VcsListRefsResult::default());
        };
        let common = git.ref_common_dir().await?;
        let (cached, current, worktrees, remotes) = tokio::try_join!(
            self.cached_refs(&git, &common, params.refresh == Some(true)),
            git.checked_out_branch(),
            async {
                registration::registered(&directory)
                    .await
                    .map_err(|_| git_failed(&["worktree"]))
            },
            git.ref_remotes(),
        )?;
        let mut live = Vec::new();
        if let Some(current) = &current {
            let full = format!("{HEADS}{current}");
            if !cached.iter().any(|entry| entry.full_name == full) {
                live = git
                    .ref_records(&[&full])
                    .await?
                    .into_iter()
                    .filter(|entry| entry.full_name == full)
                    .collect();
            }
        }
        let occupied = worktrees
            .iter()
            .filter(|tree| !tree.prunable && tree.path != root)
            .filter_map(|tree| {
                Some((
                    tree.branch.as_deref()?,
                    canonicalize(&tree.path)
                        .unwrap_or_else(|_| tree.path.clone())
                        .to_string_lossy()
                        .into_owned(),
                ))
            })
            .collect();
        let default = git.ref_default(&remotes).await;
        let view = RefView {
            root: &root,
            current: current.as_deref(),
            default: default
                .as_ref()
                .map(|(remote, branch)| (remote.as_str(), branch.as_str())),
            remotes: &remotes,
            occupied,
        };
        let mut refs = cached;
        if !live.is_empty() {
            live.extend(refs.iter().cloned());
            refs = Arc::from(live);
        }
        let refs = visible_refs(
            &refs,
            &view,
            params.ref_kind.unwrap_or(VcsRefKind::All),
            params.include_matching_remote_refs == Some(true),
            query.as_deref(),
        );
        let total_count = u32::try_from(refs.len()).map_err(|_| git_failed(&["for-each-ref"]))?;
        let cursor = params.cursor.unwrap_or_default();
        let refs: Vec<_> = refs
            .into_iter()
            .skip(cursor as usize)
            .take(params.limit.unwrap_or(REF_PAGE_SIZE) as usize)
            .collect();
        let next = cursor.saturating_add(refs.len() as u32);
        Ok(VcsListRefsResult {
            is_at_repository_root: real_location(&root).map(|root| root == directory),
            refs,
            is_repo: true,
            has_primary_remote: !remotes.is_empty(),
            next_cursor: (next < total_count).then_some(next),
            total_count,
        })
    }

    pub(super) async fn reserve_ref_checkout(
        &self,
        checkout: &WorkspaceSearchRoot,
    ) -> Result<RefLease, RpcError> {
        let directory = self
            .ref_source(checkout)?
            .ok_or(ErrorCode::NotARepository)?;
        let git = self.git_at(&directory);
        let root = git
            .ref_worktree_root()
            .await?
            .ok_or(ErrorCode::NotARepository)?;
        let directory_lock = self.checkout_lock(&directory);
        let worktree_lock = self.checkout_lock(&root);
        let directory_guard = directory_lock.clone().lock_owned().await;
        let worktree_guard = if !Arc::ptr_eq(&directory_lock, &worktree_lock) {
            Some(worktree_lock.clone().lock_owned().await)
        } else {
            None
        };
        if self.ref_source(checkout)?.as_ref() != Some(&directory)
            || git.ref_worktree_root().await?.as_ref() != Some(&root)
        {
            return Err(ErrorCode::CheckoutBusy.into());
        }
        self.assert_checkout_idle(&directory, None).await?;
        let common = git.ref_common_dir().await?;
        let common_lock = self.checkout_lock(&common);
        let common_lock = (!Arc::ptr_eq(&directory_lock, &common_lock)
            && !Arc::ptr_eq(&worktree_lock, &common_lock))
        .then_some(common_lock);
        Ok(RefLease {
            git,
            common,
            common_lock,
            _directory: directory_guard,
            _worktree: worktree_guard,
        })
    }

    pub(crate) async fn vcs_switch_ref(
        &self,
        params: VcsSwitchRefParams,
    ) -> Result<VcsSwitchRefResult, RpcError> {
        let name = validate_ref_name(&params.ref_name)?;
        let lease = self.reserve_ref_checkout(&params.checkout).await?;
        let common_guard = lease.lock_common().await;
        let result = self
            .switch_reserved_ref(&lease.git, &lease.common, name, common_guard)
            .await;
        self.finish_ref_switch(lease).await;
        result
    }

    async fn switch_reserved_ref(
        &self,
        git: &Git,
        common: &Path,
        name: &str,
        common_guard: Option<OwnedMutexGuard<()>>,
    ) -> Result<VcsSwitchRefResult, RpcError> {
        let target = git.prepare_ref_switch(name).await;
        self.ref_snapshots.invalidate(common);
        let target = target?;
        self.assert_checkout_idle(&git.root, None).await?;
        match target {
            target @ SwitchTarget::Local(_) => {
                drop(common_guard);
                git.switch_ref(target).await
            }
            target @ SwitchTarget::Git(_) => {
                let result = git.switch_ref(target).await;
                drop(common_guard);
                result
            }
        }
    }

    pub(crate) async fn vcs_create_ref(
        &self,
        params: VcsCreateRefParams,
    ) -> Result<VcsCreateRefResult, RpcError> {
        let name = validate_ref_name(&params.ref_name)?;
        let lease = self.reserve_ref_checkout(&params.checkout).await?;
        {
            let _common = lease.lock_common().await;
            let created = lease.git.run_ref_branch(&["branch", "--", name]).await;
            self.ref_snapshots.invalidate(&lease.common);
            created?;
        }
        if params.switch_ref == Some(true) {
            self.assert_checkout_idle(&lease.git.root, None).await?;
            let switched = lease
                .git
                .switch_ref(SwitchTarget::Local(name.to_owned()))
                .await;
            if let (WorkspaceSearchRoot::ThreadId(id), Ok(result)) = (&params.checkout, &switched) {
                let updated = self
                    .store()
                    .remember_local_checkout_branch(id, result.ref_name.as_deref());
                if let Err(error) = updated {
                    tracing::warn!(%error, thread = %id, "could not remember the created branch");
                }
            }
            self.finish_ref_switch(lease).await;
            switched?;
        }
        Ok(VcsCreateRefResult {
            ref_name: name.to_owned(),
        })
    }

    pub(super) async fn finish_ref_switch(&self, lease: RefLease) {
        let RefLease {
            git,
            _directory,
            _worktree,
            ..
        } = lease;
        self.publish_ref_switch(git, (_directory, _worktree)).await;
    }

    async fn publish_ref_switch(&self, git: Git, reservations: impl Send) {
        let shared = self.runtime_shared().clone();
        let head = thread_status::publish_checkout_branch(&shared, &git.root, &git).await;
        drop(reservations);
        match head {
            Ok(head) => {
                tokio::spawn(async move {
                    if let Err(error) =
                        thread_status::refresh_checkout(&shared, &git.root, &git, &head, None).await
                    {
                        tracing::warn!(%error, "could not refresh Git status after switching refs");
                    }
                });
            }
            Err(error) => {
                tracing::warn!(%error, "could not publish Git branch after switching refs")
            }
        }
    }

    pub(crate) async fn select_thread_branch(
        &self,
        params: ThreadSelectBranchParams,
    ) -> Result<VcsSwitchRefResult, RpcError> {
        let id = &params.thread_id;
        let name = validate_ref_name(&params.ref_name)?;
        let thread = self.store().thread(id)?;
        let project = self.store().project(&thread.project_id)?;
        if project.is_scratch() || thread.archived {
            return Err(ErrorCode::InvalidParams.into());
        }
        let source = self.thread_workspace(id)?;
        let project_root = Path::new(&project.workspace_root);
        let project_git = self.git_at(project_root);
        let primary = project_git
            .ref_worktree_root()
            .await?
            .ok_or(ErrorCode::NotARepository)?;
        let common = project_git.ref_common_dir().await?;
        let full = format!("{HEADS}{name}");
        let occupied = project_git.branch_checkout(&full).await?;
        let original = thread.worktree_path.as_deref().map(Path::new);
        let next = s1_client_core::branch_picker::target_worktree(
            &primary,
            original,
            occupied.as_deref(),
            project_git.selected_ref_is_default(name, &full).await?,
        );
        let target = next.unwrap_or(project_root);
        let git = self.git_at(target);
        let reservations = self.reserve_branch_selection(&source, target).await?;
        if self.thread_workspace(id)? != source || git.ref_common_dir().await? != common {
            return Err(ErrorCode::CheckoutBusy.into());
        }
        if let Some(worktree) = next
            && (self
                .store()
                .worktree_claims()?
                .iter()
                .any(|claim| claim.tree.path == worktree)
                || self
                    .store()
                    .worktree_provision(worktree)?
                    .is_some_and(|provision| provision.removal_incomplete))
        {
            return Err(ErrorCode::CheckoutBusy.into());
        }
        self.assert_checkout_idle(&source, None).await?;
        if source != target {
            self.assert_checkout_idle(target, None).await?;
        }
        let result = if occupied.is_some() {
            if project_git.branch_checkout(&full).await? != occupied
                || git.checked_out_branch().await?.as_deref() != Some(name)
            {
                return Err(ErrorCode::CheckoutBusy.into());
            }
            VcsSwitchRefResult {
                ref_name: Some(name.to_owned()),
            }
        } else {
            let guard = if reservations.iter().any(|(path, _)| path == &common) {
                None
            } else {
                Some(self.checkout_lock(&common).lock_owned().await)
            };
            match self.switch_reserved_ref(&git, &common, name, guard).await {
                Ok(result) => result,
                Err(error) => {
                    self.publish_ref_switch(git, reservations).await;
                    return Err(error);
                }
            }
        };
        let path = next.map(Path::to_string_lossy);
        let updated = self
            .store()
            .select_thread_branch(
                id,
                thread.worktree_path.as_deref(),
                path.as_deref(),
                result.ref_name.as_deref(),
            )?
            .ok_or(ErrorCode::CheckoutBusy)?;
        if next != original {
            self.reload(id);
        }
        self.hub().thread_upserted(&updated);
        self.publish_ref_switch(git, reservations).await;
        Ok(result)
    }

    async fn reserve_branch_selection(
        &self,
        source: &Path,
        target: &Path,
    ) -> Result<Vec<(PathBuf, OwnedMutexGuard<()>)>, RpcError> {
        let mut paths = Vec::new();
        for path in [source, target] {
            let root = self
                .git_at(path)
                .ref_worktree_root()
                .await?
                .ok_or(ErrorCode::NotARepository)?;
            paths.extend(
                [real_location(path), real_location(&root)]
                    .into_iter()
                    .flatten(),
            );
        }
        paths.sort_by_key(|path| (Reverse(path.components().count()), path.clone()));
        paths.dedup();
        let mut reservations = Vec::new();
        for path in paths {
            let guard = self.checkout_lock(&path).lock_owned().await;
            reservations.push((path, guard));
        }
        Ok(reservations)
    }
}
