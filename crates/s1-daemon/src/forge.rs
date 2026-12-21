macro_rules! reaction_document {
    ($query:literal) => {
        concat!(
            $query,
            "
        fragment ReviewReactions on Reactable {
            reactionGroups { content viewerHasReacted reactors(first:10) {
                totalCount nodes {
                    ... on User {login}
                    ... on Bot {login}
                    ... on Mannequin {login}
                    ... on Organization {login}
                }
            } }
        }"
        )
    };
}

mod app_access;
mod app_sign_in;
pub mod created;
mod credentials;
mod discovery;
pub(crate) mod issues;
mod limits;
mod listing;
pub(crate) mod pull_requests;
mod repositories;
pub(crate) mod review;
#[cfg(all(test, unix))]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder, StatusCode, Url, header};
use s1_protocol::model::Timestamp;
use s1_protocol::source_control::{SourceControlDiscoveryResult, SourceControlFailureReason};
use s1_provider::Env;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::clock::Clock;

use credentials::{Credentials, Held};
use limits::{Limits, Resource};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const MAX_JOB_LOG: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadBody {
    Standard,
    JobLog,
}

struct ResponseBody {
    bytes: Vec<u8>,
    truncated: bool,
}

#[derive(Clone, Copy)]
struct RequestPolicy {
    resource: Resource,
    priority: Priority,
    body: ReadBody,
}

enum CredentialChoice<'a> {
    Preferred,
    Pinned(&'a Held),
}

struct RequestFailure {
    error: Error,
    refused_app: bool,
}

