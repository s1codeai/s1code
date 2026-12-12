use std::collections::BTreeMap;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use s1_protocol::model::RepositoryIdentity;
use url::{Host, Url};

use super::Git;

const KEY_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

impl Git {
    pub(crate) async fn repository_identity(&self) -> Option<RepositoryIdentity> {
        let (remotes, config) = tokio::join!(
            self.repository_identity_query(&["remote", "-v"]),
            self.repository_identity_query(&[
                "config",
                "--get-regexp",
                r"^remote\..*\.(url|gh-resolved)$"
            ]),
        );
        let config = config.as_deref().unwrap_or_default();
        let remote_output = remotes?;
        let remotes = fetch_remote_keys(&remote_output, config);
        let canonical_key = marked_remote(&remotes, config)
            .or_else(|| remotes.get("upstream"))
            .or_else(|| remotes.get("origin"))
            .or_else(|| remotes.values().next())?;
        let root_path = match self
            .repository_identity_query(&["rev-parse", "--show-toplevel"])
            .await
        {
            Some(root) => native_root(root.strip_suffix('\n').unwrap_or(&root)),
            None => {
                let bare = self
                    .repository_identity_query(&[
                        "rev-parse",
                        "--is-bare-repository",
                        "--absolute-git-dir",
                    ])
                    .await?;
                native_root(bare.strip_prefix("true\n")?.strip_suffix('\n')?)
            }
        };
        Some(RepositoryIdentity {
            root_path,
            canonical_key: canonical_key.clone(),
            origin_key: remotes
                .get("origin")
                .filter(|key| *key != canonical_key)
                .cloned(),
        })
    }

    async fn repository_identity_query(&self, args: &[&str]) -> Option<String> {
        let cmd = self
            .command(args)
            .timeout(Duration::from_secs(2))
            .without_credential_prompts();
        let output = self.run(args, cmd).await.ok()?;
        if output.stdout_truncated {
            return None;
        }
        String::from_utf8(output.stdout).ok()
    }
}

fn native_root(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(real) => crate::worktree::directory::strip_verbatim_prefix(real)
            .to_string_lossy()
            .into_owned(),
        Err(error) => {
            tracing::debug!(%error, path, "could not resolve the repository root");
            path.to_owned()
        }
    }
}

pub(super) fn fetch_remote_urls(remotes: &str) -> impl Iterator<Item = (&str, &str)> {
    remotes.lines().filter_map(|line| {
        let (name, value) = line.split_once('\t')?;
        let (url, suffix) = value.rsplit_once(" (fetch)")?;
        (suffix.is_empty() || (suffix.starts_with(" [") && suffix.ends_with(']')))
            .then_some((name, url))
    })
}

fn fetch_remote_keys<'a>(remotes: &'a str, config: &'a str) -> BTreeMap<&'a str, String> {
    let mut configured = BTreeMap::new();
    for (name, url) in remote_config(config, ".url") {
        configured.entry(name).or_insert(url);
    }

    fetch_remote_urls(remotes)
        .filter_map(|(name, url)| {
            let written_key = configured.get(name).and_then(|url| repository_key(url));
            let key = written_key
                .filter(|key| recognized_host(key_host(key)))
                .or_else(|| repository_key(url))?;
            Some((name, key))
        })
        .collect()
}

fn remote_config<'a>(config: &'a str, suffix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    config.lines().filter_map(move |line| {
        let (key, value) = line.split_once(' ')?;
        Some((key.strip_prefix("remote.")?.strip_suffix(suffix)?, value))
    })
}

fn marked_remote<'a>(remotes: &'a BTreeMap<&str, String>, config: &str) -> Option<&'a String> {
    let mut marks = remote_config(config, ".gh-resolved")
        .filter_map(|(name, value)| Some((remotes.get(name)?, value.trim())));
    let (marked, value) = marks.next()?;
    if marks.next().is_some() {
        return None;
    }
    if value == "base" {
        return Some(marked);
    }
    let key = format!("{}/{}", key_host(marked), value.to_lowercase());
    remotes.values().find(|remote| **remote == key)
}

fn key_host(key: &str) -> &str {
    key.split('/').next().unwrap_or_default()
}

fn azure_host(host: &str) -> bool {
    host == "dev.azure.com"
        || host.ends_with(".dev.azure.com")
        || host.ends_with(".visualstudio.com")
}

fn recognized_host(host: &str) -> bool {
    azure_host(host)
        || host.ends_with(".github.com")
        || host.ends_with(".gitlab.com")
        || host.ends_with(".bitbucket.org")
        || host
            .split('.')
            .any(|part| matches!(part, "github" | "gitlab" | "bitbucket"))
}

