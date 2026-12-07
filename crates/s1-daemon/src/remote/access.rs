use super::{AuthError, dpop::digest};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::hmac;
use std::{io, path::Path};

pub(super) struct Signer(hmac::Key);

impl Signer {
    pub fn load(home: &Path) -> io::Result<Self> {
        let secret =
            crate::atomic_file::read_or_create(&home.join("secrets/session-hmac"), || {
                let mut key = vec![0; 32];
                getrandom::fill(&mut key)
                    .map_err(|_| io::Error::other("session_key_generation_failed"))?;
                Ok(key)
            })?;
        if secret.len() != 32 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self(hmac::Key::new(hmac::HMAC_SHA256, &secret)))
    }
    pub fn pairing_code(&self, id: &str) -> String {
        use s1_protocol::connect::PAIRING_ALPHABET as ALPHABET;
        let signature = hmac::sign(&self.0, format!("connect-pairing:{id}").as_bytes());
        signature.as_ref()[..24]
            .iter()
            .map(|b| char::from(ALPHABET[usize::from(b & 31)]))
            .collect()
    }
    pub fn issue(&self, nonce: &str, expires: i64) -> String {
        let claims = format!("v1.{nonce}.{expires}");
        let signature = hmac::sign(&self.0, claims.as_bytes());
        format!("{claims}.{}", B64.encode(signature.as_ref()))
    }
    pub fn subject<'a>(&self, token: &'a str, now: Option<i64>) -> Result<&'a str, AuthError> {
        let (claims, signature) = token.rsplit_once('.').ok_or(AuthError::Invalid)?;
        let signature = B64.decode(signature).map_err(|_| AuthError::Invalid)?;
        hmac::verify(&self.0, claims.as_bytes(), &signature).map_err(|_| AuthError::Invalid)?;
        let (nonce, expiry) = claims
            .strip_prefix("v1.")
            .and_then(|s| s.split_once('.'))
            .ok_or(AuthError::Invalid)?;
        let expiry: i64 = expiry.parse().map_err(|_| AuthError::Invalid)?;
        if now.is_some_and(|now| expiry <= now) {
            return Err(AuthError::Invalid);
        }
        Ok(nonce)
    }
    pub fn lookup(&self, token: &str, now: i64) -> Result<String, AuthError> {
        if token.starts_with("v1.") {
            Ok(Self::bound_digest(self.subject(token, Some(now))?))
        } else {
            Ok(digest(token))
        }
    }
    pub fn bound_digest(nonce: &str) -> String {
        let mut value = vec![255];
        value.extend_from_slice(nonce.as_bytes());
        digest(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renewing_requires_the_signed_subject_after_the_access_token_expires() {
        let signer = Signer(hmac::Key::new(hmac::HMAC_SHA256, &[1; 32]));
        let token = signer.issue("opaque", 3600);
        assert_eq!(
            signer.lookup(&token, 3599).unwrap(),
            Signer::bound_digest("opaque")
        );
        assert_ne!(
            signer.lookup("opaque", 3599).unwrap(),
            Signer::bound_digest("opaque")
        );
        assert!(signer.lookup(&token, 3600).is_err());
        assert_eq!(signer.subject(&token, None).unwrap(), "opaque");
        assert!(
            signer
                .subject(&token.replace(".3600.", ".7200."), None)
                .is_err()
        );
    }
}
