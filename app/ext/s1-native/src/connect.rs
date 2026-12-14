#[cfg(any(target_os = "macos", windows))]
pub mod browser;
pub mod host_requests;

use crate::{
    bridge::ActionResult,
    codes::FailureCode,
    live::remote::{self, code, perform},
    rpc::{self, Fallible},
};
use futures::{
    future::{AbortHandle, Abortable},
    lock::Mutex,
};
use nsh_core::prelude::*;
use s1_client_core::net::remote::{
    Discovery, Failure,
    account::{self, Account, Config, Storage},
};
use s1_protocol::{
    connect::{
        Approval, HostAction, HostStatus, MANAGED_TUNNEL_LIMIT, MANAGED_TUNNEL_PROVIDER,
        TunnelStatus,
    },
    ops::{ConnectHost, ConnectInstall, ConnectProof, ConnectWait},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, PartialEq, JsObject)]
pub struct ConnectConfigView {
    pub relay: String,
    pub clerk: String,
    pub client_id: String,
}

pub fn built_in_config() -> ConnectConfigView {
    let config = Config::default();
    ConnectConfigView {
        relay: config.relay,
        clerk: config.clerk,
        client_id: config.client_id,
    }
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct ConnectAccountView {
    pub signed_in: bool,
    pub identity: Option<String>,
    pub relay: Option<String>,
    pub expires_at: Option<f64>,
    pub error: Option<FailureCode>,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct ConnectSignInView {
    pub kind: Option<SignInKind>,
    pub authorize_url: Option<String>,
    pub attempt_id: Option<u32>,
    pub verification_url: Option<String>,
    pub verification_url_complete: Option<String>,
    pub user_code: Option<String>,
    pub expires_at: Option<f64>,
    pub error: Option<FailureCode>,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct ConnectListView {
    pub environments: Vec<ConnectEnvironmentView>,
    pub tunnels_in_use: u32,
    pub tunnel_limit: u32,
    pub error: Option<FailureCode>,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct ConnectEnvironmentView {
    pub pinned: bool,
    pub env_id: String,
    pub label: String,
    pub origin: String,
    pub linked_at: String,
    pub paired: bool,
    pub current_host: bool,
    pub managed_tunnel: bool,
}

#[derive(Clone, Copy, PartialEq, PropEnum)]
pub enum ConnectTunnelState {
    Unlinked,
    Starting,
    Online,
    Recovering,
    Unavailable,
    UnlinkPending,
}

#[derive(Clone, Copy, PartialEq, PropEnum)]
pub enum ConnectApprovalState {
    Pending,
    Approved,
    Denied,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct ConnectDeviceView {
    pub verification_code: Option<String>,
    pub key: String,
    pub label: Option<String>,
    pub requested_at: f64,
    pub state: ConnectApprovalState,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct ConnectHostView {
    pub relay_changed: bool,
    pub revision: Option<String>,
    pub env_id: Option<String>,
    pub cloud_user_id: Option<String>,
    pub relay: Option<String>,
    pub origin: Option<String>,
    pub tunnel: Option<ConnectTunnelState>,
    pub can_link: bool,
    pub can_manage_devices: bool,
    pub can_change_policy: bool,
    pub require_approval: bool,
    pub devices: Vec<ConnectDeviceView>,
    pub error: Option<FailureCode>,
}

rpc::fallible!(
    ConnectAccountView,
    ConnectSignInView,
    ConnectListView,
    ConnectHostView
);

#[derive(Clone, Copy, PartialEq, PropEnum)]
pub enum SignInKind {
    Browser,
    DeviceCode,
}

#[cfg(not(target_arch = "wasm32"))]
type Login = account::BrowserLogin;
#[cfg(target_arch = "wasm32")]
type Login = account::Login;

struct Attempt {
    previous: Option<Account>,
    login: Login,
}
thread_local! {
    static SERIAL:Cell<u32>=const{Cell::new(0)};
    static LOGIN:RefCell<Option<Attempt>>=const{RefCell::new(None)};
    static POLL:RefCell<Option<AbortHandle>>=const{RefCell::new(None)};
    static EDIT:Rc<Mutex<()>>=Rc::new(Mutex::new(()));
}

fn replace_login() -> u32 {
    if let Some(abort) = POLL.take() {
        abort.abort();
    }
    LOGIN.take();
    let id = SERIAL.get().wrapping_add(1);
    SERIAL.set(id);
    id
}

pub fn cancel(id: u32) {
    if SERIAL.get() == id {
        replace_login();
    }
}

pub async fn begin(relay: String, clerk: String, client_id: String) -> ConnectSignInView {
    let id = replace_login();
    let result = perform(async move {
        let previous = Storage::local()?.read().await?;
        let config = Config {
            relay,
            clerk,
            client_id,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let login = Login::begin(config, 0, None).await?;
        #[cfg(target_arch = "wasm32")]
        let login = account::begin(config).await?;
        Ok(Attempt { previous, login })
    })
    .await;
    match result {
        Ok(attempt) if SERIAL.get() == id => {
            #[cfg(not(target_arch = "wasm32"))]
            let view = ConnectSignInView {
                kind: Some(SignInKind::Browser),
                attempt_id: Some(id),
                authorize_url: Some(attempt.login.authorize.to_string()),
                expires_at: Some(attempt.login.expires_at as f64),
                ..Default::default()
            };
            #[cfg(target_arch = "wasm32")]
            let view = ConnectSignInView {
                kind: Some(SignInKind::DeviceCode),
                authorize_url: None,
                attempt_id: Some(id),
                expires_at: Some(attempt.login.expires_at as f64),
                verification_url: Some(attempt.login.prompt.verification_uri.clone()),
                verification_url_complete: attempt.login.prompt.verification_uri_complete.clone(),
                user_code: Some(attempt.login.prompt.user_code.clone()),
                error: None,
            };
            LOGIN.set(Some(attempt));
            view
        }
        Ok(_) => ConnectSignInView::failed(FailureCode::RemoteAuthentication.into()),
        Err(e) => ConnectSignInView::failed(code(e).into()),
    }
}

pub async fn finish(id: u32) -> ActionResult {
    if SERIAL.get() != id {
        return ActionResult::failed(FailureCode::RemoteAuthentication);
    }
    let Some(Attempt { previous, login }) = LOGIN.take() else {
        return ActionResult::failed(FailureCode::InvalidParams);
    };
    let (abort, registration) = AbortHandle::new_pair();
    POLL.set(Some(abort));
    let result = perform(async move {
        #[cfg(not(target_arch = "wasm32"))]
        let finish = login.finish_for_app();
        #[cfg(target_arch = "wasm32")]
        let finish = login.finish();
        Abortable::new(finish, registration)
            .await
            .map_err(|_| Failure::Authentication)?
    })
    .await;
    let edit = EDIT.with(Clone::clone);
    let _guard = edit.lock().await;
    if SERIAL.get() != id {
        return ActionResult::failed(FailureCode::RemoteAuthentication);
    }
    POLL.take();
    let account = match result {
        Ok(a) => a,
        Err(e) => return ActionResult::failed(code(e)),
    };
    match perform(async move {
        #[cfg(not(target_arch = "wasm32"))]
        let (account, reply) = account;
        let saved = Storage::local()?
            .replace(previous.as_ref(), Some(&account))
            .await;
        #[cfg(not(target_arch = "wasm32"))]
        reply.complete(saved.is_ok()).await;
        saved
    })
    .await
    {
        Ok(()) => {
            remote::account_changed();
            ActionResult::ok()
        }
        Err(e) => ActionResult::failed(code(e)),
    }
}

pub async fn account() -> ConnectAccountView {
    match perform(async {
        let storage = Storage::local()?;
        Ok((storage.read().await?, storage.take_relay_change()?))
    })
    .await
    {
        Ok((None, true)) => {
            remote::account_changed();
            if let Some(error) = remote::reconcile(true).await.code {
                eprintln!("Could not reload environments after relay change: {error:?}");
            }
            ConnectAccountView::failed(FailureCode::RelayChanged.into())
        }
        Ok((Some(a), _changed)) => ConnectAccountView {
            signed_in: true,
            identity: a.identity,
            relay: Some(a.config.relay),
            expires_at: Some(a.expires_at as f64),
            error: None,
        },
        Ok((None, false)) => ConnectAccountView::default(),
        Err(e) => ConnectAccountView::failed(code(e).into()),
    }
}

pub async fn sign_out() -> ActionResult {
    replace_login();
    let edit = EDIT.with(Clone::clone);
    let _guard = edit.lock().await;
    match perform(async {
        let storage = Storage::local()?;
        let old = storage.read().await?;
        storage.replace(old.as_ref(), None).await
    })
    .await
    {
        Ok(()) => {
            remote::account_changed();
            remote::reconcile(true).await
        }
        Err(e) => ActionResult::failed(code(e)),
    }
}

pub async fn list() -> ConnectListView {
    let primary = match crate::state::primary_id() {
        Ok(primary) => primary,
        Err(code) => return ConnectListView::failed(code.into()),
    };
    let pending_primary = crate::state::STATE
        .with_borrow(|s| !s.discovery_ready || (s.primary_expected && primary.is_none()));
    let result = perform(async move {
        let account = Storage::local()?.active().await?;
        Ok((account.listing().await?, primary))
    })
    .await;
    match result {
        Ok((mut listing, primary)) => {
            let view = discovery_view(&listing, primary.as_deref());
            spawn(async move {
                if (!pending_primary || primary.is_some())
                    && let Err(error) =
                        perform(async move { listing.adopt_compatible(primary.as_deref()).await })
                            .await
                {
                    if error != Failure::Authentication {
                        eprintln!("Connect adoption failed: {error:?}");
                    }
                    return;
                }
                if let Some(error) = remote::reconcile(true).await.code {
                    eprintln!("Connect reconcile failed: {error:?}");
                }
            });
            view
        }
        Err(e) => ConnectListView::failed(code(e).into()),
    }
}

fn discovery_view(listing: &Discovery, primary: Option<&str>) -> ConnectListView {
    let mut environments = crate::state::STATE.with_borrow(|state| {
        listing
            .environments
            .iter()
            .map(|env| {
                let id = env.environment_id.as_str();
                let local = state
                    .primary
                    .as_ref()
                    .filter(|p| p.environment_id.as_deref() == Some(id));
                let current_host = local.is_some() || primary == Some(id);
                let saved = listing.catalog.entries.iter().find(|row| row.id == id);
                ConnectEnvironmentView {
                    pinned: if current_host {
                        listing.catalog.local_pin.is_some_and(|(pinned, _)| pinned)
                    } else {
                        saved.is_some_and(|row| row.preferences.pinned)
                    },
                    current_host,
                    paired: !current_host && saved.is_some(),
                    env_id: env.environment_id.clone(),
                    label: local
                        .map(|p| &p.daemon_name)
                        .or_else(|| saved.map(|r| &r.label))
                        .unwrap_or(&env.label)
                        .clone(),
                    origin: env.endpoint.http_base_url.clone(),
                    linked_at: env.linked_at.clone(),
                    managed_tunnel: env.endpoint.provider_kind == MANAGED_TUNNEL_PROVIDER,
                }
            })
            .collect::<Vec<_>>()
    });
    s1_client_core::net::remote::order_pinned_first(&mut environments, |row| row.pinned);
    let tunnels_in_use = environments.iter().filter(|env| env.managed_tunnel).count();
    ConnectListView {
        environments,
        tunnels_in_use: u32::try_from(tunnels_in_use).unwrap_or(u32::MAX),
        tunnel_limit: MANAGED_TUNNEL_LIMIT,
        error: None,
    }
}

pub(crate) fn refresh_discovery() {
    if !crate::state::STATE.with_borrow(|s| s.discovery_ready) {
        return;
    }
    spawn(async {
        let result = list().await;
        if let Some(error) = result.error
            && error != FailureCode::RemoteAuthentication
        {
            eprintln!("Connect discovery failed: {error:?}");
        }
    });
}

pub async fn unlink_discovered(id: String) -> ActionResult {
    match perform(async move {
        Storage::local()?
            .active()
            .await?
            .remove_link(&id, None)
            .await
    })
    .await
    {
        Ok(()) => {
            remote::account_changed();
            ActionResult::ok()
        }
        Err(e) => ActionResult::failed(code(e)),
    }
}

pub async fn check(id: String) -> ActionResult {
    match perform(async move { Storage::local()?.active().await?.check(&id).await }).await {
        Ok(()) => ActionResult::ok(),
        Err(e) => ActionResult::failed(code(e)),
    }
}

pub async fn join(id: String, label: String) -> ActionResult {
    if let Some(result) = crate::state::primary_action(&id) {
        return result;
    }
    let result = perform(async move {
        let account = Storage::local()?.active().await?;
        let saved = account.connect(&id, label).await?;
        account.require_current().await?;
        Ok(saved)
    })
    .await;
    match result {
        Ok(saved) => remote::register_connect(saved).await,
        Err(Failure::ApprovalPending) => match perform(account::verification_code()).await {
            Ok(detail) => ActionResult {
                detail: Some(detail),
                ..ActionResult::failed(FailureCode::ApprovalPending)
            },
            Err(e) => ActionResult::failed(code(e)),
        },
        Err(e) => ActionResult::failed(code(e)),
    }
}

fn host_view(status: HostStatus) -> ConnectHostView {
    let relay_changed = match status
        .relay
        .as_deref()
        .map(account::relay_changed)
        .transpose()
    {
        Ok(changed) => changed.unwrap_or(false),
        Err(error) => return ConnectHostView::failed(code(error).into()),
    };
    ConnectHostView {
        relay_changed,
        revision: Some(status.revision),
        env_id: Some(status.environment_id),
        cloud_user_id: status.cloud_user_id,
        relay: status.relay,
        origin: status.endpoint,
        can_link: status.can_link,
        can_manage_devices: status.can_manage_devices,
        can_change_policy: status.can_change_policy,
        require_approval: status.require_approval,
        error: None,
        tunnel: Some(match status.tunnel {
            TunnelStatus::Unlinked => ConnectTunnelState::Unlinked,
            TunnelStatus::Starting => ConnectTunnelState::Starting,
            TunnelStatus::Online => ConnectTunnelState::Online,
            TunnelStatus::Recovering => ConnectTunnelState::Recovering,
            TunnelStatus::Unavailable => ConnectTunnelState::Unavailable,
            TunnelStatus::UnlinkPending => ConnectTunnelState::UnlinkPending,
        }),
        devices: status
            .devices
            .into_iter()
            .map(|d| ConnectDeviceView {
                verification_code: s1_protocol::connect::verification_code(&d.key),
                key: d.key,
                label: d.label,
                requested_at: d.requested_at as f64,
                state: match d.state {
                    Approval::Pending => ConnectApprovalState::Pending,
                    Approval::Approved => ConnectApprovalState::Approved,
                    Approval::Denied => ConnectApprovalState::Denied,
                },
            })
            .collect(),
    }
}

pub async fn host(env: &str, action: HostAction) -> ConnectHostView {
    rpc::read::<ConnectHost, _>(env, &action, host_view).await
}

pub async fn wait(env: &str, revision: String) -> ConnectHostView {
    if let Err(e) = rpc::call::<ConnectWait>(env, &revision).await {
        return ConnectHostView::failed(e);
    }
    host(env, HostAction::Status).await
}

async fn link(env: &str) -> Result<(), rpc::Failure> {
    let (account, challenge) = perform(async {
        let account = Storage::local()?.active().await?;
        let challenge = account.challenge().await?;
        Ok((account, challenge))
    })
    .await
    .map_err(code)?;
    let proof = rpc::call::<ConnectProof>(env, &challenge).await?;
    let linked = perform(async move { account.register(&proof).await })
        .await
        .map_err(code)?;
    rpc::call::<ConnectInstall>(env, &linked).await?;
    Ok(())
}

pub async fn link_host(env: &str) -> ConnectHostView {
    if let Err(e) = link(env).await {
        return ConnectHostView::failed(e);
    }
    host(env, HostAction::Status).await
}

pub async fn unlink_host(env: &str) -> ConnectHostView {
    let pending = match rpc::call::<ConnectHost>(env, &HostAction::Unlink { account: None }).await {
        Ok(p) => p,
        Err(e) => return ConnectHostView::failed(e),
    };
    let Some(relay) = pending.relay.clone() else {
        return host_view(pending);
    };
    let id = pending.environment_id.clone();
    let user = pending.cloud_user_id.clone();
    let expected = relay.clone();
    match perform(async move {
        let account = Storage::local()?.active().await?;
        if account.config.relay != expected {
            return Err(Failure::Authentication);
        }
        account.remove_link(&id, user.as_deref()).await
    })
    .await
    {
        Ok(()) => host(env, HostAction::ConfirmUnlink { relay }).await,
        Err(e) => ConnectHostView {
            error: Some(code(e)),
            ..host_view(pending)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_host_prompts_for_reenable_only_on_a_different_relay() {
        let mut status = HostStatus {
            revision: "before".into(),
            environment_id: "machine".into(),
            cloud_user_id: None,
            relay: None,
            endpoint: None,
            tunnel: TunnelStatus::Unlinked,
            can_link: true,
            can_manage_devices: true,
            can_change_policy: true,
            require_approval: false,
            devices: vec![],
        };
        assert!(!host_view(status.clone()).relay_changed);
        status.relay = Some("https://old.invalid".into());
        status.tunnel = TunnelStatus::Online;
        assert!(host_view(status.clone()).relay_changed);
        status.relay = Some(account::configured_relay().unwrap());
        assert!(!host_view(status).relay_changed);
    }
}
