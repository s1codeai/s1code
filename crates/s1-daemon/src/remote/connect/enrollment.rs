use super::{Binding, Engine, Host, Identity, Link, Origin, http_client, origin_url, proof};
use crate::clock::Clock;
use s1_protocol::connect::PROVISIONING_LIMIT;
use s1_protocol::connect::host_request::{self, HostView, Reported, RequestId, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalStatus {
    Failed,
    #[serde(untagged)]
    Relay(Status),
}

impl std::fmt::Display for LocalStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Relay(status) => status.fmt(f),
            Self::Failed => f.write_str("failed"),
        }
    }
}

impl LocalStatus {
    fn active(self) -> bool {
        matches!(self, Self::Relay(status) if status.active())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub request_id: RequestId,
    relay: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaces_relay: Option<String>,
    host_key_thumbprint: String,
    pub masked_address: String,
    pub status: LocalStatus,
    pub expires_at: String,
    pub last_error: Option<String>,
}

impl Record {
    pub fn code(&self) -> String {
        host_request::code(&self.request_id, &self.host_key_thumbprint)
    }
    fn apply_view(&mut self, view: HostView, linked: bool) -> Option<String> {
        self.expires_at = view.expires_at;
        if view.status == Status::Linked && !linked {
            self.status = LocalStatus::Failed;
            self.last_error
                .get_or_insert_with(|| "approval_spent".into());
            return None;
        }
        self.status = LocalStatus::Relay(view.status);
        self.last_error = None;
        view.challenge.filter(|_| view.status == Status::Approved)
    }

    fn url(&self, action: &str) -> String {
        format!(
            "{}/v1/host-requests/{}/{action}",
            self.relay,
            self.request_id.as_str()
        )
    }
}

#[derive(Deserialize, thiserror::Error, Debug)]
#[error("{code}")]
struct Refusal {
    code: String,
    reason: Option<String>,
    status: Option<Status>,
}

impl Refusal {
    fn terminal(&self) -> Option<Status> {
        if self.code == "host_request_not_found" || self.reason.as_deref() == Some("key_mismatch") {
            Some(Status::Expired)
        } else {
            self.status.filter(|status| !status.active())
        }
    }
}

async fn post(
    http: &reqwest::Client,
    identity: &Identity,
    relay: &str,
    url: &str,
    now: i64,
    mut claims: Value,
) -> anyhow::Result<HostView> {
    claims["environmentPublicKey"] = json!(proof::pem(identity));
    let proof = proof::sign(
        identity,
        "s1-env-host-request+jwt",
        relay,
        now,
        now + 300,
        claims,
    )?;
    let response = crate::http::send(http.post(url).json(&json!({ "proof": proof }))).await?;
    let status = response.status();
    let body = super::read_body(response).await?;
    if !status.is_success() {
        if status.is_client_error()
            && let Ok(error) = serde_json::from_slice::<Refusal>(&body)
        {
            return Err(error.into());
        }
        anyhow::bail!("relay_http_{}", status.as_u16());
    }
    Ok(serde_json::from_slice(&body)?)
}

async fn action(
    http: &reqwest::Client,
    identity: &Identity,
    rec: &Record,
    action: &str,
    now: i64,
) -> anyhow::Result<HostView> {
    let view = post(
        http,
        identity,
        &rec.relay,
        &rec.url(action),
        now,
        json!({ "action": action, "requestId": rec.request_id }),
    )
    .await?;
    anyhow::ensure!(
        view.request_id == rec.request_id,
        "host_request_id_mismatch"
    );
    Ok(view)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Idle,
    Waiting,
    Unfinished,
}

#[derive(Default)]
struct Pace {
    unfinished: u64,
    since: Option<tokio::time::Instant>,
}

impl Pace {
    fn after(&mut self, step: Step) -> Duration {
        let since = *self.since.get_or_insert_with(tokio::time::Instant::now);
        self.unfinished = match step {
            Step::Unfinished => self.unfinished + 1,
            Step::Idle | Step::Waiting => 0,
        };
        let seconds = match step {
            Step::Idle => {
                self.since = None;
                60
            }
            Step::Waiting => match since.elapsed().as_secs() {
                0..300 => 5,
                300..1800 => 10,
                1800.. => 60,
            },
            Step::Unfinished => (self.unfinished * 10).min(60),
        };
        Duration::from_secs(seconds)
    }
}

pub(super) struct Enrollment {
    home: PathBuf,
    asked: tokio::sync::Notify,
}

impl Enrollment {
    pub(super) fn at(home: &Path) -> Self {
        Self {
            home: home.to_owned(),
            asked: tokio::sync::Notify::new(),
        }
    }

