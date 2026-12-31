use futures::stream::{self, StreamExt};
pub(super) use s1_client_core::net::remote::peer_origin;
use s1_client_core::net::remote::{RouteNetwork, add_peer_origin, network, plain_lan};
use serde_json::json;

use super::*;

const HEALTH_STEP: Duration = Duration::from_secs(3);

pub(super) fn clean_urls(raw: &[String], allow_lan: bool) -> Result<Vec<String>, Failure> {
    if raw.len() > MAX_ADDRESSES {
        return Err(Failure::NoAddress);
    }
    let mut urls = Vec::new();
    for address in raw {
        if address.len() <= 2048
            && let Some(origin) = peer_origin(address)
        {
            add_peer_origin(&mut urls, origin);
        }
    }
    match urls.first() {
        None => Err(Failure::NoAddress),
        Some(first) if !allow_lan && plain_lan(first) => Err(Failure::InsecureRoute),
        Some(_) => Ok(urls),
    }
}

fn check_replacement(saved: &[String], primary: &str) -> Result<(), Failure> {
    if plain_lan(primary) && saved.iter().any(|url| !plain_lan(url)) {
        return Err(Failure::InsecureRoute);
    }
    Ok(())
}

fn expired(stored: &Stored, now: i64) -> bool {
    stored.summary.status == Status::Expired || stored.summary.expires_at <= now
}

fn secret() -> Result<String, Failure> {
    random_token().map_err(|_| Failure::Storage)
}

async fn receive<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> Result<T, Failure> {
    let (body, _) = response(request).await?;
    Ok(body)
}

pub(super) async fn response<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> Result<(T, Option<i64>), Failure> {
    let mut response = crate::http::send(request)
        .await
        .map_err(|_| Failure::Unreachable)?;
    let status = response.status().as_u16();
    match status {
        200 | 201 | 400 | 401 | 403 => (),
        404 | 405 => return Err(Failure::Incompatible),
        _other => return Err(Failure::Unreachable),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unreachable)? {
        if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err(Failure::Incompatible);
        }
        bytes.extend_from_slice(&chunk);
    }
    if status >= 400 {
        let body = serde_json::from_slice::<Value>(&bytes).ok();
        return Err(
            match (status, body.as_ref().and_then(|v| v["code"].as_str())) {
                (401, Some("invalid_credential")) => Failure::Refused,
                (400, Some("invalid_scope")) | (403, Some("agents_off")) => Failure::NoPermission,
                _other => Failure::Unreachable,
            },
        );
    }
    let expires = response
        .headers()
        .get(LINK_EXPIRY)
        .and_then(|v| v.to_str().ok())
        .and_then(s1_protocol::model::parse_timestamp);
    let body = serde_json::from_slice(&bytes).map_err(|_| Failure::Incompatible)?;
    Ok((body, expires))
}

impl Peers {
    pub(super) fn client(&self, url: &str) -> &reqwest::Client {
        match network(url) {
            RouteNetwork::Lan
            | RouteNetwork::Loopback
            | RouteNetwork::Vpn
            | RouteNetwork::Tailnet => &self.local,
            RouteNetwork::Public | RouteNetwork::Ssh => &self.public,
        }
    }

    async fn probe(&self, url: &str, expected: Option<&str>) -> Result<Descriptor, Failure> {
        if peer_origin(url).as_deref() != Some(url) {
            return Err(Failure::NoAddress);
        }
        let desc: Descriptor = receive(self.client(url).get(format!("{url}{DESCRIPTOR}")).timeout(
            if network(url) == RouteNetwork::Loopback {
                Duration::from_secs(3)
            } else {
                Duration::from_secs(10)
            },
        ))
        .await
        .map_err(|error| match error {
            Failure::Refused => Failure::Unreachable,
            other => other,
        })?;
        if expected.is_some_and(|id| desc.environment_id != id) {
            return Err(Failure::WrongEnvironment);
        }
        if !desc.capabilities.peer_links
            || desc.protocol_version.major != s1_protocol::PROTOCOL_VERSION.major
        {
            return Err(Failure::Incompatible);
        }
        Ok(desc)
    }

    pub(super) async fn first(&self, link: &Summary) -> Result<(Descriptor, String), Failure> {
        let mut probes = stream::iter(link.urls.iter().cloned())
            .map(|url| async move {
                let descriptor = self.probe(&url, Some(&link.environment_id)).await?;
                Ok((descriptor, url))
            })
            .buffer_unordered(MAX_ADDRESSES);
        let mut error = Failure::Unreachable;
        while let Some(result) = probes.next().await {
            match result {
                Ok(route) => return Ok(route),
                Err(failure) if error == Failure::Unreachable => error = failure,
                Err(_) => (),
            }
        }
        Err(error)
    }

