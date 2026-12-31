mod grants;
mod waiting;

use super::{
    account::{Account, Storage, secure_origin},
    *,
};
pub(super) use grants::forget;
use s1_protocol::connect::{Endpoint, Link, ListedEnvironment, PROVISIONING_LIMIT};
use s1_transport::ConnectTransport;
use serde_json::{Value, json};
pub(super) use waiting::asking;

fn endpoint_failure(body: &Value) -> Failure {
    match body["endpointFailure"].as_str() {
        Some("tunnel_down") => Failure::TunnelDown,
        Some("origin_unreachable") => Failure::OriginUnreachable,
        Some("dns") => Failure::Dns,
        Some("tls") => Failure::Tls,
        Some("timeout") => Failure::Timeout,
        Some("refused") => Failure::Refused,
        Some("invalid_response") => Failure::InvalidResponse,
        Some("unknown") => Failure::Unknown,
        None if body["offlineReason"] == "tunnel_released" => Failure::TunnelNotEnabled,
        None => Failure::EndpointUnavailable,
        Some(_unknown) => Failure::InvalidResponse,
    }
}

fn failure(status: u16, body: &Value) -> Failure {
    match body["code"].as_str() {
        Some("environment_connect_not_authorized") => match body["reason"].as_str() {
            Some("environment_link_not_found") => Failure::NotLinked,
            Some("managed_endpoint_allocation_not_ready") => Failure::TunnelPending,
            Some("managed_endpoint_allocation_not_found" | "endpoint_provider_not_managed") => {
                Failure::TunnelNotEnabled
            }
            _reason => Failure::Permission,
        },
        Some("host_request_invalid") if body["reason"] == "key_mismatch" => {
            Failure::IdentityMismatch
        }
        Some(
            "host_request_invalid"
            | "host_request_conflict"
            | "host_request_not_found"
            | "host_request_rate_limited",
        ) => Failure::RelayError,
        Some("environment_endpoint_unavailable") => endpoint_failure(body),
        Some("environment_endpoint_timed_out") => Failure::Timeout,
        Some("environment_link_limit_exceeded") => Failure::TunnelLimit,
        Some("auth_invalid") if body["dpopFailureReason"] == "time_window" => Failure::ClockSkew,
        Some("auth_invalid") => Failure::Authentication,
        _code => match status {
            401 => Failure::Authentication,
            403 => Failure::Permission,
            404 => Failure::NotLinked,
            504 => Failure::Timeout,
            _status => Failure::RelayError,
        },
    }
}

async fn request<T: serde::de::DeserializeOwned>(
    method: &str,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    limit: Duration,
) -> Result<T, Failure> {
    let (status, data) = fetch(&http()?, method, url, headers, body, limit).await?;
    decode(status, &data)
}

fn decode<T: serde::de::DeserializeOwned>(status: u16, data: &[u8]) -> Result<T, Failure> {
    if !(200..300).contains(&status) {
        return Err(failure(
            status,
            &serde_json::from_slice(data).unwrap_or(Value::Null),
        ));
    }
    serde_json::from_slice(data).map_err(|_| Failure::InvalidResponse)
}

