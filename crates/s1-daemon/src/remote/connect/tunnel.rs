use super::*;
use crate::process;
use std::env::consts::EXE_SUFFIX;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    time::Instant,
};

const LOOK_WHEN_ASKED: Duration = Duration::from_secs(5);

pub(super) async fn supervise(engine: Arc<Engine>, mut changes: watch::Receiver<Option<Link>>) {
    let Some(origin) = engine.remote.get() else {
        return;
    };
    let mut closing = engine.closing();
    loop {
        let link = changes.borrow_and_update().clone();
        tokio::select! {
            biased;
            _=closing.wait_for(|v|*v)=>return,
            result=changes.changed()=>if result.is_err(){return;},
            ()=generation(&engine,origin,link)=>(),
        }
    }
}

async fn generation(engine: &Engine, origin: &Origin, link: Option<Link>) {
    let Some(link) = link else {
        return std::future::pending().await;
    };
    if link.disabled {
        return finish_unlink(engine, origin, &link).await;
    }
    let host = &origin.connect;
    let hint = host.binding.path.with_file_name("connect-http2.json");
    let mut policy = match tunnel_policy::Policy::load(&hint) {
        Ok(policy) => policy,
        Err(error) => {
            tracing::error!(%error,"could not read connector protocol hint");
            host.set_status(TunnelStatus::Unavailable);
            return std::future::pending().await;
        }
    };
    let mut connector_failures = 0u8;
    let mut last_download = None;
    let explicit = std::env::var("TUNNEL_TRANSPORT_PROTOCOL").is_ok_and(|p| !p.trim().is_empty());
    let mut attempt = 0u32;
    loop {
        let mut stable = false;
        let mut switched = false;
        match register(engine, origin, &link, connector_failures >= 4).await {
            Ok(Some(config)) => {
                let _gate = host.gate.lock().await;
                if current(host, &link)
                    && let Err(error) = host.save(Some(config))
                {
                    tracing::error!(%error,"could not save recovered tunnel");
                }
            }
            Ok(None) => {
                if let Some(program) = executable(&host.binaries, &mut last_download).await {
                    if let Ok(mut child) = process::connector(
                        &program,
                        &link.endpoint_runtime.connector_token,
                        !explicit && policy.http2(engine.clock().now_ms()),
                    ) {
                        if let Some(stderr) = child.stderr.take() {
                            let decision = tokio::select! {biased; decision=monitor(engine,origin,&link,stderr,&mut stable,&mut policy,explicit)=>decision,_=child.wait()=>tunnel_policy::Decision::Continue };
                            match decision {
                                tunnel_policy::Decision::RetryHttp2 => {
                                    switched = true;
                                    if let Err(error) =
                                        crate::atomic_file::write_atomic(&hint, |file| {
                                            serde_json::to_writer(file, &engine.clock().now_ms())?;
                                            Ok(())
                                        })
                                    {
                                        tracing::warn!(%error,"could not save connector protocol hint");
                                    }
                                }
                                tunnel_policy::Decision::Recover => connector_failures = 4,
                                tunnel_policy::Decision::Continue => {
                                    connector_failures = connector_failures.saturating_add(1)
                                }
                            }
                        }
                        process::kill_group(&mut child).await;
                    }
                } else {
                    host.set_status(TunnelStatus::Unavailable);
                }
            }
            Err(e) if revoked(&e) => withdraw(engine, origin, &link).await,
            Err(error) => tracing::warn!(%error,"could not register the connect tunnel"),
        }
        if switched {
            continue;
        }
        if *host.status.borrow() != TunnelStatus::Unavailable {
            host.set_status(TunnelStatus::Recovering);
        }
        if stable {
            connector_failures = 0;
            attempt = 0;
        }
        rest(host, Duration::from_secs((1u64 << attempt.min(6)).min(60))).await;
        attempt = attempt.saturating_add(1);
    }
}

