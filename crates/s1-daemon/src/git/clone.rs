use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use reqwest::Url;
use s1_protocol::git_action::{GitActionProgressKind, GitActionProgressStream};
use s1_protocol::project_clone::{ProjectCloneProtocol, ProjectCloneStage};
use s1_protocol::source_control::SourceControlRepositoryInfo;
use s1_protocol::{ErrorCode, RpcError};

use super::{
    actions::{GitActionFailure, remote_auth_failure},
    process::{GitCommand, GitOutput, GitProcessError},
};

pub(crate) const MAX_DETAIL_CHARS: usize = 200;

#[derive(Clone)]
pub(crate) struct CloneRemote {
    raw: String,
    visible: String,
    fallback: Option<Fallback>,
}

#[derive(Clone)]
enum Fallback {
    Ssh(String),
    Https(String),
}

impl CloneRemote {
    pub(crate) fn from_repository(
        repository: &SourceControlRepositoryInfo,
        protocol: Option<ProjectCloneProtocol>,
    ) -> Result<Self, RpcError> {
        let url = match protocol {
            Some(ProjectCloneProtocol::Https) => &repository.url,
            None | Some(ProjectCloneProtocol::Auto | ProjectCloneProtocol::Ssh) => {
                &repository.ssh_url
            }
        };
        Self::parse(url, protocol)
    }

    pub(crate) fn parse(
        input: &str,
        protocol: Option<ProjectCloneProtocol>,
    ) -> Result<Self, RpcError> {
        let raw = input.trim();
        if raw.is_empty() || raw.chars().any(char::is_control) {
            return Err(invalid_remote());
        }
        let automatic = matches!(protocol, None | Some(ProjectCloneProtocol::Auto));
        let (visible, fallback) = if raw.contains("://") {
            url_remote(raw, automatic)?
        } else if Path::new(raw).is_absolute()
            || ["./", "../", "~/"]
                .iter()
                .any(|prefix| raw.starts_with(prefix))
        {
            (raw.to_owned(), None)
        } else {
            scp_remote(raw, automatic)?
        };
        Ok(Self {
            raw: raw.to_owned(),
            visible,
            fallback,
        })
    }

    pub(crate) fn public_url(&self) -> &str {
        &self.visible
    }

    #[cfg(feature = "fake-agent")]
    pub(crate) fn local_path(&self) -> Option<&Path> {
        let path = Path::new(&self.raw);
        path.is_absolute().then_some(path)
    }

    pub(crate) async fn run(
        &self,
        checkout: &CloneDestination,
        path_env: Option<&str>,
        on_output: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<&str, CloneFailure> {
        let primary = checkout
            .run(&self.raw, &self.visible, path_env, false, on_output)
            .await?;
        if primary.success() {
            return Ok(self.public_url());
        }
        match &self.fallback {
            Some(Fallback::Https(url))
                if matches!(
                    auth_failure(&primary),
                    Some(
                        GitActionFailure::AuthenticationFailed
                            | GitActionFailure::HostKeyUnverified
                    )
                ) =>
            {
                checkout.retry_after(&self.visible).await?;
                checkout
                    .run(url, url, path_env, false, on_output)
                    .await?
                    .success_or_failure()
                    .map(|()| url.as_str())
            }
            Some(Fallback::Ssh(url))
                if auth_failure(&primary) == Some(GitActionFailure::AuthenticationFailed) =>
            {
                checkout.retry_after(&self.visible).await?;
                checkout
                    .run(url, url, path_env, true, on_output)
                    .await?
                    .success_or_failure()
                    .map(|()| url.as_str())
            }
            Some(Fallback::Https(_) | Fallback::Ssh(_)) | None => {
                primary.success_or_failure().map(|()| self.public_url())
            }
        }
    }

    pub(crate) async fn discard(&self, checkout: &CloneDestination) -> Result<(), CloneFailure> {
        if checkout.discard(&self.visible).await? {
            return Ok(());
        }
        match &self.fallback {
            Some(Fallback::Ssh(url) | Fallback::Https(url)) => {
                checkout.discard(url).await.map(|_| ())
            }
            None => Ok(()),
        }
    }
}

fn invalid_remote() -> RpcError {
    RpcError::new(ErrorCode::InvalidParams)
        .with("field", "remoteUrl")
        .with("reason", "invalid_clone_url")
}

fn url_remote(raw: &str, automatic: bool) -> Result<(String, Option<Fallback>), RpcError> {
    let mut url = Url::parse(raw).map_err(|_| invalid_remote())?;
    let ssh = matches!(url.scheme(), "ssh" | "git+ssh" | "ssh+git");
    let web = matches!(url.scheme(), "http" | "https");
    if !ssh && !web && !matches!(url.scheme(), "file" | "git") {
        return Err(invalid_remote());
    }
    if url.scheme() != "file" && url.host_str().is_none() {
        return Err(invalid_remote());
    }
    let credentials = url.password().is_some()
        || (!ssh && !url.username().is_empty())
        || url.query().is_some()
        || url.fragment().is_some();
    let fallback = if automatic && !credentials && url.port().is_none() && url.path().len() > 1 {
        if ssh {
            url.host_str()
                .map(|host| Fallback::Https(format!("https://{host}{}", url.path())))
        } else if url.scheme() == "https" && url.host_str() == Some("github.com") {
            Some(Fallback::Ssh(format!(
                "git@github.com:{}",
                url.path().trim_start_matches('/')
            )))
        } else {
            None
        }
    } else {
        None
    };
    if credentials {
        if !ssh && !url.username().is_empty() {
            url.set_username("").map_err(|()| invalid_remote())?;
        }
        if url.password().is_some() {
            url.set_password(None).map_err(|()| invalid_remote())?;
        }
        url.set_query(None);
        url.set_fragment(None);
    }
    Ok((
        if credentials {
            url.to_string()
        } else {
            raw.to_owned()
        },
        fallback,
    ))
}

fn scp_remote(raw: &str, automatic: bool) -> Result<(String, Option<Fallback>), RpcError> {
    static SCP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:[^@/\s:]+@)?(\[[^]@\s/]+\]|[^@:/\s\[\]]+):([^:].*)$")
            .expect("valid SCP clone URL pattern")
    });
    let parsed = SCP.captures(raw).ok_or_else(invalid_remote)?;
    let host = &parsed[1];
    let path = &parsed[2];
    let query = path.find('?');
    let public = query.map_or(raw, |start| &raw[..raw.len() - path.len() + start]);
    let fallback = (automatic && query.is_none() && !path.starts_with('/'))
        .then(|| Fallback::Https(format!("https://{host}/{path}")));
    Ok((public.to_owned(), fallback))
}

