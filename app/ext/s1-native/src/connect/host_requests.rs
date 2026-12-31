use super::{ActionResult, Failure, FailureCode, Fallible, Storage, account_code, perform, rpc};
use nsh_core::prelude::*;
use s1_client_core::net::remote::host_requests::Listed;
use s1_protocol::connect::host_request::Status;

#[derive(Clone, Copy, PartialEq, PropEnum)]
pub enum ConnectHostRequestState {
    Pending,
    Approved,
    Linked,
    Rejected,
    Cancelled,
    Expired,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct ConnectHostRequestView {
    pub account_generation: String,
    pub request_id: String,
    pub status: ConnectHostRequestState,
    pub environment_id: String,
    pub environment_public_key: String,
    pub host_key_thumbprint: String,
    pub managed_tunnels_enabled: bool,
    pub host_name: String,
    pub platform: String,
    pub arch: String,
    pub version: String,
    pub country: Option<String>,
    pub city: Option<String>,
    pub as_organization: Option<String>,
    pub created_at: String,
    pub last_seen_at: String,
    pub expires_at: String,
    pub decided_at: Option<String>,
    pub code: Option<String>,
    pub key_mismatch: bool,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct ConnectHostRequestsView {
    pub requests: Vec<ConnectHostRequestView>,
    pub error: Option<FailureCode>,
}

rpc::fallible!(ConnectHostRequestsView);

fn view(generation: &str, item: Listed) -> ConnectHostRequestView {
    let r = item.record;
    let (country, city, as_organization) = r
        .observed
        .map(|seen| (seen.country, seen.city, seen.as_organization))
        .unwrap_or_default();
    ConnectHostRequestView {
        account_generation: generation.into(),
        request_id: r.request_id.as_str().into(),
        status: match r.status {
            Status::Pending => ConnectHostRequestState::Pending,
            Status::Approved => ConnectHostRequestState::Approved,
            Status::Linked => ConnectHostRequestState::Linked,
            Status::Rejected => ConnectHostRequestState::Rejected,
            Status::Cancelled => ConnectHostRequestState::Cancelled,
            Status::Expired => ConnectHostRequestState::Expired,
        },
        environment_id: r.environment_id,
        environment_public_key: r.environment_public_key,
        host_key_thumbprint: r.host_key_thumbprint,
        managed_tunnels_enabled: r.managed_tunnels_enabled,
        host_name: r.reported.host_name,
        platform: r.reported.platform,
        arch: r.reported.arch,
        version: r.reported.version,
        country,
        city,
        as_organization,
        created_at: r.created_at,
        last_seen_at: r.last_seen_at,
        expires_at: r.expires_at,
        decided_at: r.decided_at,
        key_mismatch: item.code.is_none(),
        code: item.code,
    }
}

pub async fn list() -> ConnectHostRequestsView {
    match perform(async {
        let storage = Storage::local()?;
        let account = storage.active().await?;
        let requests = account.host_requests().await?;
        if !storage
            .read()
            .await?
            .is_some_and(|a| a.generation == account.generation)
        {
            return Err(Failure::Authentication);
        }
        Ok(requests
            .into_iter()
            .map(|item| view(&account.generation, item))
            .collect())
    })
    .await
    {
        Ok(requests) => ConnectHostRequestsView {
            requests,
            error: None,
        },
        Err(error) => ConnectHostRequestsView::failed(account_code(error).into()),
    }
}

pub async fn decide(request: ConnectHostRequestView, approve: bool) -> ActionResult {
    match perform(async move {
        let account = Storage::local()?.active().await?;
        if account.generation != request.account_generation {
            return Err(Failure::Authentication);
        }
        let id = request
            .request_id
            .try_into()
            .map_err(|_| Failure::InvalidResponse)?;
        if approve {
            account
                .approve_host_request(
                    &id,
                    &request.environment_public_key,
                    &request.host_key_thumbprint,
                )
                .await
        } else {
            account.reject_host_request(&id).await
        }
    })
    .await
    {
        Ok(()) => ActionResult::ok(),
        Err(error) => ActionResult::failed(account_code(error)),
    }
}
