pub(crate) mod actions;
pub(crate) mod branch_name;
pub mod checkpoint;
pub mod process;
pub(crate) mod status;
pub(crate) mod worktree;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::workbench::{
    DiffScope, DiffStat, GitCommit, GitDiff, GitDiffFile, GitDiffParams, GitFileStatus, GitRef,
    GitRefs, GitSummary,
};
use s1_protocol::{ErrorCode, RpcError};

use process::{GitCommand, GitOutput};

pub const TOO_LARGE_PATCH_BYTES: usize = 200 * 1024;
pub const TOO_LARGE_LINES: u32 = 1_000;
const MAX_PATCH_BYTES: usize = 4 * 1024 * 1024;
const MAX_UNTRACKED: usize = 2_000;
const MAX_COUNTED_BYTES: u64 = 8 * 1024 * 1024;
const MAX_COMMITS: usize = 100;
const BINARY_SNIFF_BYTES: usize = 8_000;
const LISTING_MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const LISTING_TIMEOUT: Duration = Duration::from_secs(20);
const PATCH_MAX_OUTPUT_BYTES: usize = 10_000_000;

pub struct Git {
    root: PathBuf,
    path_env: Option<String>,
}

pub(crate) struct DefaultBranch {
    pub(crate) name: String,
    pub(crate) remote: Option<String>,
}

impl DefaultBranch {
    pub(crate) fn reference(&self) -> String {
        match &self.remote {
            Some(remote) => format!("refs/remotes/{remote}/{}", self.name),
            None => format!("refs/heads/{}", self.name),
        }
    }
}

pub(crate) enum DefaultBranchUnavailable {
    AmbiguousRemote,
    LocalHead,
    RemoteHead,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusMap {
    files: HashMap<String, GitFileStatus>,
    untracked_dirs: Vec<String>,
}

impl StatusMap {
    pub fn file(&self, path: &str) -> Option<GitFileStatus> {
        self.files.get(path).copied().or_else(|| {
            self.untracked_dirs
                .iter()
                .any(|dir| path.starts_with(dir.as_str()))
                .then_some(GitFileStatus::Untracked)
        })
    }

    pub fn dir(&self, path: &str) -> Option<GitFileStatus> {
        let slashed = format!("{path}/");
        self.untracked_dirs
            .iter()
            .any(|dir| slashed.starts_with(dir.as_str()))
            .then_some(GitFileStatus::Untracked)
    }

