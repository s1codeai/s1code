use crate::{atomic_file::write_atomic, process, sync::RwLockExt};
use s1_protocol::remote::{DESCRIPTOR, Descriptor, DirectEndpoint, Network, TailnetFailure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::RwLock,
    time::Duration,
};
use tokio::{net::TcpStream, sync::Mutex, time::Instant};

const STATUS_TIMEOUT: Duration = Duration::from_millis(3500);
const PROBE_TIMEOUT: Duration = Duration::from_millis(2500);
const UNVERIFY_AFTER_MISSES: u8 = 3;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Status {
    backend_state: Option<String>,
    #[serde(rename = "Self")]
    node: Option<Node>,
}
#[derive(Deserialize)]
struct Node {
    #[serde(default, rename = "TailscaleIPs")]
    addresses: Vec<IpAddr>,
    #[serde(rename = "DNSName")]
    dns_name: Option<String>,
    #[serde(rename = "CapMap")]
    capabilities: Option<serde_json::Value>,
}
impl Status {
    fn origin(&self, port: u16) -> Result<String, TailnetFailure> {
        if self
            .backend_state
            .as_deref()
            .is_some_and(|state| state != "Running")
        {
            return Err(TailnetFailure::NotRunning);
        }
        let node = self.node.as_ref().ok_or(TailnetFailure::MagicDnsMissing)?;
        if node
            .capabilities
            .as_ref()
            .and_then(serde_json::Value::as_object)
            .is_some_and(|caps| !caps.contains_key("https"))
        {
            return Err(TailnetFailure::HttpsDisabled);
        }
        let host = node
            .dns_name
            .as_deref()
            .unwrap_or_default()
            .trim()
            .trim_end_matches('.');
        if host.is_empty()
            || !host.split('.').all(|name| {
                !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        {
            return Err(TailnetFailure::MagicDnsMissing);
        }
        let url = url::Url::parse(&format!("https://{host}:{port}"))
            .map_err(|_| TailnetFailure::MagicDnsMissing)?;
        Ok(url.origin().ascii_serialization())
    }
}

#[derive(Deserialize, Default)]
struct ServeConfig {
    #[serde(default, rename = "TCP")]
    tcp: BTreeMap<String, TcpHandler>,
    #[serde(default, rename = "Web")]
    web: BTreeMap<String, WebHandler>,
}
#[derive(Deserialize)]
struct TcpHandler {
    #[serde(rename = "TCPForward")]
    forward: Option<String>,
}
#[derive(Deserialize)]
struct WebHandler {
    #[serde(default, rename = "Handlers")]
    paths: BTreeMap<String, Handler>,
}
#[derive(Deserialize)]
struct Handler {
    #[serde(rename = "Proxy")]
    proxy: Option<String>,
}

enum Holder {
    Ours,
    Other,
    Loopback(String, u16),
}
fn target(bind: SocketAddr) -> SocketAddr {
    if bind.ip().is_unspecified() {
        super::endpoints::loopback(bind)
    } else {
        bind
    }
}

fn holder(proxy: &str, local: SocketAddr) -> Holder {
    if proxy.starts_with("unix:") {
        return Holder::Other;
    }
    let proxy = if proxy.bytes().all(|b| b.is_ascii_digit()) && !proxy.is_empty() {
        format!("127.0.0.1:{proxy}")
    } else {
        proxy.to_owned()
    };
    let (address, default) = if let Some(s) = proxy
        .strip_prefix("https://")
        .or_else(|| proxy.strip_prefix("https+insecure://"))
    {
        (s, 443)
    } else {
        (proxy.strip_prefix("http://").unwrap_or(&proxy), 80)
    };
    let Some(authority) = address
        .split(['/', '?', '#'])
        .next()
        .and_then(|s| s.rsplit('@').next())
        .and_then(|s| s.parse::<http::uri::Authority>().ok())
    else {
        return Holder::Other;
    };
    let host = authority
        .host()
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    let port = authority.port_u16().unwrap_or(default);
    let ip = host.parse::<IpAddr>().ok().map(|ip| ip.to_canonical());
    let same = match ip {
        Some(IpAddr::V6(ip)) if ip.is_unspecified() => {
            local.ip() == IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
                || local.ip() == IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
        }
        Some(IpAddr::V4(ip)) if ip.is_unspecified() => {
            local.ip() == IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
        }
        Some(ip) => ip == local.ip().to_canonical(),
        None => host == "localhost" && local.ip().is_loopback(),
    };
    if port == local.port() && same {
        return Holder::Ours;
    }
    if ip.is_some_and(|ip| ip.is_loopback()) || host == "localhost" {
        Holder::Loopback(host, port)
    } else {
        Holder::Other
    }
}

fn root_owners(raw: &str, port: u16, local: SocketAddr) -> Result<Vec<Holder>, TailnetFailure> {
    let config = serde_json::from_str::<Option<ServeConfig>>(raw)
        .map_err(|_| TailnetFailure::InvalidStatus)?
        .unwrap_or_default();
    let mut holders = Vec::new();
    if config
        .tcp
        .get(&port.to_string())
        .is_some_and(|h| h.forward.is_some())
    {
        holders.push(Holder::Other)
    }
    for (binding, site) in config.web {
        if binding
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
            == Some(port)
            && let Some(root) = site.paths.get("/")
        {
            holders.push(
                root.proxy
                    .as_deref()
                    .map(|s| holder(s, local))
                    .unwrap_or(Holder::Other),
            )
        }
    }
    Ok(holders)
}
async fn can_publish<Fut>(
    raw: &str,
    port: u16,
    local: SocketAddr,
    connect: impl Fn((String, u16)) -> Fut,
) -> Result<(), TailnetFailure>
where
    Fut: Future<Output = io::Result<TcpStream>>,
{
    let holders = root_owners(raw, port, local)?;
    for owner in holders {
        match owner {
            Holder::Ours => (),
            Holder::Other => return Err(TailnetFailure::PortOccupied),
            Holder::Loopback(host, port) => {
                let result = tokio::time::timeout(PROBE_TIMEOUT, connect((host, port))).await;
                if !matches!(result, Ok(Err(e)) if e.kind() == io::ErrorKind::ConnectionRefused) {
                    return Err(TailnetFailure::PortOccupied);
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Probe {
    Ours,
    Other,
    Missing,
}
async fn probe(origin: &str, id: &str) -> Probe {
    let Ok(client) = crate::http::direct_any_scheme()
        .timeout(PROBE_TIMEOUT)
        .build()
    else {
        return Probe::Missing;
    };
    let Ok(mut response) = crate::http::send(client.get(format!("{origin}{DESCRIPTOR}"))).await
    else {
        return Probe::Missing;
    };
    if matches!(response.status().as_u16(), 502..=504) {
        return Probe::Missing;
    }
    if !response.status().is_success() {
        return Probe::Other;
    }
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if bytes.len() + chunk.len() <= 1024 * 1024 => bytes.extend(chunk),
            Ok(Some(_)) => return Probe::Other,
            Ok(None) => break,
            Err(_error) => return Probe::Missing,
        }
    }
    match serde_json::from_slice::<Descriptor>(&bytes) {
        Ok(desc) if desc.environment_id == id => Probe::Ours,
        Ok(_) | Err(_) => Probe::Other,
    }
}

async fn output(
    executable: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<String, TailnetFailure> {
    let limit = if args.contains(&"--json") {
        8 * 1024 * 1024
    } else {
        64 * 1024
    };
    process::run_bounded(executable, args, timeout, limit)
        .await
        .and_then(process::CommandOutput::check)
        .map_err(|error| match error {
            process::ProcessError::Exit { stderr, .. }
                if stderr
                    .to_ascii_lowercase()
                    .contains("doesn't support connecting to remote destinations") =>
            {
                TailnetFailure::UnsupportedTarget
            }
            process::ProcessError::NotInstalled => TailnetFailure::NotInstalled,
            process::ProcessError::Exit { stderr, .. }
                if cfg!(target_os = "linux")
                    && [
                        "permission denied",
                        "access denied",
                        "must be root",
                        "operator",
                    ]
                    .iter()
                    .any(|p| stderr.to_ascii_lowercase().contains(p)) =>
            {
                TailnetFailure::OperatorRequired
            }
            process::ProcessError::Timeout(_) => TailnetFailure::Timeout,
            process::ProcessError::Exit { .. }
            | process::ProcessError::Spawn(_)
            | process::ProcessError::Exchange(_)
            | process::ProcessError::OutputLimit
            | process::ProcessError::Signalled
            | process::ProcessError::Encoding(_) => TailnetFailure::CommandFailed,
        })
}

async fn running_node() -> Option<Node> {
    let raw = output(
        Path::new(process::TAILSCALE),
        &["status", "--json"],
        STATUS_TIMEOUT,
    )
    .await
    .ok()?;
    let status = serde_json::from_str::<Status>(&raw).ok()?;
    status
        .node
        .filter(|_| status.backend_state.as_deref() == Some("Running"))
}

fn local_address(node: &Node) -> Option<IpAddr> {
    node.addresses
        .iter()
        .copied()
        .filter(|ip| super::tailnet::tailnet(*ip))
        .min_by_key(IpAddr::is_ipv6)
}

pub(super) async fn direct_address() -> Option<IpAddr> {
    local_address(&running_node().await?)
}

pub(super) async fn ssh_targets() -> (Vec<s1_protocol::remote::SshTarget>, Option<IpAddr>) {
    use s1_protocol::remote::{SshKind, SshTarget};
    async fn listens(ip: IpAddr) -> bool {
        tokio::time::timeout(
            Duration::from_millis(300),
            TcpStream::connect(SocketAddr::new(ip, 22)),
        )
        .await
        .is_ok_and(|r| r.is_ok())
    }
    let (v4, v6) = tokio::join!(
        listens(std::net::Ipv4Addr::LOCALHOST.into()),
        listens(std::net::Ipv6Addr::LOCALHOST.into())
    );
    let username = current_username();
    let mut targets = Vec::new();
    let executable = Path::new(process::TAILSCALE);
    let node = running_node().await;
    let address = node.as_ref().and_then(local_address);
    if let Some(node) = node
        && let Some(dns) = node
            .dns_name
            .as_deref()
            .map(|s| s.trim_end_matches('.'))
            .filter(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            })
    {
        let mut available = v4 || v6;
        for ip in node.addresses {
            if available {
                break;
            }
            available = listens(ip).await
        }
        if !available && let Ok(raw) = output(executable, &["debug", "prefs"], STATUS_TIMEOUT).await
        {
            available = serde_json::from_str::<serde_json::Value>(&raw)
                .ok()
                .and_then(|v| v["RunSSH"].as_bool())
                == Some(true);
        }
        if available {
            targets.push(SshTarget {
                kind: SshKind::Tailscale,
                host: dns.into(),
                username: username.clone(),
            });
        }
    }
    if (v4 || v6)
        && let Some(host) = crate::environment_label::system_hostname()
        && let Some(short) = host
            .to_str()
            .and_then(|s| s.split('.').next())
            .filter(|s| !s.is_empty())
    {
        targets.push(SshTarget {
            kind: SshKind::Mdns,
            host: format!("{short}.local"),
            username,
        });
    }
    (targets, address)
}

fn current_username() -> Option<String> {
    #[cfg(unix)]
    {
        nix::unistd::User::from_uid(nix::unistd::Uid::current())
            .ok()
            .flatten()
            .map(|u| u.name)
    }
    #[cfg(not(unix))]
    {
        std::env::var("USERNAME")
            .ok()
            .filter(|name| !name.is_empty())
    }
}

async fn origin(executable: &Path, port: u16) -> Result<String, TailnetFailure> {
    let json = output(executable, &["status", "--json"], STATUS_TIMEOUT).await?;
    serde_json::from_str::<Status>(&json)
        .map_err(|_| TailnetFailure::InvalidStatus)?
        .origin(port)
}

async fn publish<F, Fut>(
    executable: &Path,
    port: u16,
    bind: SocketAddr,
    persist: impl FnOnce(&str) -> Result<(), TailnetFailure>,
    check: F,
) -> Result<(String, bool), TailnetFailure>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Probe> + Send,
{
    let origin = origin(executable, port).await?;
    match check(origin.clone()).await {
        Probe::Ours => {
            persist(&origin)?;
            return Ok((origin, true));
        }
        Probe::Other => return Err(TailnetFailure::PortOccupied),
        Probe::Missing => (),
    }
    let local = target(bind);
    let config = output(executable, &["serve", "status", "--json"], STATUS_TIMEOUT).await?;
    can_publish(&config, port, local, TcpStream::connect).await?;
    persist(&origin)?;
    output(
        executable,
        &[
            "serve",
            "--bg",
            &format!("--https={port}"),
            &format!("http://{local}"),
        ],
        Duration::from_secs(10),
    )
    .await?;
    for attempt in 0..5 {
        match check(origin.clone()).await {
            Probe::Ours => return Ok((origin, true)),
            Probe::Other => return Err(TailnetFailure::PortOccupied),
            Probe::Missing if attempt < 4 => tokio::time::sleep(Duration::from_secs(1)).await,
            Probe::Missing => (),
        }
    }
    Ok((origin, false))
}

#[derive(Clone, Serialize, Deserialize)]
struct Config {
    port: std::num::NonZeroU16,
    #[serde(default)]
    origin: Option<String>,
}
pub(super) struct Serve {
    path: PathBuf,
    config: RwLock<Option<Config>>,
    verified: RwLock<Option<String>>,
    operation: Mutex<()>,
    next_check: std::sync::Mutex<Instant>,
    misses: std::sync::Mutex<u8>,
}
impl Serve {
    pub(super) fn load(home: &Path) -> io::Result<Self> {
        let path = home.join("tailscale-serve.json");
        let config = match std::fs::read(&path) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes).map_err(io::Error::other)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            config: RwLock::new(config),
            verified: RwLock::default(),
            operation: Mutex::new(()),
            next_check: std::sync::Mutex::new(Instant::now()),
            misses: std::sync::Mutex::new(0),
        })
    }
    pub(super) async fn enable(
        &self,
        port: u16,
        bind: SocketAddr,
        id: &str,
    ) -> Result<(String, bool), TailnetFailure> {
        let _guard = self.operation.lock().await;
        let port = std::num::NonZeroU16::new(port).ok_or(TailnetFailure::InvalidStatus)?;
        let (url, ready) = publish(
            Path::new(process::TAILSCALE),
            port.get(),
            bind,
            |url| {
                let config = Config {
                    port,
                    origin: Some(url.into()),
                };
                let bytes = serde_json::to_vec(&config).map_err(|_| TailnetFailure::Persistence)?;
                write_atomic(&self.path, |file| file.write_all(&bytes))
                    .map_err(|_| TailnetFailure::Persistence)?;
                *self.config.write_locked() = Some(config);
                Ok(())
            },
            |url: String| async move { probe(&url, id).await },
        )
        .await?;

        *self.verified.write_locked() = ready.then(|| url.clone());
        Ok((url, ready))
    }
    pub(super) async fn disable(&self, bind: SocketAddr) -> Result<(), TailnetFailure> {
        self.disable_with(Path::new(process::TAILSCALE), bind).await
    }
    async fn disable_with(
        &self,
        executable: &Path,
        bind: SocketAddr,
    ) -> Result<(), TailnetFailure> {
        let _guard = self.operation.lock().await;
        let Some(config) = self.config.read_locked().clone() else {
            return Ok(());
        };
        let port = config.port.get();
        let raw = output(executable, &["serve", "status", "--json"], STATUS_TIMEOUT).await?;
        let owners = root_owners(&raw, port, target(bind))?;
        if owners.iter().any(|h| !matches!(h, Holder::Ours)) {
            return Err(TailnetFailure::PortOccupied);
        }
        if !owners.is_empty() {
            output(
                executable,
                &["serve", &format!("--https={port}"), "--set-path=/", "off"],
                STATUS_TIMEOUT,
            )
            .await?;
        }
        match std::fs::remove_file(&self.path) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return Err(TailnetFailure::Persistence),
        }
        *self.config.write_locked() = None;
        *self.verified.write_locked() = None;
        Ok(())
    }
    pub(super) fn due(&self) -> bool {
        use crate::sync::LockExt;
        if self.config.read_locked().is_none() {
            return false;
        }
        let mut next = self.next_check.locked();
        if *next > Instant::now() {
            return false;
        }
        *next = Instant::now() + Duration::from_secs(30);
        true
    }
    pub(super) async fn refresh(&self, id: &str) {
        let Ok(_guard) = self.operation.try_lock() else {
            return;
        };
        let Some(config) = self.config.read_locked().clone() else {
            return;
        };
        let checked = match origin(Path::new(process::TAILSCALE), config.port.get()).await {
            Ok(url) => match probe(&url, id).await {
                Probe::Ours => Ok(url),
                Probe::Other => Err(true),
                Probe::Missing => Err(false),
            },
            Err(error) => {
                tracing::debug!(reason=%error,"tailnet route unavailable");
                Err(false)
            }
        };
        let mut misses = crate::sync::LockExt::locked(&self.misses);
        match checked {
            Ok(url) => {
                *misses = 0;
                *self.verified.write_locked() = Some(url);
            }
            Err(taken) => {
                *misses = misses.saturating_add(1);
                if taken || *misses >= UNVERIFY_AFTER_MISSES {
                    *self.verified.write_locked() = None;
                }
            }
        }
    }
    pub(super) fn claimed(&self) -> Option<String> {
        self.config
            .read_locked()
            .as_ref()?
            .origin
            .clone()
            .or_else(|| self.verified.read_locked().clone())
    }
    pub(super) fn pending(&self) -> Option<String> {
        let origin = self.config.read_locked().as_ref()?.origin.clone()?;
        (self.verified.read_locked().as_deref() != Some(&origin)).then_some(origin)
    }
    pub(super) fn endpoint(&self) -> Option<DirectEndpoint> {
        self.verified
            .read_locked()
            .as_ref()
            .map(|url| DirectEndpoint {
                kind: Network::Tailnet,
                http_base_url: format!("{url}/"),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_preserves_unknown_https_capability() {
        for (caps, expected) in [
            ("", Ok("https://fixture.ts.net".into())),
            (r#","CapMap":{}"#, Err(TailnetFailure::HttpsDisabled)),
            (
                r#","CapMap":{"https":null}"#,
                Ok("https://fixture.ts.net".into()),
            ),
        ] {
            let raw = format!(
                r#"{{"BackendState":"Running","Self":{{"DNSName":"fixture.ts.net."{caps}}}}}"#
            );
            assert_eq!(
                serde_json::from_str::<Status>(&raw).unwrap().origin(443),
                expected
            );
        }
        let status: Status = serde_json::from_str(
            r#"{"BackendState":"Stopped","Self":{"DNSName":"fixture.ts.net"}}"#,
        )
        .unwrap();
        assert_eq!(status.origin(443), Err(TailnetFailure::NotRunning));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn serve_uses_only_an_available_root_on_the_fake_cli() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("tailscale");
        let log = dir.path().join("calls");
        let config = dir.path().join("serve.json");
        let script = format!(
            r#"#!/bin/sh
echo "$*" >> '{}'
case "$1 $2" in
  'status --json') echo '{{"BackendState":"Running","Self":{{"DNSName":"fixture.ts.net.","CapMap":{{"https":null}}}}}}';;
  'serve status') cat '{}';;
  'serve --bg') exit 0;;
  'serve --https=443') [ "$3" = '--set-path=/' ] && [ "$4" = 'off' ];;
  *) exit 9;;
esac
"#,
            log.display(),
            config.display()
        );
        s1_provider::testing::install_script(dir.path(), "tailscale", &script);
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let bind = listener.local_addr().unwrap();
        let foreign = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let occupied = serde_json::json!({"Web":{"fixture.ts.net:443":{"Handlers":{"/":{"Proxy":format!("http://{}",foreign.local_addr().unwrap())}}}}});
        std::fs::write(&config, occupied.to_string()).unwrap();
        let record = dir.path().join("tailscale-serve.json");
        std::fs::write(&record, r#"{"port":443,"origin":"https://fixture.ts.net"}"#).unwrap();
        let serve = Serve::load(dir.path()).unwrap();
        assert_eq!(
            serve.disable_with(&program, bind).await,
            Err(TailnetFailure::PortOccupied)
        );
        assert!(record.exists());
        assert!(
            !std::fs::read_to_string(&log)
                .unwrap()
                .contains("--set-path=/ off")
        );
        let missing = |_url: String| std::future::ready(Probe::Missing);
        assert_eq!(
            publish(&program, 443, bind, |_| Ok(()), missing)
                .await
                .unwrap_err(),
            TailnetFailure::PortOccupied
        );
        assert!(!std::fs::read_to_string(&log).unwrap().contains("--bg"));
        std::fs::write(&config, "null").unwrap();
        assert_eq!(
            publish(
                &program,
                443,
                bind,
                |_| Err(TailnetFailure::Persistence),
                missing
            )
            .await
            .unwrap_err(),
            TailnetFailure::Persistence
        );
        assert!(!std::fs::read_to_string(&log).unwrap().contains("--bg"));
        let ours = serde_json::json!({"Web":{"fixture.ts.net:443":{"Handlers":{"/":{"Proxy":format!("http://{bind}")},"/another":{"Proxy":"http://other.invalid"}}}}});
        std::fs::write(&config, ours.to_string()).unwrap();
        serve.disable_with(&program, bind).await.unwrap();
        assert!(!record.exists());
        assert!(
            std::fs::read_to_string(&log)
                .unwrap()
                .lines()
                .any(|l| l == "serve --https=443 --set-path=/ off")
        );
        let checks = std::cell::Cell::new(0);
        let (url, verified) = publish(
            &program,
            443,
            bind,
            |_| Ok(()),
            |_url: String| {
                let n = checks.get();
                checks.set(n + 1);
                std::future::ready(if n == 0 { Probe::Missing } else { Probe::Ours })
            },
        )
        .await
        .unwrap();
        assert_eq!(url, "https://fixture.ts.net");
        assert!(verified);
        let calls = std::fs::read_to_string(&log).unwrap();
        assert!(
            calls
                .lines()
                .any(|line| line == format!("serve --bg --https=443 http://{bind}"))
        );
        publish(
            &program,
            443,
            bind,
            |_| Ok(()),
            |_url: String| std::future::ready(Probe::Ours),
        )
        .await
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&log)
                .unwrap()
                .matches("--bg")
                .count(),
            1
        );
        assert_eq!(
            publish(
                &program,
                443,
                bind,
                |_| Ok(()),
                |_url: String| std::future::ready(Probe::Other)
            )
            .await
            .unwrap_err(),
            TailnetFailure::PortOccupied
        );
    }

    #[tokio::test]
    async fn static_tcp_and_malformed_mappings_are_preserved() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let local = listener.local_addr().unwrap();
        for raw in [
            r#"{"TCP":{"443":{"TCPForward":"localhost:9"}}}"#,
            r#"{"Web":{"host:443":{"Handlers":{"/":{"Path":"/files"}}}}}"#,
        ] {
            assert_eq!(
                can_publish(raw, 443, local, TcpStream::connect).await,
                Err(TailnetFailure::PortOccupied)
            );
        }
        assert_eq!(
            can_publish("{", 443, local, TcpStream::connect).await,
            Err(TailnetFailure::InvalidStatus)
        );
        assert!(matches!(
            holder(&local.port().to_string(), local),
            Holder::Ours
        ));
        let proxy = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = proxy.local_addr().unwrap().port();
        let mapping =
            serde_json::json!({"Web":{"node:443":{"Handlers":{"/":{"Proxy":port.to_string()}}}}})
                .to_string();
        assert_eq!(
            can_publish(&mapping, 443, local, TcpStream::connect).await,
            Err(TailnetFailure::PortOccupied)
        );
        can_publish(&mapping, 443, local, |(host, target)| {
            assert_eq!(host, "127.0.0.1");
            assert_eq!(target, port);
            std::future::ready(Err(io::ErrorKind::ConnectionRefused.into()))
        })
        .await
        .unwrap();
    }
}
