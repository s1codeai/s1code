use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

crate::string_enum! {
    pub enum Status {
        Pending => "pending",
        Approved => "approved",
        Linked => "linked",
        Rejected => "rejected",
        Cancelled => "cancelled",
        Expired => "expired",
    }
}

impl Status {
    pub fn active(self) -> bool {
        matches!(self, Self::Pending | Self::Approved)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct RequestId(String);

impl RequestId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RequestId {
    type Error = &'static str;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        let suffix = raw.strip_prefix("hr_").ok_or("invalid_host_request_id")?;
        if (16..=64).contains(&suffix.len())
            && suffix
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            Ok(Self(raw))
        } else {
            Err("invalid_host_request_id")
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reported {
    pub host_name: String,
    pub platform: String,
    pub arch: String,
    pub version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Observed {
    pub country: Option<String>,
    pub city: Option<String>,
    pub as_organization: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientRecord {
    pub request_id: RequestId,
    pub status: Status,
    pub environment_id: String,
    pub environment_public_key: String,
    pub host_key_thumbprint: String,
    pub managed_tunnels_enabled: bool,
    pub reported: Reported,
    pub observed: Option<Observed>,
    pub created_at: String,
    pub last_seen_at: String,
    pub expires_at: String,
    pub decided_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostView {
    pub request_id: RequestId,
    pub status: Status,
    pub expires_at: String,
    pub challenge: Option<String>,
}

pub fn key_thumbprint(pem: &str) -> Option<String> {
    let pem = pem.replace("\\n", "\n");
    let body = pem
        .replace("-----BEGIN PUBLIC KEY-----", "")
        .replace("-----END PUBLIC KEY-----", "");
    let der = STANDARD
        .decode(body.split_whitespace().collect::<String>())
        .ok()?;
    (!der.is_empty()).then(|| URL_SAFE_NO_PAD.encode(Sha256::digest(der)))
}

pub fn code(id: &RequestId, thumbprint: &str) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let hash = Sha256::digest(format!(
        "s1-host-request-code-v1:{}:{thumbprint}",
        id.as_str()
    ));
    let bits = hash[..5]
        .iter()
        .fold(0u64, |bits, byte| (bits << 8) | u64::from(*byte));
    let mut code = String::with_capacity(9);
    for i in (0..8).rev() {
        if i == 3 {
            code.push('-');
        }
        code.push(char::from(ALPHABET[((bits >> (5 * i)) & 31) as usize]));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_request_code_binds_the_request_to_the_spki_bytes() {
        let pem = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAGb9ECWmEzf6FQbrBZ9w7lshQhqowtrbLDFw4rXAxZuE=\n-----END PUBLIC KEY-----";
        let thumbprint = key_thumbprint(pem).unwrap();
        assert_eq!(thumbprint, "oekVYFTgT6yJmunydRMs3Ael28TqLCrTof_G4NJTaB8");
        assert_eq!(
            key_thumbprint(&pem.replace('\n', "\\n")).as_ref(),
            Some(&thumbprint)
        );
        assert_eq!(key_thumbprint("bad key!"), None);
        let id = RequestId::try_from("hr_aaaaaaaaaaaaaaaa".to_owned()).unwrap();
        assert_eq!(code(&id, &thumbprint), "AJ7H-MPSH");
        assert!(RequestId::try_from("hr_aaaaaaaaaaaaaaaa/../approve".to_owned()).is_err());
    }
}
