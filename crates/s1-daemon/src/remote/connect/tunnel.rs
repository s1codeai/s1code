use super::*;
use crate::process;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    time::Instant,
};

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
    let Some(link) = link.filter(|l| !l.disabled) else {
        return std::future::pending().await;
    };
    let host = &origin.connect;
    let program = std::env::var_os("S1_CLOUDFLARED")
        .map_or_else(|| PathBuf::from("cloudflared"), PathBuf::from);
    let mut attempt = 0u32;
    loop {
        let start = Instant::now();
        match register(engine, origin, &link, attempt >= 4).await {
            Ok(Some(config)) => {
                let _gate = host.gate.lock().await;
                if current(host, &link)
                    && let Err(error) = host.save(Some(config))
                {
                    tracing::error!(%error,"could not save recovered tunnel");
                }
            }
            Ok(None) => {
                if compatible(&program).await {
                    if let Ok(mut child) =
                        process::connector(&program, &link.endpoint_runtime.connector_token)
                    {
                        if let Some(stderr) = child.stderr.take() {
                            tokio::select! { _=child.wait()=>(), ()=monitor(host,&link,stderr)=>() }
                        }
                        process::kill_group(&mut child).await;
                    }
                } else {
                    host.status.send_replace(TunnelStatus::Unavailable);
                }
            }
            Err(e) if matches!(e.code, ErrorCode::InsufficientScope | ErrorCode::NotFound) => {
                let _gate = host.gate.lock().await;
                if current(host, &link) {
                    let mut disabled = link.clone();
                    disabled.disabled = true;
                    if host.save(Some(disabled)).is_ok()
                        && engine
                            .store()
                            .withdraw_connect(engine.clock().now_ms())
                            .is_ok()
                    {
                        origin.invalidation.send_replace(());
                        if let Err(error) = host.save(None) {
                            tracing::error!(%error,"could not clear revoked link");
                        }
                    } else {
                        tracing::error!("could not persist link revocation");
                    }
                }
            }
            Err(_unavailable) => (),
        }
        if *host.status.borrow() != TunnelStatus::Unavailable {
            host.status.send_replace(TunnelStatus::Recovering);
        }
        if start.elapsed() >= Duration::from_secs(30) {
            attempt = 0;
        }
        tokio::time::sleep(Duration::from_secs((1u64 << attempt.min(6)).min(60))).await;
        attempt = attempt.saturating_add(1);
    }
}

fn current(host: &Host, link: &Link) -> bool {
    host.change.borrow().as_ref().is_some_and(|l| {
        !l.disabled
            && l.environment_credential == link.environment_credential
            && l.endpoint_runtime.connector_token == link.endpoint_runtime.connector_token
    })
}

async fn compatible(program: &Path) -> bool {
    let Ok(output) = process::run(program, &["--version"], Duration::from_secs(5))
        .await
        .and_then(|v| v.check())
    else {
        return false;
    };
    output
        .split_whitespace()
        .find_map(|word| {
            let mut p = word.split('.');
            let v = (
                p.next()?.parse::<u32>().ok()?,
                p.next()?.parse::<u32>().ok()?,
                p.next()?.parse::<u32>().ok()?,
            );
            p.next().is_none().then_some(v)
        })
        .is_some_and(|version| version >= (2026, 10, 3))
}

async fn register(
    engine: &Engine,
    origin: &Origin,
    link: &Link,
    force: bool,
) -> Result<Option<Link>, RpcError> {
    let host = &origin.connect;
    let url = format!(
        "{}/v1/environments/{}/tunnel",
        link.relay_issuer, link.environment_id
    );
    let request = |register: bool| {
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
        Ok::<_, RpcError>(
            host.http
                .post(if register {
                    format!("{url}/recovery")
                } else {
                    url.clone()
                })
                .bearer_auth(&link.environment_credential)
                .json(&body),
        )
    };
    let state: Value = receive(request(true)?).await?;
    match state["status"].as_str() {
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
    let recovered: Recovered = receive(request(false)?).await?;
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

async fn monitor(host: &Host, link: &Link, stderr: tokio::process::ChildStderr) {
    let mut lines = BufReader::new(stderr);
    let mut metrics = None;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_ready = Instant::now();
    let mut line = Vec::new();
    loop {
        let mut bounded = (&mut lines).take(8192u64.saturating_sub(line.len() as u64));
        tokio::select! {
            result=bounded.read_until(b'\n',&mut line)=>{
                if !matches!(result,Ok(1..)) || line.len()>=8192{return;}
                if let Some(tail)=String::from_utf8_lossy(&line).split("Starting metrics server on ").nth(1)
                    && let Some((addr,_))=tail.split_once("/metrics")
                    && let Ok(addr)=addr.parse::<SocketAddr>() && addr.ip()==std::net::Ipv4Addr::LOCALHOST {metrics=Some(addr);}
                line.clear();
            },
            _=tick.tick()=>{
                if let Some(addr)=metrics && healthy(host,link,addr).await{
                    host.status.send_replace(TunnelStatus::Online);
                    last_ready=Instant::now();
                }else if last_ready.elapsed()>=Duration::from_secs(30){return;}
                else if *host.status.borrow()==TunnelStatus::Online{host.status.send_replace(TunnelStatus::Recovering);}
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