    pub fn changed_inside(&self, path: &str) -> bool {
        let slashed = format!("{path}/");
        self.files.keys().any(|file| file.starts_with(&slashed))
            || self
                .untracked_dirs
                .iter()
                .any(|dir| dir.starts_with(&slashed) || slashed.starts_with(dir.as_str()))
    }
}

struct Untracked {
    file: GitDiffFile,
    patch: Option<String>,
}

fn git_failed(args: &[&str]) -> RpcError {
    RpcError::new(ErrorCode::Internal)
        .with("tool", "git")
        .with("command", args.first().copied().unwrap_or_default())
}

pub fn missing_checkpoint() -> RpcError {
    RpcError::new(ErrorCode::NotFound).with("kind", "checkpoint")
}

fn bad_ref(name: &str) -> RpcError {
    RpcError::new(ErrorCode::InvalidParams).with("ref", name)
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl Git {
    pub fn new(root: &Path, path_env: Option<&str>) -> Self {
        Self {
            root: root.to_path_buf(),
            path_env: path_env.map(str::to_owned),
        }
    }

    fn command(&self, args: &[&str]) -> GitCommand {
        let command = GitCommand::new(&self.root)
            .args(["-c", "core.quotepath=false"])
            .args(args)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C");
        match &self.path_env {
            Some(path) => command.env("PATH", path),
            None => command,
        }
    }

    async fn run(&self, args: &[&str], command: GitCommand) -> Result<GitOutput, RpcError> {
        command.run().await.map_err(|_| git_failed(args))
    }

    async fn stdout(&self, args: &[&str]) -> Result<Vec<u8>, RpcError> {
        Ok(self.run(args, self.command(args)).await?.stdout)
    }

    async fn listing(&self, args: &[&str], separator: u8) -> Result<Vec<u8>, RpcError> {
        let command = self
            .command(args)
            .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
            .timeout(LISTING_TIMEOUT);
        Ok(whole_records(self.run(args, command).await?, separator))
    }

    async fn patch(&self, args: &[&str]) -> Result<(String, bool), RpcError> {
        let command = self.command(args).max_output_bytes(PATCH_MAX_OUTPUT_BYTES);
        let output = self.run(args, command).await?;
        let mut text = lossy(&output.stdout);
        if output.stdout_truncated {
            let end = text.rfind("\ndiff --git ").map_or(0, |at| at + 1);
            text.truncate(end);
        }
        Ok((text, output.stdout_truncated))
    }

    async fn line(&self, args: &[&str]) -> Option<String> {
        let text = lossy(&self.stdout(args).await.ok()?).trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    pub async fn is_repo(&self) -> bool {
        self.line(&["rev-parse", "--is-inside-work-tree"])
            .await
            .is_some_and(|out| out == "true")
    }

    async fn head(&self) -> Option<String> {
        self.line(&["rev-parse", "--verify", "-q", "HEAD^{commit}"])
            .await
    }

    async fn empty_tree(&self) -> Result<String, RpcError> {
        self.line(&["hash-object", "-t", "tree", "/dev/null"])
            .await
            .ok_or_else(|| git_failed(&["hash-object"]))
    }

    async fn head_or_empty(&self) -> Result<String, RpcError> {
        match self.head().await {
            Some(head) => Ok(head),
            None => self.empty_tree().await,
        }
    }

    async fn prefix(&self) -> String {
        self.line(&["rev-parse", "--show-prefix"])
            .await
            .unwrap_or_default()
    }

    pub(crate) async fn remote_default(&self, remote: &str, query_remote: bool) -> Option<String> {
        let prefix = format!("refs/remotes/{remote}/");
        let symbolic = format!("{prefix}HEAD");
        if let Some(reference) = self.line(&["symbolic-ref", "--quiet", &symbolic]).await
            && let Some(branch) = reference.strip_prefix(&prefix)
            && branch != "HEAD"
            && self.resolve(&reference).await.is_ok()
        {
            return Some(branch.to_owned());
        }
        if !query_remote {
            return None;
        }
        let output = self
            .command(&["ls-remote", "--symref", "--", remote, "HEAD"])
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .timeout(Duration::from_secs(5))
            .run()
            .await
            .ok()?;
        let output = std::str::from_utf8(&output.stdout).ok()?;
        output.lines().find_map(|line| {
            line.strip_prefix("ref: refs/heads/")?
                .strip_suffix("\tHEAD")
                .filter(|branch| !branch.is_empty())
                .map(str::to_owned)
        })
    }

    pub(crate) async fn default_branch(
        &self,
        query_remote: bool,
    ) -> Result<DefaultBranch, DefaultBranchUnavailable> {
        let remotes = worktree::remotes(&self.root).await;
        let primary = remotes
            .iter()
            .find(|remote| remote.as_str() == "origin")
            .or_else(|| (remotes.len() == 1).then(|| &remotes[0]));
        if let Some(remote) = primary {
            if let Some(branch) = self.remote_default(remote, query_remote).await {
                return Ok(DefaultBranch {
                    name: branch,
                    remote: Some(remote.clone()),
                });
            }
            if query_remote {
                return Err(DefaultBranchUnavailable::RemoteHead);
            }
        } else if !remotes.is_empty() {
            return Err(DefaultBranchUnavailable::AmbiguousRemote);
        }

        let local = worktree::local_branches(&self.root).await;
        if let Some(configured) = self.line(&["config", "--get", "init.defaultBranch"]).await
            && local.contains(&configured)
        {
            return Ok(DefaultBranch {
                name: configured,
                remote: None,
            });
        }
        if let [only] = local.as_slice() {
            return Ok(DefaultBranch {
                name: only.clone(),
                remote: None,
            });
        }
        let conventional: Vec<_> = local
            .iter()
            .filter(|name| matches!(name.as_str(), "main" | "master"))
            .collect();
        if let [only] = conventional.as_slice() {
            return Ok(DefaultBranch {
                name: (*only).clone(),
                remote: None,
            });
        }
        Err(DefaultBranchUnavailable::LocalHead)
    }

    pub async fn default_base(&self) -> Option<String> {
        let base = self.default_branch(false).await.ok()?;
        Some(match base.remote {
            Some(remote) => format!("{remote}/{}", base.name),
            None => base.name,
        })
    }

    async fn resolve(&self, name: &str) -> Result<String, RpcError> {
        let name = name.trim();
        if name.is_empty() || name.starts_with('-') {
            return Err(bad_ref(name));
        }
        let spec = format!("{name}^{{commit}}");
        self.line(&["rev-parse", "--verify", "-q", &spec])
            .await
            .ok_or_else(|| bad_ref(name))
    }

    async fn merge_base(&self, base: &str) -> Result<String, RpcError> {
        let base = self.resolve(base).await?;
        let Some(head) = self.head().await else {
            return Ok(base);
        };
        Ok(self
            .line(&["merge-base", &base, &head])
            .await
            .unwrap_or(base))
    }

    async fn tracked(
        &self,
        range: &[String],
        ignore_whitespace: bool,
        with_patch: bool,
        only: Option<&str>,
    ) -> Result<(Vec<GitDiffFile>, HashMap<String, String>, bool), RpcError> {
        let mut base: Vec<&str> = vec![
            "diff",
            "--relative",
            "--no-color",
            "--no-ext-diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "-M",
        ];
        if ignore_whitespace {
            base.push("-w");
        }
        base.extend(range.iter().map(String::as_str));
        let with = |extra: &[&'static str]| {
            let mut args = base.clone();
            args.extend_from_slice(extra);
            args.push("--");
            args
        };
        let numstat = self.listing(&with(&["--numstat", "-z"]), 0).await?;
        let statuses = self.listing(&with(&["--name-status", "-z"]), 0).await?;
        let mut files = merge_stats(&parse_name_status(&statuses), &parse_numstat(&numstat));
        if !with_patch {
            return Ok((files, HashMap::new(), false));
        }
        let mut patch_args = with(&[]);
        let scoped: Vec<String> = match only {
            Some(only) => files
                .iter()
                .filter(|file| file.path == only || file.old_path.as_deref() == Some(only))
                .flat_map(|file| std::iter::once(&file.path).chain(&file.old_path))
                .map(|path| format!(":(literal){path}"))
                .collect(),
            None => Vec::new(),
        };
        if only.is_some() && scoped.is_empty() {
            return Ok((files, HashMap::new(), false));
        }
        patch_args.extend(scoped.iter().map(String::as_str));
        let (text, truncated) = self.patch(&patch_args).await?;
        let patches = split_patch(&text);
        if truncated {
            for file in &mut files {
                if !file.binary
                    && file.additions + file.deletions > 0
                    && !patches.contains_key(&header_for(file))
                {
                    file.too_large = true;
                }
            }
        }
        Ok((files, patches, truncated))
    }

    fn untracked_paths(&self, listed: &[u8]) -> Vec<String> {
        listed
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(lossy)
            .take(MAX_UNTRACKED)
            .collect()
    }

    async fn untracked(&self, with_patch: bool) -> Result<Vec<Untracked>, RpcError> {
        let listed = self
            .listing(&["ls-files", "--others", "--exclude-standard", "-z"], 0)
            .await?;
        Ok(self
            .untracked_paths(&listed)
            .into_iter()
            .filter_map(|path| untracked_file(&self.root, path, with_patch))
            .collect())
    }

    pub(crate) async fn live_status(
        &self,
    ) -> Result<Option<s1_protocol::model::GitStatus>, RpcError> {
        if !self.is_repo().await {
            return Ok(None);
        }
        let status = self
            .listing(
                &[
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "-z",
                    "--untracked-files=all",
                ],
                0,
            )
            .await?;
        let branch = parse_branch(&status);
        let has_primary_remote = !worktree::remotes(&self.root).await.is_empty();
        let default = self.default_branch(false).await.ok();
        let is_default_ref = branch.head.as_deref().is_some_and(|head| match &default {
            Some(default) => default.name == head,
            None => matches!(head, "main" | "master"),
        });
        let has_upstream = branch.upstream.is_some();
        let base_count = match (&branch.head, &default) {
            (Some(_), Some(default)) if !has_upstream || !is_default_ref => self
                .line(&[
                    "rev-list",
                    "--count",
                    "--end-of-options",
                    &format!("{}..HEAD", default.reference()),
                ])
                .await
                .and_then(|count| count.parse().ok())
                .unwrap_or(0),
            _ => 0,
        };
        let ahead = if has_upstream {
            branch.ahead
        } else {
            base_count
        };
        let ahead_of_default = if is_default_ref { 0 } else { base_count };
        Ok(Some(s1_protocol::model::GitStatus {
            branch: branch.head,
            dirty_files: u32::try_from(parse_status(&status, "").files.len()).unwrap_or(u32::MAX),
            ahead,
            behind: branch.behind,
            has_upstream,
            has_primary_remote,
            is_default_ref,
            ahead_of_default,
        }))
    }

    pub async fn summary(&self) -> Result<GitSummary, RpcError> {
        if !self.is_repo().await {
            return Ok(GitSummary::default());
        }
        let status = self
            .listing(
                &[
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "-z",
                    "--untracked-files=no",
                ],
                0,
            )
            .await?;
        let branch = parse_branch(&status);
        let untracked: Vec<GitDiffFile> = self
            .untracked(false)
            .await?
            .into_iter()
            .map(|u| u.file)
            .collect();
        let head = self.head_or_empty().await?;
        let (tracked, ..) = self.tracked(&[head], false, false, None).await?;
        let uncommitted = stat(tracked.iter().chain(&untracked));
        let base_ref = self.default_base().await;
        let against_base = match &base_ref {
            Some(base) => {
                let from = self.merge_base(base).await?;
                let (tracked, ..) = self.tracked(&[from], false, false, None).await?;
                stat(tracked.iter().chain(&untracked))
            }
            None => DiffStat::default(),
        };
        Ok(GitSummary {
            repo: true,
            branch: branch.head,
            upstream: branch.upstream,
            ahead: branch.ahead,
            behind: branch.behind,
            base_ref,
            against_base,
            uncommitted,
        })
    }

    pub async fn diff(
        &self,
        params: &GitDiffParams,
        checkpoints: Option<(String, String)>,
    ) -> Result<GitDiff, RpcError> {
        if !self.is_repo().await {
            return Err(RpcError::new(ErrorCode::NotARepository));
        }
        let (range, base_ref, include_untracked) = match params.scope {
            DiffScope::Base => {
                let base = match params.base.clone() {
                    Some(base) => base,
                    None => self.default_base().await.ok_or_else(|| bad_ref("base"))?,
                };
                (vec![self.merge_base(&base).await?], Some(base), true)
            }
            DiffScope::Uncommitted => (vec![self.head_or_empty().await?], None, true),
            DiffScope::Commit => {
                let commit = params.commit.as_deref().ok_or_else(|| bad_ref("commit"))?;
                let sha = self.resolve(commit).await?;
                let parent = match self
                    .line(&["rev-parse", "--verify", "-q", &format!("{sha}^")])
                    .await
                {
                    Some(parent) => parent,
                    None => self.empty_tree().await?,
                };
                (vec![parent, sha], None, false)
            }
            DiffScope::Turn | DiffScope::Thread => {
                let (from, to) = checkpoints.ok_or_else(missing_checkpoint)?;
                let mut range = Vec::new();
                for reference in [from, to] {
                    let commit = format!("{reference}^{{commit}}");
                    if self
                        .line(&["rev-parse", "--verify", "-q", &commit])
                        .await
                        .is_none()
                    {
                        return Err(missing_checkpoint());
                    }
                    range.push(commit);
                }
                (range, None, false)
            }
        };
        let (mut files, mut patches, truncated) = self
            .tracked(
                &range,
                params.ignore_whitespace,
                true,
                params.path.as_deref(),
            )
            .await?;
        if include_untracked {
            for mut untracked in self.untracked(true).await? {
                if let Some(patch) = untracked.patch {
                    patches.insert(header_for(&untracked.file), patch);
                }
                untracked.file.too_large = false;
                files.push(untracked.file);
            }
        }
        let mut diff = assemble(base_ref, files, &patches, params.path.as_deref());
        diff.truncated |= truncated;
        Ok(diff)
    }

    pub(crate) async fn project_worktree_refs(
        &self,
    ) -> Result<s1_protocol::workbench::ProjectWorktreeRefs, RpcError> {
        let refs = match self.refs().await {
            Ok(refs) => refs,
            Err(error) if error.code == ErrorCode::NotARepository => return Ok(Default::default()),
            Err(error) => return Err(error),
        };
        let (current_branch, worktree_paths, remotes, default) = tokio::join!(
            self.line(&["symbolic-ref", "--quiet", "--short", "HEAD"]),
            worktree::worktree_paths(&self.root),
            worktree::remotes(&self.root),
            self.default_branch(false),
        );
        Ok(s1_protocol::workbench::ProjectWorktreeRefs {
            repository: true,
            has_remote: !remotes.is_empty(),
            default_remote: default.is_ok_and(|base| base.remote.is_some()),
            current_branch,
            worktree_paths: worktree_paths
                .into_iter()
                .filter_map(|path| path.canonicalize().ok())
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            worktree_aliases: Default::default(),
            refs,
        })
    }

    pub async fn refs(&self) -> Result<GitRefs, RpcError> {
        if !self.is_repo().await {
            return Err(RpcError::new(ErrorCode::NotARepository));
        }
        let listed = self
            .listing(
                &[
                    "for-each-ref",
                    "--format=%(refname)",
                    "refs/heads",
                    "refs/remotes",
                ],
                b'\n',
            )
            .await?;
        Ok(GitRefs {
            default_base: self.default_base().await,
            branches: parse_refs(&lossy(&listed)),
        })
    }

    pub async fn commits(&self, base: Option<&str>) -> Result<Vec<GitCommit>, RpcError> {
        if !self.is_repo().await {
            return Err(RpcError::new(ErrorCode::NotARepository));
        }
        let base = match base {
            Some(base) => Some(base.to_owned()),
            None => self.default_base().await,
        };
        let (Some(base), Some(_)) = (base, self.head().await) else {
            return Ok(Vec::new());
        };
        let base = self.resolve(&base).await?;
        let range = format!("{base}..HEAD");
        let limit = format!("-n{MAX_COMMITS}");
        let listed = self
            .stdout(&[
                "log",
                "--no-color",
                "--format=%H%x1f%h%x1f%s%x1f%an%x1f%ct%x1e",
                &limit,
                &range,
                "--",
            ])
            .await?;
        Ok(parse_log(&lossy(&listed)))
    }

    pub async fn status(&self) -> Option<StatusMap> {
        if !self.is_repo().await {
            return None;
        }
        let prefix = self.prefix().await;
        let out = self
            .listing(
                &[
                    "status",
                    "--porcelain=v2",
                    "-z",
                    "--untracked-files=normal",
                    "--",
                    ".",
                ],
                0,
            )
            .await
            .ok()?;
        Some(parse_status(&out, &prefix))
    }

    pub async fn ignored(&self, paths: &[String]) -> HashSet<String> {
        if paths.is_empty() {
            return HashSet::new();
        }
        let mut input = Vec::new();
        for path in paths {
            input.extend_from_slice(path.as_bytes());
            input.push(0);
        }
        let output = match self
            .command(&["check-ignore", "-z", "--stdin"])
            .allow_non_zero_exit()
            .stdin(input)
            .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
            .timeout(LISTING_TIMEOUT)
            .run()
            .await
        {
            Ok(output) => output,
            Err(_) => return HashSet::new(),
        };
        whole_records(output, 0)
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(lossy)
            .collect()
    }

    pub async fn listed_files(&self) -> Option<Vec<String>> {
        let out = self
            .listing(
                &[
                    "ls-files",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "-z",
                ],
                0,
            )
            .await
            .ok()?;
        let mut seen = HashSet::new();
        Some(
            out.split(|byte| *byte == 0)
                .filter(|part| !part.is_empty())
                .map(lossy)
                .filter(|path| seen.insert(path.clone()))
                .collect(),
        )
    }
}

fn whole_records(output: GitOutput, separator: u8) -> Vec<u8> {
    let mut bytes = output.stdout;
    if output.stdout_truncated {
        let end = bytes
            .iter()
            .rposition(|byte| *byte == separator)
            .map_or(0, |at| at + 1);
        bytes.truncate(end);
    }
    bytes
}

fn stat<'a>(files: impl Iterator<Item = &'a GitDiffFile>) -> DiffStat {
    files.fold(DiffStat::default(), |acc, file| DiffStat {
        files: acc.files + 1,
        additions: acc.additions + file.additions,
        deletions: acc.deletions + file.deletions,
    })
}

fn assemble(
    base_ref: Option<String>,
    files: Vec<GitDiffFile>,
    patches: &HashMap<String, String>,
    only: Option<&str>,
) -> GitDiff {
    let mut out = GitDiff {
        base_ref,
        ..GitDiff::default()
    };
    for mut file in files {
        let wanted = only.is_none_or(|p| file.path == p || file.old_path.as_deref() == Some(p));
        if !wanted {
            continue;
        }
        let patch = patches.get(&header_for(&file));
        let lines = file.additions + file.deletions;
        file.too_large = file.too_large
            || lines > TOO_LARGE_LINES
            || patch.is_some_and(|patch| patch.len() > TOO_LARGE_PATCH_BYTES);
        if let Some(patch) = patch
            && (!file.too_large || only.is_some())
        {
            if out.patch.len() + patch.len() > MAX_PATCH_BYTES {
                out.truncated = true;
            } else {
                out.patch.push_str(patch);
            }
        }
        out.files.push(file);
    }
    out
}

fn untracked_file(root: &Path, path: String, with_patch: bool) -> Option<Untracked> {
    let full = root.join(&path);
    let meta = std::fs::symlink_metadata(&full).ok()?;
    if meta.is_dir() {
        return None;
    }
    let size = meta.len();
    let mut file = GitDiffFile {
        path,
        old_path: None,
        status: GitFileStatus::Untracked,
        additions: 0,
        deletions: 0,
        binary: false,
        too_large: size > TOO_LARGE_PATCH_BYTES as u64,
    };
    if meta.file_type().is_symlink() {
        file.additions = 1;
        let target = std::fs::read_link(&full).ok()?;
        let text = format!("{}\n", target.display());
        let patch = with_patch.then(|| new_file_patch(&file.path, "120000", &text));
        return Some(Untracked { file, patch });
    }
    let readable = size <= MAX_COUNTED_BYTES;
    let mut bytes = Vec::new();
    let mut handle = std::fs::File::open(&full).ok()?;
    if readable {
        handle.read_to_end(&mut bytes).ok()?;
    } else {
        (&mut handle)
            .take(BINARY_SNIFF_BYTES as u64)
            .read_to_end(&mut bytes)
            .ok()?;
    }
    file.binary = bytes.iter().take(BINARY_SNIFF_BYTES).any(|byte| *byte == 0);
    if file.binary {
        let patch = with_patch.then(|| binary_patch(&file.path));
        return Some(Untracked { file, patch });
    }
    if !readable {
        return Some(Untracked { file, patch: None });
    }
    let text = String::from_utf8_lossy(&bytes);
    file.additions = text.lines().count() as u32;
    file.too_large = file.too_large || file.additions > TOO_LARGE_LINES;
    let patch = with_patch.then(|| new_file_patch(&file.path, mode(&meta), &text));
    Some(Untracked { file, patch })
}

#[cfg(unix)]
fn mode(meta: &std::fs::Metadata) -> &'static str {
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o111 != 0 {
        "100755"
    } else {
        "100644"
    }
}

#[cfg(not(unix))]
fn mode(_meta: &std::fs::Metadata) -> &'static str {
    "100644"
}

