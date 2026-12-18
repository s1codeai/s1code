use std::collections::HashSet;

use reqwest::{Method, Url};
use s1_protocol::source_control::{
    SourceControlProviderKind, SourceControlPublishPreview, SourceControlRepositoryInfo,
    SourceControlRepositoryMatch, SourceControlRepositorySearchResult,
    SourceControlRepositoryVisibility,
};
use serde::Deserialize;
use serde_json::json;

use super::pull_requests::Repository;
use super::{CredentialChoice, Error, Forge, GitHubHost, Priority, RestRequest};

#[derive(Deserialize)]
struct RepositoryResponse {
    full_name: String,
    html_url: String,
    ssh_url: String,
}

#[derive(Deserialize)]
struct SearchRepositoryResponse {
    #[serde(flatten)]
    repository: RepositoryResponse,
    private: bool,
    pushed_at: Option<String>,
}

#[derive(Deserialize)]
struct SearchResponse {
    items: Vec<SearchRepositoryResponse>,
}

const SEARCH_LIMIT: usize = 8;

pub(super) fn selector(input: &str, default: &GitHubHost) -> Option<Repository> {
    if input.contains("://") {
        let url = Url::parse(input).ok()?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            return None;
        }
        return Repository::new(url.host_str()?, url.path().trim_matches('/'));
    }
    match input
        .trim_matches('/')
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        [owner, name] => Repository::new(default.as_str(), &format!("{owner}/{name}")),
        [host, owner, name] if host.contains('.') => {
            Repository::new(host, &format!("{owner}/{name}"))
        }
        [] | [_] | [_, _, ..] => None,
    }
}

fn info(host: &GitHubHost, raw: RepositoryResponse) -> Result<SourceControlRepositoryInfo, Error> {
    let repo = Repository::new(host.as_str(), &raw.full_name).ok_or(Error::Invalid)?;
    let web = Url::parse(&raw.html_url).map_err(|_| Error::Invalid)?;
    let ssh_prefix = format!("git@{host}:", host = host.as_str());
    let matches_repo = |name: &str| {
        Repository::new(host.as_str(), name).is_some_and(|selected| {
            selected
                .name_with_owner()
                .eq_ignore_ascii_case(&repo.name_with_owner())
        })
    };
    if web.scheme() != "https"
        || web.host_str() != Some(host.as_str())
        || !web.username().is_empty()
        || web.password().is_some()
        || web.port().is_some()
        || web.query().is_some()
        || web.fragment().is_some()
        || !matches_repo(web.path().trim_matches('/'))
        || !raw
            .ssh_url
            .strip_prefix(&ssh_prefix)
            .is_some_and(matches_repo)
    {
        return Err(Error::Invalid);
    }
    Ok(SourceControlRepositoryInfo {
        provider: SourceControlProviderKind::GitHub,
        name_with_owner: raw.full_name,
        url: raw.html_url,
        ssh_url: raw.ssh_url,
    })
}

impl Forge {
    fn repository_host(&self) -> Result<GitHubHost, Error> {
        GitHubHost::parse(
            self.env
                .get("GH_HOST")
                .map(String::as_str)
                .filter(|host| !host.trim().is_empty())
                .unwrap_or("github.com"),
        )
    }

    async fn viewer_login(
        &self,
        host: &GitHubHost,
        credential: CredentialChoice<'_>,
    ) -> Result<String, Error> {
        let data = self
            .rest_using(
                host,
                RestRequest {
                    priority: Priority::Interactive,
                    ..RestRequest::get(&["user"])
                },
                "application/vnd.github+json",
                credential,
            )
            .await?;
        super::discovery::viewer_login(&data)
    }

