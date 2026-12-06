use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::git::process::{GitCommand, GitProcessError};

const BRANCH_PREFIX_MAX_BYTES: usize = 23;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error(transparent)]
    Process(GitProcessError),
    #[error("{0}")]
    Failed(String),
}

pub async fn git(cwd: &Path, args: &[&str]) -> Result<String, GitError> {
    git_with_deadline(cwd, args, None).await
}

pub(crate) async fn remove_registration(cwd: &Path, path: &str) -> Result<String, GitError> {
    let args = [
        "-c",
        "status.showUntrackedFiles=normal",
        "worktree",
        "remove",
        "--",
        path,
    ];
    git_with_deadline(cwd, &args, Some(std::time::Duration::from_secs(5 * 60))).await
}

async fn git_with_deadline(
    cwd: &Path,
    args: &[&str],
    timeout: Option<std::time::Duration>,
) -> Result<String, GitError> {
    let mut command = GitCommand::new(cwd).args(args);
    if let Some(timeout) = timeout {
        command = command.timeout(timeout);
    }
    let output = command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "")
        .run()
        .await
        .map_err(|err| match err {
            GitProcessError::Exit { stderr, .. } => GitError::Failed(stderr),
            other @ (GitProcessError::Cancelled
            | GitProcessError::NotInstalled
            | GitProcessError::MissingCwd
            | GitProcessError::Spawn(_)
            | GitProcessError::Stdin(_)
            | GitProcessError::Read(_)
            | GitProcessError::Timeout(_)
            | GitProcessError::MissingExitCode) => GitError::Process(other),
        })?;
    if output.stdout_truncated {
        return Err(GitError::Failed("Git output was truncated".into()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

async fn succeeds(cwd: &Path, args: &[&str]) -> bool {
    git(cwd, args).await.is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub(crate) lock_reason: String,
}

impl Worktree {
    pub fn new(path: PathBuf, branch: String) -> Self {
        Self {
            path,
            branch,
            lock_reason: format!("s1code-create-{}", uuid::Uuid::new_v4()),
        }
    }
}

pub async fn head(cwd: &Path) -> Result<String, GitError> {
    git(cwd, &["rev-parse", "HEAD"]).await
}

pub async fn is_repository(cwd: &Path) -> bool {
    succeeds(cwd, &["rev-parse", "--show-toplevel"]).await
}

pub async fn current_branch(cwd: &Path) -> Option<String> {
    git(cwd, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .await
        .ok()
        .filter(|branch| !branch.is_empty())
}

pub async fn common_dir(cwd: &Path) -> Result<PathBuf, GitError> {
    git(
        cwd,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await
    .map(PathBuf::from)
}

pub async fn resolve_commit(cwd: &Path, reference: &str) -> Result<String, GitError> {
    let target = format!("{reference}^{{commit}}");
    git(
        cwd,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &target,
        ],
    )
    .await
}

pub async fn has_commit(cwd: &Path, reference: &str) -> bool {
    resolve_commit(cwd, reference).await.is_ok()
}

pub async fn local_branches(cwd: &Path) -> Vec<String> {
    git(
        cwd,
        &[
            "branch",
            "--list",
            "--no-column",
            "--format=%(refname:lstrip=2)",
        ],
    )
    .await
    .map(|out| out.lines().map(str::to_owned).collect())
    .unwrap_or_default()
}

pub async fn worktree_paths(cwd: &Path) -> Vec<PathBuf> {
    git(cwd, &["worktree", "list", "--porcelain", "-z"])
        .await
        .map(|out| {
            out.split('\0')
                .filter_map(|line| line.strip_prefix("worktree "))
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

pub async fn remotes(cwd: &Path) -> Vec<String> {
    git(cwd, &["remote"])
        .await
        .map(|out| out.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

fn plain_branch(name: &str) -> bool {
    name != "HEAD"
        && !name.starts_with('-')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.chars().any(|c| {
            c <= ' ' || c == '\x7f' || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        })
}

pub async fn remote_base(cwd: &Path, base_ref: &str) -> Option<(String, String)> {
    let known = remotes(cwd).await;
    let local_name = base_ref.strip_prefix("refs/heads/").unwrap_or(base_ref);
    let local = format!("refs/heads/{local_name}");
    let has_local = !base_ref.starts_with("refs/remotes/")
        && succeeds(cwd, &["show-ref", "--verify", "--quiet", &local]).await;
    let upstream = if has_local {
        git(
            cwd,
            &[
                "for-each-ref",
                "--format=%(upstream:remotename)\t%(upstream:remoteref)",
                &local,
            ],
        )
        .await
        .ok()
        .and_then(|line| {
            let (remote, merge) = line.split_once('\t')?;
            let branch = merge.strip_prefix("refs/heads/")?;
            (remote != "." && !remote.is_empty()).then(|| (remote.to_owned(), branch.to_owned()))
        })
    } else {
        None
    };
    let parsed = || {
        if has_local || base_ref.starts_with("refs/heads/") {
            return None;
        }
        let name = base_ref.strip_prefix("refs/remotes/").unwrap_or(base_ref);
        known
            .iter()
            .filter_map(|remote| {
                name.strip_prefix(&format!("{remote}/"))
                    .map(|branch| (remote.clone(), branch.to_owned()))
            })
            .max_by_key(|(remote, _)| remote.len())
    };
    let preferred = || {
        if base_ref.starts_with("refs/remotes/") {
            return None;
        }
        known
            .iter()
            .find(|remote| remote.as_str() == "origin")
            .or_else(|| (known.len() == 1).then(|| &known[0]))
            .map(|remote| (remote.clone(), local_name.to_owned()))
    };
    let (remote, branch) = upstream.or_else(parsed).or_else(preferred)?;
    (known.contains(&remote) && plain_branch(&branch)).then_some((remote, branch))
}

pub async fn fetch_remote_base(
    cwd: &Path,
    remote: &str,
    branch: &str,
) -> Result<(String, String), GitError> {
    let tracking = format!("refs/remotes/{remote}/{branch}");
    let refspec = format!("+refs/heads/{branch}:{tracking}");
    git(
        cwd,
        &["fetch", "--quiet", "--no-tags", "--", remote, &refspec],
    )
    .await?;
    let sha = resolve_commit(cwd, &tracking).await?;
    Ok((sha, tracking))
}

fn branch_prefix(branch: &str) -> String {
    let flat = branch.replace('/', "-");
    let mut end = flat.len().min(BRANCH_PREFIX_MAX_BYTES);
    while !flat.is_char_boundary(end) {
        end -= 1;
    }
    flat[..end].to_owned()
}

pub fn managed_path(
    worktrees: &Path,
    project_root: &Path,
    common_dir: &Path,
    branch: &str,
) -> PathBuf {
    let digest = Sha256::digest(format!("{}\0{branch}", common_dir.display()).as_bytes());
    let hash: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let folder = project_root.file_name().map_or_else(
        || "project".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let base = worktrees
        .join(folder)
        .join(format!("{}-{hash}", branch_prefix(branch)));
    let mut candidate = base.clone();
    let mut suffix = 2;
    while std::fs::symlink_metadata(&candidate).is_ok() {
        candidate = PathBuf::from(format!("{}-{suffix}", base.display()));
        suffix += 1;
    }
    candidate
}

pub async fn add(
    repository: &Path,
    worktree: &Worktree,
    oid: &str,
    track: Option<&str>,
) -> Result<(), GitError> {
    create_branch(repository, worktree, oid).await?;
    checkout_branch(repository, worktree, track).await
}

pub(crate) fn setup_ref(tree: &Worktree) -> String {
    format!("refs/s1code/setup/{}", tree.lock_reason)
}

pub(crate) async fn create_claimed_branch(
    repository: &Path,
    tree: &Worktree,
    oid: &str,
) -> Result<(), GitError> {
    let reference = format!("refs/heads/{}", tree.branch);
    git(repository, &["check-ref-format", "--branch", &tree.branch]).await?;
    let marker = setup_ref(tree);
    let transaction =
        format!("start\ncreate {reference} {oid}\ncreate {marker} {oid}\nprepare\ncommit\n");
    GitCommand::new(repository)
        .args(["update-ref", "--stdin"])
        .stdin(transaction.into_bytes())
        .run()
        .await
        .map_err(GitError::Process)?;
    Ok(())
}

async fn create_branch(repository: &Path, worktree: &Worktree, oid: &str) -> Result<(), GitError> {
    if worktree.branch.starts_with('-') || oid.starts_with('-') {
        return Err(GitError::Failed(
            "Ref names cannot start with '-'.".to_owned(),
        ));
    }
    git(
        repository,
        &["branch", "--no-track", "--", &worktree.branch, oid],
    )
    .await?;
    Ok(())
}

pub(crate) async fn checkout_branch(
    repository: &Path,
    worktree: &Worktree,
    track: Option<&str>,
) -> Result<(), GitError> {
    if let Some(base) = track.filter(|base| base.starts_with("refs/remotes/")) {
        let base_key = format!("branch.{}.s1codeBaseUpstream", worktree.branch);
        if git(repository, &["config", "--local", &base_key, base])
            .await
            .is_ok()
        {
            let upstream = format!("--set-upstream-to={base}");
            let _ = git(repository, &["branch", &upstream, "--", &worktree.branch]).await;
        }
    }
    add_registered(repository, worktree).await
}

pub(crate) async fn add_registered(repository: &Path, worktree: &Worktree) -> Result<(), GitError> {
    let path = worktree.path.to_string_lossy();
    git(
        repository,
        &[
            "worktree",
            "add",
            "--lock",
            "--reason",
            &worktree.lock_reason,
            "--",
            &path,
            &worktree.branch,
        ],
    )
    .await
    .map(|_| ())
}

async fn owns_registration(repository: &Path, worktree: &Worktree) -> bool {
    let Ok(list) = git(repository, &["worktree", "list", "--porcelain", "-z"]).await else {
        return false;
    };
    let want = std::fs::canonicalize(&worktree.path).unwrap_or_else(|_| worktree.path.clone());
    let lock = format!("locked {}", worktree.lock_reason);
    list.split("\0\0").any(|entry| {
        let mut fields = entry.split('\0');
        fields
            .next()
            .and_then(|path| path.strip_prefix("worktree "))
            .is_some_and(|path| {
                let path = Path::new(path);
                path == worktree.path || std::fs::canonicalize(path).is_ok_and(|path| path == want)
            })
            && fields.any(|field| field == lock)
    })
}

fn read_pointer(path: &Path) -> Option<String> {
    const LIMIT: u64 = 8192;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut value = String::new();
    file.take(LIMIT + 1).read_to_string(&mut value).ok()?;
    (value.len() as u64 <= LIMIT).then_some(value)
}

pub(crate) fn admin_directory(path: &Path, common: &Path) -> Option<PathBuf> {
    let pointer = read_pointer(&path.join(".git"))?;
    let admin = path
        .join(pointer.trim().strip_prefix("gitdir: ")?)
        .canonicalize()
        .ok()?;
    let registrations = common.join("worktrees").canonicalize().ok()?;
    if admin.parent() != Some(&registrations) {
        return None;
    }
    let backlink = read_pointer(&admin.join("gitdir"))?;
    let gitfile = admin.join(backlink.trim());
    (gitfile.file_name()? == ".git" && gitfile.parent()?.canonicalize().ok()?.as_path() == path)
        .then_some(admin)
}

pub(crate) fn stale_admin_directory(path: &Path, common: &Path) -> Option<PathBuf> {
    let registrations = common.join("worktrees");
    if !registrations.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let gitfile = path.join(".git");
    if !matches!(gitfile.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return None;
    }
    let mut matching = None;
    for entry in registrations.read_dir().ok()? {
        let entry = entry.ok()?;
        if !entry.file_type().ok()?.is_dir() {
            continue;
        }
        let admin = entry.path();
        let Some(backlink) = read_pointer(&admin.join("gitdir")) else {
            continue;
        };
        let target = admin.join(backlink.trim());
        if target.file_name().is_some_and(|name| name == ".git")
            && target
                .parent()
                .and_then(crate::worktree::directory::real_location)
                .as_deref()
                == Some(path)
        {
            if matching.is_some() {
                return None;
            }
            matching = Some(admin);
        }
    }
    let admin = matching?;
    if !matches!(admin.join("locked").symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return None;
    }
    Some(admin)
}

pub(crate) fn clear_stale_registration(path: &Path, common: &Path) -> Result<(), GitError> {
    let admin = stale_admin_directory(path, common).ok_or_else(|| {
        GitError::Failed("Could not verify the stale worktree registration".into())
    })?;
    std::fs::remove_dir_all(admin).map_err(|error| GitError::Failed(error.to_string()))
}

pub(crate) fn linked_branch_hint(path: &Path) -> Option<Option<String>> {
    let pointer = read_pointer(&path.join(".git"))?;
    let admin = path.join(pointer.trim().strip_prefix("gitdir: ")?);
    let common = admin.parent()?.parent()?;
    let admin = admin_directory(path, common)?;
    let head = read_pointer(&admin.join("HEAD"))?;
    Some(
        head.trim()
            .strip_prefix("ref: refs/heads/")
            .map(str::to_owned),
    )
}

const PROVISION_MARKER: &str = "s1code-provision";

pub(crate) fn has_provision(admin: &Path, identity: &str) -> bool {
    read_pointer(&admin.join(PROVISION_MARKER)).as_deref() == Some(identity)
}

pub(crate) async fn mark_provision(repository: &Path, worktree: &Worktree) -> bool {
    let Ok(common) = common_dir(repository).await else {
        return false;
    };
    if !owns_registration(repository, worktree).await {
        return false;
    }
    let Some(admin) = admin_directory(&worktree.path, &common) else {
        return false;
    };
    match std::fs::File::create_new(admin.join(PROVISION_MARKER)) {
        Ok(mut marker) => marker.write_all(worktree.lock_reason.as_bytes()).is_ok(),
        Err(_) => has_provision(&admin, &worktree.lock_reason),
    }
}

pub(crate) async fn rollback(repository: &Path, worktree: &Worktree, oid: &str) -> bool {
    if head(&worktree.path).await.as_deref().ok() != Some(oid)
        || current_branch(&worktree.path).await.as_deref() != Some(&worktree.branch)
    {
        return false;
    }
    if owns_registration(repository, worktree).await {
        if !mark_provision(repository, worktree).await || !unlock(repository, worktree).await {
            return false;
        }
    } else {
        let Ok(common) = common_dir(repository).await else {
            return false;
        };
        let Some(admin) = admin_directory(&worktree.path, &common) else {
            return false;
        };
        if !has_provision(&admin, &worktree.lock_reason)
            || !matches!(admin.join("locked").symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        {
            return false;
        }
    }
    remove_registration(repository, &worktree.path.to_string_lossy())
        .await
        .is_ok()
}

pub async fn unlock(repository: &Path, worktree: &Worktree) -> bool {
    if !owns_registration(repository, worktree).await {
        return false;
    }
    match git(
        repository,
        &["worktree", "unlock", "--", &worktree.path.to_string_lossy()],
    )
    .await
    {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(path = %worktree.path.display(), "worktree unlock failed: {error}");
            false
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub async fn repository(dir: &Path) -> PathBuf {
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ][..],
        ] {
            git(&repo, args).await.unwrap();
        }
        repo
    }

    #[tokio::test]
    async fn adds_a_branch_worktree_from_head() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repository(dir.path()).await;
        let base = head(&repo).await.unwrap();
        let worktree = Worktree::new(dir.path().join("child"), "s1code/child".into());
        add(&repo, &worktree, &base, None).await.unwrap();
        assert_eq!(head(&worktree.path).await.unwrap(), base);
        assert_eq!(
            current_branch(&worktree.path).await.as_deref(),
            Some("s1code/child")
        );
        assert!(matches!(
            add(&repo, &worktree, &base, None).await,
            Err(GitError::Failed(_))
        ));
        assert!(
            local_branches(&repo)
                .await
                .contains(&"s1code/child".to_owned())
        );
        assert!(owns_registration(&repo, &worktree).await);
        unlock(&repo, &worktree).await;
        assert!(!owns_registration(&repo, &worktree).await);
        assert!(has_commit(&repo, "main").await);
        assert!(!has_commit(&repo, "nope").await);
        assert_eq!(remote_base(&repo, "main").await, None);
    }

    #[test]
    fn managed_paths_follow_t3() {
        let dir = tempfile::tempdir().unwrap();
        let path = managed_path(
            dir.path(),
            Path::new("/w/app"),
            Path::new("/w/app/.git"),
            "feature/a-very-long-branch-name",
        );
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(path.starts_with(dir.path().join("app")));
        assert!(name.starts_with("feature-a-very-long-bra-"));
        assert_eq!(name.len(), 23 + 1 + 16);
        std::fs::create_dir_all(&path).unwrap();
        let next = managed_path(
            dir.path(),
            Path::new("/w/app"),
            Path::new("/w/app/.git"),
            "feature/a-very-long-branch-name",
        );
        assert!(next.to_string_lossy().ends_with("-2"));
    }
}