async fn withdraw(engine: &Engine, origin: &Origin, link: &Link) {
    let host = &origin.connect;
    let _gate = host.gate.lock().await;
    if !current(host, link) {
        return;
    }
    let mut disabled = link.clone();
    disabled.disabled = true;
    let now = engine.clock().now_ms();
    if host.save(Some(disabled)).is_err() || engine.store().withdraw_connect(now).is_err() {
        tracing::error!("could not persist link revocation");
        return;
    }
    origin.invalidation.send_replace(());
    if let Err(error) = host.save(None) {
        tracing::error!(%error,"could not clear revoked link");
    }
}

async fn rest(host: &Host, pause: Duration) {
    let mut asked = std::pin::pin!(host.recheck.notified());
    asked.as_mut().enable();
    let least = pause.min(LOOK_WHEN_ASKED);
    tokio::time::sleep(least).await;
    tokio::select! {
        () = tokio::time::sleep(pause - least) => (),
        () = asked => (),
    }
}

fn revoked(error: &RpcError) -> bool {
    matches!(
        error.code,
        ErrorCode::InsufficientScope | ErrorCode::NotFound
    )
}

async fn finish_unlink(engine: &Engine, origin: &Origin, link: &Link) {
    let host = &origin.connect;
    let mut pause = 5;
    while !matches!(registration(engine, origin, link).await, Err(error) if revoked(&error)) {
        rest(host, Duration::from_secs(pause)).await;
        pause = (pause * 2).min(3600);
    }
    let _gate = host.gate.lock().await;
    let unchanged = host.change.borrow().as_ref().is_some_and(|held| {
        held.disabled && held.environment_credential == link.environment_credential
    });
    if unchanged && let Err(error) = host.save(None) {
        tracing::error!(%error,"could not clear revoked link");
    }
}

fn current(host: &Host, link: &Link) -> bool {
    host.change.borrow().as_ref().is_some_and(|l| {
        !l.disabled
            && l.environment_credential == link.environment_credential
            && l.endpoint_runtime.connector_token == link.endpoint_runtime.connector_token
    })
}

async fn executable(dir: &Path, last_download: &mut Option<Instant>) -> Option<PathBuf> {
    use crate::agent::{acp_registry, path::find_executable};
    const PIN: (u32, u32, u32) = (2026, 10, 4);
    const MIN: (u32, u32, u32) = (2026, 10, 3);
    if let Some(explicit) = std::env::var_os("S1_CLOUDFLARED") {
        let path = PathBuf::from(explicit);
        return version(&path).await.filter(|v| *v >= MIN).map(|_| path);
    }
    let installed = dir.join(format!("cloudflared-2026.10.4{EXE_SUFFIX}"));
    if version(&installed).await == Some(PIN) {
        return Some(installed);
    }
    if let Some(path) = find_executable("cloudflared", std::env::var("PATH").ok().as_deref())
        && version(&path).await.is_some_and(|v| v >= MIN)
    {
        return Some(path);
    }
    let (name, hash) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "darwin-arm64.tgz",
            "68b6bc4080ac1330234db2a9002d07f98b000537a1bd531a687b660d4160fa7f",
        ),
        ("macos", "x86_64") => (
            "darwin-amd64.tgz",
            "f11fbef4207d715892331917dafd437f032cf4b7137ed64dea3008338c1c613d",
        ),
        ("linux", "aarch64") => (
            "linux-arm64",
            "2b7203b4fb0ba28a0c1e12f8855ce2c25f76d266a8d5edafac5540b6812acff6",
        ),
        ("linux", "x86_64") => (
            "linux-amd64",
            "ae5e8add7884b0531d66bbca4570d1de491ff6da51e4ebe7eb160cdf241d9e42",
        ),
        ("windows", "x86_64" | "aarch64") => (
            "windows-amd64.exe",
            "411b16d40c8d872243efeb52c550053d00af0a8a97fbb32e730fb8aba429eaa8",
        ),
        _platform => return None,
    };
    if last_download.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
        return None;
    }
    *last_download = Some(Instant::now());
    let install = async {
        std::fs::create_dir_all(dir)?;
        let staging=tempfile::tempdir_in(dir)?;
        let url=format!("https://github.com/cloudflare/cloudflared/releases/download/2026.10.4/cloudflared-{name}");
        let command=format!("cloudflared{EXE_SUFFIX}");
        let program=acp_registry::download_pinned_binary(url,hash,&command,staging.path()).await?;
        if version(&program).await!=Some(PIN){return Err(io::ErrorKind::InvalidData.into());}
        std::fs::rename(program,&installed)?;
        Ok::<_,io::Error>(installed)
    }.await;
    match install {
        Ok(path) => Some(path),
        Err(error) => {
            tracing::warn!(kind=?error.kind(),"could not install pinned cloudflared");
            None
        }
    }
}

