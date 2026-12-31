use super::AuthError;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
pub(super) use s1_protocol::remote::token_digest as digest;
use s1_protocol::remote::{
    ProofClaims as Claims, ProofHeader as Header, ProofReason, proof_target,
};
use subtle::ConstantTimeEq;

pub(crate) struct Proof {
    pub key: String,
    pub jti: String,
    pub expires: i64,
}

pub(super) fn verify(
    jwt: &str,
    method: &str,
    url: &str,
    token: Option<&str>,
    now: i64,
) -> Result<Proof, AuthError> {
    let invalid = || AuthError::Proof(ProofReason::Malformed);
    let (signed, sig) = jwt.rsplit_once('.').ok_or_else(invalid)?;
    let (head, body) = signed.split_once('.').ok_or_else(invalid)?;
    let decode = |s: &str| B64.decode(s).map_err(|_| invalid());
    let head: Header = serde_json::from_slice(&decode(head)?).map_err(|_| invalid())?;
    let body: Claims = serde_json::from_slice(&decode(body)?).map_err(|_| invalid())?;
    if head.typ != "dpop+jwt"
        || head.alg != "ES256"
        || head.jwk.kty != "EC"
        || head.jwk.crv != "P-256"
        || head.jwk.private.is_some()
        || body.jti.is_empty()
        || body.jti.len() > 256
    {
        return Err(invalid());
    }
    let mut key = vec![4];
    for coordinate in [&head.jwk.x, &head.jwk.y] {
        let bytes = decode(coordinate)?;
        if bytes.len() != 32 {
            return Err(invalid());
        }
        key.extend(bytes);
    }
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key)
        .verify(signed.as_bytes(), &decode(sig)?)
        .map_err(|_| AuthError::Proof(ProofReason::Signature))?;
    if !body.htm.eq_ignore_ascii_case(method) {
        return Err(AuthError::Proof(ProofReason::Method));
    }
    if Some(&body.htu) != proof_target(url).as_ref() {
        return Err(AuthError::Proof(ProofReason::Target));
    }
    if body.iat.abs_diff(now / 1000) > 300 {
        return Err(AuthError::Proof(ProofReason::Clock));
    }
    if let Some(token) = token {
        let actual = body
            .ath
            .as_deref()
            .and_then(|v| B64.decode(v).ok())
            .ok_or(AuthError::Proof(ProofReason::TokenHash))?;
        let expected = decode(&digest(token))?;
        if actual.len() != 32 || !bool::from(actual.ct_eq(&expected)) {
            return Err(AuthError::Proof(ProofReason::TokenHash));
        }
    }
    Ok(Proof {
        key: head.jwk.thumbprint().map_err(|_| invalid())?,
        jti: body.jti,
        expires: (body.iat + 301) * 1000,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
    };
    use serde_json::json;
    #[test]
    fn a_bound_grant_requires_fresh_request_and_token_proofs() {
        let rng = SystemRandom::new();
        let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der.as_ref(), &rng).unwrap();
        let point = key.public_key().as_ref();
        let header=B64.encode(json!({"typ":"dpop+jwt","alg":"ES256","jwk":{"kty":"EC","crv":"P-256","x":B64.encode(&point[1..33]),"y":B64.encode(&point[33..])}}).to_string());
        let sign = |url: &str, method: &str, token: &str, id: &str| {
            let claims = B64.encode(
                json!({"htu":url,"htm":method,"ath":digest(token),"jti":id,"iat":30}).to_string(),
            );
            let body = format!("{header}.{claims}");
            format!(
                "{body}.{}",
                B64.encode(key.sign(&rng, body.as_bytes()).unwrap())
            )
        };
        let now = 30_000;
        let store = Store::open_in_memory().unwrap();
        let url = "https://test.invalid/oauth/token";
        let jwt = sign(url, "POST", "", "one");
        let key = verify(&jwt, "POST", url, None, now).unwrap();
        assert!(
            verify(
                &jwt,
                "POST",
                &format!("{url}?tracked=public#fragment"),
                None,
                now
            )
            .is_ok()
        );
        assert!(verify(&jwt, "GET", url, None, now).is_err());
        assert!(verify(&jwt, "POST", url, None, now + 301_000).is_err());
        assert!(verify(&jwt, "POST", "https://other.invalid/oauth/token", None, now).is_err());
        store
            .grant(
                "grant",
                &Default::default(),
                &s1_protocol::remote::Grants::standard(),
                now,
                now + 300_000,
                None,
            )
            .unwrap();
        store
            .exchange(crate::store::remote::Issue {
                code: "grant",
                label: "fixture",
                digest: "token",
                proof: Some(&key),
                requested: None,
                machine: None,
                ask: false,
                now,
                expires: now + 86_400_000,
            })
            .unwrap();
        assert!(
            store
                .ticket("token", "ticket", None, now, now + 300_000, false)
                .is_err()
        );
        assert!(
            store
                .ticket("token", "ticket", Some(&key), now, now + 300_000, false)
                .is_err()
        );
        let url = "https://test.invalid/api/auth/websocket-ticket/rpc";
        let jwt = sign(url, "POST", "token", "two");
        assert!(verify(&jwt, "POST", url, Some("other"), now).is_err());
        let key = verify(&jwt, "POST", url, Some("token"), now).unwrap();
        store
            .ticket("token", "ticket", Some(&key), now, now + 300_000, false)
            .unwrap();
        assert!(store.admit("ticket", None, now, false).is_err());
        let url = "https://test.invalid/ws";
        let jwt = sign(url, "GET", "ticket", "three");
        let key = verify(&jwt, "GET", url, Some("ticket"), now).unwrap();
        assert!(
            store
                .admit("ticket", Some(&key), now + 300_000, false)
                .is_err()
        );
        store.admit("ticket", Some(&key), now, false).unwrap();
        assert!(store.admit("ticket", Some(&key), now, false).is_err());
        let renewal_url = "https://test.invalid/oauth/token";
        let renewal = verify(
            &sign(renewal_url, "POST", "", "renew"),
            "POST",
            renewal_url,
            None,
            now,
        )
        .unwrap();
        let renewed = store
            .renew("token", &renewal, None, None, now, now + 90_000_000)
            .unwrap();
        assert_eq!(renewed, s1_protocol::remote::Grants::standard());
        assert!(
            store
                .renew("token", &renewal, None, None, now, now + 90_000_000)
                .is_err()
        );
        let device = store.devices(now).unwrap().remove(0);
        store.remove_device(None, &device.id, now).unwrap();
        let revoked = verify(
            &sign(renewal_url, "POST", "", "after-revoke"),
            "POST",
            renewal_url,
            None,
            now,
        )
        .unwrap();
        assert!(
            store
                .renew("token", &revoked, None, None, now, now + 90_000_000)
                .is_err()
        );
    }
}
