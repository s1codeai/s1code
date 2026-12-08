use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::{Client, Url, header};
use s1_protocol::source_control::{
    SourceControlSignInFailure as Failure, SourceControlSignInPrompt,
};
use s1_protocol::{ErrorCode, RpcError};
use serde::Deserialize;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::time::Instant;

use super::credentials::Held;
use super::{Error, Forge, GitHubHost, ReadBody, read_response};
use crate::sync::LockExt;

const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const REFRESH_MARGIN: Duration = Duration::from_secs(300);
const MAX_LIFETIME: u64 = 366 * 24 * 60 * 60;

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: Option<u64>,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: Option<String>,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
    refresh_token_expires_in: Option<u64>,
    error: Option<String>,
    interval: Option<u64>,
}

#[derive(Clone)]
struct Endpoint {
    client: Client,
    origin: Url,
    client_id: String,
}

impl Endpoint {
    async fn post<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        fields: &[(&str, &str)],
    ) -> Result<T, Error> {
        let mut url = self.origin.clone();
        url.set_path(path);
        let mut form = vec![("client_id", self.client_id.as_str())];
        form.extend_from_slice(fields);
        let mut response = crate::http::send(
            self.client
                .post(url)
                .header(header::ACCEPT, "application/json")
                .form(&form)
                .timeout(Duration::from_secs(15)),
        )
        .await
        .map_err(|_| Error::Unreachable)?;
        if !response.status().is_success() {
            return Err(Error::Unreachable);
        }
        let body = read_response(&mut response, ReadBody::Standard).await?;
        serde_json::from_slice(&body.bytes).map_err(|_| Error::Invalid)
    }
}

struct Refresh {
    token: String,
    expires: Option<Instant>,
}

struct Grant {
    access: Held,
    expires: Option<Instant>,
    refresh: Option<Refresh>,
}

impl Grant {
    fn from_answer(answer: TokenAnswer) -> Result<Self, Error> {
        let now = Instant::now();
        let access = Held::parse(answer.access_token.as_deref().ok_or(Error::Invalid)?)?;
        let refresh = answer.refresh_token.map(|token| Refresh {
            token,
            expires: answer
                .refresh_token_expires_in
                .map(|seconds| deadline(now, seconds)),
        });
        Ok(Self {
            access,
            expires: answer.expires_in.map(|seconds| deadline(now, seconds)),
            refresh,
        })
    }
}

fn deadline(now: Instant, seconds: u64) -> Instant {
    now + Duration::from_secs(seconds.min(MAX_LIFETIME))
}

type SignInOutcome = Result<(), Failure>;

struct Attempt {
    outcome: watch::Sender<Option<SignInOutcome>>,
}

#[derive(Default)]
struct State {
    session: Option<Arc<Grant>>,
    refused: bool,
    pending: Option<Arc<Attempt>>,
}

pub(super) struct AppSignIn {
    client_id: Option<String>,
    state: Mutex<State>,
    refresh: AsyncMutex<()>,
}

