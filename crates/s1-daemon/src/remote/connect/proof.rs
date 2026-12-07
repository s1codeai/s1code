use super::*;
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64},
};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;

const SPKI_PREFIX: &[u8] = &[
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

pub(super) fn pem(identity: &Identity) -> String {
    let der = [SPKI_PREFIX, identity.public_key()].concat();
    format!(
        "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----",
        STANDARD.encode(der)
    )
}

pub(super) fn public_key(pem: &str) -> Result<Vec<u8>, AuthError> {
    let pem = pem.replace("\\n", "\n");
    let body = pem
        .trim()
        .strip_prefix("-----BEGIN PUBLIC KEY-----")
        .and_then(|s| s.strip_suffix("-----END PUBLIC KEY-----"))
        .ok_or(AuthError::Invalid)?;
    let der = STANDARD
        .decode(body.split_whitespace().collect::<String>())
        .map_err(|_| AuthError::Invalid)?;
    der.strip_prefix(SPKI_PREFIX)
        .filter(|key| key.len() == 32)
        .map(<[u8]>::to_vec)
        .ok_or(AuthError::Invalid)
}

pub(super) fn challenge_time(token: &str) -> Result<i64, AuthError> {
    #[derive(Deserialize)]
    struct Issued {
        iat: i64,
    }
    let body = token.split('.').nth(1).ok_or(AuthError::Request)?;
    let bytes = B64.decode(body).map_err(|_| AuthError::Request)?;
    let issued: Issued = serde_json::from_slice(&bytes).map_err(|_| AuthError::Request)?;
    (1..=i64::MAX - 300)
        .contains(&issued.iat)
        .then_some(issued.iat)
        .ok_or(AuthError::Request)
}

pub(super) fn sign(
    identity: &Identity,
    typ: &str,
    aud: &str,
    now: i64,
    exp: i64,
    mut payload: Value,
) -> Result<String, AuthError> {
    let id = identity.id.to_string();
    let object = payload.as_object_mut().ok_or(AuthError::Request)?;
    for (key, value) in [
        ("iss", json!(format!("s1-env:{id}"))),
        ("sub", json!(id)),
        ("aud", json!(aud)),
        ("iat", json!(now)),
        ("exp", json!(exp)),
        ("jti", json!(uuid::Uuid::new_v4().to_string())),
        ("environmentId", json!(id)),
    ] {
        object.insert(key.into(), value);
    }
    let encode = |v: Value| {
        serde_json::to_vec(&v)
            .map(|b| B64.encode(b))
            .map_err(|_| AuthError::Unavailable)
    };
    let input = format!(
        "{}.{}",
        encode(json!({"alg":"EdDSA","typ":typ}))?,
        encode(payload)?
    );
    Ok(format!(
        "{}.{}",
        input,
        B64.encode(identity.sign(input.as_bytes()))
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Callback {
    pub(super) jti: String,
    pub(super) nonce: String,
    pub(super) exp: i64,
    iss: String,
    aud: String,
    sub: String,
    iat: i64,
    environment_id: String,
    scope: Vec<String>,
    pub(super) client_proof_key_thumbprint: Option<String>,
    cnf: Option<Confirmation>,
}

#[derive(Deserialize)]
struct Confirmation {
    jkt: String,
}

pub(super) fn verify(
    token: &str,
    link: &Link,
    id: &str,
    mint: bool,
    now: i64,
) -> Result<Callback, AuthError> {
    let (input, sig) = token.rsplit_once('.').ok_or(AuthError::Invalid)?;
    let (head, body) = input.split_once('.').ok_or(AuthError::Invalid)?;
    let decode = |s: &str| B64.decode(s).map_err(|_| AuthError::Invalid);
    let header: Value = serde_json::from_slice(&decode(head)?).map_err(|_| AuthError::Invalid)?;
    let (typ, scope) = if mint {
        ("s1-cloud-mint+jwt", "environment:connect")
    } else {
        ("s1-cloud-health+jwt", "environment:status")
    };
    if header["alg"] != "EdDSA" || header["typ"] != typ {
        return Err(AuthError::Invalid);
    }
    UnparsedPublicKey::new(&ED25519, public_key(&link.cloud_mint_public_key)?)
        .verify(input.as_bytes(), &decode(sig)?)
        .map_err(|_| AuthError::Invalid)?;
    let c: Callback = serde_json::from_slice(&decode(body)?).map_err(|_| AuthError::Invalid)?;
    if c.iss != link.relay_issuer
        || c.aud != format!("s1-env:{id}")
        || c.environment_id != id
        || c.sub != link.cloud_user_id
        || c.scope != [scope]
        || c.jti.is_empty()
        || c.nonce.is_empty()
        || c.exp <= now
        || c.iat > now + 60
        || !(1..=120).contains(&c.exp.saturating_sub(c.iat))
    {
        return Err(AuthError::Invalid);
    }
    if mint
        && !c.client_proof_key_thumbprint.as_ref().is_some_and(|key| {
            B64.decode(key).is_ok_and(|bytes| bytes.len() == 32)
                && c.cnf.as_ref().is_some_and(|c| &c.jkt == key)
        })
    {
        return Err(AuthError::Invalid);
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::remote::{Exchange, TokenType};

    #[test]
    fn worker_and_daemon_share_callback_claims_and_bound_bootstrap_contract() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../../infra/relay/fixtures/connect-v1.json"
        ))
        .unwrap();
        let link:Link=serde_json::from_value(json!({
            "environmentId":fixture["environmentId"], "cloudMintPublicKey":fixture["cloudMintPublicKey"], "relayIssuer":fixture["relayIssuer"],
            "cloudUserId":"fixture-owner","environmentCredential":"fixture",
            "endpoint":{"providerKind":"cloudflare_tunnel","httpBaseUrl":"https://fixture.invalid","wsBaseUrl":"wss://fixture.invalid/ws"},
            "endpointRuntime":{"providerKind":"cloudflare_tunnel","tunnelId":"fixture","connectorToken":"fixture"}
        })).unwrap();
        for (name, mint) in [("health", false), ("mint", true)] {
            let token = fixture[name]["request"].as_str().unwrap();
            let now = fixture[name]["issuedAt"].as_i64().unwrap();
            let signed = verify(token, &link, &link.environment_id, mint, now).unwrap();
            assert!(verify(token, &link, &link.environment_id, !mint, now).is_err());
            assert!(verify(token, &link, &link.environment_id, mint, signed.exp).is_err());
            let store = crate::store::Store::open_in_memory().unwrap();
            store
                .connect_replay(&signed.jti, &signed.nonce, signed.exp, now)
                .unwrap();
            assert!(
                store
                    .connect_replay("second", &signed.nonce, signed.exp, now)
                    .is_err()
            );
        }
        let exchange: Exchange =
            serde_json::from_value(fixture["exchange"]["form"].clone()).unwrap();
        assert_eq!(exchange.subject_token_type, s1_protocol::remote::BOOTSTRAP);
        assert_eq!(
            exchange.subject_token,
            fixture["mint"]["response"]["credential"]
        );
        assert_eq!(fixture["exchange"]["scope"], Grants::standard().encode());
        assert_eq!(
            serde_json::to_value(TokenType::Dpop).unwrap(),
            fixture["exchange"]["tokenType"]
        );
        assert_eq!(
            fixture["exchange"]["expiresIn"],
            crate::remote::ACCESS_MS / 1000
        );
        let reply = crate::remote::failure(AuthError::Invalid);
        assert_eq!(
            reply.status().as_u16(),
            fixture["revoke"]["ticketStatus"].as_u64().unwrap() as u16
        );
        assert_eq!(AuthError::Invalid.to_string(), fixture["revoke"]["code"]);
    }
}
