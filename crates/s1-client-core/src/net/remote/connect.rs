use super::{
    account::{Account, Storage, secure_origin},
    *,
};
use s1_protocol::connect::{Endpoint, Link, ListedEnvironment};
use s1_transport::ConnectTransport;
use serde_json::{Value, json};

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
) -> Result<T, Failure> {
    let (status, data) = fetch(&http()?, method, url, headers, body, HTTP_LIMIT).await?;
    if !(200..300).contains(&status) {
        return Err(failure(
            status,
            &serde_json::from_slice(&data).unwrap_or(Value::Null),
        ));
    }
    serde_json::from_slice(&data).map_err(|_| Failure::InvalidResponse)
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
        request(
            method,
            format!("{}{path}", self.config.relay),
            vec![
                ("authorization".into(), format!("Bearer {}", self.bearer())),
                ("content-type".into(), "application/json".into()),
            ],
            body,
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

impl Discovery {
    pub async fn adopt_compatible(&mut self, primary: Option<&str>) -> Result<(), Failure> {
        let mut checks = FuturesUnordered::new();
        for env in &mut self.environments {
            if env.endpoint.provider_kind != "cloudflare_tunnel" {
                continue;
            }
            let saved = primary == Some(env.environment_id.as_str())
                || self
                    .catalog
                    .entries
                    .iter()
                    .any(|e| e.id == env.environment_id);
            let removed = self.catalog.removed.contains_key(&env.environment_id);
            let account = &self.account;
            checks.push(async move {
                let origin = secure_origin(&env.endpoint.http_base_url)?;
                match account.status(&env.environment_id).await {
                    Ok(Some(reported)) => env.label = reported.label,
                    Ok(None) => (),
                    Err(
                        Failure::IdentityMismatch
                        | Failure::Unsupported
                        | Failure::ClientUpdateRequired
                        | Failure::InvalidResponse,
                    ) => return Ok(()),
                    Err(Failure::Storage) => return Err(Failure::Storage),
                    Err(_unavailable) => (),
                }
                if !saved && !removed {
                    account.adopt(env, origin).await?;
                }
                Ok::<_, Failure>(())
            });
        }
        while let Some(result) = checks.next().await {
            result?;
        }
        Ok(())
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
            credential: Credential {
                connect: Some(self.transport()),
                proof_expires_at: Some(0),
                token: String::new(),
                issuing_network: Some(network(&origin)),
            },
        };
        row.routes = routes(&row, &[], &origin);
        catalog::save(None, &mut row, None).await?;
        Ok(())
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
            .account_request(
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
    pub async fn remove_link(&self, id: &str, expected_user: Option<&str>) -> Result<(), Failure> {
        let id = Uuid::parse_str(id).map_err(|_| Failure::InvalidLink)?;
        let mut path = format!("/v1/client/environment-links/{id}");
        if let Some(user) = expected_user {
            let query = serde_urlencoded::to_string([("cloudUserId", user)])
                .map_err(|_| Failure::InvalidLink)?;
            path.push('?');
            path.push_str(&query);
        }
        let _: Value = self.account_request("DELETE", &path, vec![]).await?;
        Ok(())
    }

    async fn authorized<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
        op: &str,
    ) -> Result<T, Failure> {
        let id = Uuid::parse_str(id).map_err(|_| Failure::InvalidLink)?;
        let relay = &self.config.relay;
        let url = format!("{relay}/v1/client/dpop-token");
        let client = if cfg!(target_arch = "wasm32") {
            "s1-web"
        } else {
            "s1-native"
        };
        let scope = format!("environment:{op}");
        let data = serde_urlencoded::to_string([
            ("grant_type", remote::EXCHANGE),
            ("subject_token", self.bearer()),
            ("subject_token_type", remote::ACCESS_TOKEN),
            ("requested_token_type", remote::ACCESS_TOKEN),
            ("resource", relay),
            ("scope", &scope),
            ("client_id", client),
        ])
        .map_err(|_| Failure::InvalidResponse)?;
        let proof = proof::sign("POST", &url, None).await?;
        let token: SessionToken = request(
            "POST",
            url,
            vec![
                (
                    "content-type".into(),
                    "application/x-www-form-urlencoded".into(),
                ),
                ("dpop".into(), proof),
            ],
            data.into_bytes(),
        )
        .await?;
        if token.token_type != remote::TokenType::Dpop
            || token.issued_token_type != remote::ACCESS_TOKEN
            || token.scope != scope
            || token.expires_in <= 0
        {
            return Err(Failure::InvalidResponse);
        }
        let body = if op == "connect" {
            json_body(serde_json::json!({ "clientKeyThumbprint": proof::thumbprint().await? }))?
        } else {
            b"{}".to_vec()
        };
        let url = format!("{relay}/v1/environments/{id}/{op}");
        let proof = proof::sign("POST", &url, Some(&token.access_token)).await?;
        request(
            "POST",
            url,
            vec![
                ("dpop".into(), proof),
                (
                    "authorization".into(),
                    format!("DPoP {}", token.access_token),
                ),
                ("content-type".into(), "application/json".into()),
            ],
            body,
        )
        .await
    }

    async fn status(&self, id: &str) -> Result<Option<ReportedHost>, Failure> {
        let status: Value = self.authorized(id, "status").await?;
        read_status(status, id, PROTOCOL_VERSION.major)
    }

    pub async fn check(&self, id: &str) -> Result<(), Failure> {
        self.status(id).await.map(|_| ())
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
        let mint: Mint = self.authorized(id, "connect").await?;
        if mint.environment_id != id || mint.endpoint.provider_kind != "cloudflare_tunnel" {
            return Err(Failure::IdentityMismatch);
        }
        Ok((
            secure_origin(&mint.endpoint.http_base_url)?,
            mint.credential,
        ))
    }

    pub async fn connect(&self, id: &str, label: String) -> Result<Saved, Failure> {
        let (origin, code) = self.mint(id).await?;
        let descriptor = descriptor(&http()?, &origin).await?;
        if descriptor.environment_id != id {
            return Err(Failure::IdentityMismatch);
        }
        let invitation = Invitation {
            descriptor,
            origin,
            code,
            link: None,
        };
        redeem(invitation, label, Some(self.transport())).await
    }

    pub(super) async fn reissue(&self, id: &str, issuer: &str) -> Result<Credential, Failure> {
        let (origin, code) = self.mint(id).await?;
        if origin != issuer {
            return Err(Failure::IdentityMismatch);
        }
        exchange(
            &origin,
            code,
            "S1 Connect".into(),
            Some(self.transport()),
            true,
        )
        .await
    }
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