    async fn candidates(
        &self,
        urls: &[String],
        expected: Option<&str>,
    ) -> Result<(Descriptor, Vec<String>), Failure> {
        let checked = stream::iter(urls.iter().cloned())
            .map(|url| async move {
                let desc = self.probe(&url, expected).await;
                (url, desc)
            })
            .buffered(MAX_ADDRESSES)
            .collect::<Vec<_>>()
            .await;
        let mut matched: Option<Descriptor> = None;
        let mut origins = Vec::new();
        let mut error = Failure::Unreachable;
        for (url, result) in checked {
            match result {
                Ok(desc) => {
                    if matched
                        .as_ref()
                        .is_none_or(|peer| peer.environment_id == desc.environment_id)
                    {
                        origins.push(url);
                        matched.get_or_insert(desc);
                    }
                }
                Err(failure) if error == Failure::Unreachable => error = failure,
                Err(_) => (),
            }
        }
        Ok((matched.ok_or(error)?, origins))
    }

    async fn sign_in(
        &self,
        url: &str,
        name: &str,
        local: &str,
        input: Create,
    ) -> Result<oauth::Issued, Failure> {
        let client = self.client(url);
        let post = |path: &str| {
            client
                .post(format!("{url}{path}"))
                .timeout(Duration::from_secs(12))
        };
        let registered: oauth::Registered = receive(post(oauth::REGISTER).json(&oauth::Register {
            client_name: format!("s1code · {}", name.chars().take(60).collect::<String>()),
            redirect_uris: vec![oauth::REDIRECT.into()],
            software_id: oauth::SOFTWARE.into(),
            environment_id: Some(local.to_owned()),
        }))
        .await?;
        let verifier = secret()?;
        let state = secret()?;
        let resource = format!("{url}{MCP}");
        let reply: Value = receive(post(oauth::DECIDE).json(&oauth::Approval {
            authorization: oauth::Authorization {
                client_id: registered.client_id.clone(),
                code_challenge: dpop::digest(&verifier),
                code_challenge_method: "S256".into(),
                redirect_uri: oauth::REDIRECT.into(),
                resource: resource.clone(),
                response_type: "code".into(),
                state: state.clone(),
            },
            decision: oauth::Decision {
                tag: "pairing-code".into(),
                access: input.access,
                code: input.pairing_code,
            },
        }))
        .await?;
        let redirect = Url::parse(reply["redirectTo"].as_str().ok_or(Failure::Incompatible)?)
            .map_err(|_| Failure::Incompatible)?;
        let field = |name| {
            redirect
                .query_pairs()
                .find_map(|(k, v)| (k == name).then(|| v.into_owned()))
        };
        if redirect.as_str().split_once('?').map(|(base, _)| base) != Some(oauth::REDIRECT)
            || field("state") != Some(state)
        {
            return Err(Failure::Refused);
        }
        let issued: oauth::Issued = receive(post(oauth::TOKEN).form(&oauth::Exchange {
            grant_type: "authorization_code".into(),
            code: field("code").ok_or(Failure::Refused)?,
            client_id: registered.client_id,
            code_verifier: verifier,
            redirect_uri: oauth::REDIRECT.into(),
            resource,
        }))
        .await?;
        if issued.token_type != "Bearer"
            || issued.access_token.is_empty()
            || issued.expires_in <= 0
            || Grants::parse(&issued.scope) != Some(input.access.grants())
        {
            return Err(Failure::Incompatible);
        }
        Ok(issued)
    }

