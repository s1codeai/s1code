mod action_progress;
pub(crate) mod actions;
mod auto_pull;
pub(crate) mod background_fetch;
pub(crate) mod branch_name;
mod change_request;
pub(crate) mod clone;
mod commit_writing;
mod diff;
pub(crate) mod head_watch;
mod history;
mod init;
pub(crate) mod porcelain;
mod pr_template;
pub mod process;
mod pull_request_thread;
mod push_guard;
pub(crate) mod refs;
pub(crate) mod repo;
mod repository_identity;
mod repository_publish;
mod stack_rebase;
mod stacked;
pub(crate) mod text_generation;
pub(crate) mod thread_status;

pub(crate) use change_request::OpenedChangeRequest;
pub(crate) use push_guard::PushHooks;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::model::{GitBranchChanges, GitLineChanges};
use s1_protocol::workbench::{
    DiffScope, DiffStat, GitCommit, GitDiff, GitDiffFile, GitDiffParams, GitFileStatus, GitRef,
    GitRefs, GitSummary,
};
use s1_protocol::{ErrorCode, RpcError};

use crate::worktree::registration;
use diff::*;
use porcelain::*;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkingTreeSnapshot {
    pub(crate) branch: Option<String>,
    pub(crate) head_sha: Option<String>,
    pub(crate) head_or_empty: String,
    pub(crate) ahead: u32,
    pub(crate) behind: u32,
    pub(crate) has_upstream: bool,
    pub(crate) has_primary_remote: bool,
    pub(crate) is_default_ref: bool,
    pub(crate) ahead_of_default: u32,
    pub(crate) default_ref: Option<String>,
    pub(crate) dirty_paths: Vec<String>,
    pub(crate) has_untracked: bool,
    pub(crate) working_tree: GitLineChanges,
}