    pub(crate) async fn lookup_repository(
        &self,
        input: &str,
        fallback: Option<&GitHubHost>,
    ) -> Result<SourceControlRepositoryInfo, Error> {
        let host = match fallback {
            Some(host) => host.clone(),
            None => self.repository_host()?,
        };
        let input = input.trim();
        let repo = match selector(input, &host) {
            Some(repo) => repo,
            None if valid_bare_name(input) => {
                let login = self
                    .viewer_login(&host, CredentialChoice::Preferred)
                    .await?;
                Repository::new(host.as_str(), &format!("{login}/{input}")).ok_or(Error::Invalid)?
            }
            None => return Err(Error::Invalid),
        };
        let data = self
            .rest(
                &repo.host,
                RestRequest {
                    priority: Priority::Interactive,
                    ..RestRequest::get(&["repos", &repo.owner, &repo.name])
                },
            )
            .await?;
        info(
            &repo.host,
            serde_json::from_slice(&data).map_err(|_| Error::Invalid)?,
        )
    }

    pub(crate) async fn search_repositories(
        &self,
        query: &str,
    ) -> Result<SourceControlRepositorySearchResult, Error> {
        let query = query.trim().to_lowercase();
        let mut repositories = Vec::new();
        if query.is_empty() {
            return Ok(SourceControlRepositorySearchResult { repositories });
        }
        let host = self.repository_host()?;
        if let Some((owner, prefix)) = query.split_once('/').filter(|(owner, prefix)| {
            Repository::new(host.as_str(), &format!("{owner}/placeholder")).is_some()
                && prefix.len() <= 100
                && prefix
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        }) {
            let qualifier = if prefix.is_empty() {
                format!("user:{owner}")
            } else {
                format!("user:{owner} {prefix} in:name")
            };
            let items = self
                .search_repository_index(&host, &qualifier, true)
                .await?;
            repositories = repository_matches(&host, items, false, |item_owner, name, _private| {
                item_owner.eq_ignore_ascii_case(owner) && name.to_lowercase().starts_with(prefix)
            })
            .take(SEARCH_LIMIT)
            .collect::<Result<_, _>>()?;
        } else {
            let items = self.viewer_repositories(&host).await?;
            let viewer = repository_matches(&host, items, true, |_owner, name, _private| {
                name.to_lowercase().contains(&query)
            });
            let mut seen = HashSet::new();
            append_unique(&mut repositories, &mut seen, viewer)?;
            if repositories.len() < SEARCH_LIMIT {
                let items = self
                    .search_repository_index(&host, &format!("{query} in:name"), false)
                    .await?;
                let public =
                    repository_matches(&host, items, false, |_owner, _name, private| !private);
                append_unique(&mut repositories, &mut seen, public)?;
            }
        }
        Ok(SourceControlRepositorySearchResult { repositories })
    }

    async fn viewer_repositories(
        &self,
        host: &GitHubHost,
    ) -> Result<Vec<SearchRepositoryResponse>, Error> {
        let data = self
            .rest(
                host,
                RestRequest {
                    priority: Priority::Interactive,
                    query: &[
                        ("affiliation", "owner,collaborator,organization_member"),
                        ("sort", "pushed"),
                        ("per_page", "100"),
                    ],
                    ..RestRequest::get(&["user", "repos"])
                },
            )
            .await?;
        serde_json::from_slice(&data).map_err(|_| Error::Invalid)
    }

    async fn search_repository_index(
        &self,
        host: &GitHubHost,
        query: &str,
        pushed: bool,
    ) -> Result<Vec<SearchRepositoryResponse>, Error> {
        let mut params = vec![("q", query), ("per_page", "100")];
        if pushed {
            params.extend([("sort", "updated"), ("order", "desc")]);
        }
        let data = self
            .rest(
                host,
                RestRequest {
                    priority: Priority::Interactive,
                    query: &params,
                    ..RestRequest::get(&["search", "repositories"])
                },
            )
            .await?;
        let mut response: SearchResponse =
            serde_json::from_slice(&data).map_err(|_| Error::Invalid)?;
        if pushed {
            response
                .items
                .sort_by(|left, right| right.pushed_at.cmp(&left.pushed_at));
        }
        Ok(response.items)
    }