    pub(super) async fn create(
        &self,
        engine: &Engine,
        local: &str,
        input: Create,
    ) -> Result<Summary, Failure> {
        let raw = clean_urls(&input.urls, input.allow_lan)?;
        let expected = input.expected_environment_id.as_deref();
        let (peer, urls) = self.candidates(&raw, expected).await?;
        if peer.environment_id == local {
            return Err(Failure::SelfLink);
        }
        let id = &peer.environment_id;
        let _guard = engine.reserve_request(&format!("peer:{id}")).await;
        let previous = self.load(id)?;
        let now = engine.clock().now_ms();
        if let Some(stored) = &previous {
            check_replacement(&stored.summary.urls, &urls[0])?;
        }
        if let Some(current) = previous.as_ref().filter(|s| !expired(s, now)) {
            if input.keep_existing {
                return Err(Failure::AlreadyLinked);
            }
            if expected.is_none() && !current.summary.urls.contains(&urls[0]) {
                return Err(Failure::WrongEnvironment);
            }
        } else if previous.is_none() && self.stored()?.len() >= MAX_PEERS {
            return Err(Failure::Storage);
        }
        let access = input.access;
        let issued = self.sign_in(&urls[0], &engine.name(), local, input).await?;
        let summary = Summary {
            environment_id: peer.environment_id,
            grant_id: uuid::Uuid::new_v4().to_string(),
            label: peer.label,
            urls,
            access,
            status: Status::Reachable,
            linked_at: now,
            expires_at: now.saturating_add(issued.expires_in.saturating_mul(1000)),
            last_reached_at: Some(now),
            last_error: None,
        };
        let stored = Stored {
            summary,
            token: issued.access_token,
        };
        if let Err(failure) = self.save(&stored) {
            self.end(&stored).await;
            return Err(failure);
        }
        if let Some(previous) = previous {
            self.changes.send_replace(());
            self.end(&previous).await;
        }
        Ok(stored.summary)
    }

    pub(crate) async fn remove(
        &self,
        engine: &Engine,
        id: &str,
        expected: Option<&str>,
    ) -> Result<Removed, Failure> {
        let _guard = engine.reserve_request(&format!("peer:{id}")).await;
        let Some(previous) = self.load(id)? else {
            return Ok(Removed {
                changed: false,
                removed: false,
                ended_there: false,
            });
        };
        if expected.is_some_and(|id| id != previous.summary.grant_id) {
            return Ok(Removed {
                changed: true,
                removed: false,
                ended_there: false,
            });
        }
        std::fs::remove_file(self.path(id)?).map_err(|_| Failure::Storage)?;
        self.changes.send_replace(());
        let ended_there = self.end(&previous).await;
        Ok(Removed {
            changed: false,
            removed: true,
            ended_there,
        })
    }

    async fn end(&self, previous: &Stored) -> bool {
        let Ok((_, urls)) = self
            .candidates(
                &previous.summary.urls,
                Some(&previous.summary.environment_id),
            )
            .await
        else {
            return false;
        };
        for url in urls {
            let request = self
                .client(&url)
                .post(format!("{url}{}", oauth::REVOKE))
                .form(&oauth::Revoke {
                    token: previous.token.clone(),
                })
                .timeout(Duration::from_secs(5));
            if receive::<Value>(request).await.is_ok() {
                return true;
            }
        }
        false
    }

    async fn send(
        &self,
        stored: &mut Stored,
        body: &Value,
        limit: Option<&str>,
    ) -> Result<(Value, Option<i64>), Failure> {
        let identity = self.first(&stored.summary);
        let (descriptor, url) = if limit.is_some() {
            identity.await?
        } else {
            tokio::time::timeout(HEALTH_STEP, identity)
                .await
                .map_err(|_| Failure::Unreachable)??
        };
        let mut request = self
            .client(&url)
            .post(format!("{url}{MCP}"))
            .bearer_auth(&stored.token)
            .json(body);
        if let Some(limit) = limit {
            request = request.header(MODE_LIMIT, limit);
        } else {
            request = request.timeout(HEALTH_STEP);
        }
        let result = response(request).await?;
        stored.summary.label = descriptor.label;
        Ok(result)
    }

    pub(super) async fn remember(
        &self,
        engine: &Engine,
        mut stored: Stored,
        error: Option<Failure>,
    ) -> Result<Summary, Failure> {
        let id = &stored.summary.environment_id;
        let _guard = engine.reserve_request(&format!("peer:{id}")).await;
        let saved = self
            .load(id)?
            .filter(|saved| saved.token == stored.token)
            .ok_or(Failure::Refused)?;
        stored.summary.expires_at = stored.summary.expires_at.max(saved.summary.expires_at);
        if saved.summary.status == Status::Expired {
            return Ok(saved.summary);
        }
        stored.summary.last_reached_at = saved.summary.last_reached_at;
        stored.summary.status = match error {
            None => {
                let now = engine.clock().now_ms();
                if stored
                    .summary
                    .last_reached_at
                    .is_none_or(|last| now.saturating_sub(last) >= 60_000)
                    || saved.summary.status != Status::Reachable
                {
                    stored.summary.last_reached_at = Some(now);
                }
                Status::Reachable
            }
            Some(Failure::Refused) => Status::Expired,
            Some(_) => {
                stored.summary.label.clone_from(&saved.summary.label);
                Status::Unreachable
            }
        };
        stored.summary.last_error = error;
        if saved.summary != stored.summary {
            self.save(&stored)?;
        }
        Ok(stored.summary)
    }