    pub(super) fn look_now(&self) {
        self.asked.notify_one();
    }

    fn path(&self) -> PathBuf {
        self.home.join("secrets/connect-request.json")
    }

    async fn lock(&self) -> io::Result<File> {
        let path = self.path().with_extension("lock");
        tokio::task::spawn_blocking(move || {
            let mut options = File::options();
            options.create(true).write(true).truncate(false);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let file = options.open(path)?;
            file.lock()?;
            Ok(file)
        })
        .await?
    }

    fn read(&self) -> io::Result<Option<Record>> {
        super::read_optional(&self.path())
    }

    fn write(&self, rec: &Record) -> io::Result<()> {
        super::write_json(&self.path(), rec)
    }

    async fn cancel_previous(
        http: &reqwest::Client,
        identity: &Identity,
        previous: &Record,
        now: i64,
    ) {
        if previous.status.active()
            && let Err(error) = action(http, identity, previous, "cancel", now).await
        {
            tracing::warn!(%error, request_id=previous.request_id.as_str(), "could not withdraw host request");
        }
    }

    pub(super) async fn forget(&self, now: i64) -> io::Result<()> {
        let _lock = self.lock().await?;
        let Some(previous) = self.read()? else {
            return Ok(());
        };
        std::fs::remove_file(self.path())?;
        if previous.status.active() {
            match Identity::load(&self.home).and_then(|key| Ok((key, http_client()?))) {
                Ok((key, http)) => Self::cancel_previous(&http, &key, &previous, now).await,
                Err(error) => {
                    tracing::warn!(%error, request_id=previous.request_id.as_str(), "could not sign withdrawal of forgotten host request")
                }
            }
        }
        Ok(())
    }

    fn current(&self, id: &RequestId) -> io::Result<Option<Record>> {
        Ok(self
            .read()?
            .filter(|rec| &rec.request_id == id && rec.status.active()))
    }