    fn publish_destination(
        &self,
        input: &str,
    ) -> Result<(GitHubHost, Option<String>, String), Error> {
        let default = self.repository_host()?;
        let input = input.trim();
        match selector(input, &default) {
            Some(repo) => Ok((repo.host, Some(repo.owner), repo.name)),
            None if valid_bare_name(input) => Ok((default, None, input.to_owned())),
            None => Err(Error::Invalid),
        }
    }

    pub(crate) async fn publish_preview(
        &self,
        input: &str,
    ) -> Result<SourceControlPublishPreview, Error> {
        let (host, owner, name) = self.publish_destination(input)?;
        let personal = self.personal_credential(&host).await?;
        let account = self
            .viewer_login(&host, CredentialChoice::Pinned(&personal))
            .await?;
        let repository = Repository::new(
            host.as_str(),
            &format!("{}/{name}", owner.as_ref().unwrap_or(&account)),
        )
        .ok_or(Error::Invalid)?;
        Ok(SourceControlPublishPreview {
            destination: format!("{}/{}", host.as_str(), repository.name_with_owner()),
            account,
            environment_variable: super::credentials::environment_token(&host, &self.env)
                .map(|(name, _)| name.to_owned()),
        })
    }

    pub(crate) async fn create_repository(
        &self,
        input: &str,
        visibility: SourceControlRepositoryVisibility,
    ) -> Result<SourceControlRepositoryInfo, Error> {
        let (host, owner, name) = self.publish_destination(input)?;
        let personal = self.personal_credential(&host).await?;
        let organization = match owner {
            Some(owner)
                if !self
                    .viewer_login(&host, CredentialChoice::Pinned(&personal))
                    .await?
                    .eq_ignore_ascii_case(&owner) =>
            {
                Some(owner)
            }
            Some(_) | None => None,
        };
        let path = match organization.as_deref() {
            Some(org) => &["orgs", org, "repos"][..],
            None => &["user", "repos"][..],
        };
        let data = self.rest_using(&host, RestRequest {
            method: Method::POST,
            path,
            query: &[],
            body: Some(&json!({ "name": name, "private": visibility == SourceControlRepositoryVisibility::Private })),
            priority: Priority::Interactive,
        }, "application/vnd.github+json", CredentialChoice::Pinned(&personal)).await?;
        info(
            &host,
            serde_json::from_slice(&data).map_err(|_| Error::Invalid)?,
        )
    }
}

fn repository_matches<'a>(
    host: &'a GitHubHost,
    items: Vec<SearchRepositoryResponse>,
    mine: bool,
    include: impl Fn(&str, &str, bool) -> bool + 'a,
) -> impl Iterator<Item = Result<SourceControlRepositoryMatch, Error>> + 'a {
    items.into_iter().filter_map(move |item| {
        let Some((owner, name)) = item.repository.full_name.split_once('/') else {
            return Some(Err(Error::Invalid));
        };
        if !include(owner, name, item.private) {
            return None;
        }
        Some(
            info(host, item.repository).map(|repository| SourceControlRepositoryMatch {
                name_with_owner: repository.name_with_owner,
                url: repository.url,
                ssh_url: repository.ssh_url,
                private: item.private,
                mine,
            }),
        )
    })
}

fn append_unique(
    results: &mut Vec<SourceControlRepositoryMatch>,
    seen: &mut HashSet<String>,
    items: impl IntoIterator<Item = Result<SourceControlRepositoryMatch, Error>>,
) -> Result<(), Error> {
    for item in items {
        let item = item?;
        if seen.insert(item.name_with_owner.to_ascii_lowercase()) {
            results.push(item);
            if results.len() == SEARCH_LIMIT {
                break;
            }
        }
    }
    Ok(())
}

fn valid_bare_name(name: &str) -> bool {
    Repository::new("github.com", &format!("owner/{name}")).is_some()
}