impl From<Error> for RequestFailure {
    fn from(error: Error) -> Self {
        Self {
            error,
            refused_app: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GitHubHost(String);

impl GitHubHost {
    pub fn parse(host: &str) -> Result<Self, Error> {
        let host = host.trim().to_ascii_lowercase();
        if host.is_empty()
            || host.len() > 253
            || host.parse::<std::net::IpAddr>().is_ok()
            || invalid_labels(&host)
        {
            return Err(Error::Invalid);
        }
        Ok(Self(host))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn cloud(&self) -> bool {
        self.0 == "github.com" || self.0.ends_with(".ghe.com")
    }

    fn url(&self, resource: Resource) -> Result<Url, Error> {
        let suffix = match (self.cloud(), resource) {
            (true, Resource::Rest) => "",
            (true, Resource::GraphQl) => "/graphql",
            (false, Resource::Rest) => "/api/v3",
            (false, Resource::GraphQl) => "/api/graphql",
        };
        let prefix = if self.cloud() { "api." } else { "" };
        Url::parse(&format!("https://{prefix}{}{suffix}", self.0)).map_err(|_| Error::Invalid)
    }
}

fn invalid_labels(host: &str) -> bool {
    host.split('.').any(|label| {
        label.len() > 63
            || !label
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !label
                .as_bytes()
                .last()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("GitHub CLI is missing")]
    CliMissing,
    #[error("GitHub CLI is not authenticated")]
    CliUnauthenticated,
    #[error("GitHub refused the credential")]
    Authentication,
    #[error("GitHub refused the request")]
    Forbidden,
    #[error("GitHub resource was not found")]
    NotFound,
    #[error("GitHub requests are paused until {retry_at}")]
    RateLimited { retry_at: Timestamp },
    #[error("GitHub request or response is invalid")]
    Invalid,
    #[error("GitHub issue statuses are unavailable")]
    IssueStatusesUnavailable,
    #[error("GitHub could not be reached")]
    Unreachable,
}

impl Error {
    pub fn reason(self) -> SourceControlFailureReason {
        match self {
            Self::CliMissing => SourceControlFailureReason::MissingTool,
            Self::CliUnauthenticated | Self::Authentication => {
                SourceControlFailureReason::Unauthenticated
            }
            Self::Forbidden => SourceControlFailureReason::Forbidden,
            Self::NotFound => SourceControlFailureReason::NotFound,
            Self::RateLimited { .. } => SourceControlFailureReason::RateLimited,
            Self::Invalid | Self::IssueStatusesUnavailable => SourceControlFailureReason::Invalid,
            Self::Unreachable => SourceControlFailureReason::Unreachable,
        }
    }

    pub(crate) fn retry_at(self) -> Option<Timestamp> {
        if let Self::RateLimited { retry_at } = self {
            Some(retry_at)
        } else {
            None
        }
    }

    pub(crate) fn rpc(self, operation: &'static str) -> s1_protocol::RpcError {
        use s1_protocol::ErrorCode;
        let code = match self {
            Self::Invalid | Self::IssueStatusesUnavailable => ErrorCode::InvalidParams,
            Self::NotFound => ErrorCode::NotFound,
            Self::CliMissing
            | Self::CliUnauthenticated
            | Self::Authentication
            | Self::Forbidden
            | Self::RateLimited { .. }
            | Self::Unreachable => ErrorCode::Internal,
        };
        let error = s1_protocol::RpcError::new(code)
            .with("reason", self.reason().as_str())
            .with("operation", operation);
        if let Some(retry_at) = self.retry_at() {
            error.with("retry_at", retry_at)
        } else {
            error
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Background,
    Interactive,
}

pub struct RestRequest<'a> {
    pub method: Method,
    pub path: &'a [&'a str],
    pub query: &'a [(&'a str, &'a str)],
    pub body: Option<&'a serde_json::Value>,
    pub priority: Priority,
}

impl<'a> RestRequest<'a> {
    pub fn get(path: &'a [&'a str]) -> Self {
        Self {
            method: Method::GET,
            path,
            query: &[],
            body: None,
            priority: Priority::Interactive,
        }
    }
}

#[derive(Serialize)]
pub struct GraphQlRequest<'a, V> {
    pub query: &'a str,
    #[serde(rename = "operationName")]
    pub operation_name: &'a str,
    pub variables: V,
}

#[derive(Deserialize)]
struct GraphQlAnswer<T> {
    data: Option<T>,
}

#[derive(Deserialize)]
struct GraphQlError {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: Option<String>,
    path: Option<Vec<serde_json::Value>>,
}

pub struct Forge {
    client: Result<Client, Error>,
    log_storage: Result<Client, Error>,
    env: Env,
    credentials: Credentials,
    app_sign_in: Arc<app_sign_in::AppSignIn>,
    app_access: app_access::AppAccess,
    limits: Limits,
    slots: Semaphore,
    patches: pull_requests::Patches,
    clock: Clock,
    #[cfg(test)]
    test_transport: std::sync::OnceLock<(std::net::SocketAddr, Client)>,
    #[cfg(feature = "fake-agent")]
    fixture: Option<Result<(Url, Client), Error>>,
}

impl Forge {
    pub fn new(env: Env, clock: Clock, github_app_client_id: Option<String>) -> Self {
        #[cfg(feature = "fake-agent")]
        let fixture = env.get("S1_FAKE_GITHUB_URL").map(|value| fixture(value));
        Self {
            client: crate::http::direct()
                .timeout(REQUEST_TIMEOUT)
                .user_agent("s1code")
                .build()
                .map_err(|_| Error::Unreachable),
            log_storage: crate::http::direct()
                .timeout(Duration::from_secs(60))
                .retry(reqwest::retry::never())
                .user_agent("s1code")
                .build()
                .map_err(|_| Error::Unreachable),
            credentials: Credentials::new(env.get("PATH").cloned()),
            app_sign_in: Arc::new(app_sign_in::AppSignIn::new(github_app_client_id)),
            app_access: app_access::AppAccess::default(),
            env,
            limits: Limits::default(),
            slots: Semaphore::new(8),
            patches: pull_requests::Patches::default(),
            clock,
            #[cfg(test)]
            test_transport: std::sync::OnceLock::new(),
            #[cfg(feature = "fake-agent")]
            fixture,
        }
    }

    pub async fn discover(&self) -> SourceControlDiscoveryResult {
        discovery::discover(self).await
    }

    pub async fn rest(&self, host: &GitHubHost, input: RestRequest<'_>) -> Result<Vec<u8>, Error> {
        self.rest_with_accept(host, input, "application/vnd.github+json")
            .await
    }

    async fn rest_with_accept(
        &self,
        host: &GitHubHost,
        input: RestRequest<'_>,
        accept: &str,
    ) -> Result<Vec<u8>, Error> {
        self.rest_using(host, input, accept, CredentialChoice::Preferred)
            .await
    }

    async fn rest_using(
        &self,
        host: &GitHubHost,
        input: RestRequest<'_>,
        accept: &str,
        credential: CredentialChoice<'_>,
    ) -> Result<Vec<u8>, Error> {
        let policy = RequestPolicy {
            resource: Resource::Rest,
            priority: input.priority,
            body: ReadBody::Standard,
        };
        let request = self.rest_request(host, input, accept)?;
        self.send(host, policy, request, credential)
            .await
            .map(|body| body.bytes)
    }

    fn rest_request(
        &self,
        host: &GitHubHost,
        input: RestRequest<'_>,
        accept: &str,
    ) -> Result<RequestBuilder, Error> {
        let (client, mut url) = self.transport(host, Resource::Rest)?;
        if input.path.is_empty()
            || input
                .path
                .iter()
                .any(|part| matches!(*part, "" | "." | ".."))
        {
            return Err(Error::Invalid);
        }
        url.path_segments_mut()
            .map_err(|_| Error::Invalid)?
            .pop_if_empty()
            .extend(input.path.iter().copied());
        if !input.query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(input.query.iter().copied());
        }
        let request = client
            .request(input.method, url)
            .header(header::ACCEPT, accept);
        Ok(match input.body {
            Some(body) => request.json(body),
            None => request,
        })
    }

    async fn job_log(&self, host: &GitHubHost, path: &[&str]) -> Result<ResponseBody, Error> {
        let request =
            self.rest_request(host, RestRequest::get(path), "application/vnd.github+json")?;
        self.send(
            host,
            RequestPolicy {
                resource: Resource::Rest,
                priority: Priority::Interactive,
                body: ReadBody::JobLog,
            },
            request,
            CredentialChoice::Preferred,
        )
        .await
    }

    pub async fn graphql<T: DeserializeOwned, V: Serialize>(
        &self,
        host: &GitHubHost,
        priority: Priority,
        input: &GraphQlRequest<'_, V>,
    ) -> Result<T, Error> {
        let resource = Resource::GraphQl;
        let (client, url) = self.transport(host, resource)?;
        let request = client
            .post(url)
            .header(header::ACCEPT, "application/json")
            .json(input);
        let body = self
            .send(
                host,
                RequestPolicy {
                    resource,
                    priority,
                    body: ReadBody::Standard,
                },
                request,
                CredentialChoice::Preferred,
            )
            .await?;
        let answer =
            serde_json::from_slice::<GraphQlAnswer<T>>(&body.bytes).map_err(|_| Error::Invalid)?;
        answer.data.ok_or(Error::Invalid)
    }

    fn transport(&self, host: &GitHubHost, resource: Resource) -> Result<(&Client, Url), Error> {
        self.transport_url(host, host.url(resource)?)
    }

    fn transport_url(&self, _host: &GitHubHost, url: Url) -> Result<(&Client, Url), Error> {
        #[cfg(test)]
        if let Some((address, client)) = self.test_transport.get() {
            let fixture = Url::parse(&format!("http://{address}{}", url.path()))
                .map_err(|_| Error::Invalid)?;
            return Ok((client, fixture));
        }
        #[cfg(feature = "fake-agent")]
        if let Some(fixture) = &self.fixture {
            let (origin, client) = fixture.as_ref().map_err(|error| *error)?;
            if _host.as_str() != "github.com" {
                return Err(Error::Invalid);
            }
            let mut result = origin.clone();
            result.set_path(url.path());
            return Ok((client, result));
        }
        Ok((self.client.as_ref().map_err(|error| *error)?, url))
    }

    async fn send(
        &self,
        host: &GitHubHost,
        policy: RequestPolicy,
        request: RequestBuilder,
        credential: CredentialChoice<'_>,
    ) -> Result<ResponseBody, Error> {
        let held = match credential {
            CredentialChoice::Pinned(held) => held.clone(),
            CredentialChoice::Preferred => match self.app_credential(host).await {
                Ok(Some(app)) => return self.send_prefer_app(host, policy, request, &app).await,
                Ok(None) => self.personal_credential(host).await?,
                Err(error) => self.personal_credential(host).await.map_err(|_| error)?,
            },
        };
        self.send_once(host, policy, request, &held)
            .await
            .map_err(|failure| failure.error)
    }

    async fn send_prefer_app(
        &self,
        host: &GitHubHost,
        policy: RequestPolicy,
        request: RequestBuilder,
        app: &Held,
    ) -> Result<ResponseBody, Error> {
        let retry = request.try_clone();
        match self.send_once(host, policy, request, app).await {
            Ok(body) => Ok(body),
            Err(failure) if failure.refused_app => {
                let retry = retry.ok_or(failure.error)?;
                let personal = self
                    .personal_credential(host)
                    .await
                    .map_err(|_| failure.error)?;
                self.send_once(host, policy, retry, &personal)
                    .await
                    .map_err(|failure| failure.error)
            }
            Err(failure) => Err(failure.error),
        }
    }

    async fn send_once(
        &self,
        host: &GitHubHost,
        policy: RequestPolicy,
        request: RequestBuilder,
        held: &Held,
    ) -> Result<ResponseBody, RequestFailure> {
        let RequestPolicy {
            resource,
            priority,
            body: mode,
        } = policy;
        let _slot = self.slots.acquire().await.map_err(|_| Error::Unreachable)?;
        let key = (host.clone(), held.fingerprint());
        let lease = self
            .limits
            .admit(&key, resource, priority, self.clock.now_ms())?;
        let request = request
            .header(header::AUTHORIZATION, held.authorization())
            .header("x-github-api-version", "2022-11-28");
        let mut reply = crate::http::send(request)
            .await
            .map_err(|_| Error::Unreachable)?;
        let status = reply.status();
        let headers = reply.headers().clone();
        let now = self.clock.now_ms();
        self.limits.observe(&key, resource, &headers, now);
        if status == StatusCode::FOUND && mode == ReadBody::JobLog {
            let location = headers
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or(Error::Invalid)?;
            if held.appears_in(location.as_bytes()) {
                return Err(Error::Invalid.into());
            }
            let body = self.download_job_log(location).await?;
            if held.appears_in(&body.bytes) {
                return Err(Error::Invalid.into());
            }
            self.limits.success(&key, lease, now);
            return Ok(body);
        }
        let response = read_response(&mut reply, mode).await;
        let bytes = response
            .as_ref()
            .map_or(&[][..], |body| body.bytes.as_slice());
        let mut errors = graphql_errors(resource, bytes);
        if status == StatusCode::OK {
            errors.retain(|error| !missing_pull_comparison(error));
        }
        if limits::rate_limited(status, &headers, bytes, &errors) {
            let retry_at = self
                .limits
                .pause(&key, lease, limits::retry_at(&headers, now), now);
            return Err(Error::RateLimited { retry_at }.into());
        }
        if status == StatusCode::UNAUTHORIZED
            || errors
                .iter()
                .any(|e| e.kind.as_deref() == Some("UNAUTHORIZED"))
        {
            self.app_sign_in.invalidate(held);
            self.credentials.invalidate(host, held).await;
            return Err(Error::Authentication.into());
        }
        check_response(status, &errors).map_err(|error| RequestFailure {
            error,
            refused_app: error == Error::NotFound
                || (error == Error::Forbidden
                    && (resource == Resource::GraphQl && status.is_success()
                        || app_access::forbidden_by_integration(bytes, &errors))),
        })?;
        let body = response?;
        if held.appears_in(&body.bytes) {
            return Err(Error::Invalid.into());
        }
        self.limits.success(&key, lease, now);
        Ok(body)
    }

    async fn download_job_log(&self, raw: &str) -> Result<ResponseBody, Error> {
        let signed = log_storage_url(raw)?;
        let (client, destination) = self.log_storage_transport(&signed)?;
        let mut reply = crate::http::send(client.get(destination))
            .await
            .map_err(|_| Error::Unreachable)?;
        if reply.status() != StatusCode::OK {
            return Err(Error::Invalid);
        }
        let body = read_response(&mut reply, ReadBody::JobLog).await?;
        if contains(&body.bytes, raw)
            || contains(&body.bytes, signed.as_str())
            || signed
                .query()
                .is_some_and(|query| contains(&body.bytes, query))
        {
            return Err(Error::Invalid);
        }
        Ok(body)
    }

    fn log_storage_transport(&self, signed: &Url) -> Result<(&Client, Url), Error> {
        #[cfg(test)]
        if let Some((address, client)) = self.test_transport.get() {
            let mut destination =
                Url::parse(&format!("http://{address}")).map_err(|_| Error::Invalid)?;
            destination.set_path(signed.path());
            destination.set_query(signed.query());
            return Ok((client, destination));
        }
        Ok((
            self.log_storage.as_ref().map_err(|error| *error)?,
            signed.clone(),
        ))
    }

    async fn personal_credential(&self, host: &GitHubHost) -> Result<Held, Error> {
        #[cfg(feature = "fake-agent")]
        if self.fixture.is_some() {
            return credentials::Held::parse("s1-test-github-token");
        }
        self.credentials.get(host, &self.env).await
    }
}

#[cfg(feature = "fake-agent")]
fn fixture(value: &str) -> Result<(Url, Client), Error> {
    let url = Url::parse(value).map_err(|_| Error::Invalid)?;
    if url.scheme() != "http"
        || url.path() != "/"
        || url.query().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.host_str().is_some_and(|host| {
            host.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        })
    {
        return Err(Error::Invalid);
    }
    let client = crate::http::loopback()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| Error::Unreachable)?;
    Ok((url, client))
}

fn check_response(status: StatusCode, errors: &[GraphQlError]) -> Result<(), Error> {
    if status == StatusCode::FORBIDDEN
        || errors
            .iter()
            .any(|e| e.kind.as_deref() == Some("FORBIDDEN"))
    {
        return Err(Error::Forbidden);
    }
    if status == StatusCode::NOT_FOUND
        || errors
            .iter()
            .any(|e| e.kind.as_deref() == Some("NOT_FOUND"))
    {
        return Err(Error::NotFound);
    }
    if status.is_server_error() {
        return Err(Error::Unreachable);
    }
    if !errors.is_empty() && errors.iter().all(issues::status_field_refused) {
        return Err(Error::IssueStatusesUnavailable);
    }
    if !status.is_success() && status != StatusCode::NOT_MODIFIED || !errors.is_empty() {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn missing_pull_comparison(error: &GraphQlError) -> bool {
    error.kind.as_deref() == Some("NOT_FOUND")
        && error
            .path
            .as_deref()
            .is_some_and(|path| path == ["repository", "pullRequest", "baseRef", "compare"])
        && error
            .message
            .as_deref()
            .is_some_and(|message| message.starts_with("Could not resolve head ref 'refs/pull/"))
}

fn graphql_errors(resource: Resource, body: &[u8]) -> Vec<GraphQlError> {
    #[derive(Deserialize)]
    struct Errors {
        errors: Option<Vec<GraphQlError>>,
    }
    match resource {
        Resource::Rest => Vec::new(),
        Resource::GraphQl => serde_json::from_slice::<Errors>(body)
            .ok()
            .and_then(|reply| reply.errors)
            .unwrap_or_default(),
    }
}

fn log_storage_url(raw: &str) -> Result<Url, Error> {
    let url = Url::parse(raw).map_err(|_| Error::Invalid)?;
    let host = url.host_str().ok_or(Error::Invalid)?;
    let azure_account = host
        .strip_suffix(".blob.core.windows.net")
        .and_then(|name| name.strip_prefix("productionresultssa"));
    let allowed = host == "results-receiver.actions.githubusercontent.com"
        || azure_account
            .is_some_and(|name| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()));
    if url.scheme() != "https"
        || !allowed
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Invalid);
    }
    Ok(url)
}

fn contains(bytes: &[u8], value: &str) -> bool {
    !value.is_empty()
        && bytes
            .windows(value.len())
            .any(|window| window == value.as_bytes())
}

async fn read_response(
    reply: &mut reqwest::Response,
    mode: ReadBody,
) -> Result<ResponseBody, Error> {
    let limit = match mode {
        ReadBody::Standard => MAX_RESPONSE,
        ReadBody::JobLog => MAX_JOB_LOG,
    };
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| Error::Unreachable)? {
        if bytes.len() + chunk.len() > limit {
            if mode == ReadBody::JobLog {
                bytes.extend_from_slice(&chunk[..limit - bytes.len()]);
                return Ok(ResponseBody {
                    bytes,
                    truncated: true,
                });
            }
            return Err(Error::Invalid);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(ResponseBody {
        bytes,
        truncated: false,
    })
}