fn auth_failure(output: &GitOutput) -> Option<GitActionFailure> {
    remote_auth_failure(&output.stderr_text())
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum CloneFailure {
    #[error(transparent)]
    Process(#[from] GitProcessError),
    #[error("clone exited with code {0}")]
    Exit(i32, String),
    #[error("clone destination cannot be inspected")]
    Destination(#[source] io::Error),
    #[error("clone destination contains unrelated files")]
    OtherFiles,
}

impl CloneFailure {
    pub(crate) fn rpc(self) -> RpcError {
        let error = RpcError::new(ErrorCode::InvalidParams).with("field", "destinationPath");
        match self {
            Self::Process(error_kind) => {
                let reason = match error_kind {
                    GitProcessError::Cancelled => "clone_cancelled",
                    GitProcessError::NotInstalled => "git_missing",
                    GitProcessError::MissingCwd
                    | GitProcessError::Spawn(_)
                    | GitProcessError::Stdin(_)
                    | GitProcessError::Read(_)
                    | GitProcessError::Timeout(_)
                    | GitProcessError::MissingExitCode
                    | GitProcessError::HooksUnreadable
                    | GitProcessError::Exit { .. } => "clone_failed",
                };
                error.with("reason", reason)
            }
            Self::Exit(code, detail) => error
                .with("reason", "clone_failed")
                .with("exit_code", code)
                .with("detail", detail),
            Self::Destination(_) => error.with("reason", "clone_destination_unavailable"),
            Self::OtherFiles => error.with("reason", "clone_destination_not_empty"),
        }
    }
}

trait CloneExit {
    fn success_or_failure(self) -> Result<(), CloneFailure>;
}

impl CloneExit for GitOutput {
    fn success_or_failure(self) -> Result<(), CloneFailure> {
        if self.success() {
            return Ok(());
        }
        let stderr = self.public_stderr();
        let mut tail: Vec<_> = stderr
            .split(['\n', '\r'])
            .map(str::trim)
            .filter(|line| {
                !line.is_empty()
                    && !line.starts_with("Cloning into")
                    && parse_progress(line).is_none()
            })
            .rev()
            .take(4)
            .collect();
        tail.reverse();
        let detail = tail.join(" ").chars().take(1_000).collect();
        Err(CloneFailure::Exit(self.code, detail))
    }
}

fn dir_identity(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

pub(crate) struct CloneDestination {
    pub(crate) path: PathBuf,
    identity: Option<(u64, u64)>,
}

impl CloneDestination {
    pub(crate) fn new(path: PathBuf) -> Result<Self, CloneFailure> {
        std::fs::create_dir_all(&path).map_err(CloneFailure::Destination)?;
        let directory = std::fs::symlink_metadata(&path).map_err(CloneFailure::Destination)?;
        if !directory.is_dir() {
            return Err(CloneFailure::OtherFiles);
        }
        let mut entries = std::fs::read_dir(&path).map_err(CloneFailure::Destination)?;
        if entries
            .next()
            .transpose()
            .map_err(CloneFailure::Destination)?
            .is_some()
        {
            return Err(CloneFailure::OtherFiles);
        }
        Ok(Self {
            path,
            identity: dir_identity(&directory),
        })
    }

    async fn run(
        &self,
        url: &str,
        visible: &str,
        path_env: Option<&str>,
        ssh_fallback: bool,
        on_output: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<GitOutput, CloneFailure> {
        let parent = self.path.parent().ok_or(CloneFailure::OtherFiles)?;
        let leaf = self.path.file_name().ok_or(CloneFailure::OtherFiles)?;
        let mut git = GitCommand::new(parent)
            .args(["clone", "--progress", "--", visible])
            .arg(leaf)
            .env("GIT_PROGRESS_DELAY", "0")
            .env("GIT_ALLOW_PROTOCOL", "file:git:http:https:ssh")
            .without_credential_prompts()
            .max_output_bytes(256 * 1024)
            .allow_non_zero_exit()
            .unbounded();
        if let Some(path) = path_env {
            git = git.env("PATH", path);
        }
        if ssh_fallback {
            git = git
                .env("SSH_ASKPASS", "")
                .env("SSH_ASKPASS_REQUIRE", "never");
        }
        if url != visible {
            git = git.config(&format!("url.{url}.insteadOf"), visible);
        }
        let report = |event| {
            if let GitActionProgressKind::HookOutput {
                stream: GitActionProgressStream::Stderr,
                text,
                ..
            } = event
            {
                on_output(&text);
            }
        };
        Ok(git.run_with_progress(Some(&report)).await?)
    }

    async fn retry_after(&self, origin: &str) -> Result<(), CloneFailure> {
        self.discard(origin).await?;
        Ok(())
    }

    async fn discard(&self, origin: &str) -> Result<bool, CloneFailure> {
        let directory = match tokio::fs::symlink_metadata(&self.path).await {
            Ok(directory) => directory,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(CloneFailure::Destination(error)),
        };
        if !directory.is_dir()
            || directory.file_type().is_symlink()
            || dir_identity(&directory) != self.identity
        {
            return Ok(false);
        }
        let git_dir = self.path.join(".git");
        if !tokio::fs::symlink_metadata(&git_dir)
            .await
            .is_ok_and(|entry| entry.is_dir())
        {
            return Ok(false);
        }
        let config = GitCommand::new(&self.path)
            .args(["config", "--local", "--get", "remote.origin.url"])
            .without_credential_prompts()
            .allow_non_zero_exit()
            .run()
            .await?;
        if !config.success() || config.stdout_text().trim() != origin {
            return Ok(false);
        }
        let mut entries = tokio::fs::read_dir(&self.path)
            .await
            .map_err(CloneFailure::Destination)?;
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(CloneFailure::Destination)?
        {
            let kind = entry.file_type().await.map_err(CloneFailure::Destination)?;
            if kind.is_dir() {
                tokio::fs::remove_dir_all(entry.path())
                    .await
                    .map_err(CloneFailure::Destination)?;
            } else {
                tokio::fs::remove_file(entry.path())
                    .await
                    .map_err(CloneFailure::Destination)?;
            }
        }
        Ok(true)
    }
}

pub(crate) fn parse_progress(
    line: &str,
) -> Option<(ProjectCloneStage, Option<u8>, Option<String>)> {
    use ProjectCloneStage::{Checkout, Counting, Receiving, Resolving};
    static PERCENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s):\s+(\d+)%\s+\(\d+/\d+\)(.*)$").expect("valid clone progress pattern")
    });
    let line = line.trim();
    let stage = [
        ("remote: Enumerating objects", Counting),
        ("remote: Counting objects", Counting),
        ("remote: Compressing objects", Counting),
        ("Receiving objects", Receiving),
        ("Resolving deltas", Resolving),
        ("Updating files", Checkout),
        ("Checking out files", Checkout),
        ("Filtering content", Checkout),
    ]
    .into_iter()
    .find_map(|(prefix, stage)| line.starts_with(prefix).then_some(stage))?;
    let Some((_, [amount, tail])) = PERCENT.captures(line).map(|capture| capture.extract()) else {
        return Some((stage, None, None));
    };
    let tail = tail.trim_end();
    let tail = tail.strip_suffix(", done.").unwrap_or(tail).trim();
    if !tail.is_empty() && !tail.starts_with(',') {
        return Some((stage, None, None));
    }
    let detail = tail.trim_start_matches(',').trim();
    let detail = (!detail.is_empty() && detail != "done.")
        .then(|| detail.chars().take(MAX_DETAIL_CHARS).collect());
    Some((
        stage,
        amount
            .parse::<u64>()
            .ok()
            .map(|percent| percent.min(100) as u8),
        detail,
    ))
}
