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
    let output = GitCommand::new(cwd)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "")
        .run()
        .await
        .map_err(|err| match err {
            GitProcessError::Exit { stderr, .. } => GitError::Failed(stderr),
            other => GitError::Process(other),
        })?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

async fn succeeds(cwd: &Path, args: &[&str]) -> bool {
    git(cwd, args).await.is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    lock_reason: String,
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

pub async fn has_commit(cwd: &Path, reference: &str) -> bool {
    let target = format!("{reference}^{{commit}}");
    succeeds(cwd, &["rev-parse", "--verify", "--quiet", &target]).await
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
    git(cwd, &["worktree", "list", "--porcelain"])
        .await
        .map(|out| {
            out.lines()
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
    let local = format!("refs/heads/{base_ref}");
    let upstream = if succeeds(cwd, &["show-ref", "--verify", "--quiet", &local]).await {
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
        let mut sorted = known.clone();
        sorted.sort_by_key(|remote| std::cmp::Reverse(remote.len()));
        sorted.into_iter().find_map(|remote| {
            base_ref
                .strip_prefix(&format!("{remote}/"))
                .map(|branch| (remote.clone(), branch.to_owned()))
        })
    };
    let (remote, branch) = upstream
        .or_else(parsed)
        .unwrap_or_else(|| ("origin".to_owned(), base_ref.to_owned()));
    (known.contains(&remote) && plain_branch(&branch)).then_some((remote, branch))
}

pub async fn fetch_remote_base(cwd: &Path, base_ref: &str) -> Option<(String, String)> {
    let (remote, branch) = remote_base(cwd, base_ref).await?;
    let refspec = format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}");
    git(
        cwd,
        &["fetch", "--quiet", "--no-tags", "--", &remote, &refspec],
    )
    .await
    .ok()?;
    let tracking = format!("refs/remotes/{remote}/{branch}");
    let sha = git(
        cwd,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{tracking}^{{commit}}"),
        ],
    )
    .await
    .ok()?;
    Some((sha, tracking))
}

pub fn temporary_branch() -> String {
    let hex: String = uuid::Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(8)
        .collect();
    format!("s1code/{hex}")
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

pub async fn add(repository: &Path, worktree: &Worktree, base: &str) -> Result<(), GitError> {
    if worktree.branch.starts_with('-') || base.starts_with('-') {
        return Err(GitError::Failed(
            "Ref names cannot start with '-'.".to_owned(),
        ));
    }
    git(
        repository,
        &["branch", "--no-track", "--", &worktree.branch, base],
    )
    .await?;
    if base.starts_with("refs/remotes/") {
        let upstream = format!("--set-upstream-to={base}");
        let _ = git(repository, &["branch", &upstream, "--", &worktree.branch]).await;
    }
    let path = worktree.path.to_string_lossy();
    if let Err(err) = git(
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
    {
        remove_owned_registration(repository, worktree).await;
        let _ = git(repository, &["branch", "-D", "--", &worktree.branch]).await;
        return Err(err);
    }
    Ok(())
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

async fn remove_owned_registration(repository: &Path, worktree: &Worktree) -> bool {
    if !owns_registration(repository, worktree).await {
        return false;
    }
    git(
        repository,
        &[
            "worktree",
            "remove",
            "--force",
            "--force",
            "--",
            &worktree.path.to_string_lossy(),
        ],
    )
    .await
    .is_ok()
}

pub async fn remove(repository: &Path, worktree: &Worktree) {
    if remove_owned_registration(repository, worktree).await {
        let _ = git(repository, &["branch", "-D", "--", &worktree.branch]).await;
    }
}

pub async fn unlock(repository: &Path, worktree: &Worktree) {
    if owns_registration(repository, worktree).await
        && let Err(error) = git(
            repository,
            &["worktree", "unlock", "--", &worktree.path.to_string_lossy()],
        )
        .await
    {
        tracing::warn!(path = %worktree.path.display(), "worktree unlock failed: {error}");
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
        add(&repo, &worktree, &base).await.unwrap();
        assert_eq!(head(&worktree.path).await.unwrap(), base);
        assert_eq!(
            current_branch(&worktree.path).await.as_deref(),
            Some("s1code/child")
        );
        assert!(matches!(
            add(&repo, &worktree, &base).await,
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
        assert!(temporary_branch().starts_with("s1code/"));
    }
}
