use std::collections::BTreeSet;
use std::time::Duration;

use s1_protocol::source_control::{
    SourceControlAppAccess, SourceControlAppAccessInput, SourceControlAppAccessStatus as Status,
};
use serde::Deserialize;
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::app_sign_in::supported_host;
use super::pull_requests::Repository as RepositoryName;
use super::repositories::selector;
use super::{CredentialChoice, Error, Forge, GitHubHost, GraphQlError, Held, RestRequest};

const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 10;

#[derive(Default)]
pub(super) struct AppAccess(Mutex<Option<Entry>>);

impl AppAccess {
    pub(super) async fn clear(&self) {
        *self.0.lock().await = None;
    }
}

struct Entry {
    fingerprint: [u8; 32],
    expires: Instant,
    coverage: Result<Coverage, Error>,
}

#[derive(Default)]
struct Coverage {
    accounts: BTreeSet<String>,
    repositories: BTreeSet<String>,
}

#[derive(Deserialize)]
struct Installations {
    installations: Vec<Installation>,
}

#[derive(Deserialize)]
struct Installation {
    id: u64,
    repository_selection: String,
    account: Option<Account>,
}

#[derive(Deserialize)]
struct Account {
    login: String,
}

#[derive(Deserialize)]
struct Repositories {
    repositories: Vec<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

impl Forge {
    pub(crate) async fn check_app_access(
        &self,
        input: SourceControlAppAccessInput,
    ) -> SourceControlAppAccess {
        SourceControlAppAccess {
            status: self.app_reach(&input.host, &input.repository).await,
        }
    }

    async fn app_reach(&self, host: &str, repository: &str) -> Status {
        if !supported_host(host) {
            return Status::SignedOut;
        }
        let Ok(host) = GitHubHost::parse(host) else {
            return Status::SignedOut;
        };
        let credential = match self.app_credential(&host).await {
            Ok(Some(credential)) => credential,
            Ok(None) => return Status::SignedOut,
            Err(_) => return Status::Covered,
        };
        let Some(repository) = RepositoryName::from_remote(repository.trim())
            .or_else(|| selector(repository.trim(), &host))
            .filter(|repo| repo.host == host)
        else {
            return Status::Covered;
        };
        let mut cache = self.app_access.0.lock().await;
        let fingerprint = credential.fingerprint();
        if let Some(entry) = &*cache
            && entry.fingerprint == fingerprint
            && entry.expires > Instant::now()
        {
            return coverage_status(&entry.coverage, &repository);
        }
        let coverage = tokio::time::timeout(
            super::REQUEST_TIMEOUT,
            self.app_coverage(&host, &credential),
        )
        .await
        .unwrap_or(Err(Error::Unreachable));
        let answer = coverage_status(&coverage, &repository);
        let ttl = if coverage.is_ok() { 120 } else { 30 };
        *cache = Some(Entry {
            fingerprint,
            expires: Instant::now() + Duration::from_secs(ttl),
            coverage,
        });
        answer
    }

    async fn app_coverage(&self, host: &GitHubHost, credential: &Held) -> Result<Coverage, Error> {
        let mut coverage = Coverage::default();
        for page in 1..=MAX_PAGES {
            let list: Installations = self
                .app_page(host, credential, &["user", "installations"], page)
                .await?;
            let complete = list.installations.len() < PAGE_SIZE;
            for installation in list.installations {
                let Some(account) = installation.account else {
                    continue;
                };
                let owner = account.login.to_ascii_lowercase();
                if installation.repository_selection == "all"
                    || !self
                        .app_repository_pages(host, credential, installation.id, &mut coverage)
                        .await?
                {
                    coverage.accounts.insert(owner);
                }
            }
            if complete {
                break;
            }
        }
        Ok(coverage)
    }

    async fn app_repository_pages(
        &self,
        host: &GitHubHost,
        credential: &Held,
        id: u64,
        coverage: &mut Coverage,
    ) -> Result<bool, Error> {
        let id = id.to_string();
        let path = ["user", "installations", &id, "repositories"];
        for page in 1..=MAX_PAGES {
            let list: Repositories = self.app_page(host, credential, &path, page).await?;
            let complete = list.repositories.len() < PAGE_SIZE;
            coverage.repositories.extend(
                list.repositories
                    .into_iter()
                    .map(|repo| repo.full_name.to_ascii_lowercase()),
            );
            if complete {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn app_page<T: serde::de::DeserializeOwned>(
        &self,
        host: &GitHubHost,
        credential: &Held,
        path: &[&str],
        page: usize,
    ) -> Result<T, Error> {
        let query = [("per_page", "100"), ("page", &page.to_string()[..])];
        let body = self
            .rest_as_app(
                host,
                credential,
                RestRequest {
                    query: &query,
                    ..RestRequest::get(path)
                },
            )
            .await?;
        serde_json::from_slice(&body).map_err(|_| Error::Invalid)
    }

    pub(super) async fn app_viewer(
        &self,
        host: &GitHubHost,
        credential: &Held,
    ) -> Result<String, Error> {
        let data = self
            .rest_as_app(host, credential, RestRequest::get(&["user"]))
            .await?;
        super::discovery::viewer_login(&data)
    }

    async fn rest_as_app(
        &self,
        host: &GitHubHost,
        credential: &Held,
        request: RestRequest<'_>,
    ) -> Result<Vec<u8>, Error> {
        self.rest_using(
            host,
            request,
            "application/vnd.github+json",
            CredentialChoice::Pinned(credential),
        )
        .await
    }
}

fn coverage_status(coverage: &Result<Coverage, Error>, repository: &RepositoryName) -> Status {
    match coverage {
        Ok(coverage)
            if !coverage
                .accounts
                .contains(&repository.owner.to_ascii_lowercase())
                && !coverage
                    .repositories
                    .contains(&repository.name_with_owner().to_ascii_lowercase()) =>
        {
            Status::NotCovered
        }
        Ok(_) | Err(_) => Status::Covered,
    }
}

pub(super) fn forbidden_by_integration(bytes: &[u8], errors: &[GraphQlError]) -> bool {
    #[derive(Deserialize)]
    struct Message {
        message: String,
    }
    fn integration(message: &str) -> bool {
        message
            .to_ascii_lowercase()
            .contains("not accessible by integration")
    }
    errors
        .iter()
        .filter_map(|error| error.message.as_deref())
        .any(integration)
        || serde_json::from_slice::<Message>(bytes).is_ok_and(|error| integration(&error.message))
}