fn json_body(value: Value) -> Result<Vec<u8>, Failure> {
    serde_json::to_vec(&value).map_err(|_| Failure::InvalidResponse)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReportedHost {
    environment_id: String,
    label: String,
    orchestration_protocol_version: Option<u16>,
}

pub struct Discovery {
    account: Account,
    pub environments: Vec<ListedEnvironment>,
    pub catalog: Catalog,
}

impl Account {
    pub(super) async fn account_request<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> Result<T, Failure> {
        self.account_request_within(HTTP_LIMIT, method, path, body)
            .await
    }

    async fn account_request_within<T: serde::de::DeserializeOwned>(
        &self,
        limit: Duration,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> Result<T, Failure> {
        request(
            method,
            format!("{}{path}", self.config.relay),
            vec![
                ("authorization".into(), format!("Bearer {}", self.bearer())),
                ("content-type".into(), "application/json".into()),
            ],
            body,
            limit,
        )
        .await
    }

    pub async fn environments(&self) -> Result<Vec<ListedEnvironment>, Failure> {
        #[derive(Deserialize)]
        struct Listing {
            environments: Vec<ListedEnvironment>,
        }
        let list: Listing = self
            .account_request("GET", "/v1/environments", vec![])
            .await?;
        for e in &list.environments {
            Uuid::parse_str(&e.environment_id).map_err(|_| Failure::InvalidResponse)?;
            secure_origin(&e.endpoint.http_base_url)?;
        }
        Ok(list.environments)
    }
    pub async fn listing(self) -> Result<Discovery, Failure> {
        let environments = self.environments().await?;
        let catalog = load_report().await?;
        if catalog.invalid {
            return Err(Failure::Storage);
        }
        self.require_current().await?;
        Ok(Discovery {
            account: self,
            environments,
            catalog,
        })
    }
}

pub enum DiscoveryUpdate {
    Saved,
    Online {
        environment_id: String,
        revision: u64,
    },
}

impl Discovery {
    pub async fn adopt_compatible(&mut self, primary: Option<&str>) -> Result<(), Failure> {
        self.adopt_when_ready(primary, |_| ()).await
    }

    pub async fn adopt_when_ready(
        &mut self,
        primary: Option<&str>,
        mut changed: impl FnMut(DiscoveryUpdate),
    ) -> Result<(), Failure> {
        let mut checks = FuturesUnordered::new();
        for env in &mut self.environments {
            if env.endpoint.provider_kind != "cloudflare_tunnel" {
                continue;
            }
            let current = self
                .catalog
                .entries
                .iter()
                .find(|e| e.id == env.environment_id);
            let local = primary == Some(env.environment_id.as_str());
            let removed = self.catalog.removed.contains_key(&env.environment_id);
            let account = &self.account;
            checks.push(async move {
                let origin = secure_origin(&env.endpoint.http_base_url)?;
                let online = match account
                    .status(&env.environment_id, Some(&env.endpoint))
                    .await
                {
                    Ok(status) => {
                        if let Some(reported) = status {
                            env.label = reported.label;
                        }
                        true
                    }
                    Err(
                        Failure::IdentityMismatch
                        | Failure::Unsupported
                        | Failure::ClientUpdateRequired
                        | Failure::InvalidResponse,
                    ) => return Ok(None),
                    Err(Failure::Storage) => return Err(Failure::Storage),
                    Err(_unavailable) => false,
                };
                if local || removed {
                    return Ok(None);
                }
                let Some(saved) = current else {
                    account.adopt(env, origin).await?;
                    return Ok(Some(DiscoveryUpdate::Saved));
                };
                let missing = saved.over_relay(account.transport(), &origin)?.is_some();
                if missing && account.join(&saved.id, &origin).await? {
                    return Ok(Some(DiscoveryUpdate::Saved));
                }
                Ok::<_, Failure>((online && saved.uses_relay(account, &origin)).then(|| {
                    DiscoveryUpdate::Online {
                        environment_id: saved.id.clone(),
                        revision: saved.connection_revision(),
                    }
                }))
            });
        }
        while let Some(result) = checks.next().await {
            if let Some(update) = result? {
                self.account.require_current().await?;
                changed(update);
            }
        }
        self.account.require_current().await
    }
}

impl Saved {
    fn over_relay(
        &self,
        transport: ConnectTransport,
        origin: &str,
    ) -> Result<Option<Self>, Failure> {
        let known = self
            .routes
            .iter()
            .any(|route| route.connect && route.origin == origin)
            && self
                .credential_at(origin)
                .is_some_and(|credential| credential.connect.is_some());
        if known || self.preferences.connect_declined {
            return Ok(None);
        }
        let mut next = self.clone();
        next.routes.retain(|route| route.origin != origin);
        next.routes.push(Route {
            connect: true,
            learned: false,
            credential_origin: Some(origin.into()),
            link: None,
            id: origin.into(),
            origin: origin.into(),
            network: network(origin),
        });
        if next.paired_origin == origin {
            next.credential = unused(transport, origin);
        } else {
            next.alternates
                .insert(origin.into(), unused(transport, origin));
        }
        let replaced = |route: &&Route| route.connect && route.origin != origin;
        for old in self.routes.iter().filter(replaced) {
            next.apply(&CatalogEdit::RemoveRoute(old.id.clone()))
                .map_err(|_| Failure::Storage)?;
        }
        next.preferences.connect_declined = false;
        arrange(&mut next.routes, &next.preferences.route_order);
        Ok(Some(next))
    }

    fn uses_relay(&self, account: &Account, origin: &str) -> bool {
        self.preferences.enabled
            && self
                .routes
                .iter()
                .filter(|route| route.connect && route.origin == origin)
                .filter_map(|route| self.credential_for(route)?.connect.as_ref())
                .any(|transport| transport.belongs_to(&account.config.relay, &account.generation))
    }
}

fn unused(transport: ConnectTransport, origin: &str) -> Credential {
    Credential {
        connect: Some(transport),
        proof_expires_at: Some(0),
        token: String::new(),
        issuing_network: Some(network(origin)),
    }
}

impl Account {
    pub(super) async fn adopt(
        &self,
        env: &ListedEnvironment,
        origin: String,
    ) -> Result<(), Failure> {
        let mut row = Saved {
            connection_revision: None,
            revision: 0,
            preferences: Default::default(),
            server_version: None,
            ssh_targets: vec![],
            id: env.environment_id.clone(),
            label: env.label.clone(),
            paired_origin: origin.clone(),
            routes: vec![],
            alternates: Default::default(),
            credential: unused(self.transport(), &origin),
        };
        row.routes = routes(&row, &[], &origin);
        catalog::save(None, &mut row, None).await?;
        Ok(())
    }

    pub(super) async fn join(&self, id: &str, origin: &str) -> Result<bool, Failure> {
        loop {
            let Some(saved) = load().await?.into_iter().find(|saved| saved.id == id) else {
                return Ok(false);
            };
            let Some(mut next) = saved.over_relay(self.transport(), origin)? else {
                return Ok(false);
            };
            let live = saved.preferences.enabled;
            let connection = live.then(|| saved.connection_revision());
            if catalog::save(Some(saved.revision()), &mut next, connection).await? {
                return Ok(true);
            }
        }
    }

    pub async fn challenge(&self) -> Result<s1_protocol::connect::LinkChallenge, Failure> {
        #[derive(Deserialize)]
        struct Challenge {
            challenge: String,
        }
        let c: Challenge = self
            .account_request(
                "POST",
                "/v1/client/environment-link-challenges",
                json_body(json!({"managedTunnelsEnabled":true}))?,
            )
            .await?;
        Ok(s1_protocol::connect::LinkChallenge {
            relay: self.config.relay.clone(),
            challenge: c.challenge,
        })
    }
    pub async fn register(&self, proof: &str) -> Result<Link, Failure> {
        let link: Link = self
            .account_request_within(
                PROVISIONING_LIMIT,
                "POST",
                "/v1/client/environment-links",
                json_body(json!({"managedTunnelsEnabled":true,"proof":proof}))?,
            )
            .await?;
        if secure_origin(&link.relay_issuer)? != self.config.relay {
            return Err(Failure::IdentityMismatch);
        }
        Ok(link)
    }
    pub async fn remove_link(&self, id: &str) -> Result<bool, Failure> {
        #[derive(Deserialize)]
        struct Removal {
            ok: bool,
        }
        let id = Uuid::parse_str(id).map_err(|_| Failure::InvalidLink)?;
        let path = format!("/v1/client/environment-links/{id}");
        let removal: Removal = self.account_request("DELETE", &path, vec![]).await?;
        Ok(removal.ok)
    }

    async fn status(
        &self,
        id: &str,
        expected: Option<&Endpoint>,
    ) -> Result<Option<ReportedHost>, Failure> {
        let status: Value = self.status_response(id).await?;
        if let Some(registered) = expected {
            let endpoint = &status["endpoint"];
            if endpoint["httpBaseUrl"] != registered.http_base_url
                || endpoint["wsBaseUrl"] != registered.ws_base_url
                || endpoint["providerKind"] != registered.provider_kind
            {
                return Err(Failure::IdentityMismatch);
            }
        }
        read_status(status, id, PROTOCOL_VERSION.major)
    }

    pub async fn check(&self, id: &str) -> Result<(), Failure> {
        self.status(id, None).await.map(|_| ())
    }

    fn transport(&self) -> ConnectTransport {
        ConnectTransport {
            relay: self.config.relay.clone(),
            account_generation: self.generation.clone(),
        }
    }

    async fn mint(&self, id: &str) -> Result<(String, String), Failure> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Mint {
            environment_id: String,
            endpoint: Endpoint,
            credential: String,
        }
        let mint: Mint = self.mint_response(id).await?;
        if mint.environment_id != id || mint.endpoint.provider_kind != "cloudflare_tunnel" {
            return Err(Failure::IdentityMismatch);
        }
        Ok((
            secure_origin(&mint.endpoint.http_base_url)?,
            mint.credential,
        ))
    }

    pub async fn connect(&self, id: &str, label: String, ask: bool) -> Result<Saved, Failure> {
        introduce(&label);
        waiting::ask(id, ask);
        let (origin, issued) = self.issue(id).await?;
        let descriptor = descriptor(&http()?, &origin).await?;
        if descriptor.environment_id != id {
            return Err(Failure::IdentityMismatch);
        }
        check_pairing_major(PROTOCOL_VERSION.major, descriptor.protocol_version.major)?;
        Ok(saved(descriptor, origin, issued))
    }

    async fn issue(&self, id: &str) -> Result<(String, Credential), Failure> {
        let mut known = waiting::held(self, id);
        loop {
            let retry = known.is_some();
            let grant = match known.take() {
                Some(grant) => grant,
                None => {
                    let (origin, code) = self.mint(id).await?;
                    waiting::Grant { origin, code }
                }
            };
            let mut request = remote::Exchange::bootstrap(grant.code.clone(), String::new());
            request.client_label = device_name();
            request.ask = waiting::asking(id);
            let issued = exchange(&grant.origin, request, Some(self.transport()), true).await;
            waiting::settle(self, id, &grant, issued.as_ref().err().copied());
            match issued {
                Err(Failure::Authentication) if retry => (),
                issued => return issued.map(|credential| (grant.origin, credential)),
            }
        }
    }

    pub(super) async fn reissue(&self, id: &str, issuer: &str) -> Result<Credential, Failure> {
        let (origin, credential) = self.issue(id).await?;
        if origin != issuer {
            return Err(Failure::IdentityMismatch);
        }
        Ok(credential)
    }
}

pub fn request_access(id: &str) {
    waiting::ask(id, true);
}

fn read_status(status: Value, id: &str, major: u16) -> Result<Option<ReportedHost>, Failure> {
    if status["environmentId"] != id {
        return Err(Failure::IdentityMismatch);
    }
    match status["status"].as_str() {
        Some("online") if status["descriptor"].is_null() => Ok(None),
        Some("online") => {
            let host: ReportedHost = serde_json::from_value(status["descriptor"].clone())
                .map_err(|_| Failure::InvalidResponse)?;
            if host.environment_id != id {
                return Err(Failure::IdentityMismatch);
            }
            super::check_pairing_major(major, host.orchestration_protocol_version.unwrap_or(1))?;
            Ok(Some(host))
        }
        Some("offline") => Err(endpoint_failure(&status)),
        _other => Err(Failure::InvalidResponse),
    }
}

pub(super) async fn owner(transport: &ConnectTransport) -> Result<Account, Failure> {
    let storage = Storage::local()?;
    let current = storage.read().await?.ok_or(Failure::Authentication)?;
    if !transport.belongs_to(&current.config.relay, &current.generation) {
        return Err(Failure::Authentication);
    }
    Ok(current)
}

pub(super) async fn probe(
    client: &Http,
    origin: &str,
    transport: Option<&ConnectTransport>,
    id: &str,
) -> Result<Descriptor, Failure> {
    let result = bounded(descriptor(client, origin), Duration::from_millis(2500)).await;
    match (result, transport) {
        (Err(original), Some(transport)) => {
            let account = Storage::local()?.active().await?;
            if !transport.belongs_to(&account.config.relay, &account.generation) {
                return Err(Failure::Authentication);
            }
            account.check(id).await?;
            Err(original)
        }
        (other, _) => other,
    }
}

impl Saved {
    pub(super) fn remove_relay_routes(&mut self) -> Result<bool, Failure> {
        let ids: Vec<_> = self
            .routes
            .iter()
            .filter(|route| route.connect)
            .map(|r| r.id.clone())
            .collect();
        for id in ids {
            match self.apply(&CatalogEdit::RemoveRoute(id)) {
                Ok(()) => (),
                Err(EditFailure::LastRoute) => return Ok(false),
                Err(_) => return Err(Failure::Storage),
            }
        }
        self.preferences.connect_declined = false;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_keeps_an_older_machine_eligible_for_paired_maintenance() {
        let status = |daemon| {
            json!({
                "status": "online",
                "environmentId": "test",
                "descriptor": {
                    "environmentId": "test",
                    "label": "Host",
                    "orchestrationProtocolVersion": daemon,
                },
            })
        };
        assert_eq!(
            read_status(status(1), "test", 2).unwrap().unwrap().label,
            "Host"
        );
        assert!(matches!(
            read_status(status(3), "test", 2),
            Err(Failure::ClientUpdateRequired)
        ));
        assert!(matches!(
            read_status(status(1), "other", 2),
            Err(Failure::IdentityMismatch)
        ));
    }

    #[test]
    fn a_full_account_is_reported_as_the_tunnel_limit() {
        let body = json!({"code":"environment_link_limit_exceeded","maxTunnels":10,"traceId":"t"});
        assert_eq!(failure(403, &body), Failure::TunnelLimit);
        assert_eq!(failure(403, &json!({})), Failure::Permission);
    }
}
