use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use s1_protocol::remote::{ProofClaims, ProofHeader, ProofJwk, proof_target, token_digest};

use super::Failure;

fn input(
    jwk: ProofJwk,
    jti: String,
    method: &str,
    url: &str,
    token: Option<&str>,
) -> Result<String, Failure> {
    let header = ProofHeader {
        typ: "dpop+jwt".into(),
        alg: "ES256".into(),
        jwk,
    };
    let claims = ProofClaims {
        htm: method.into(),
        htu: proof_target(url).ok_or(Failure::InvalidLink)?,
        iat: super::now() / 1000,
        jti,
        ath: token.map(token_digest),
    };
    Ok(format!(
        "{}.{}",
        B64.encode(serde_json::to_vec(&header).map_err(|_| Failure::InvalidResponse)?),
        B64.encode(serde_json::to_vec(&claims).map_err(|_| Failure::InvalidResponse)?)
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn key() -> Result<ring::signature::EcdsaKeyPair, Failure> {
    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair},
    };
    use std::io::{ErrorKind, Write};
    let dir = super::super::application_home()
        .ok_or(Failure::Storage)?
        .join("environments");
    let path = dir.join("client-es256.pk8");
    let rng = SystemRandom::new();
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            std::fs::create_dir_all(&dir).map_err(|_| Failure::Storage)?;
            let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| Failure::Storage)?;
            let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                .map_err(|_| Failure::Storage)?;
            tmp.write_all(key.as_ref())
                .and_then(|()| tmp.as_file().sync_all())
                .map_err(|_| Failure::Storage)?;
            match tmp.persist_noclobber(&path) {
                Ok(_) => key.as_ref().to_vec(),
                Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {
                    std::fs::read(path).map_err(|_| Failure::Storage)?
                }
                Err(_e) => return Err(Failure::Storage),
            }
        }
        Err(_e) => return Err(Failure::Storage),
    };
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &bytes, &rng)
        .map_err(|_| Failure::Storage)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) async fn sign(method: &str, url: &str, token: Option<&str>) -> Result<String, Failure> {
    use ring::rand::SystemRandom;
    let key = key()?;
    let jwk = public_jwk(&key);
    let rng = SystemRandom::new();
    let body = input(jwk, nonce().await?, method, url, token)?;
    let signature = key
        .sign(&rng, body.as_bytes())
        .map_err(|_| Failure::Storage)?;
    Ok(format!("{body}.{}", B64.encode(signature.as_ref())))
}

#[cfg(target_arch = "wasm32")]
pub(super) async fn sign(method: &str, url: &str, token: Option<&str>) -> Result<String, Failure> {
    let host = super::web::host()?;
    let (jwk, nonce) = host.proof_material().await?;
    let body = input(jwk, nonce, method, url, token)?;
    let signature = host.sign(body.clone()).await?;
    Ok(format!("{body}.{}", B64.encode(signature)))
}

pub(in crate::net) async fn nonce() -> Result<String, Failure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use ring::rand::{SecureRandom, SystemRandom};
        let mut id = [0; 16];
        SystemRandom::new()
            .fill(&mut id)
            .map_err(|_| Failure::Storage)?;
        Ok(B64.encode(id))
    }
    #[cfg(target_arch = "wasm32")]
    {
        Ok(super::web::host()?.proof_material().await?.1)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn public_jwk(key: &ring::signature::EcdsaKeyPair) -> ProofJwk {
    use ring::signature::KeyPair;
    let point = key.public_key().as_ref();
    ProofJwk {
        private: None,
        kty: "EC".into(),
        crv: "P-256".into(),
        x: B64.encode(&point[1..33]),
        y: B64.encode(&point[33..]),
    }
}

pub(super) async fn thumbprint() -> Result<String, Failure> {
    #[cfg(not(target_arch = "wasm32"))]
    let jwk = public_jwk(&key()?);
    #[cfg(target_arch = "wasm32")]
    let jwk = super::web::host()?.proof_material().await?.0;
    jwk.thumbprint().map_err(|_| Failure::InvalidResponse)
}

pub(super) async fn verification_code() -> Result<String, Failure> {
    s1_protocol::connect::verification_code(&thumbprint().await?).ok_or(Failure::InvalidResponse)
}