    async fn step(&self, engine: &Engine, origin: &Origin) -> anyhow::Result<Step> {
        let Some(record) = self.read()?.filter(|rec| rec.status.active()) else {
            return Ok(Step::Idle);
        };
        let host = &origin.connect;
        let now = engine.clock().now_ms() / 1000;
        let result = action(&host.http, &origin.identity, &record, "poll", now).await;
        let _gate = host.gate.lock().await;
        let lock = self.lock().await?;
        let Some(previous) = self.current(&record.request_id)? else {
            return Ok(Step::Idle);
        };
        let mut current = previous.clone();
        let linked = host
            .change
            .borrow()
            .as_ref()
            .is_some_and(|l| !l.disabled && l.relay_issuer == record.relay);
        let challenge = match result {
            Ok(view)
                if view.status.active()
                    && host.change.borrow().as_ref().is_some_and(|link| {
                        !link.disabled && record.replaces_relay.as_ref() != Some(&link.relay_issuer)
                    }) =>
            {
                Self::cancel_previous(&host.http, &origin.identity, &record, now).await;
                current.status = LocalStatus::Relay(Status::Cancelled);
                current.last_error = None;
                None
            }
            Ok(view) => current.apply_view(view, linked),
            Err(error) => {
                if let Some(status) = error.downcast_ref::<Refusal>().and_then(Refusal::terminal) {
                    current.status = LocalStatus::Relay(status);
                }
                current.last_error = Some(error.to_string());
                None
            }
        };
        if current != previous {
            self.write(&current)?;
        }
        drop(lock);
        if !current.status.active() {
            return Ok(Step::Idle);
        }
        let Some(challenge) = challenge else {
            return Ok(Step::Waiting);
        };
        let proof = host.link_proof(engine, origin, &record.relay, &challenge)?;
        let response = super::receive::<Link>(
            host.http
                .post(record.url("link"))
                .timeout(PROVISIONING_LIMIT)
                .json(&json!({"proof":proof})),
        )
        .await;
        let _lock = self.lock().await?;
        let Some(mut current) = self.current(&record.request_id)? else {
            return Ok(Step::Idle);
        };
        let step = match response.and_then(|link| host.install(engine, origin, &record.relay, link))
        {
            Ok(()) => {
                current.status = LocalStatus::Relay(Status::Linked);
                current.last_error = None;
                Step::Idle
            }
            Err(error) => {
                tracing::warn!(%error, request_id = record.request_id.as_str(), "approved host request did not link");
                current.last_error = Some(error.to_string());
                Step::Unfinished
            }
        };
        self.write(&current)?;
        Ok(step)
    }
}

pub async fn create(home: &Path, relay: &str, address: &str) -> anyhow::Result<Option<Record>> {
    let address = address.trim();
    let (masked_initial, domain) = address
        .split_once('@')
        .filter(|(name, domain)| {
            !name.is_empty()
                && domain
                    .rsplit_once('.')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
        })
        .and_then(|(local, domain)| Some((local.chars().next()?, domain)))
        .ok_or_else(|| anyhow::anyhow!("invalid_address"))?;
    anyhow::ensure!(
        address.len() <= 320 && !domain.contains('@') && !address.contains(char::is_whitespace),
        "invalid_address"
    );
    let relay = origin_url(relay)?;
    std::fs::create_dir_all(home)?;
    let identity = Identity::load(home)?;
    let enrollment = Enrollment::at(home);
    let _lock = enrollment.lock().await?;
    let old = super::read_optional::<Link>(&Binding::path(home))?.filter(|link| !link.disabled);
    if old.as_ref().is_some_and(|link| link.relay_issuer == relay) {
        return Ok(None);
    }
    let http = http_client()?;
    let now = Clock::default().now_ms() / 1000;
    let previous = enrollment.read()?;
    let (platform, arch) = Host::platform();
    let name = crate::environment_label::system_hostname().unwrap_or_default();
    let name = name.to_string_lossy();
    let reported = Reported {
        host_name: if name.trim().is_empty() {
            "unknown".into()
        } else {
            name.trim().chars().take(128).collect()
        },
        platform: platform.into(),
        arch: arch.into(),
        version: crate::service::update::VERSION.into(),
    };
    let claims = json!({
        "action": "create",
        "address": address,
        "managedTunnelsEnabled": true,
        "reported": reported,
    });
    let view = post(
        &http,
        &identity,
        &relay,
        &format!("{relay}/v1/host-requests"),
        now,
        claims,
    )
    .await?;
    let rec = Record {
        request_id: view.request_id,
        replaces_relay: old.map(|link| link.relay_issuer),
        relay,
        host_key_thumbprint: host_request::key_thumbprint(&proof::pem(&identity))
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?,
        masked_address: format!("{masked_initial}***@{domain}"),
        status: LocalStatus::Relay(view.status),
        expires_at: view.expires_at,
        last_error: None,
    };
    enrollment.write(&rec)?;
    if let Some(previous) =
        previous.filter(|p| p.request_id != rec.request_id || p.relay != rec.relay)
    {
        Enrollment::cancel_previous(&http, &identity, &previous, now).await;
    }
    Ok(Some(rec))
}

pub async fn reachable(public: &str) -> bool {
    match http_client() {
        Ok(http) => super::tunnel::answers(&http, public).await,
        Err(_unusable) => false,
    }
}

pub fn status(home: &Path) -> anyhow::Result<Record> {
    let mut rec = Enrollment::at(home)
        .read()?
        .ok_or_else(|| anyhow::anyhow!("no_host_request"))?;
    if rec.status.active()
        && OffsetDateTime::parse(&rec.expires_at, &Rfc3339)? <= OffsetDateTime::now_utc()
    {
        rec.status = LocalStatus::Relay(Status::Expired);
        rec.last_error = None;
    }
    Ok(rec)
}

pub async fn cancel(home: &Path) -> anyhow::Result<Record> {
    let enrollment = Enrollment::at(home);
    let _lock = enrollment.lock().await?;
    let mut rec = status(home)?;
    if rec.status.active() {
        let result = action(
            &http_client()?,
            &Identity::load(home)?,
            &rec,
            "cancel",
            Clock::default().now_ms() / 1000,
        )
        .await;
        let status = match result {
            Ok(view) => view.status,
            Err(error) => error
                .downcast_ref::<Refusal>()
                .and_then(Refusal::terminal)
                .ok_or(error)?,
        };
        rec.status = LocalStatus::Relay(status);
        rec.last_error = None;
        if status != Status::Linked {
            enrollment.write(&rec)?;
        }
    }
    Ok(rec)
}

pub(super) async fn supervise(engine: Arc<Engine>) {
    let Some(origin) = engine.remote.get() else {
        return;
    };
    let mut closing = engine.closing();
    let enrollment = &origin.connect.enrollment;
    let mut pace = Pace::default();
    let poll = async {
        loop {
            let step = enrollment
                .step(&engine, origin)
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "host enrollment poll failed");
                    Step::Waiting
                });
            tokio::select! {
                () = tokio::time::sleep(pace.after(step)) => (),
                () = enrollment.asked.notified() => (),
            }
        }
    };
    tokio::select! { () = poll => (), _ = closing.wait_for(|v| *v) => () }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_approved_host_that_could_not_link_tries_again_soon_and_then_less_often() {
        let mut pace = Pace::default();
        let mut wait = |step| pace.after(step).as_secs();
        assert_eq!(wait(Step::Waiting), 5);
        assert_eq!(
            [(); 7].map(|()| wait(Step::Unfinished)),
            [10, 20, 30, 40, 50, 60, 60]
        );
        assert_eq!(wait(Step::Waiting), 5);
        assert_eq!(wait(Step::Unfinished), 10);
        tokio::time::advance(Duration::from_secs(300)).await;
        assert_eq!(wait(Step::Waiting), 10);
        tokio::time::advance(Duration::from_secs(1500)).await;
        assert_eq!(wait(Step::Waiting), 60);
        assert_eq!(wait(Step::Idle), 60);
        assert_eq!(wait(Step::Waiting), 5);
    }

    #[test]
    fn spent_host_request_recovers_a_completed_install_and_never_relinks_a_failed_one() {
        let id = RequestId::try_from("hr_aaaaaaaaaaaaaaaa".to_owned()).unwrap();
        let spent = || HostView {
            request_id: id.clone(),
            status: Status::Linked,
            expires_at: "later".into(),
            challenge: None,
        };
        let mut record = Record {
            request_id: id.clone(),
            relay: "https://relay.test".into(),
            replaces_relay: None,
            host_key_thumbprint: "key".into(),
            masked_address: "u***@example.test".into(),
            status: LocalStatus::Relay(Status::Approved),
            expires_at: "later".into(),
            last_error: None,
        };
        assert!(record.apply_view(spent(), true).is_none());
        assert_eq!(record.status, LocalStatus::Relay(Status::Linked));
        assert!(record.apply_view(spent(), false).is_none());
        assert_eq!(record.status, LocalStatus::Failed);
        assert!(!record.status.active());
        for status in [LocalStatus::Failed, LocalStatus::Relay(Status::Approved)] {
            let wire = serde_json::to_string(&status).unwrap();
            assert_eq!(serde_json::from_str::<LocalStatus>(&wire).unwrap(), status);
        }
    }
}