fn repository_key(remote: &str) -> Option<String> {
    let remote = remote.trim();
    if remote
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:"))
    {
        return None;
    }
    let (host, path) = if remote.contains("://") {
        let url = Url::parse(remote).ok()?;
        if !matches!(url.scheme(), "https" | "http" | "ssh" | "git") {
            return None;
        }
        (
            Host::parse(url.host_str()?).ok()?.to_string(),
            url.path().to_owned(),
        )
    } else {
        let (host, path) = scp_remote(remote)?;
        (Host::parse(host).ok()?.to_string(), path.to_owned())
    };
    let mut parts: Vec<_> = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let lower = percent_decode_str(part)
                .decode_utf8()
                .map_or_else(|_| part.to_lowercase(), |value| value.to_lowercase());
            utf8_percent_encode(&lower, KEY_SEGMENT)
                .to_string()
                .to_lowercase()
        })
        .collect();
    if parts.len() < 2 {
        return None;
    }
    if azure_host(&host) {
        if let [version, org, project, repo] = parts.as_slice()
            && version == "v3"
        {
            if host == "ssh.dev.azure.com" {
                return Some(format!("dev.azure.com/{org}/{project}/_git/{repo}"));
            }
            if host == "vs-ssh.visualstudio.com" {
                return Some(format!("{org}.visualstudio.com/{project}/_git/{repo}"));
            }
        }
        return Some(format!("{host}/{}", parts.join("/")));
    }
    let host = match host.as_str() {
        "altssh.gitlab.com" => "gitlab.com",
        "ssh.bitbucket.org" | "altssh.bitbucket.org" if parts.len() == 2 => "bitbucket.org",
        other => other,
    };
    let repo = parts.last_mut()?;
    if let Some(name) = repo.strip_suffix(".git") {
        *repo = name.to_owned();
    }
    (!repo.is_empty()).then(|| format!("{host}/{}", parts.join("/")))
}

fn scp_remote(remote: &str) -> Option<(&str, &str)> {
    let colon = remote.find(':')?;
    if remote[..colon].contains(['/', '\\'])
        || remote.as_bytes().get(colon + 1) == Some(&b':') && !remote[..colon].contains('[')
    {
        return None;
    }
    let colon = if remote[..colon].contains('[') {
        remote.find("]:")? + 1
    } else {
        colon
    };
    let (authority, path) = remote.split_at(colon);
    let host = authority.rsplit('@').next()?;
    if host.len() == 1 && authority == host || authority.chars().any(char::is_whitespace) {
        return None;
    }
    Some((host, &path[1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_repository_keys_ignore_transport_and_credentials() {
        for (remote, key) in [
            ("git@GitHub.com:Octo/Test.git", "github.com/octo/test"),
            (
                "https://user:pass@github.com/Octo/Test.git/?token=secret",
                "github.com/octo/test",
            ),
            (
                "ssh://git@altssh.gitlab.com:443/Group/Sub/Ä(b).git",
                "gitlab.com/group/sub/%c3%a4(b)",
            ),
            (
                "git@ssh.dev.azure.com:v3/Org/Team/Repo.git",
                "dev.azure.com/org/team/_git/repo.git",
            ),
            (
                "https://dev.azure.com/Org/Team/_git/Repo.git",
                "dev.azure.com/org/team/_git/repo.git",
            ),
            ("git@[::1]:Group/Repo", "[::1]/group/repo"),
        ] {
            assert_eq!(repository_key(remote).as_deref(), Some(key), "{remote}");
        }
        for remote in [
            "/home/repo.git",
            "file:///home/r",
            "C:/other/repo",
            "./repo:with/colon",
            "ext::some/command",
            "https://host/only",
        ] {
            assert_eq!(repository_key(remote), None, "{remote}");
        }
    }

    #[tokio::test]
    async fn partial_clone_reports_the_same_github_repository_to_forge_and_identity() {
        let temp = tempfile::tempdir().unwrap();
        let git = Git::new(temp.path(), None);
        for args in [
            ["init", "--quiet"].as_slice(),
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/microsoft/vscode.git",
            ],
            &["config", "remote.origin.promisor", "true"],
            &["config", "remote.origin.partialclonefilter", "blob:none"],
        ] {
            let status = git.run(args, git.command(args)).await.unwrap();
            assert!(status.success());
        }
        let identity = git.repository_identity().await.unwrap();
        assert_eq!(identity.canonical_key, "github.com/microsoft/vscode");
        let repo = git.github_repository().await.unwrap();
        assert_eq!(repo.name_with_owner(), "microsoft/vscode");
    }

    #[test]
    fn configured_forge_wins_over_rewrite_and_gh_mark_wins_over_upstream() {
        let config =
            "remote.origin.url https://github.com/Owner/Repo.git\nremote.origin.gh-resolved base";
        let remotes = "origin\tfile:///mirror/repo (fetch) [blob:none]\norigin\tfile:///mirror/repo (push)\nupstream\tgit@github.com:upstream/repo (fetch)";
        let keys = fetch_remote_keys(remotes, config);
        assert_eq!(keys["origin"], "github.com/owner/repo");
        assert_eq!(marked_remote(&keys, config), keys.get("origin"));
    }
}