impl DefaultBranch {
    pub(crate) fn reference(&self) -> String {
        match &self.remote {
            Some(remote) => format!("refs/remotes/{remote}/{}", self.name),
            None => format!("refs/heads/{}", self.name),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemoteLookup {
    LocalRefs,
    AskRemote,
}

pub(crate) enum DefaultBranchUnavailable {
    AmbiguousRemote,
    LocalHead,
    RemoteHead,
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
    pub(crate) async fn github_repository(
        &self,
    ) -> Option<crate::forge::pull_requests::Repository> {
        self.github_remotes()
            .await
            .into_iter()
            .min_by_key(|(name, _)| match name.as_str() {
                "origin" => 0,
                "upstream" => 1,
                _ => 2,
            })
            .map(|(_, repo)| repo)
    }

    async fn github_remotes(&self) -> Vec<(String, crate::forge::pull_requests::Repository)> {
        use crate::forge::pull_requests::Repository;

        let Some(effective) = self.line(&["remote", "-v"]).await else {
            return Vec::new();
        };
        let fetch_urls: Vec<_> = effective
            .lines()
            .filter_map(|line| {
                let (name, entry) = line.split_once('\t')?;
                Some((name, entry.strip_suffix(" (fetch)")?))
            })
            .collect();
        let mut remotes: Vec<_> = fetch_urls
            .iter()
            .filter_map(|(name, url)| Some(((*name).to_owned(), Repository::from_remote(url)?)))
            .collect();
        if remotes.len() == fetch_urls.len() {
            return remotes;
        }
        let Some(raw) = self
            .line(&["config", "--null", "--get-regexp", "^remote\\..*\\.url$"])
            .await
        else {
            return remotes;
        };
        let mut seen: std::collections::HashSet<_> =
            remotes.iter().map(|(name, _)| name.clone()).collect();
        remotes.extend(raw.split('\0').filter_map(|entry| {
            let (key, url) = entry.split_once('\n')?;
            let remote = key.strip_prefix("remote.")?.strip_suffix(".url")?;
            if !seen.insert(remote.to_owned()) {
                return None;
            }
            Some((remote.to_owned(), Repository::from_remote(url)?))
        }));
        remotes
    }

    pub(crate) async fn prepared_pull_request(&self, branch: &str) -> Option<String> {
        let key = format!("branch.{branch}.s1codePullRequest");
        self.line(&["config", "--local", "--get", &key]).await
    }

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
        self.run_listing(args, separator, self.command(args)).await
    }

    async fn run_listing(
        &self,
        args: &[&str],
        separator: u8,
        command: GitCommand,
    ) -> Result<Vec<u8>, RpcError> {
        let command = command
            .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
            .timeout(LISTING_TIMEOUT);
        Ok(whole_records(self.run(args, command).await?, separator))
    }

    async fn patch(&self, args: &[&str], command: GitCommand) -> Result<(String, bool), RpcError> {
        let command = command.max_output_bytes(PATCH_MAX_OUTPUT_BYTES);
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

    async fn require_repo(&self) -> Result<(), RpcError> {
        if self.is_repo().await {
            Ok(())
        } else {
            Err(RpcError::new(ErrorCode::NotARepository))
        }
    }

    async fn config(&self, key: &str) -> Option<String> {
        self.line(&["config", "--get", key]).await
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

    pub(crate) async fn remote_default(
        &self,
        remote: &str,
        lookup: RemoteLookup,
    ) -> Option<String> {
        let prefix = format!("refs/remotes/{remote}/");
        let symbolic = format!("{prefix}HEAD");
        if let Some(reference) = self.line(&["symbolic-ref", "--quiet", &symbolic]).await
            && let Some(branch) = reference.strip_prefix(&prefix)
            && branch != "HEAD"
            && self.resolve(&reference).await.is_ok()
        {
            return Some(branch.to_owned());
        }
        if lookup == RemoteLookup::LocalRefs {
            return None;
        }
        let output = self
            .command(&["ls-remote", "--symref", "--", remote, "HEAD"])
            .without_credential_prompts()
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
        lookup: RemoteLookup,
    ) -> Result<DefaultBranch, DefaultBranchUnavailable> {
        let remotes = repo::remotes(&self.root).await;
        let primary = remotes
            .iter()
            .find(|remote| remote.as_str() == "origin")
            .or_else(|| (remotes.len() == 1).then(|| &remotes[0]));
        if let Some(remote) = primary {
            if let Some(branch) = self.remote_default(remote, lookup).await {
                return Ok(DefaultBranch {
                    name: branch,
                    remote: Some(remote.clone()),
                });
            }
            if lookup == RemoteLookup::AskRemote {
                return Err(DefaultBranchUnavailable::RemoteHead);
            }
        } else if !remotes.is_empty() {
            return Err(DefaultBranchUnavailable::AmbiguousRemote);
        }

        let local = repo::local_branches(&self.root).await;
        if let Some(configured) = self.config("init.defaultBranch").await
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
        let base = self.default_branch(RemoteLookup::LocalRefs).await.ok()?;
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

    pub(crate) async fn working_tree_snapshot(
        &self,
    ) -> Result<Option<WorkingTreeSnapshot>, RpcError> {
        if !self.is_repo().await {
            return Ok(None);
        }
        let status = self.checkout_status().await?;
        let branch = parse_branch(&status);
        let has_primary_remote = !repo::remotes(&self.root).await.is_empty();
        let default = self.default_branch(RemoteLookup::LocalRefs).await.ok();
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
        let head_or_empty = self.head_or_empty().await?;
        let files = parse_status(&status, "").files;
        let has_untracked = files.values().any(|file| *file == GitFileStatus::Untracked);
        let mut dirty_paths: Vec<String> = files.into_keys().collect();
        dirty_paths.sort();
        let working_tree = self.line_changes(&head_or_empty).await?;
        Ok(Some(WorkingTreeSnapshot {
            branch: branch.head,
            head_sha: branch.head_sha,
            head_or_empty,
            ahead,
            behind: branch.behind,
            has_upstream,
            has_primary_remote,
            is_default_ref,
            ahead_of_default,
            default_ref: default.as_ref().map(DefaultBranch::reference),
            dirty_paths,
            has_untracked,
            working_tree,
        }))
    }

    pub(crate) async fn branch_changed_paths(
        &self,
        base_ref: &str,
    ) -> Result<Vec<String>, RpcError> {
        let Some(_) = self.head().await else {
            return Ok(Vec::new());
        };
        let base_sha = self.merge_base(base_ref).await?;
        let bytes = self
            .listing(
                &[
                    "diff-tree",
                    "--no-commit-id",
                    "--name-only",
                    "-r",
                    "-z",
                    &base_sha,
                    "HEAD",
                    "--",
                ],
                0,
            )
            .await?;
        Ok(bytes
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(lossy)
            .collect())
    }

    pub(crate) async fn live_status(
        &self,
    ) -> Result<Option<s1_protocol::model::GitStatus>, RpcError> {
        let Some(snap) = self.working_tree_snapshot().await? else {
            return Ok(None);
        };
        let branch_changes = match self
            .branch_changes(
                &snap.head_or_empty,
                snap.default_ref.as_deref(),
                snap.has_untracked,
            )
            .await
        {
            Ok(changes) => Some(changes),
            Err(error) => {
                tracing::debug!(%error, "Git branch change totals unavailable");
                None
            }
        };
        Ok(Some(s1_protocol::model::GitStatus {
            branch: snap.branch,
            head_sha: snap.head_sha,
            dirty_files: u32::try_from(snap.dirty_paths.len()).unwrap_or(u32::MAX),
            ahead: snap.ahead,
            behind: snap.behind,
            has_upstream: snap.has_upstream,
            has_primary_remote: snap.has_primary_remote,
            is_default_ref: snap.is_default_ref,
            ahead_of_default: snap.ahead_of_default,
            working_tree: Some(snap.working_tree),
            branch_changes,
            pr: None,
            refs_revision: None,
        }))
    }

    async fn checkout_status(&self) -> Result<Vec<u8>, RpcError> {
        self.listing(
            &[
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=all",
            ],
            0,
        )
        .await
    }

    async fn line_changes(&self, base: &str) -> Result<GitLineChanges, RpcError> {
        let bytes = self
            .listing(
                &[
                    "diff-index",
                    "--no-ext-diff",
                    "--no-textconv",
                    "-M",
                    "--numstat",
                    "-z",
                    base,
                    "--",
                ],
                0,
            )
            .await?;
        Ok(parse_numstat(&bytes)
            .into_iter()
            .fold(GitLineChanges::default(), |mut lines, file| {
                lines.insertions = lines.insertions.saturating_add(file.additions.unwrap_or(0));
                lines.deletions = lines.deletions.saturating_add(file.deletions.unwrap_or(0));
                lines
            }))
    }

    async fn branch_changes(
        &self,
        head: &str,
        base_ref: Option<&str>,
        has_untracked: bool,
    ) -> Result<GitBranchChanges, RpcError> {
        let base_ref = base_ref.map(str::to_owned);
        let mut lines = match &base_ref {
            Some(base) => self.line_changes(&self.merge_base(base).await?).await?,
            None => self.line_changes(head).await?,
        };
        if has_untracked {
            let untracked = self.untracked(Patches::Skip).await?;
            for entry in untracked {
                lines.insertions = lines.insertions.saturating_add(entry.file.additions);
            }
        }
        Ok(GitBranchChanges { base_ref, lines })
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
            .untracked(Patches::Skip)
            .await?
            .into_iter()
            .map(|u| u.file)
            .collect();
        let head = self.head_or_empty().await?;
        let (tracked, ..) = self
            .tracked(&[head], false, Patches::Skip, None, None)
            .await?;
        let uncommitted = stat(tracked.iter().chain(&untracked));
        let base_ref = self.default_base().await;
        let against_base = match &base_ref {
            Some(base) => {
                let from = self.merge_base(base).await?;
                let (tracked, ..) = self
                    .tracked(&[from], false, Patches::Skip, None, None)
                    .await?;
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
            registration::worktree_paths(&self.root),
            repo::remotes(&self.root),
            self.default_branch(RemoteLookup::LocalRefs),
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
        self.require_repo().await?;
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
        self.require_repo().await?;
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
            commit_hook_failure: None,
        };
        assert_eq!(whole_records(output(b"a\0b\0par", true), 0), b"a\0b\0");
        assert_eq!(whole_records(output(b"a\0b\0par", false), 0), b"a\0b\0par");
        assert_eq!(whole_records(output(b"partial", true), b'\n'), b"");
    }
}