    async fn check(&self, engine: &Engine, mut stored: Stored) -> Result<Summary, Failure> {
        if expired(&stored, engine.clock().now_ms()) {
            stored.summary.status = Status::Expired;
            return Ok(stored.summary);
        }
        let ping = json!({"jsonrpc":"2.0","id":"health","method":"ping"});
        let error = match self.send(&mut stored, &ping, None).await {
            Ok((value, expires)) if value["id"] == "health" && value["result"].is_object() => {
                if let Some(expiry) = expires {
                    stored.summary.expires_at = expiry;
                }
                None
            }
            Ok(_) => Some(Failure::Incompatible),
            Err(error) => Some(error),
        };
        self.remember(engine, stored, error).await
    }

    pub(crate) async fn list(&self, engine: &Engine) -> Result<Vec<Summary>, Failure> {
        let mut output = Vec::new();
        let mut probes = stream::iter(self.stored()?)
            .map(|stored| self.check(engine, stored))
            .buffered(8);
        while let Some(result) = probes.next().await {
            match result {
                Ok(link) => output.push(link),
                Err(Failure::Refused) => (),
                Err(error) => return Err(error),
            }
        }
        Ok(output)
    }

    pub(crate) async fn call(
        &self,
        engine: &Engine,
        id: &str,
        name: &str,
        arguments: Value,
        limit: &str,
        meta: Value,
    ) -> Result<Value, Failure> {
        let mut stored = self.load(id)?.ok_or(Failure::NoAddress)?;
        if expired(&stored, engine.clock().now_ms()) {
            return Err(Failure::Refused);
        }
        let input = json!({"jsonrpc":"2.0","id":"call","method":"tools/call","params":{"name":name,"arguments":arguments,"_meta":meta}});
        let result = self.send(&mut stored, &input, Some(limit)).await;
        if let Ok((_, Some(expiry))) = &result {
            stored.summary.expires_at = *expiry;
        }
        self.remember(engine, stored, result.as_ref().err().copied())
            .await?;
        let (reply, _) = result?;
        if reply["id"] != "call" || reply["jsonrpc"] != "2.0" {
            return Err(Failure::Incompatible);
        }
        Ok(reply["result"].clone())
    }
}

impl Peers {
    pub(super) async fn pair_client(
        &self,
        engine: &Engine,
        caller: Option<&Grants>,
        input: s1_protocol::peer::PairClient,
    ) -> Result<s1_protocol::peer::Pairing, Failure> {
        let id = &input.environment_id;
        let _guard = engine.reserve_request(&format!("peer:{id}")).await;
        let stored = self.load(id)?.ok_or(Failure::NoAddress)?;
        if stored.summary.access != Access::FullAccess || expired(&stored, engine.clock().now_ms())
        {
            return Err(Failure::Refused);
        }
        let (host, url) = self.first(&stored.summary).await?;
        let grants = caller.cloned().unwrap_or_else(Grants::standard);
        let scopes = if let Some(access) = input.for_link {
            if !host.capabilities.link_pairing_for_link {
                return Err(Failure::Incompatible);
            }
            if !access
                .grants()
                .scopes()
                .iter()
                .all(|scope| grants.contains(*scope))
            {
                return Err(Failure::Refused);
            }
            Vec::new()
        } else {
            grants.scopes().to_vec()
        };
        let request = oauth::PairRequest {
            link: input.for_link,
            scopes,
            client_label: input.client_label,
        };
        let issued: oauth::PairReply = receive(
            self.client(&url)
                .post(format!("{url}{PAIR_CLIENT}"))
                .bearer_auth(&stored.token)
                .json(&request)
                .timeout(Duration::from_secs(10)),
        )
        .await?;
        let expires_at =
            s1_protocol::model::parse_timestamp(&issued.expires_at).ok_or(Failure::Incompatible)?;
        if issued.credential.is_empty() || expires_at <= engine.clock().now_ms() {
            return Err(Failure::Refused);
        }
        Ok(s1_protocol::peer::Pairing {
            environment_id: id.clone(),
            urls: stored.summary.urls,
            code: issued.credential,
            expires_at,
        })
    }
}

