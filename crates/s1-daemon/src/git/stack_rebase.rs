use std::num::NonZeroU32;
use std::time::Duration;

use reqwest::Url;
use s1_protocol::pull_request::PullRequestStackLayer;
use tempfile::TempDir;

use super::{Git, process::GitOutput};
use crate::forge::pull_requests::{Repository, StackError};

struct StackRemote {
    fetch: String,
    push: String,
}

struct Rebase {
    git: Git,
    _directory: TempDir,
    completed: u32,
}

impl Git {
    pub(crate) async fn cascade_stack(
        &self,
        repo: &Repository,
        base: &str,
        merged_parent: Option<&str>,
        layers: &[&PullRequestStackLayer],
    ) -> Result<u32, StackError> {
        let remote = self.stack_remote(repo).await?;
        let first = layers.first().ok_or(StackError::Unsupported)?;
        let directory = tempfile::Builder::new()
            .prefix("s1-stack-")
            .tempdir()
            .map_err(|_| StackError::Git {
                number: first.number,
                completed: 0,
            })?;
        let mut rebase = Rebase {
            git: Git::new(directory.path(), self.path_env.as_deref()),
            _directory: directory,
            completed: 0,
        };
        let base_head = rebase.fetch(&remote, base, layers).await?;
        rebase
            .apply(&remote, &base_head, merged_parent, layers)
            .await
    }

    async fn stack_remote(&self, repo: &Repository) -> Result<StackRemote, StackError> {
        let remote = self
            .github_remotes()
            .await
            .into_iter()
            .filter(|(_, identity)| {
                identity.host == repo.host
                    && identity
                        .name_with_owner()
                        .eq_ignore_ascii_case(&repo.name_with_owner())
            })
            .min_by_key(|(name, _)| (name != "origin", name != "upstream"))
            .map(|(name, _)| name)
            .ok_or(StackError::Permission)?;
        let fetch = self
            .line(&["remote", "get-url", &remote])
            .await
            .ok_or(StackError::Permission)?;
        let push = self
            .line(&["remote", "get-url", "--push", &remote])
            .await
            .ok_or(StackError::Permission)?;
        if !safe_remote(&fetch, repo) || !safe_remote(&push, repo) {
            return Err(StackError::Permission);
        }
        Ok(StackRemote { fetch, push })
    }
}

impl Rebase {
    async fn run(
        &self,
        args: &[&str],
        number: NonZeroU32,
        allow_status: bool,
    ) -> Result<GitOutput, StackError> {
        let command = self
            .git
            .command(args)
            .timeout(Duration::from_secs(120))
            .without_credential_prompts()
            .config("http.followRedirects", "false")
            .config("user.name", "s1code")
            .config("user.email", "s1code@users.noreply.github.com");
        let command = if allow_status {
            command.allow_non_zero_exit()
        } else {
            command
        };
        command.run().await.map_err(|_| StackError::Git {
            number,
            completed: self.completed,
        })
    }

    async fn fetch(
        &self,
        remote: &StackRemote,
        base: &str,
        layers: &[&PullRequestStackLayer],
    ) -> Result<String, StackError> {
        let first = layers.first().ok_or(StackError::Unsupported)?.number;
        self.run(&["init", "--quiet", "--template="], first, false)
            .await?;
        let mut branches = vec![format!("+refs/heads/{base}:refs/s1code/stack-base")];
        self.validate_branch(base, first).await?;
        for layer in layers {
            self.validate_branch(&layer.head_branch, layer.number)
                .await?;
            branches.push(format!(
                "+refs/heads/{}:refs/s1code/stack/{}",
                layer.head_branch, layer.number
            ));
        }
        let mut args = vec!["fetch", "--quiet", "--no-tags", "--", remote.fetch.as_str()];
        args.extend(branches.iter().map(String::as_str));
        self.run(&args, first, false).await?;
        for layer in layers {
            let expected = layer
                .head_sha
                .as_deref()
                .filter(|sha| valid_oid(sha))
                .ok_or(StackError::Changed)?;
            let actual = self
                .run(
                    &["rev-parse", &format!("refs/s1code/stack/{}", layer.number)],
                    layer.number,
                    false,
                )
                .await?;
            if actual.stdout_text().trim() != expected {
                return Err(StackError::Changed);
            }
        }
        let output = self
            .run(&["rev-parse", "refs/s1code/stack-base"], first, false)
            .await?;
        oid(output, first, self.completed)
    }