impl AppSignIn {
    pub(super) fn new(client_id: Option<String>) -> Self {
        Self {
            client_id: client_id.filter(|id| !id.trim().is_empty()),
            state: Mutex::default(),
            refresh: AsyncMutex::default(),
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.client_id.is_some()
    }

    pub(super) fn has_session(&self) -> bool {
        self.state.locked().session.is_some()
    }

    fn install_attempt(&self, attempt: Arc<Attempt>) {
        if let Some(previous) = self.state.locked().pending.replace(attempt) {
            finish(&previous, Err(Failure::Failed));
        }
    }

    fn complete(&self, attempt: &Arc<Attempt>, result: Result<Grant, Failure>) {
        let mut state = self.state.locked();
        if !state
            .pending
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, attempt))
            || attempt.outcome.borrow().is_some()
        {
            return;
        }
        let outcome = result.map(|grant| {
            state.session = Some(Arc::new(grant));
            state.refused = false;
        });
        finish(attempt, outcome);
    }

    pub(super) fn cancel(&self, sign_out: bool) {
        let mut state = self.state.locked();
        if let Some(attempt) = &state.pending {
            finish(attempt, Err(Failure::Cancelled));
        }
        if sign_out {
            state.pending = None;
            state.session = None;
            state.refused = false;
        }
    }

    async fn wait(&self) -> SignInOutcome {
        let mut outcome = self
            .state
            .locked()
            .pending
            .as_ref()
            .ok_or(Failure::NotStarted)?
            .outcome
            .subscribe();
        let result = outcome
            .wait_for(Option::is_some)
            .await
            .map_err(|_| Failure::Failed)?;
        result.as_ref().copied().ok_or(Failure::Failed)?
    }

    fn replace_grant(&self, starting: &Arc<Grant>, new: Option<Arc<Grant>>) -> Option<Held> {
        let mut state = self.state.locked();
        if state
            .session
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, starting))
        {
            state.session = new;
            state.refused = false;
        }
        state
            .session
            .as_ref()
            .filter(|_| !state.refused)
            .map(|grant| grant.access.clone())
    }

    pub(super) fn invalidate(&self, rejected: &Held) {
        let mut state = self.state.locked();
        if state
            .session
            .as_ref()
            .is_some_and(|grant| grant.access.fingerprint() == rejected.fingerprint())
        {
            state.refused = true;
        }
    }

    async fn token(&self, endpoint: &Endpoint) -> Result<Option<Held>, Error> {
        let _guard = self.refresh.lock().await;
        let (session, refused) = {
            let state = self.state.locked();
            (state.session.clone(), state.refused)
        };
        let Some(session) = session else {
            return Ok(None);
        };
        let now = Instant::now();
        if !refused
            && session
                .expires
                .is_none_or(|expires| expires > now + REFRESH_MARGIN)
        {
            return Ok(Some(session.access.clone()));
        }
        let Some(refresh) = &session.refresh else {
            return Ok(self.replace_grant(&session, None));
        };
        if refresh.expires.is_some_and(|expiry| expiry <= now) {
            return Ok(self.replace_grant(&session, None));
        }
        match refresh_grant(endpoint, &refresh.token).await {
            Ok(next) => Ok(self.replace_grant(&session, next.map(Arc::new))),
            Err(error) => {
                let state = self.state.locked();
                let usable = state.session.as_ref().filter(|grant| {
                    !state.refused && grant.expires.is_none_or(|expiry| expiry > Instant::now())
                });
                match usable {
                    Some(grant) => Ok(Some(grant.access.clone())),
                    None if state.session.is_none() => Ok(None),
                    None => Err(error),
                }
            }
        }
    }
}

fn finish(attempt: &Attempt, result: SignInOutcome) {
    attempt.outcome.send_if_modified(|state| {
        if state.is_some() {
            return false;
        }
        *state = Some(result);
        true
    });
}

async fn refresh_grant(endpoint: &Endpoint, token: &str) -> Result<Option<Grant>, Error> {
    let answer: TokenAnswer = endpoint
        .post(
            "/login/oauth/access_token",
            &[("grant_type", "refresh_token"), ("refresh_token", token)],
        )
        .await?;
    if matches!(
        answer.error.as_deref(),
        Some("bad_refresh_token" | "incorrect_client_credentials")
    ) {
        return Ok(None);
    }
    Grant::from_answer(answer).map(Some)
}

async fn poll(endpoint: &Endpoint, code: &DeviceCode, expires: Instant) -> Result<Grant, Failure> {
    let mut interval = code.interval.unwrap_or(5).clamp(1, MAX_LIFETIME);
    loop {
        let next = deadline(Instant::now(), interval);
        tokio::time::sleep_until(next.min(expires)).await;
        if Instant::now() >= expires {
            return Err(Failure::Expired);
        }
        let fields = [
            ("device_code", code.device_code.as_str()),
            ("grant_type", DEVICE_GRANT),
        ];
        let request = endpoint.post::<TokenAnswer>("/login/oauth/access_token", &fields);
        let Ok(answer) = tokio::time::timeout_at(expires, request).await else {
            return Err(Failure::Expired);
        };
        let Ok(answer) = answer else {
            continue;
        };
        if answer.access_token.is_some() {
            return Grant::from_answer(answer).map_err(|_| Failure::Failed);
        }
        match answer.error.as_deref() {
            Some("authorization_pending") => (),
            Some("slow_down") => {
                interval = answer
                    .interval
                    .unwrap_or(interval.saturating_add(5))
                    .clamp(1, MAX_LIFETIME);
            }
            Some("expired_token") => return Err(Failure::Expired),
            Some("access_denied") => return Err(Failure::Denied),
            Some(_) | None => return Err(Failure::Failed),
        }
    }
}

