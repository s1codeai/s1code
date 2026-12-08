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
        Some("environment_link_limit_exceeded") => Failure::Permission,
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
    let (status, data) = fetch(&http()?, method, url, headers, body).await?;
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

    pub async fn check(&self, id: &str) -> Result<(), Failure> {
        let status: Value = self.authorized(id, "status").await?;
        if status["environmentId"] != id {
            return Err(Failure::IdentityMismatch);
        }
        match status["status"].as_str() {
            Some("online") => Ok(()),
            Some("offline") => Err(endpoint_failure(&status)),
            _other => Err(Failure::InvalidResponse),
        }
    }

    pub async fn connect(&self, id: &str, label: String) -> Result<Saved, Failure> {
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
        let origin = secure_origin(&mint.endpoint.http_base_url)?;
        let descriptor = descriptor(&http()?, &origin).await?;
        if descriptor.environment_id != id {
            return Err(Failure::IdentityMismatch);
        }
        let transport = ConnectTransport {
            relay: self.config.relay.clone(),
            account_generation: self.generation.clone(),
        };
        super::redeem(
            Invitation {
                descriptor,
                origin,
                code: mint.credential,
            },
            label,
            Some(transport),
        )
        .await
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

pub(super) async fn clear_session_tokens(generation: &str) -> Result<(), Failure> {
    loop {
        let report = load_report().await?;
        let mut conflict = false;
        for entry in report.entries {
            let mut next = entry.clone();
            let mut changed = false;
            for credential in
                std::iter::once(&mut next.credential).chain(next.alternates.values_mut())
            {
                if !credential.token.is_empty()
                    && credential
                        .connect
                        .as_ref()
                        .is_some_and(|c| c.account_generation == generation)
                {
                    credential.token.clear();
                    credential.proof_expires_at = Some(0);
                    changed = true;
                }
            }
            if changed && !catalog::persist(Some(&entry), &mut next).await? {
                conflict = true;
            }
        }
        if !conflict {
            return if report.invalid {
                Err(Failure::Storage)
            } else {
                Ok(())
            };
        }
    }
}