    async fn validate_branch(&self, branch: &str, number: NonZeroU32) -> Result<(), StackError> {
        if branch.starts_with('-') {
            return Err(StackError::Changed);
        }
        self.run(
            &["check-ref-format", &format!("refs/heads/{branch}")],
            number,
            false,
        )
        .await?;
        Ok(())
    }

    async fn apply(
        &mut self,
        remote: &StackRemote,
        base_head: &str,
        merged_parent: Option<&str>,
        layers: &[&PullRequestStackLayer],
    ) -> Result<u32, StackError> {
        let first = layers.first().ok_or(StackError::Unsupported)?;
        let head = first.head_sha.as_deref().ok_or(StackError::Changed)?;
        let mut parent_old = self
            .fork_point(base_head, head, merged_parent, first.number)
            .await?;
        let mut parent_new = base_head.to_owned();
        for layer in layers {
            let old = layer.head_sha.as_deref().ok_or(StackError::Changed)?;
            self.run(
                &["checkout", "--quiet", "--detach", old],
                layer.number,
                false,
            )
            .await?;
            let replay = self
                .run(
                    &["rebase", "--quiet", "--onto", &parent_new, &parent_old],
                    layer.number,
                    true,
                )
                .await?;
            if !replay.success() {
                return Err(StackError::Conflict {
                    number: layer.number,
                    completed: self.completed,
                });
            }
            let current = self
                .run(&["rev-parse", "HEAD"], layer.number, false)
                .await?;
            let current = oid(current, layer.number, self.completed)?;
            if current != old {
                let lease = format!("--force-with-lease=refs/heads/{}:{old}", layer.head_branch);
                let refspec = format!("{current}:refs/heads/{}", layer.head_branch);
                self.run(
                    &["push", "--quiet", &lease, "--", &remote.push, &refspec],
                    layer.number,
                    false,
                )
                .await?;
            }
            self.completed += 1;
            parent_old = old.to_owned();
            parent_new = current;
        }
        Ok(self.completed)
    }

    async fn fork_point(
        &self,
        base: &str,
        head: &str,
        merged_parent: Option<&str>,
        number: NonZeroU32,
    ) -> Result<String, StackError> {
        if let Some(parent) = merged_parent.filter(|sha| valid_oid(sha))
            && self
                .run(&["merge-base", "--is-ancestor", parent, head], number, true)
                .await?
                .success()
        {
            return Ok(parent.to_owned());
        }
        let output = self.run(&["merge-base", base, head], number, false).await?;
        oid(output, number, self.completed)
    }
}

fn oid(output: GitOutput, number: NonZeroU32, completed: u32) -> Result<String, StackError> {
    let sha = output.stdout_text().trim().to_owned();
    valid_oid(&sha)
        .then_some(sha)
        .ok_or(StackError::Git { number, completed })
}

fn valid_oid(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn safe_remote(value: &str, repo: &Repository) -> bool {
    if let Ok(url) = Url::parse(value) {
        if url.scheme() == "file" {
            return url.to_file_path().is_ok() && url.query().is_none() && url.fragment().is_none();
        }
        if url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || (url.scheme() == "https" && !url.username().is_empty())
            || !matches!(url.scheme(), "https" | "ssh")
        {
            return false;
        }
    } else if !value.starts_with("git@") {
        return false;
    }
    Repository::from_remote(value).is_some_and(|location| {
        location.host == repo.host
            && location
                .name_with_owner()
                .eq_ignore_ascii_case(&repo.name_with_owner())
    })
}