async fn version(program: &Path) -> Option<(u32, u32, u32)> {
    let Ok(output) = process::run(program, &["--version"], Duration::from_secs(5))
        .await
        .and_then(|v| v.check())
    else {
        return None;
    };
    output.split_whitespace().find_map(|word| {
        let mut p = word.split('.');
        let v = (
            p.next()?.parse::<u32>().ok()?,
            p.next()?.parse::<u32>().ok()?,
            p.next()?.parse::<u32>().ok()?,
        );
        p.next().is_none().then_some(v)
    })
}

fn ask(
    engine: &Engine,
    origin: &Origin,
    link: &Link,
    register: bool,
) -> Result<reqwest::RequestBuilder, RpcError> {
    let host = &origin.connect;
    let url = format!(
        "{}/v1/environments/{}/tunnel",
        link.relay_issuer, link.environment_id
    );
    let mut body = json!({"cloudUserId":link.cloud_user_id,"origin":host.local()});
    if register {
        body["tunnelId"] = json!(link.endpoint_runtime.tunnel_id);
    }
    let mut claims = body.clone();
    claims["action"] = json!(if register { "register" } else { "recover" });
    let now = engine.clock().now_ms() / 1000;
    body["proof"] = json!(
        proof::sign(
            &origin.identity,
            "s1-env-managed-tunnel-recovery+jwt",
            &link.relay_issuer,
            now,
            now + 120,
            claims
        )
        .map_err(super::super::management::rpc_error)?
    );
    Ok(host
        .http
        .post(if register {
            format!("{url}/recovery")
        } else {
            url
        })
        .bearer_auth(&link.environment_credential)
        .json(&body))
}

async fn registration(engine: &Engine, origin: &Origin, link: &Link) -> Result<Value, RpcError> {
    receive(ask(engine, origin, link, true)?).await
}

