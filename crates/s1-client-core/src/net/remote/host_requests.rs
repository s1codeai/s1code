use super::{Failure, account::Account, catalog};
use s1_protocol::connect::host_request::{self, ClientRecord, RequestId};
use serde::{Deserialize, Serialize};

const CLIENT_PATH: &str = "/v1/client/host-requests";

fn verified_thumbprint(public_key: &str, expected: &str) -> Option<String> {
    host_request::key_thumbprint(public_key).filter(|thumbprint| thumbprint == expected)
}

pub struct Listed {
    pub record: ClientRecord,
    pub code: Option<String>,
}

impl From<ClientRecord> for Listed {
    fn from(record: ClientRecord) -> Self {
        let code = verified_thumbprint(&record.environment_public_key, &record.host_key_thumbprint)
            .map(|thumbprint| host_request::code(&record.request_id, &thumbprint));
        Self { record, code }
    }
}

impl Account {
    pub async fn host_requests(&self) -> Result<Vec<Listed>, Failure> {
        #[derive(Deserialize)]
        struct Listing {
            requests: Vec<ClientRecord>,
        }
        let list: Listing = self.account_request("GET", CLIENT_PATH, Vec::new()).await?;
        Ok(list.requests.into_iter().map(Listed::from).collect())
    }

    pub async fn approve_host_request(
        &self,
        request_id: &RequestId,
        public_key: &str,
        expected_thumbprint: &str,
    ) -> Result<(), Failure> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Approval {
            host_key_thumbprint: String,
        }
        let thumbprint = verified_thumbprint(public_key, expected_thumbprint)
            .ok_or(Failure::IdentityMismatch)?;
        let body = serde_json::to_vec(&Approval {
            host_key_thumbprint: thumbprint,
        })
        .map_err(|_| Failure::InvalidResponse)?;
        let path = format!("{CLIENT_PATH}/{}/approve", request_id.as_str());
        let approved: ClientRecord = self.account_request("POST", &path, body).await?;
        catalog::readmit(&approved.environment_id).await
    }

    pub async fn reject_host_request(&self, request_id: &RequestId) -> Result<(), Failure> {
        let path = format!("{CLIENT_PATH}/{}/reject", request_id.as_str());
        let _: ClientRecord = self.account_request("POST", &path, vec![]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mismatched_host_request_key_has_no_display_code() {
        let r = json!({"requestId":"hr_aaaaaaaaaaaaaaaa","status":"pending","environmentId":"host",
            "environmentPublicKey":"AQ==","hostKeyThumbprint":"other","managedTunnelsEnabled":true,
            "reported":{"hostName":"host","arch":"arm64","platform":"linux","version":"1"},
            "observed":null,"createdAt":"now","expiresAt":"later","lastSeenAt":"now","decidedAt":null,
            "code":"SPOO-FED1"});
        assert!(
            Listed::from(serde_json::from_value::<ClientRecord>(r).unwrap())
                .code
                .is_none()
        );
    }
}