fn new_file_patch(path: &str, mode: &str, text: &str) -> String {
    let mut out = format!(
        "diff --git {} {}\nnew file mode {mode}\n",
        quote_path("a/", path),
        quote_path("b/", path)
    );
    if text.is_empty() {
        return out;
    }
    let lines: Vec<&str> = text.lines().collect();
    out.push_str(&format!(
        "--- /dev/null\n+++ {}\n@@ -0,0 +1{} @@\n",
        quote_path("b/", path),
        if lines.len() == 1 {
            String::new()
        } else {
            format!(",{}", lines.len())
        }
    ));
    for line in &lines {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    if !text.ends_with('\n') {
        out.push_str("\\ No newline at end of file\n");
    }
    out
}

fn binary_patch(path: &str) -> String {
    format!(
        "diff --git {} {}\nnew file mode 100644\nBinary files /dev/null and {} differ\n",
        quote_path("a/", path),
        quote_path("b/", path),
        quote_path("b/", path)
    )
}

pub fn quote_path(prefix: &str, path: &str) -> String {
    let needs = path
        .chars()
        .any(|c| c == '"' || c == '\\' || (c as u32) < 0x20 || c as u32 == 0x7f);
    if !needs {
        return format!("{prefix}{path}");
    }
    let mut out = String::from("\"");
    out.push_str(prefix);
    for c in path.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\{:03o}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn header_for(file: &GitDiffFile) -> String {
    let old = file.old_path.as_deref().unwrap_or(&file.path);
    format!(
        "diff --git {} {}",
        quote_path("a/", old),
        quote_path("b/", &file.path)
    )
}

pub fn split_patch(patch: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    let mut current: Option<(String, String)> = None;
    for line in patch.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if let Some((header, body)) = current.take() {
                out.insert(header, body);
            }
            let header = line.trim_end_matches(['\n', '\r']).to_owned();
            current = Some((header, line.to_owned()));
        } else if let Some((_, body)) = current.as_mut() {
            body.push_str(line);
        }
    }
    if let Some((header, body)) = current {
        out.insert(header, body);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NameStatus {
    status: GitFileStatus,
    path: String,
    old_path: Option<String>,
}

fn parse_name_status(out: &[u8]) -> Vec<NameStatus> {
    let mut parts = out.split(|byte| *byte == 0).map(lossy);
    let mut list = Vec::new();
    while let Some(code) = parts.next() {
        let Some(letter) = code.chars().next() else {
            continue;
        };
        let Some(first) = parts.next() else {
            break;
        };
        let (status, path, old_path) = match letter {
            'R' | 'C' => {
                let Some(second) = parts.next() else {
                    break;
                };
                let status = if letter == 'R' {
                    GitFileStatus::Renamed
                } else {
                    GitFileStatus::Added
                };
                let old = (letter == 'R').then_some(first);
                (status, second, old)
            }
            'A' => (GitFileStatus::Added, first, None),
            'D' => (GitFileStatus::Deleted, first, None),
            'U' => (GitFileStatus::Conflicted, first, None),
            _ => (GitFileStatus::Modified, first, None),
        };
        list.push(NameStatus {
            status,
            path,
            old_path,
        });
    }
    list
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NumStat {
    path: String,
    additions: u32,
    deletions: u32,
    binary: bool,
}

fn parse_numstat(out: &[u8]) -> Vec<NumStat> {
    let mut parts = out.split(|byte| *byte == 0).map(lossy);
    let mut list = Vec::new();
    while let Some(record) = parts.next() {
        let mut fields = record.splitn(3, '\t');
        let (Some(added), Some(deleted), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            let _old = parts.next();
            match parts.next() {
                Some(new) => new,
                None => break,
            }
        } else {
            path.to_owned()
        };
        let binary = added == "-" && deleted == "-";
        list.push(NumStat {
            path,
            additions: added.parse().unwrap_or(0),
            deletions: deleted.parse().unwrap_or(0),
            binary,
        });
    }
    list
}

fn merge_stats(statuses: &[NameStatus], numstats: &[NumStat]) -> Vec<GitDiffFile> {
    let counts: HashMap<&str, &NumStat> = numstats.iter().map(|n| (n.path.as_str(), n)).collect();
    statuses
        .iter()
        .map(|entry| {
            let count = counts.get(entry.path.as_str());
            GitDiffFile {
                path: entry.path.clone(),
                old_path: entry.old_path.clone(),
                status: entry.status,
                additions: count.map_or(0, |c| c.additions),
                deletions: count.map_or(0, |c| c.deletions),
                binary: count.is_some_and(|c| c.binary),
                too_large: false,
            }
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BranchInfo {
    head: Option<String>,
    upstream: Option<String>,
    ahead: u32,
    behind: u32,
}

fn parse_branch(out: &[u8]) -> BranchInfo {
    let mut info = BranchInfo::default();
    for record in out.split(|byte| *byte == 0).map(lossy) {
        let Some(header) = record.strip_prefix("# ") else {
            continue;
        };
        if let Some(head) = header.strip_prefix("branch.head ") {
            info.head = (head != "(detached)").then(|| head.to_owned());
        } else if let Some(upstream) = header.strip_prefix("branch.upstream ") {
            info.upstream = Some(upstream.to_owned());
        } else if let Some(ab) = header.strip_prefix("branch.ab ") {
            for part in ab.split_whitespace() {
                if let Some(n) = part.strip_prefix('+') {
                    info.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    info.behind = n.parse().unwrap_or(0);
                }
            }
        }
    }
    info
}

fn parse_status(out: &[u8], prefix: &str) -> StatusMap {
    let mut map = StatusMap::default();
    let mut records = out.split(|byte| *byte == 0).map(lossy);
    while let Some(record) = records.next() {
        let (status, path) = match record.chars().next() {
            Some('1') => {
                let fields: Vec<&str> = record.splitn(9, ' ').collect();
                let Some(path) = fields.get(8) else { continue };
                let xy = fields.get(1).copied().unwrap_or("..");
                let status = if xy.starts_with('A') {
                    GitFileStatus::Added
                } else if xy.contains('D') {
                    GitFileStatus::Deleted
                } else {
                    GitFileStatus::Modified
                };
                (status, path.to_string())
            }
            Some('2') => {
                let fields: Vec<&str> = record.splitn(10, ' ').collect();
                let _orig = records.next();
                let Some(path) = fields.get(9) else { continue };
                (GitFileStatus::Renamed, path.to_string())
            }
            Some('u') => {
                let fields: Vec<&str> = record.splitn(11, ' ').collect();
                let Some(path) = fields.get(10) else { continue };
                (GitFileStatus::Conflicted, path.to_string())
            }
            Some('?') => (
                GitFileStatus::Untracked,
                record[2.min(record.len())..].to_owned(),
            ),
            _ => continue,
        };
        let Some(relative) = path.strip_prefix(prefix) else {
            continue;
        };
        if relative.is_empty() {
            continue;
        }
        if status == GitFileStatus::Untracked && relative.ends_with('/') {
            map.untracked_dirs.push(relative.to_owned());
        } else {
            map.files.insert(relative.to_owned(), status);
        }
    }
    map
}

fn parse_refs(out: &str) -> Vec<GitRef> {
    out.lines()
        .filter(|line| !line.ends_with("/HEAD"))
        .filter_map(|line| {
            if let Some(name) = line.strip_prefix("refs/heads/") {
                Some(GitRef {
                    name: name.to_owned(),
                    remote: false,
                })
            } else {
                line.strip_prefix("refs/remotes/").map(|name| GitRef {
                    name: name.to_owned(),
                    remote: true,
                })
            }
        })
        .collect()
}

fn parse_log(out: &str) -> Vec<GitCommit> {
    out.split('\u{1e}')
        .filter_map(|record| {
            let record = record.trim_start_matches('\n');
            let fields: Vec<&str> = record.split('\u{1f}').collect();
            let [sha, short, subject, author, time] = fields.as_slice() else {
                return None;
            };
            Some(GitCommit {
                sha: (*sha).to_owned(),
                short: (*short).to_owned(),
                subject: (*subject).to_owned(),
                author: (*author).to_owned(),
                time_ms: time.trim().parse::<i64>().unwrap_or(0) * 1000,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_listings_drop_the_partial_record() {
        let output = |stdout: &[u8], truncated| GitOutput {
            code: 0,
            stdout: stdout.to_vec(),
            stderr: Vec::new(),
            stdout_truncated: truncated,
            stderr_truncated: false,
        };
        assert_eq!(whole_records(output(b"a\0b\0par", true), 0), b"a\0b\0");
        assert_eq!(whole_records(output(b"a\0b\0par", false), 0), b"a\0b\0par");
        assert_eq!(whole_records(output(b"partial", true), b'\n'), b"");
    }

    #[test]
    fn numstat_handles_renames_and_binary() {
        let out = b"3\t1\tsrc/a.rs\0-\t-\timg.png\x000\t0\t\0old name.txt\0new name.txt\0";
        let parsed = parse_numstat(out);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].additions, 3);
        assert_eq!(parsed[0].deletions, 1);
        assert!(parsed[1].binary);
        assert_eq!(parsed[2].path, "new name.txt");
    }

    #[test]
    fn name_status_maps_letters_to_codes() {
        let out = b"M\0a.rs\0A\0b.rs\0D\0c.rs\0R087\0old.rs\0new.rs\0U\0d.rs\0T\0e.rs\0";
        let parsed = parse_name_status(out);
        let codes: Vec<GitFileStatus> = parsed.iter().map(|p| p.status).collect();
        assert_eq!(
            codes,
            vec![
                GitFileStatus::Modified,
                GitFileStatus::Added,
                GitFileStatus::Deleted,
                GitFileStatus::Renamed,
                GitFileStatus::Conflicted,
                GitFileStatus::Modified,
            ]
        );
        assert_eq!(parsed[3].old_path.as_deref(), Some("old.rs"));
        assert_eq!(parsed[3].path, "new.rs");
    }

    #[test]
    fn patch_splits_by_header_and_quotes_special_paths() {
        let patch = "diff --git a/x y.txt b/x y.txt\n@@ -1 +1 @@\n-a\n+b\ndiff --git \"a/t\\tab\" \"b/t\\tab\"\n@@ -1 +1 @@\n-c\n+d\n";
        let split = split_patch(patch);
        assert_eq!(split.len(), 2);
        assert!(split.contains_key("diff --git a/x y.txt b/x y.txt"));
        let quoted = format!(
            "diff --git {} {}",
            quote_path("a/", "t\tab"),
            quote_path("b/", "t\tab")
        );
        assert!(split[&quoted].ends_with("+d\n"));
        assert_eq!(quote_path("b/", "中文.md"), "b/中文.md");
    }

    #[test]
    fn branch_header_reads_upstream_and_divergence() {
        let out = b"# branch.oid abc\0# branch.head feat\0# branch.upstream origin/feat\0# branch.ab +2 -3\0";
        let info = parse_branch(out);
        assert_eq!(info.head.as_deref(), Some("feat"));
        assert_eq!(info.upstream.as_deref(), Some("origin/feat"));
        assert_eq!((info.ahead, info.behind), (2, 3));
        let detached = parse_branch(b"# branch.head (detached)\0");
        assert_eq!(detached.head, None);
    }

    #[test]
    fn status_strips_prefix_and_collapses_untracked_dirs() {
        let out = b"1 .M N... 100644 100644 100644 a b sub/a.txt\0? sub/udir/\0? other.txt\0u UU N... 1 2 3 4 h1 h2 h3 sub/c.txt\x002 R. N... 100644 100644 100644 a b R100 sub/new.rs\0sub/old.rs\0";
        let map = parse_status(out, "sub/");
        assert_eq!(map.file("a.txt"), Some(GitFileStatus::Modified));
        assert_eq!(map.file("udir/deep/x.txt"), Some(GitFileStatus::Untracked));
        assert_eq!(map.file("c.txt"), Some(GitFileStatus::Conflicted));
        assert_eq!(map.file("new.rs"), Some(GitFileStatus::Renamed));
        assert_eq!(map.file("other.txt"), None);
        assert!(map.changed_inside("udir"));
        assert_eq!(map.dir("udir/deep"), Some(GitFileStatus::Untracked));
        assert!(!map.changed_inside("src"));
    }

    #[test]
    fn refs_and_log_parse() {
        let refs =
            parse_refs("refs/heads/main\nrefs/remotes/origin/HEAD\nrefs/remotes/origin/main\n");
        assert_eq!(refs.len(), 2);
        assert!(refs[1].remote);
        let log = parse_log("abc\u{1f}ab\u{1f}fix: x\u{1f}Ann\u{1f}1700000000\u{1e}\n");
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].time_ms, 1_700_000_000_000);
    }

    #[test]
    fn new_file_patch_counts_lines_and_marks_missing_newline() {
        let patch = new_file_patch("a.txt", "100644", "one\ntwo");
        assert!(patch.contains("@@ -0,0 +1,2 @@\n+one\n+two\n\\ No newline at end of file\n"));
        let single = new_file_patch("b.txt", "100644", "x\n");
        assert!(single.contains("@@ -0,0 +1 @@\n+x\n"));
    }
}