async fn register(
    engine: &Engine,
    origin: &Origin,
    link: &Link,
    force: bool,
) -> Result<Option<Link>, RpcError> {
    match registration(engine, origin, link).await?["status"].as_str() {
        Some("ready") if !force => return Ok(None),
        Some("ready" | "recovery_required") => (),
        _unknown => return Err(invalid()),
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Recovered {
        endpoint: Endpoint,
        endpoint_runtime: Runtime,
    }
    let recovered: Recovered =
        receive(ask(engine, origin, link, false)?.timeout(PROVISIONING_LIMIT)).await?;
    if recovered.endpoint.provider_kind != "cloudflare_tunnel"
        || recovered.endpoint_runtime.provider_kind != "cloudflare_tunnel"
    {
        return Err(invalid());
    }
    let mut next = link.clone();
    next.endpoint = recovered.endpoint;
    next.endpoint.http_base_url = origin_url(&next.endpoint.http_base_url)?;
    next.endpoint_runtime = recovered.endpoint_runtime;
    if next.endpoint.http_base_url == link.endpoint.http_base_url
        && next.endpoint_runtime.connector_token == link.endpoint_runtime.connector_token
        && next.endpoint_runtime.tunnel_id == link.endpoint_runtime.tunnel_id
    {
        return Ok(None);
    }
    Ok(Some(next))
}

pub(super) async fn answers(http: &reqwest::Client, public: &str) -> bool {
    let request = http.get(format!("{public}{}", s1_protocol::remote::DESCRIPTOR));
    crate::http::send(request.timeout(Duration::from_secs(5)))
        .await
        .is_ok_and(|reply| reply.status().is_success())
}

async fn withdrawn(engine: &Engine, origin: &Origin, link: &Link) -> Option<bool> {
    if answers(&origin.connect.http, &link.endpoint.http_base_url).await {
        return None;
    }
    let refused = registration(engine, origin, link)
        .await
        .is_err_and(|error| revoked(&error));
    Some(refused)
}

async fn monitor(
    engine: &Engine,
    origin: &Origin,
    link: &Link,
    stderr: tokio::process::ChildStderr,
    stable: &mut bool,
    policy: &mut tunnel_policy::Policy,
    explicit: bool,
) -> tunnel_policy::Decision {
    const LOOK: Duration = Duration::from_secs(120);
    let host = &origin.connect;
    let mut looked = Instant::now();
    let mut pause = LOOK;
    let mut asked = false;
    let mut lines = BufReader::new(stderr);
    let mut metrics = None;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_ready = Instant::now();
    let mut ready_since: Option<Instant> = None;
    let mut line = Vec::new();
    loop {
        let mut bounded = (&mut lines).take(8192u64.saturating_sub(line.len() as u64));
        tokio::select! {
            result=bounded.read_until(b'\n',&mut line)=>{
                if !matches!(result,Ok(1..)) || line.len()>=8192{return tunnel_policy::Decision::Continue;}
                let output=String::from_utf8_lossy(&line);
                let decision=policy.observe(&output,engine.clock().now_ms(),explicit);
                if decision!=tunnel_policy::Decision::Continue{return decision;}
                if let Some(tail)=output.split("Starting metrics server on ").nth(1)
                    && let Some((addr,_))=tail.split_once("/metrics")
                    && let Ok(addr)=addr.parse::<SocketAddr>() && addr.ip()==std::net::Ipv4Addr::LOCALHOST {metrics=Some(addr);}
                line.clear();
            },
            ()=host.recheck.notified()=>asked=true,
            _=tick.tick()=>{
                if looked.elapsed()>=if asked {LOOK_WHEN_ASKED} else {pause} {
                    asked = false;
                    pause = match withdrawn(engine,origin,link).await {
                        Some(true) => return tunnel_policy::Decision::Continue,
                        Some(false) => (pause * 2).min(Duration::from_secs(3600)),
                        None => LOOK,
                    };
                    looked = Instant::now();
                }
                if let Some(addr)=metrics && healthy(host,link,addr).await{
                    host.set_status(TunnelStatus::Online);
                    last_ready=Instant::now();
                    *stable |= ready_since.get_or_insert(last_ready).elapsed()>=Duration::from_secs(30);
                }else if last_ready.elapsed()>=Duration::from_secs(30){return tunnel_policy::Decision::Continue;}
                else {ready_since=None; if *host.status.borrow()==TunnelStatus::Online{host.set_status(TunnelStatus::Recovering);}}
            }
        }
    }
}

async fn healthy(host: &Host, link: &Link, addr: SocketAddr) -> bool {
    let read = |path: &str| {
        receive::<Value>(
            host.http
                .get(format!("http://{addr}/{path}"))
                .timeout(Duration::from_secs(2)),
        )
    };
    let (Ok(ready), Ok(config)) = tokio::join!(read("ready"), read("config")) else {
        return false;
    };
    let Ok(url) = url::Url::parse(&link.endpoint.http_base_url) else {
        return false;
    };
    let local = format!("http://{}", host.addr);
    ready["readyConnections"]
        .as_u64()
        .is_some_and(|count| count > 0)
        && config["config"]["ingress"].as_array().is_some_and(|rules| {
            rules
                .iter()
                .any(|r| r["hostname"].as_str() == url.host_str() && r["service"] == local)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    async fn replying(status: &'static str) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let public = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            assert!(line.starts_with("GET /.well-known/s1/environment "));
            while line != "\r\n" {
                line.clear();
                stream.read_line(&mut line).await.unwrap();
            }
            let reply =
                format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            stream.write_all(reply.as_bytes()).await.unwrap();
        });
        public
    }

    #[tokio::test]
    async fn a_name_that_still_resolves_is_not_proof_that_the_host_is_reachable() {
        let http = http_client().unwrap();
        assert!(answers(&http, &replying("200 OK").await).await);
        assert!(!answers(&http, &replying("530 Origin DNS error").await).await);
        let closed = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap()
            .local_addr()
            .unwrap();
        assert!(!answers(&http, &format!("http://{closed}")).await);
    }
}