impl Peers {
    pub(super) async fn read_thread(
        &self,
        engine: &Engine,
        input: &s1_protocol::peer::ThreadRead,
    ) -> Result<s1_protocol::peer::ThreadPage, Failure> {
        let mut stored = self
            .load(&input.environment_id)?
            .ok_or(Failure::NoAddress)?;
        if expired(&stored, engine.clock().now_ms()) {
            return Err(Failure::Refused);
        }
        let (peer, url) = self.first(&stored.summary).await?;
        if !peer.capabilities.linked_thread_read {
            return Err(Failure::Incompatible);
        }
        let request = self
            .client(&url)
            .post(format!("{url}{READ_THREAD}"))
            .bearer_auth(&stored.token)
            .json(input);
        let reply = response::<Result<s1_protocol::peer::ThreadPage, Failure>>(request).await;
        if let Ok((_, Some(expires))) = &reply {
            stored.summary.expires_at = *expires;
        }
        let current = self
            .remember(engine, stored, reply.as_ref().err().copied())
            .await?;
        if current.status == Status::Expired {
            return Err(Failure::Refused);
        }
        let (page, _) = reply?;
        let page = page?;
        if page.environment_id != input.environment_id || page.thread_id != input.thread_id {
            return Err(Failure::WrongEnvironment);
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent::launcher::Launcher, remote::json as reply, store::Store};
    use s1_provider::{AgentRegistry, Env};

    #[test]
    fn a_legacy_link_request_cannot_opt_in_to_sending_secrets_over_the_lan() {
        let input: Create = serde_json::from_value(json!({
            "urls": ["http://192.168.1.5:4444"],
            "pairing_code": "unused",
            "access": "read-only"
        }))
        .unwrap();
        assert_eq!(
            clean_urls(&input.urls, input.allow_lan),
            Err(Failure::InsecureRoute)
        );
    }

    #[test]
    fn peers_use_private_lan_only_in_the_absence_of_a_protected_route() {
        let lan = "http://192.168.1.7:4444".to_owned();
        let tls = "https://machine.invalid".to_owned();
        let vpn = "http://100.66.0.1:1234".to_owned();
        assert_eq!(
            clean_urls(std::slice::from_ref(&lan), true).unwrap(),
            std::slice::from_ref(&lan)
        );
        for safe in [tls, vpn] {
            let addresses = vec![lan.clone(), safe.clone(), lan.clone()];
            assert_eq!(
                check_replacement(std::slice::from_ref(&safe), &lan),
                Err(Failure::InsecureRoute)
            );
            assert!(check_replacement(std::slice::from_ref(&lan), &safe).is_ok());
            assert_eq!(clean_urls(&addresses, false).unwrap(), [safe]);
        }
        assert_eq!(
            clean_urls(&["http://192.169.1.7".into()], true),
            Err(Failure::NoAddress)
        );
    }

    #[tokio::test]
    async fn a_slow_identity_check_does_not_consume_the_authenticated_ping_budget() {
        let root = tempfile::tempdir().unwrap();
        let engine = Engine::new(
            Arc::new(Store::open_in_memory().unwrap()),
            Arc::new(Launcher::new(AgentRegistry::empty(), Env::new())),
            "test",
        );
        let peers = Peers::new(root.path()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        peers
            .save(&Stored {
                summary: Summary {
                    environment_id: id.clone(),
                    grant_id: String::new(),
                    label: "Previous".into(),
                    urls: vec![format!("http://{}", listener.local_addr().unwrap())],
                    access: Access::ReadOnly,
                    status: Status::Reachable,
                    linked_at: 0,
                    expires_at: i64::MAX,
                    last_reached_at: None,
                    last_error: None,
                },
                token: "fixture".into(),
            })
            .unwrap();
        let serving = tokio::spawn(async move {
            let handler = service_fn(move |request: Request<Incoming>| {
                let environment_id = id.clone();
                async move {
                    let read = request.method() == Method::GET;
                    request.into_body().collect().await.unwrap();
                    tokio::time::pause();
                    tokio::time::advance(Duration::from_secs(2)).await;
                    tokio::time::resume();
                    if read {
                        reply(Descriptor {
                            closed: false,
                            capabilities: CAPABILITIES,
                            environment_id,
                            label: "Verified".into(),
                            protocol_version: s1_protocol::PROTOCOL_VERSION,
                            server_version: None,
                            direct_endpoints: vec![],
                            ssh_targets: vec![],
                        })
                    } else {
                        reply(json!({"jsonrpc":"2.0","id":"health","result":{}}))
                    }
                }
            });
            let (socket, _) = listener.accept().await.unwrap();
            http1::Builder::new()
                .serve_connection(TokioIo::new(socket), handler)
                .await
                .unwrap();
        });
        let result = peers.list(&engine).await.unwrap();
        serving.abort();
        assert_eq!(result[0].status, Status::Reachable);
        assert_eq!(result[0].label, "Verified");
    }
}
