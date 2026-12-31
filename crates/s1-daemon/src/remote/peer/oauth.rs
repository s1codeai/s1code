use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

use super::{Access, AuthError, Engine, Origin, Reply, dpop, random_token};
use crate::sync::LockExt;

pub(super) const REGISTER: &str = "/oauth/mcp/register";
pub(super) const DECIDE: &str = "/oauth/mcp/decision";
pub(super) const TOKEN: &str = "/oauth/mcp/token";
pub(super) const REVOKE: &str = "/oauth/mcp/revoke";
pub(super) const REDIRECT: &str = "http://127.0.0.1/s1code-peer-link";
pub(super) const SOFTWARE: &str = "s1code-peer-link";
const MAX_PENDING: usize = 256;
const APPROVAL_MS: i64 = 60_000;

#[derive(Default)]
pub(super) struct Authorizations(Mutex<HashMap<String, Registration>>);

struct Registration {
    name: String,
    machine: Option<String>,
    expires: i64,
    decision: Option<Approved>,
}

struct Approved {
    challenge: String,
    code: String,
    resource: String,
    access: Access,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Register {
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub software_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Registered {
    pub client_id: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Authorization {
    pub client_id: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub redirect_uri: String,
    pub resource: String,
    pub response_type: String,
    pub state: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Decision {
    #[serde(rename = "_tag")]
    pub tag: String,
    pub code: String,
    pub access: Access,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Approval {
    pub authorization: Authorization,
    pub decision: Decision,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Exchange {
    pub grant_type: String,
    pub code: String,
    pub client_id: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub resource: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Issued {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: i64,
    pub scope: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Revoke {
    pub token: String,
}

pub(in crate::remote) fn pairing_digest(access: Access, code: &str) -> String {
    format!("peer-code:{}:{}", access.as_str(), dpop::digest(code))
}

fn authorization_digest(code: &str) -> String {
    format!("peer-authorization:{}", dpop::digest(code))
}

fn session_digest(token: &str) -> String {
    format!("peer-session:{}", dpop::digest(token))
}

impl Authorizations {
    pub(super) fn register(&self, input: Register, now: i64) -> Result<Reply, AuthError> {
        if input.redirect_uris != [REDIRECT]
            || input.software_id != SOFTWARE
            || input.client_name.trim().is_empty()
            || input.client_name.len() > 256
            || input.client_name.chars().any(char::is_control)
            || input
                .environment_id
                .as_ref()
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_err())
        {
            return Err(AuthError::Request);
        }
        let mut clients = self.0.locked();
        clients.retain(|_, entry| entry.expires > now);
        if clients.len() >= MAX_PENDING {
            return Err(AuthError::Unavailable);
        }
        let id = random_token()?;
        clients.insert(
            id.clone(),
            Registration {
                name: input.client_name,
                machine: input.environment_id,
                expires: now + APPROVAL_MS,
                decision: None,
            },
        );
        let mut response = super::json(Registered { client_id: id })?;
        *response.status_mut() = http::StatusCode::CREATED;
        Ok(response)
    }

    pub(super) fn decide(
        &self,
        engine: &Engine,
        input: Approval,
        resource: &str,
        now: i64,
    ) -> Result<Reply, AuthError> {
        let Approval {
            authorization,
            decision,
        } = input;
        if authorization.redirect_uri != REDIRECT
            || authorization.resource != resource
            || authorization.code_challenge_method != "S256"
            || authorization.response_type != "code"
            || authorization.code_challenge.len() != 43
            || authorization.state.is_empty()
            || authorization.state.len() > 256
            || decision.tag != "pairing-code"
        {
            return Err(AuthError::Request);
        }
        let mut clients = self.0.locked();
        let registration = clients
            .get_mut(&authorization.client_id)
            .filter(|r| r.expires > now && r.decision.is_none())
            .ok_or(AuthError::Invalid)?;
        let code = random_token()?;
        let digest = authorization_digest(&code);
        let pairing = decision
            .code
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>()
            .to_ascii_uppercase();
        let expires = now + APPROVAL_MS;
        engine.store().approve_peer(
            &pairing_digest(decision.access, &pairing),
            &dpop::digest(pairing),
            &digest,
            now,
            expires,
            &decision.access.grants(),
        )?;
        registration.expires = expires;
        registration.decision = Some(Approved {
            challenge: authorization.code_challenge,
            resource: authorization.resource,
            access: decision.access,
            code: digest,
        });
        let mut redirect = Url::parse(REDIRECT).map_err(|_| AuthError::Unavailable)?;
        redirect
            .query_pairs_mut()
            .append_pair("code", &code)
            .append_pair("state", &authorization.state);
        super::json(json!({"redirectTo":redirect.as_str()}))
    }

    pub(super) fn exchange(
        &self,
        engine: &Engine,
        input: Exchange,
        resource: &str,
        now: i64,
    ) -> Result<Reply, AuthError> {
        if input.grant_type != "authorization_code"
            || input.redirect_uri != REDIRECT
            || input.resource != resource
            || !(43..=128).contains(&input.code_verifier.len())
        {
            return Err(AuthError::Request);
        }
        let mut clients = self.0.locked();
        let registration = clients
            .get(&input.client_id)
            .filter(|r| r.expires > now)
            .ok_or(AuthError::Invalid)?;
        let approved = registration.decision.as_ref().ok_or(AuthError::Invalid)?;
        if approved.resource != resource
            || approved.challenge != dpop::digest(&input.code_verifier)
            || approved.code != authorization_digest(&input.code)
        {
            return Err(AuthError::Invalid);
        }
        let token = format!("{}.{}", approved.access.as_str(), random_token()?);
        let granted = engine.store().exchange(crate::store::remote::Issue {
            code: &approved.code,
            label: &registration.name,
            digest: &session_digest(&token),
            proof: None,
            requested: Some(crate::store::remote::Requested::Peer(approved.access)),
            machine: registration.machine.as_deref(),
            ask: false,
            now,
            expires: now + super::LINK_MS,
        })?;
        clients.remove(&input.client_id);
        super::json(Issued {
            access_token: token,
            token_type: "Bearer".into(),
            expires_in: super::LINK_MS / 1000,
            scope: granted.encode(),
        })
    }
}

pub(super) fn session(
    engine: &Engine,
    token: &str,
    now: i64,
) -> Result<(Access, String, i64), AuthError> {
    let access = token
        .split_once('.')
        .and_then(|(access, _)| Access::parse(access))
        .ok_or(AuthError::Invalid)?;
    let (session, until) = engine.store().peer_session(&session_digest(token), now)?;
    Ok((access, session, until))
}

pub(super) fn revoke(
    engine: &Engine,
    origin: &Origin,
    input: Revoke,
    now: i64,
) -> Result<Reply, AuthError> {
    match session(engine, &input.token, now) {
        Ok((_, id, _)) => {
            engine.store().revoke_sessions(
                None,
                Some(&s1_protocol::remote::SessionRevocation::Session { session_id: id }),
                now,
            )?;
            origin.invalidation.send_replace(());
        }
        Err(AuthError::Invalid) => (),
        Err(error) => return Err(error),
    }
    super::json(json!({}))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PairRequest {
    #[serde(default)]
    pub link: Option<Access>,
    pub scopes: Vec<s1_protocol::remote::Scope>,
    pub client_label: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PairReply {
    pub credential: String,
    pub expires_at: String,
}

pub(super) fn authorize(
    engine: &Engine,
    headers: &http::HeaderMap,
) -> Result<(Access, String, i64), AuthError> {
    let token = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(AuthError::Invalid)?;
    let session = session(engine, token, engine.clock().now_ms())?;
    allowed(engine)?;
    Ok(session)
}

pub(super) fn allowed(engine: &Engine) -> Result<(), AuthError> {
    use s1_protocol::remote::AgentPolicy;
    match engine.store().sharing()?.agents {
        AgentPolicy::Ask | AgentPolicy::Allow => Ok(()),
        AgentPolicy::Never => Err(AuthError::AgentsOff),
    }
}

pub(super) fn pair_client(
    engine: &Engine,
    origin: &Origin,
    headers: &http::HeaderMap,
    request: PairRequest,
) -> Result<Reply, AuthError> {
    use super::{GrantKind, Grants, PairOptions};
    let (access, session, _) = authorize(engine, headers)?;
    if access != Access::FullAccess {
        return Err(AuthError::Scope);
    }
    let grants = match request.link {
        Some(grant) if request.scopes.is_empty() => grant.grants(),
        Some(_) => return Err(AuthError::Request),
        None => Grants::standard()
            .intersect(&Grants::from_scopes(&request.scopes))
            .ok_or(AuthError::Scope)?,
    };
    let label: String = request
        .client_label
        .chars()
        .filter(|ch| !ch.is_control())
        .take(80)
        .collect();
    if label.trim().is_empty() {
        return Err(AuthError::Request);
    }
    let options = PairOptions {
        label: Some(label),
        ttl_seconds: Some(180),
        scopes: grants.scopes().to_vec(),
        ..Default::default()
    };
    let grant = origin.grant(
        engine,
        &grants,
        &options,
        GrantKind::Via(&session, request.link),
    )?;
    super::json(PairReply {
        credential: grant.code,
        expires_at: crate::mcp::time::IsoTime(grant.expires_at).format(),
    })
}
