use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use s1_protocol::checkpoint::CheckpointFile;

use crate::git::process::{GitCommand, GitOutput, GitProcessError};

const INDEX_CONFIG: [&str; 10] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "sparse.expectFilesOutsideOfPatterns=false",
    "-c",
    "core.splitIndex=false",
    "-c",
    "splitIndex.sharedIndexExpire=never",
    "-c",
    "core.ignorestat=false",
];
const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "s1code"),
    ("GIT_AUTHOR_EMAIL", "s1code@users.noreply.github.com"),
    ("GIT_COMMITTER_NAME", "s1code"),
    ("GIT_COMMITTER_EMAIL", "s1code@users.noreply.github.com"),
];
const CLEAN_STATUS_MAX_OUTPUT_BYTES: usize = 4_096;
const LISTING_MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const RECOVERY_MAX_CANDIDATES: usize = 64;
const NOT_A_REPOSITORY: [&str; 2] = [
    "fatal: not a git repository",
    "fatal: cannot use bare repository",
];

#[derive(Debug, thiserror::Error)]
pub enum CheckpointError {
    #[error("the workspace is not inside a git work tree")]
    NotARepository,
    #[error(transparent)]
    Git(#[from] GitProcessError),
    #[error("checkpoint index could not be prepared: {0}")]
    Io(#[from] std::io::Error),
    #[error("git returned unexpected output for {0}")]
    Unexpected(&'static str),
    #[error("part of the workspace could not be read")]
    Unreadable,
}

impl CheckpointError {
    pub fn timed_out(&self) -> bool {
        matches!(self, Self::Git(GitProcessError::Timeout(_)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub commit: String,
    pub tree: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub from: Option<Snapshot>,
    pub to: Snapshot,
}

impl Range {
    pub fn unchanged(&self) -> bool {
        self.from
            .as_ref()
            .is_some_and(|from| from.tree == self.to.tree)
    }
}

struct Repository {
    common_dir: PathBuf,
    index: PathBuf,
    head: Option<String>,
}

pub(crate) struct TempIndex(pub(crate) PathBuf);

impl TempIndex {
    pub(crate) fn new(common_dir: &Path) -> Self {
        Self(common_dir.join(format!(
            "s1-checkpoint-index-{}",
            uuid::Uuid::new_v4().simple()
        )))
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let mut lock = self.0.clone().into_os_string();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
    }
}

fn text(output: &GitOutput) -> String {
    output.stdout_text().trim().to_owned()
}

fn oid(output: &GitOutput, command: &'static str) -> Result<String, CheckpointError> {
    let oid = text(output);
    if oid.is_empty() {
        return Err(CheckpointError::Unexpected(command));
    }
    Ok(oid)
}

fn missing_folder_is_not_a_repository(err: GitProcessError) -> CheckpointError {
    match err {
        GitProcessError::MissingCwd => CheckpointError::NotARepository,
        other @ (GitProcessError::Cancelled
        | GitProcessError::NotInstalled
        | GitProcessError::Spawn(_)
        | GitProcessError::Stdin(_)
        | GitProcessError::Read(_)
        | GitProcessError::Timeout(_)
        | GitProcessError::MissingExitCode
        | GitProcessError::HooksUnreadable
        | GitProcessError::Exit { .. }) => other.into(),
    }
}

fn not_a_repository(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr).lines().any(|line| {
        NOT_A_REPOSITORY
            .iter()
            .any(|prefix| line.starts_with(prefix))
    })
}

async fn resolve(cwd: &Path) -> Result<Repository, CheckpointError> {
    let output = GitCommand::new(cwd)
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--git-path",
            "index",
            "--show-toplevel",
            "--show-prefix",
            "--verify",
            "--quiet",
            "HEAD",
        ])
        .allow_non_zero_exit()
        .run()
        .await
        .map_err(missing_folder_is_not_a_repository)?;
    let head_exists = output.code == 0;
    if !head_exists && output.code != 1 {
        if not_a_repository(&output.stderr) {
            return Err(CheckpointError::NotARepository);
        }
        return Err(output.into_exit_error().into());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.split('\n').collect();
    let expected = if head_exists { 6 } else { 5 };
    if lines.len() != expected || lines.last() != Some(&"") {
        return Err(CheckpointError::Unexpected("rev-parse"));
    }
    Ok(Repository {
        common_dir: PathBuf::from(lines[0]),
        index: PathBuf::from(lines[1]),
        head: head_exists.then(|| lines[4].to_owned()),
    })
}

pub async fn clean_head(cwd: &Path) -> Result<Option<String>, CheckpointError> {
    let output = GitCommand::new(cwd)
        .args([
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .max_output_bytes(CLEAN_STATUS_MAX_OUTPUT_BYTES)
        .run()
        .await?;
    if output.stdout_truncated || unreadable(&output.stderr) {
        return Ok(None);
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().filter(|line| !line.is_empty()).collect();
    if lines.iter().any(|line| !line.starts_with("# ")) {
        return Ok(None);
    }
    Ok(lines
        .iter()
        .find_map(|line| line.strip_prefix("# branch.oid "))
        .filter(|head| {
            (40..=64).contains(&head.len())
                && head
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
        .map(str::to_owned))
}

pub async fn resolve_ref(cwd: &Path, reference: &str) -> Result<Option<Snapshot>, CheckpointError> {
    let output = GitCommand::new(cwd)
        .args([
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{reference}^{{commit}}"),
        ])
        .allow_non_zero_exit()
        .run()
        .await
        .map_err(missing_folder_is_not_a_repository)?;
    match output.code {
        _ if not_a_repository(&output.stderr) => Err(CheckpointError::NotARepository),
        0 => {
            let commit = oid(&output, "rev-parse")?;
            let tree = GitCommand::new(cwd)
                .args(["rev-parse", &format!("{commit}^{{tree}}")])
                .run()
                .await?;
            Ok(Some(Snapshot {
                commit,
                tree: oid(&tree, "rev-parse")?,
            }))
        }
        1 if !has_fatal(&output.stderr) => Ok(None),
        _ => Err(output.into_exit_error().into()),
    }
}

fn has_fatal(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr)
        .lines()
        .any(|line| line.starts_with("fatal:") || line.starts_with("error:"))
}

pub async fn has_ref(cwd: &Path, reference: &str) -> Result<bool, CheckpointError> {
    Ok(resolve_ref(cwd, reference).await?.is_some())
}

fn indexed(cwd: &Path, index: &TempIndex) -> GitCommand {
    GitCommand::new(cwd)
        .args(INDEX_CONFIG)
        .env("GIT_INDEX_FILE", &index.0)
}

fn identified(command: GitCommand) -> GitCommand {
    IDENTITY
        .iter()
        .fold(command, |command, (key, value)| command.env(key, value))
}

fn racy_mtime(modified: SystemTime) -> Option<u64> {
    let millis = modified.duration_since(UNIX_EPOCH).ok()?.as_millis();
    let seconds = u64::try_from(millis.checked_sub(1)? / 1000).ok()?;
    (seconds > 0).then_some(seconds)
}

fn set_mtime(path: &Path, seconds: u64) -> std::io::Result<()> {
    let time = UNIX_EPOCH + Duration::from_secs(seconds);
    std::fs::File::options().write(true).open(path)?.set_times(
        std::fs::FileTimes::new()
            .set_accessed(time)
            .set_modified(time),
    )
}

async fn seed(cwd: &Path, user_index: &Path, index: &TempIndex) -> bool {
    let reused = async {
        let modified = tokio::fs::metadata(user_index)
            .await
            .ok()?
            .modified()
            .ok()?;
        let seconds = racy_mtime(modified)?;
        tokio::fs::copy(user_index, &index.0).await.ok()?;
        indexed(cwd, index)
            .args(["read-tree", "--reset", "HEAD"])
            .run()
            .await
            .ok()?;
        set_mtime(&index.0, seconds).ok()
    };
    reused.await.is_some()
}

async fn prepare(cwd: &Path, repo: &Repository, index: &TempIndex) -> Result<(), CheckpointError> {
    if repo.head.is_none() || seed(cwd, &repo.index, index).await {
        return Ok(());
    }
    let _ = tokio::fs::remove_file(&index.0).await;
    indexed(cwd, index)
        .args(["read-tree", "HEAD"])
        .run()
        .await?;
    Ok(())
}

fn unreadable(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr)
        .lines()
        .any(|line| line.starts_with("warning: could not open directory "))
}

async fn add(cwd: &Path, index: &TempIndex, exclusions: &[String]) -> Result<(), CheckpointError> {
    let output = indexed(cwd, index)
        .args(["-c", "core.safecrlf=false", "add", "-A", "--", "."])
        .args(exclusions)
        .run()
        .await?;
    if unreadable(&output.stderr) {
        return Err(CheckpointError::Unreadable);
    }
    Ok(())
}

async fn uncommitted_nested_repositories(
    cwd: &Path,
) -> Result<Option<Vec<String>>, CheckpointError> {
    let output = GitCommand::new(cwd)
        .args([
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ])
        .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
        .run()
        .await?;
    if output.stdout_truncated {
        return Ok(None);
    }
    let candidates: Vec<String> = output
        .stdout
        .split(|byte| *byte == 0)
        .map(|entry| String::from_utf8_lossy(entry).into_owned())
        .filter(|entry| entry.ends_with('/'))
        .collect();
    if candidates.len() > RECOVERY_MAX_CANDIDATES {
        return Ok(None);
    }
    let mut exclusions = Vec::new();
    for entry in candidates {
        let nested = cwd.join(&entry);
        if nested.join(".git").exists() && resolve_ref(&nested, "HEAD").await?.is_none() {
            exclusions.push(format!(":(exclude,literal){entry}"));
        }
    }
    Ok(Some(exclusions))
}

async fn stage(cwd: &Path, index: &TempIndex) -> Result<(), CheckpointError> {
    match add(cwd, index, &[]).await {
        Err(CheckpointError::Git(err @ GitProcessError::Exit { .. })) => {
            match uncommitted_nested_repositories(cwd).await? {
                Some(exclusions) if !exclusions.is_empty() => add(cwd, index, &exclusions).await,
                _ => Err(err.into()),
            }
        }
        other => other,
    }
}

async fn commit_tree(
    cwd: &Path,
    tree: &str,
    head: Option<&str>,
    reference: &str,
    turn: Option<&str>,
) -> Result<String, CheckpointError> {
    let mut command = identified(GitCommand::new(cwd)).args(["commit-tree", tree]);
    if let Some(head) = head {
        command = command.args(["-p", head]);
    }
    let output = command
        .args(["-m", &format!("s1 checkpoint ref={reference}")])
        .args(
            turn.map(|turn| ["-m".to_owned(), format!("{TURN_TRAILER}{turn}")])
                .into_iter()
                .flatten(),
        )
        .run()
        .await?;
    oid(&output, "commit-tree")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexBasis {
    Prepared,
    UserIndex,
}

async fn snapshot(
    cwd: &Path,
    reference: &str,
    turn: Option<&str>,
    basis: IndexBasis,
) -> Result<Snapshot, CheckpointError> {
    let repo = resolve(cwd).await?;
    let keep: fn(&[u8]) -> bool = if sparse(cwd).await? {
        assume_unchanged_only
    } else {
        manually_flagged
    };
    let flagged = !flagged_entries(GitCommand::new(cwd), keep)
        .await?
        .is_empty();
    if let Some(head) = &repo.head
        && !flagged
        && clean_head(cwd).await?.as_deref() == Some(head.as_str())
    {
        let tree = format!("{head}^{{tree}}");
        let commit = commit_tree(cwd, &tree, Some(head), reference, turn).await?;
        let tree = GitCommand::new(cwd)
            .args(["rev-parse", &tree])
            .run()
            .await?;
        return Ok(Snapshot {
            commit,
            tree: oid(&tree, "rev-parse")?,
        });
    }
    let index = TempIndex::new(&repo.common_dir);
    if basis == IndexBasis::UserIndex && tokio::fs::try_exists(&repo.index).await? {
        tokio::fs::copy(&repo.index, &index.0).await?;
        keep_racy_time(&repo.index, &index).await;
    } else {
        prepare(cwd, &repo, &index).await?;
    }
    if flagged && tokio::fs::try_exists(&index.0).await? {
        let entries = flagged_entries(indexed(cwd, &index), keep).await?;
        if !entries.is_empty() {
            indexed(cwd, &index)
                .args(["update-index", "-z", "--index-info"])
                .stdin(entries)
                .run()
                .await?;
            keep_racy_time(&repo.index, &index).await;
        }
    }
    stage(cwd, &index).await?;
    let tree = oid(
        &indexed(cwd, &index).arg("write-tree").run().await?,
        "write-tree",
    )?;
    let commit = commit_tree(cwd, &tree, repo.head.as_deref(), reference, turn).await?;
    Ok(Snapshot { commit, tree })
}

pub(crate) struct HandoffSnapshot {
    pub tip: String,
    pub index: Snapshot,
    pub working: Snapshot,
}

pub(crate) async fn handoff_snapshot(cwd: &Path) -> Result<HandoffSnapshot, CheckpointError> {
    let repo = resolve(cwd).await?;
    let tip = repo.head.ok_or(CheckpointError::Unexpected("HEAD"))?;
    let index = TempIndex::new(&repo.common_dir);
    if tokio::fs::try_exists(&repo.index).await? {
        tokio::fs::copy(&repo.index, &index.0).await?;
    } else {
        indexed(cwd, &index).args(["read-tree", &tip]).run().await?;
    }
    let staged = oid(
        &indexed(cwd, &index).arg("write-tree").run().await?,
        "write-tree",
    )?;
    let keep: fn(&[u8]) -> bool = if sparse(cwd).await? {
        assume_unchanged_only
    } else {
        manually_flagged
    };
    let flagged = flagged_entries(indexed(cwd, &index), keep).await?;
    if !flagged.is_empty() {
        indexed(cwd, &index)
            .args(["update-index", "-z", "--index-info"])
            .stdin(flagged)
            .run()
            .await?;
    }
    keep_racy_time(&repo.index, &index).await;
    add(cwd, &index, &[]).await?;
    let tree = oid(
        &indexed(cwd, &index).arg("write-tree").run().await?,
        "write-tree",
    )?;
    let save = async |tree: String, name: &str| -> Result<Snapshot, CheckpointError> {
        let commit = commit_tree(cwd, &tree, Some(&tip), name, None).await?;
        Ok(Snapshot { tree, commit })
    };
    let index = save(staged, "handoff-index").await?;
    let working = save(tree, "handoff-files").await?;
    Ok(HandoffSnapshot {
        tip,
        index,
        working,
    })
}

pub(crate) async fn hold_branch(cwd: &Path, commit: &str) -> Result<String, CheckpointError> {
    commit_tree(
        cwd,
        &format!("{commit}^{{tree}}"),
        Some(commit),
        "handoff-extra",
        None,
    )
    .await
}

pub(crate) async fn branch_snapshot(
    cwd: &Path,
    shot: &HandoffSnapshot,
) -> Result<String, CheckpointError> {
    if shot.working.tree == shot.index.tree {
        return Ok(shot.working.commit.clone());
    }
    commit_tree(
        cwd,
        &shot.working.tree,
        Some(&shot.index.commit),
        "handoff-branch",
        None,
    )
    .await
}

const TURN_TRAILER: &str = "s1-turn: ";

fn manually_flagged(record: &[u8]) -> bool {
    matches!(record.first(), Some(tag) if tag.is_ascii_lowercase() || *tag == b'S')
}

fn assume_unchanged_only(record: &[u8]) -> bool {
    matches!(record.first(), Some(tag) if tag.is_ascii_lowercase() && *tag != b's')
}

async fn flagged_entries(
    command: GitCommand,
    keep: fn(&[u8]) -> bool,
) -> Result<Vec<u8>, CheckpointError> {
    let output = command
        .args(["ls-files", "--full-name", "--stage", "-v", "-z"])
        .keep_records(keep)
        .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
        .run()
        .await?;
    if output.stdout_truncated {
        return Err(CheckpointError::Unexpected("ls-files"));
    }
    let mut entries = Vec::new();
    for record in output.stdout.split(|byte| *byte == 0) {
        if let [_, b' ', entry @ ..] = record
            && !entry.starts_with(b"160000 ")
        {
            entries.extend_from_slice(entry);
            entries.push(0);
        }
    }
    Ok(entries)
}

async fn keep_racy_time(user_index: &Path, index: &TempIndex) {
    let seconds = tokio::fs::metadata(user_index)
        .await
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(racy_mtime);
    if let Some(seconds) = seconds {
        let _ = set_mtime(&index.0, seconds);
    }
}

pub async fn capture(
    cwd: &Path,
    reference: &str,
    previous: Option<&str>,
    turn: Option<&str>,
) -> Result<Range, CheckpointError> {
    let to = write_ref(cwd, reference, turn, IndexBasis::Prepared).await?;
    let from = match previous {
        Some(previous) => resolve_ref(cwd, previous).await?,
        None => None,
    };
    Ok(Range { from, to })
}

pub async fn backup(cwd: &Path, reference: &str) -> Result<(), CheckpointError> {
    write_ref(cwd, reference, None, IndexBasis::UserIndex).await?;
    Ok(())
}

async fn write_ref(
    cwd: &Path,
    reference: &str,
    turn: Option<&str>,
    basis: IndexBasis,
) -> Result<Snapshot, CheckpointError> {
    let written = snapshot(cwd, reference, turn, basis).await?;
    GitCommand::new(cwd)
        .args(["update-ref", reference, &written.commit])
        .run()
        .await?;
    Ok(written)
}

const CLEAN_PASSES: usize = 4;

pub struct SavedIndex {
    saved: PathBuf,
    index: PathBuf,
    existed: bool,
}

impl SavedIndex {
    pub async fn take(cwd: &Path) -> Result<Self, CheckpointError> {
        let repo = resolve(cwd).await?;
        let saved = repo
            .common_dir
            .join(format!("s1-rollback-index-{}", uuid::Uuid::new_v4()));
        let existed = tokio::fs::try_exists(&repo.index).await?;
        if existed {
            tokio::fs::copy(&repo.index, &saved).await?;
        }
        Ok(Self {
            saved,
            index: repo.index,
            existed,
        })
    }

    pub async fn put_back(&self, cwd: &Path, backup: &str) -> Result<(), CheckpointError> {
        restore_tree(cwd, &format!("{backup}^{{commit}}")).await?;
        if self.existed {
            tokio::fs::copy(&self.saved, &self.index).await?;
        } else {
            match tokio::fs::remove_file(&self.index).await {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
                _ => {}
            }
        }
        Ok(())
    }
}

impl Drop for SavedIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.saved);
    }
}

pub async fn restore(cwd: &Path, reference: &str) -> Result<(), CheckpointError> {
    let result = restore_tree(cwd, &format!("{reference}^{{commit}}")).await;
    let reset = GitCommand::new(cwd)
        .args(["reset", "--quiet", "--", "."])
        .run()
        .await;
    result?;
    reset?;
    Ok(())
}

async fn restore_tree(cwd: &Path, commit: &str) -> Result<(), CheckpointError> {
    let tree = format!("--with-tree={commit}");
    let tracked = GitCommand::new(cwd)
        .args(["ls-files", "--cached", &tree, "-z", "--", "."])
        .max_output_bytes(4096)
        .run()
        .await?;
    if !tracked.stdout.is_empty() {
        let bits = (!sparse(cwd).await?).then_some("--ignore-skip-worktree-bits");
        GitCommand::new(cwd)
            .args(["restore", "--source", commit, "--worktree", "--staged"])
            .args(bits)
            .args(["--", "."])
            .run()
            .await?;
    }
    for _ in 0..CLEAN_PASSES {
        let cleaned = GitCommand::new(cwd)
            .args(["clean", "-fd", "--", "."])
            .run()
            .await?;
        if cleaned.stdout.is_empty() {
            break;
        }
    }
    Ok(())
}

pub async fn sparse(cwd: &Path) -> Result<bool, CheckpointError> {
    let output = GitCommand::new(cwd)
        .args(["config", "--bool", "core.sparseCheckout"])
        .allow_non_zero_exit()
        .run()
        .await?;
    Ok(String::from_utf8_lossy(&output.stdout).trim() == "true")
}

pub async fn is_repository(cwd: &Path) -> Result<bool, CheckpointError> {
    match resolve(cwd).await {
        Ok(_) => Ok(true),
        Err(CheckpointError::NotARepository) => Ok(false),
        Err(err) => Err(err),
    }
}

pub async fn refs_under(cwd: &Path, prefix: &str) -> Result<Vec<String>, CheckpointError> {
    resolve(cwd).await?;
    let output = GitCommand::new(cwd)
        .args(["for-each-ref", "--format=%(refname)", prefix])
        .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
        .run()
        .await?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

pub async fn delete_refs(cwd: &Path, refs: &[String]) -> Result<(), CheckpointError> {
    if refs.is_empty() {
        return Ok(());
    }
    let input: String = refs.iter().map(|name| format!("delete {name}\n")).collect();
    GitCommand::new(cwd)
        .args(["update-ref", "--stdin"])
        .stdin(input.into_bytes())
        .run()
        .await?;
    Ok(())
}

pub async fn ref_turn(cwd: &Path, reference: &str) -> Result<Option<String>, CheckpointError> {
    let output = GitCommand::new(cwd)
        .args([
            "log",
            "-1",
            "--format=%B",
            &format!("{reference}^{{commit}}"),
        ])
        .run()
        .await?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix(TURN_TRAILER))
        .map(str::to_owned))
}

pub async fn changed_files(
    cwd: &Path,
    from: &str,
    to: &str,
) -> Result<Vec<CheckpointFile>, CheckpointError> {
    let output = GitCommand::new(cwd)
        .args([
            "-c",
            "diff.suppressBlankEmpty=false",
            "diff",
            "--relative",
            "--numstat",
            "-z",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--submodule=short",
            &format!("{from}^{{commit}}"),
            &format!("{to}^{{commit}}"),
        ])
        .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
        .run()
        .await?;
    if output.stdout_truncated {
        return Err(CheckpointError::Unexpected("diff --numstat"));
    }
    Ok(parse_numstat(&output.stdout))
}

pub fn parse_numstat(stdout: &[u8]) -> Vec<CheckpointFile> {
    let mut files: Vec<CheckpointFile> = crate::git::porcelain::parse_numstat(stdout)
        .into_iter()
        .filter(|stat| !stat.path.is_empty())
        .filter_map(|stat| {
            Some(CheckpointFile {
                additions: stat.additions?,
                deletions: stat.deletions?,
                path: stat.path,
            })
        })
        .collect();
    files.sort_by(|left, right| left.path.cmp(&right.path));
    files
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub async fn git(cwd: &Path, args: &[&str]) -> String {
        let output = identified(GitCommand::new(cwd))
            .args(args)
            .run()
            .await
            .unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    pub async fn repository(commit: bool) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]).await;
        git(dir.path(), &["config", "core.autocrlf", "false"]).await;
        std::fs::write(dir.path().join(".gitignore"), "ignored.log\n").unwrap();
        std::fs::write(dir.path().join("kept.txt"), "kept\n").unwrap();
        std::fs::write(dir.path().join("staged.txt"), "one\n").unwrap();
        if commit {
            git(dir.path(), &["add", "-A"]).await;
            git(dir.path(), &["commit", "-q", "-m", "init"]).await;
        }
        dir
    }

    fn leftover_indexes(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir.join(".git"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("s1-checkpoint-index-"))
            .collect()
    }

    #[test]
    fn numstat_reads_renames_and_binary_counts() {
        let files = parse_numstat(b"3\t1\tb.txt\0-\t-\timage.png\x000\t0\t\0old.txt\0new.txt\0");
        let summary: Vec<_> = files
            .iter()
            .map(|file| (file.path.as_str(), file.additions, file.deletions))
            .collect();
        assert_eq!(
            summary,
            [("b.txt", 3, 1), ("image.png", 0, 0), ("new.txt", 0, 0)]
        );
    }

    #[test]
    fn numstat_drops_a_record_whose_count_does_not_fit() {
        let files = parse_numstat(b"4294967296\t0\tbig.txt\x001\t1\tsmall.txt\0");
        let paths: Vec<_> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["small.txt"]);
    }

    #[tokio::test]
    async fn captures_the_workspace_without_changing_the_user_index() {
        let repo = repository(true).await;
        let cwd = repo.path();
        let baseline = capture(cwd, "refs/s1/checkpoints/t/ordinal/0", None, None)
            .await
            .unwrap();
        assert_eq!(baseline.from, None);
        std::fs::write(cwd.join("staged.txt"), "one\ntwo\n").unwrap();
        git(cwd, &["add", "staged.txt"]).await;
        std::fs::write(cwd.join("kept.txt"), "changed\n").unwrap();
        std::fs::write(cwd.join("untracked.txt"), "new\n").unwrap();
        std::fs::write(cwd.join("ignored.log"), "noise\n").unwrap();
        let index_before = git(cwd, &["ls-files", "--stage"]).await;
        let staged_before = git(cwd, &["diff", "--cached", "--name-only"]).await;

        let range = capture(
            cwd,
            "refs/s1/checkpoints/t/ordinal/1",
            Some("refs/s1/checkpoints/t/ordinal/0"),
            Some("trn_1"),
        )
        .await
        .unwrap();
        assert_eq!(
            ref_turn(cwd, "refs/s1/checkpoints/t/ordinal/1")
                .await
                .unwrap()
                .as_deref(),
            Some("trn_1")
        );
        assert_eq!(
            ref_turn(cwd, "refs/s1/checkpoints/t/ordinal/0")
                .await
                .unwrap(),
            None
        );

        assert_eq!(git(cwd, &["ls-files", "--stage"]).await, index_before);
        assert_eq!(
            git(cwd, &["diff", "--cached", "--name-only"]).await,
            staged_before
        );
        assert!(!range.unchanged());
        assert_eq!(range.from.as_ref(), Some(&baseline.to));
        let tree = git(cwd, &["ls-tree", "-r", "--name-only", &range.to.commit]).await;
        assert!(tree.contains("untracked.txt"));
        assert!(!tree.contains("ignored.log"));
        let head = git(cwd, &["rev-parse", "HEAD"]).await;
        let parent = git(cwd, &["rev-parse", &format!("{}^", range.to.commit)]).await;
        assert_eq!(parent, head);
        let files = changed_files(
            cwd,
            "refs/s1/checkpoints/t/ordinal/0",
            "refs/s1/checkpoints/t/ordinal/1",
        )
        .await
        .unwrap();
        let summary: Vec<_> = files
            .iter()
            .map(|file| (file.path.as_str(), file.additions, file.deletions))
            .collect();
        assert_eq!(
            summary,
            [
                ("kept.txt", 1, 1),
                ("staged.txt", 1, 0),
                ("untracked.txt", 1, 0)
            ]
        );
        assert!(leftover_indexes(cwd).is_empty());
        assert!(git(cwd, &["stash", "list"]).await.is_empty());
    }

    #[tokio::test]
    async fn reads_a_folder_as_clean_only_when_nothing_differs_from_head() {
        let repo = repository(true).await;
        let cwd = repo.path();
        let head = git(cwd, &["rev-parse", "HEAD"]).await.trim().to_owned();
        assert_eq!(clean_head(cwd).await.unwrap(), Some(head.clone()));
        std::fs::write(cwd.join("ignored.log"), "noise\n").unwrap();
        assert_eq!(clean_head(cwd).await.unwrap(), Some(head));
        std::fs::write(cwd.join("new.txt"), "new\n").unwrap();
        assert_eq!(clean_head(cwd).await.unwrap(), None);
        std::fs::remove_file(cwd.join("new.txt")).unwrap();
        std::fs::write(cwd.join("kept.txt"), "edited\n").unwrap();
        assert_eq!(clean_head(cwd).await.unwrap(), None);
    }

    #[tokio::test]
    async fn clean_folders_reuse_the_head_tree() {
        let repo = repository(true).await;
        let cwd = repo.path();
        let range = capture(cwd, "refs/s1/checkpoints/t/ordinal/0", None, None)
            .await
            .unwrap();
        let head_tree = git(cwd, &["rev-parse", "HEAD^{tree}"]).await;
        assert_eq!(range.to.tree, head_tree.trim());
        let again = capture(
            cwd,
            "refs/s1/checkpoints/t/ordinal/1",
            Some("refs/s1/checkpoints/t/ordinal/0"),
            None,
        )
        .await
        .unwrap();
        assert!(again.unchanged());
    }

    #[tokio::test]
    async fn captures_before_the_first_commit_without_staging_files() {
        let repo = repository(false).await;
        let cwd = repo.path();
        let range = capture(cwd, "refs/s1/checkpoints/t/ordinal/0", None, None)
            .await
            .unwrap();
        let tree = git(cwd, &["ls-tree", "-r", "--name-only", &range.to.commit]).await;
        assert!(tree.contains("kept.txt") && tree.contains("staged.txt"));
        let parents = git(cwd, &["rev-list", "--parents", "-n", "1", &range.to.commit]).await;
        assert_eq!(parents.split_whitespace().count(), 1);
        assert_eq!(git(cwd, &["ls-files"]).await, "");
        assert!(leftover_indexes(cwd).is_empty());
    }

    #[tokio::test]
    async fn skips_uncommitted_nested_repositories() {
        let repo = repository(true).await;
        let cwd = repo.path();
        let nested = cwd.join("vendor");
        std::fs::create_dir(&nested).unwrap();
        git(&nested, &["init", "-q"]).await;
        std::fs::write(nested.join("inner.txt"), "inner\n").unwrap();
        std::fs::write(cwd.join("outer.txt"), "outer\n").unwrap();
        let range = capture(cwd, "refs/s1/checkpoints/t/ordinal/0", None, None)
            .await
            .unwrap();
        let tree = git(cwd, &["ls-tree", "-r", "--name-only", &range.to.commit]).await;
        assert!(tree.contains("outer.txt"));
        assert!(!tree.contains("vendor"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unreadable_files_fail_the_capture_instead_of_leaving_them_out() {
        use std::os::unix::fs::PermissionsExt;
        let repo = repository(true).await;
        let cwd = repo.path();
        let locked = cwd.join("locked.txt");
        std::fs::write(&locked, "secret\n").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o0)).unwrap();
        let reference = "refs/s1/checkpoints/t/ordinal/0";
        let outcome = capture(cwd, reference, None, None).await;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(outcome, Err(CheckpointError::Git(_))));
        assert!(!has_ref(cwd, reference).await.unwrap());
        assert!(leftover_indexes(cwd).is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unreadable_folders_fail_the_capture_even_when_git_only_warns() {
        use std::os::unix::fs::PermissionsExt;
        let repo = repository(true).await;
        let cwd = repo.path();
        let locked = cwd.join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("inside.txt"), "inside\n").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o0)).unwrap();
        let reference = "refs/s1/checkpoints/t/ordinal/0";
        let outcome = capture(cwd, reference, None, None).await;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(outcome, Err(CheckpointError::Unreadable)));
        assert!(!has_ref(cwd, reference).await.unwrap());
    }

    #[tokio::test]
    async fn reads_absent_refs_as_absent_and_reports_non_repositories() {
        let repo = repository(true).await;
        assert!(
            !has_ref(repo.path(), "refs/s1/checkpoints/t/ordinal/9")
                .await
                .unwrap()
        );
        let plain = tempfile::tempdir().unwrap();
        assert!(matches!(
            capture(plain.path(), "refs/s1/checkpoints/t/ordinal/0", None, None).await,
            Err(CheckpointError::NotARepository)
        ));
    }

    #[tokio::test]
    async fn restoring_an_empty_tree_removes_files_with_staged_and_unstaged_edits() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        git(cwd, &["init", "-q", "-b", "main"]).await;
        let reference = "refs/s1/checkpoints/t/ordinal/0";
        capture(cwd, reference, None, None).await.unwrap();
        std::fs::write(cwd.join("new.txt"), "staged\n").unwrap();
        git(cwd, &["add", "new.txt"]).await;
        std::fs::write(cwd.join("new.txt"), "edited again\n").unwrap();
        std::fs::create_dir(cwd.join("nested")).unwrap();
        std::fs::write(cwd.join("nested/loose.txt"), "loose\n").unwrap();

        restore(cwd, reference).await.unwrap();

        assert!(!cwd.join("new.txt").exists());
        assert!(!cwd.join("nested").exists());
        assert_eq!(git(cwd, &["ls-files"]).await, "");
    }

    #[tokio::test]
    async fn restoring_a_subfolder_overrides_skip_worktree_bits() {
        let repo = repository(true).await;
        let cwd = repo.path().join("sub");
        std::fs::create_dir(&cwd).unwrap();
        std::fs::write(cwd.join("keep.gitkeep"), "").unwrap();
        git(repo.path(), &["add", "-A"]).await;
        git(repo.path(), &["commit", "-q", "-m", "sub"]).await;
        std::fs::remove_file(cwd.join("keep.gitkeep")).unwrap();
        git(repo.path(), &["rm", "-q", "--cached", "sub/keep.gitkeep"]).await;
        git(repo.path(), &["commit", "-q", "-m", "empty sub"]).await;
        let reference = "refs/s1/checkpoints/t/ordinal/0";
        capture(&cwd, reference, None, None).await.unwrap();

        for names in [vec!["plain.txt", "hidden.txt"], vec!["hidden.txt"]] {
            for name in &names {
                std::fs::write(cwd.join(name), format!("{name}\n")).unwrap();
            }
            git(repo.path(), &["add", "-A"]).await;
            git(repo.path(), &["commit", "-q", "-m", "files"]).await;
            git(
                repo.path(),
                &["update-index", "--skip-worktree", "sub/hidden.txt"],
            )
            .await;

            restore(&cwd, reference).await.unwrap();

            for name in &names {
                assert!(!cwd.join(name).exists(), "{name}");
            }
            assert!(repo.path().join("kept.txt").exists());
            git(repo.path(), &["reset", "-q", "--hard"]).await;
            git(
                repo.path(),
                &["update-index", "--no-skip-worktree", "sub/hidden.txt"],
            )
            .await;
            git(repo.path(), &["rm", "-q", "-r", "sub"]).await;
            git(repo.path(), &["commit", "-q", "-m", "clear"]).await;
            std::fs::create_dir_all(&cwd).unwrap();
        }
    }
}
