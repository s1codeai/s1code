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
