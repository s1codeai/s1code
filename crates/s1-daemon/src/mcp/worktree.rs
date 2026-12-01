use std::path::{Path, PathBuf};

use tokio::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git could not start: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("{0}")]
    Failed(String),
}

pub async fn git(cwd: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .kill_on_drop(true)
        .output()
        .await?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(GitError::Failed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
}

pub async fn head(cwd: &Path) -> Result<String, GitError> {
    git(cwd, &["rev-parse", "HEAD"]).await
}

pub async fn add(repository: &Path, worktree: &Worktree, base: &str) -> Result<(), GitError> {
    let path = worktree.path.to_string_lossy();
    git(
        repository,
        &["worktree", "add", "-b", &worktree.branch, &path, base],
    )
    .await
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn adds_a_branch_worktree_from_head() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q"][..],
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
        let base = head(&repo).await.unwrap();
        let worktree = Worktree {
            path: dir.path().join("child"),
            branch: "s1code/child".into(),
        };
        add(&repo, &worktree, &base).await.unwrap();
        assert_eq!(head(&worktree.path).await.unwrap(), base);
        assert!(matches!(
            add(&repo, &worktree, &base).await,
            Err(GitError::Failed(_))
        ));
    }
}
