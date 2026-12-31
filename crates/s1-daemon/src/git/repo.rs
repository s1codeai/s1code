use std::path::{Path, PathBuf};

use crate::git::process::{GitCommand, GitProcessError};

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

pub(crate) async fn git_with_deadline(
    cwd: &Path,
    args: &[&str],
    timeout: Option<std::time::Duration>,
) -> Result<String, GitError> {
    let mut command = GitCommand::new(cwd).args(args);
    if let Some(timeout) = timeout {
        command = command.timeout(timeout);
    }
    let output = command
        .without_credential_prompts()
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
            | GitProcessError::MissingExitCode
            | GitProcessError::HooksUnreadable) => GitError::Process(other),
        })?;
    if output.stdout_truncated {
        return Err(GitError::Failed("Git output was truncated".into()));
    }
    Ok(output.stdout_text().trim().to_owned())
}

async fn succeeds(cwd: &Path, args: &[&str]) -> bool {
    git(cwd, args).await.is_ok()
}

pub async fn head(cwd: &Path) -> Result<String, GitError> {
    git(cwd, &["rev-parse", "HEAD"]).await
}

pub async fn is_repository(cwd: &Path) -> bool {
    toplevel(cwd).await.is_some()
}

pub async fn toplevel(cwd: &Path) -> Option<PathBuf> {
    git(cwd, &["rev-parse", "--show-toplevel"])
        .await
        .ok()
        .map(PathBuf::from)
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

pub(crate) async fn is_ancestor(cwd: &Path, commit: &str, of: &str) -> Option<bool> {
    let output = GitCommand::new(cwd)
        .args(["merge-base", "--is-ancestor", commit, of])
        .allow_non_zero_exit()
        .run()
        .await
        .ok()?;
    match output.code {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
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
            known
                .iter()
                .any(|name| name == remote)
                .then(|| (remote.to_owned(), branch.to_owned()))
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

pub(crate) fn valid_oid(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
}