pub(super) fn supported_host(host: &str) -> bool {
    host.trim().eq_ignore_ascii_case("github.com")
}

impl Forge {
    fn app_endpoint(&self) -> Result<Endpoint, Error> {
        let client_id = self.app_sign_in.client_id.clone().ok_or(Error::Invalid)?;
        let host = GitHubHost::parse("github.com")?;
        let url = Url::parse("https://github.com").map_err(|_| Error::Invalid)?;
        let (client, origin) = self.transport_url(&host, url)?;
        Ok(Endpoint {
            client: client.clone(),
            origin,
            client_id,
        })
    }

    pub(super) async fn app_credential(&self, host: &GitHubHost) -> Result<Option<Held>, Error> {
        if !self.app_sign_in.enabled()
            || !supported_host(host.as_str())
            || !self.app_sign_in.has_session()
        {
            return Ok(None);
        }
        self.app_sign_in.token(&self.app_endpoint()?).await
    }

    pub(crate) async fn start_app_sign_in(
        &self,
        host: &str,
    ) -> Result<SourceControlSignInPrompt, RpcError> {
        if !self.app_sign_in.enabled() || !supported_host(host) {
            return Err(sign_in_error(Failure::Unsupported));
        }
        let endpoint = self
            .app_endpoint()
            .map_err(|_| sign_in_error(Failure::Failed))?;
        let code: DeviceCode = endpoint
            .post("/login/device/code", &[])
            .await
            .map_err(|_| sign_in_error(Failure::Failed))?;
        let (prompt, expires) = self
            .app_prompt(&code)
            .ok_or_else(|| sign_in_error(Failure::Failed))?;
        let (outcome, mut receiver) = watch::channel(None);
        let attempt = Arc::new(Attempt { outcome });
        let sign_in = self.app_sign_in.clone();
        sign_in.install_attempt(attempt.clone());
        tokio::spawn(async move {
            tokio::select! {
                biased;
                _ = receiver.wait_for(Option::is_some) => (),
                result = poll(&endpoint, &code, expires) => sign_in.complete(&attempt, result),
            }
        });
        Ok(prompt)
    }

    fn app_prompt(&self, code: &DeviceCode) -> Option<(SourceControlSignInPrompt, Instant)> {
        let uri = Url::parse(&code.verification_uri).ok()?;
        if uri.as_str() != "https://github.com/login/device"
            || code.device_code.trim().is_empty()
            || code.user_code.is_empty()
            || code.user_code.len() > 32
            || !code
                .user_code
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
            || code.user_code == code.device_code
            || code.expires_in == 0
        {
            return None;
        }
        let expires_at = self
            .clock
            .now_ms()
            .saturating_add((code.expires_in.min(MAX_LIFETIME) as i64) * 1000);
        Some((
            SourceControlSignInPrompt {
                user_code: code.user_code.clone(),
                verification_uri: uri.into(),
                expires_at: u64::try_from(expires_at).ok()?,
            },
            deadline(Instant::now(), code.expires_in),
        ))
    }

    pub(crate) async fn wait_app_sign_in(&self, host: &str) -> Result<String, RpcError> {
        if !supported_host(host) {
            return Err(sign_in_error(Failure::NotStarted));
        }
        self.app_sign_in.wait().await.map_err(sign_in_error)?;
        let host = GitHubHost::parse(host).map_err(|_| sign_in_error(Failure::Unsupported))?;
        let held = self
            .app_credential(&host)
            .await
            .map_err(|_| sign_in_error(Failure::Failed))?
            .ok_or_else(|| sign_in_error(Failure::Failed))?;
        self.app_access.clear().await;
        self.app_viewer(&host, &held)
            .await
            .map_err(|_| sign_in_error(Failure::Failed))
    }

    pub(crate) fn cancel_app_sign_in(&self, host: &str, sign_out: bool) {
        if supported_host(host) {
            self.app_sign_in.cancel(sign_out);
        }
    }
}

fn sign_in_error(reason: Failure) -> RpcError {
    RpcError::new(ErrorCode::Internal).with("reason", reason.as_str())
}
