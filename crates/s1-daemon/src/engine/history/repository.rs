use super::small_text;
use s1_protocol::onboarding::ProjectGit;
use s1_protocol::platform::canonicalize;
use std::path::{Path, PathBuf};

fn remote(value: &str) -> Option<(String, String)> {
    let raw = value.trim().trim_matches('"');
    let (host, repository) = if raw.contains("://") {
        let url = url::Url::parse(raw).ok()?;
        if !matches!(url.scheme(), "git" | "ssh" | "https" | "http") {
            return None;
        }
        (
            url.host_str()?.to_owned(),
            url.path().trim_matches('/').to_owned(),
        )
    } else {
        let (host, path) = raw.split_once(':')?;
        let host = host.rsplit('@').next()?;
        if host.contains('/') || host.is_empty() {
            return None;
        }
        (host.to_owned(), path.trim_matches('/').to_owned())
    };
    let repo = repository.strip_suffix(".git").unwrap_or(&repository);
    if !repo.contains('/')
        || repo
            .split('/')
            .any(|s| s.is_empty() || s == ".." || s == ".")
    {
        return None;
    }
    Some((format!("{host}/{repo}").to_ascii_lowercase(), repo.into()))
}

fn config(dir: &Path) -> (bool, ProjectGit) {
    let raw = small_text(&dir.join("config")).unwrap_or_default();
    let mut section = "";
    let mut origin = None;
    let mut first = None;
    let mut bare = false;
    for line in raw.lines().map(str::trim) {
        let mut rest = line;
        if let Some((name, value)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) {
            section = name.trim();
            rest = value.trim();
        }
        let Some((key, value)) = rest.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if section.eq_ignore_ascii_case("core") && key.eq_ignore_ascii_case("bare") {
            bare = matches!(
                value.to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            );
        }
        if key.eq_ignore_ascii_case("url")
            && (section.starts_with("remote ") || section.starts_with("remote."))
        {
            if matches!(section, "remote \"origin\"" | "remote.origin") {
                origin.get_or_insert(value);
            }
            first.get_or_insert(value);
        }
    }
    let (remote_key, repository) = origin.or(first).and_then(remote).unzip();
    (
        bare,
        ProjectGit {
            remote_key,
            repository,
        },
    )
}

#[derive(Clone)]
pub(super) struct Checkout {
    pub root: PathBuf,
    pub branch: Option<String>,
    pub git: Option<ProjectGit>,
}

pub(super) fn checkout(cwd: &Path) -> Checkout {
    let mut git = cwd.join(".git");
    let mut root = cwd.to_owned();
    let mut branch = None;
    if let Some(pointer) =
        small_text(&git).and_then(|s| s.trim().strip_prefix("gitdir: ").map(str::to_owned))
    {
        git = cwd.join(pointer);
    }
    let project_git = if git.is_dir() {
        let common =
            small_text(&git.join("commondir")).and_then(|s| canonicalize(git.join(s.trim())).ok());
        let (bare, info) = config(common.as_deref().unwrap_or(&git));
        if !bare
            && let Some(common) = common.filter(|p| {
                p.file_name().is_some_and(|n| n == ".git") && p.join("config").is_file()
            })
            && let Some(main) = common.parent()
        {
            root = main.to_owned();
            branch = small_text(&git.join("HEAD"))
                .and_then(|s| s.trim().strip_prefix("ref: refs/heads/").map(str::to_owned));
        }
        Some(info)
    } else {
        None
    };
    Checkout {
        root,
        branch,
        git: project_git,
    }
}
