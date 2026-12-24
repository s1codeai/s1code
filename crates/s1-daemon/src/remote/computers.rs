use super::{AuthError, Engine, GrantKind, Origin, dpop, management};
use crate::sync::LockExt;
use s1_protocol::{
    ErrorCode, Op, Request, RpcError,
    ops::{ComputerInvite, ComputerRespond, ComputerWait},
    remote::{ComputerClaim, ComputerReceipt, ComputerReply, Grants, PairOptions, PairingGrant},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::oneshot;
use uuid::Uuid;

const MAX_PENDING: usize = 32;
const RETURN_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Invitations(Mutex<HashMap<String, Pending>>);

pub(crate) struct Issuer {
    engine: Arc<Engine>,
    id: Uuid,
}

impl Issuer {
    pub(crate) fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            id: Uuid::new_v4(),
        }
    }

    pub(crate) fn issue(&self, request: &Request) -> Result<serde_json::Value, RpcError> {
        request.params::<ComputerInvite>()?;
        let engine = &self.engine;
        let origin = engine.remote.get().ok_or(ErrorCode::Disconnected)?;
        let grant = origin
            .grant(
                engine,
                &Grants::standard(),
                &PairOptions::default(),
                GrantKind::Computer,
            )
            .map_err(management::rpc_error)?;
        let now = engine.clock().now_ms();
        if let Err(error) = origin.invitations.register(self.id, &grant, now) {
            engine
                .store()
                .revoke_link(&grant.id, now)
                .map_err(management::rpc_error)?;
            return Err(error);
        }
        serde_json::to_value(grant).map_err(RpcError::internal)
    }
}

impl Drop for Issuer {
    fn drop(&mut self) {
        let Some(origin) = self.engine.remote.get() else {
            return;
        };
        let ids: Vec<_> = origin
            .invitations
            .0
            .locked()
            .extract_if(|_, entry| entry.issuer == self.id)
            .filter_map(|(id, entry)| entry.session.is_none().then_some(id))
            .collect();
        let now = self.engine.clock().now_ms();
        for id in ids {
            if let Err(error) = self.engine.store().revoke_link(&id, now)
                && !matches!(error, AuthError::Device)
            {
                tracing::warn!(%id, ?error, "could not withdraw the computer invitation");
            }
        }
    }
}

struct Pending {
    issuer: Uuid,
    expires: i64,
    digest: String,
    session: Option<String>,
    send: Option<oneshot::Sender<ComputerReply>>,
    receive: Option<oneshot::Receiver<ComputerReply>>,
    receipt: Option<oneshot::Sender<bool>>,
}

pub(super) fn digest(code: &str) -> String {
    format!("computer:{}", dpop::digest(code))
}

impl Invitations {
    fn register(&self, issuer: Uuid, grant: &PairingGrant, now: i64) -> Result<(), RpcError> {
        let mut pending = self.0.locked();
        pending.retain(|_, entry| entry.expires > now);
        if pending.len() >= MAX_PENDING {
            return Err(ErrorCode::ServerBusy.into());
        }
        let (send, receive) = oneshot::channel();
        pending.insert(
            grant.id.clone(),
            Pending {
                issuer,
                expires: grant.expires_at,
                digest: digest(&grant.code),
                session: None,
                send: Some(send),
                receive: Some(receive),
                receipt: None,
            },
        );
        Ok(())
    }

    pub(super) fn redeem(
        &self,
        digest: &str,
        now: i64,
        exchange: impl FnOnce() -> Result<crate::store::remote::Session, AuthError>,
    ) -> Result<Grants, AuthError> {
        let mut pending = self.0.locked();
        let entry = pending
            .values_mut()
            .find(|p| p.digest == digest && p.session.is_none() && p.expires > now)
            .ok_or(AuthError::Invalid)?;
        let issued = exchange()?;
        entry.session = Some(issued.id);
        Ok(issued.grants)
    }

    pub(super) fn claim(
        &self,
        engine: &Engine,
        session: &str,
        claim: ComputerClaim,
    ) -> Result<(), RpcError> {
        if claim.code.len() != 12 || claim.label.trim().is_empty() || claim.label.len() > 256 {
            return Err(ErrorCode::InvalidParams.into());
        }
        let now = engine.clock().now_ms();
        let code = digest(&claim.code);
        let mut pending = self.0.locked();
        if pending
            .values()
            .any(|entry| entry.session.as_deref() == Some(session) && entry.expires > now)
        {
            return Err(ErrorCode::AlreadyExists.into());
        }
        let entry = pending
            .values_mut()
            .find(|entry| entry.digest == code && entry.session.is_none() && entry.expires > now)
            .ok_or(ErrorCode::PermissionExpired)?;
        engine
            .store()
            .claim_computer(&code, session, claim.label.trim(), now)
            .map_err(management::rpc_error)?;
        entry.session = Some(session.to_owned());
        Ok(())
    }

    pub(super) fn cancel(&self, id: &str) {
        self.0.locked().remove(id);
    }

    pub(super) fn clear(&self) {
        self.0.locked().clear();
    }

    pub(super) fn finish(&self, receipt: ComputerReceipt) -> Result<(), RpcError> {
        let mut pending = self.0.locked();
        let entry = pending.get_mut(&receipt.id).ok_or(ErrorCode::NotFound)?;
        let tx = entry.receipt.take().ok_or(ErrorCode::NotFound)?;
        pending.remove(&receipt.id);
        tx.send(receipt.connected)
            .map_err(|_| ErrorCode::Disconnected.into())
    }

    async fn wait(&self, engine: &Engine, id: String) -> Result<ComputerReply, RpcError> {
        let (rx, remaining) = {
            let mut pending = self.0.locked();
            let entry = pending.get_mut(&id).ok_or(ErrorCode::NotFound)?;
            let remaining = entry.expires.saturating_sub(engine.clock().now_ms());
            let rx = entry.receive.take().ok_or(ErrorCode::AlreadyExists)?;
            (rx, Duration::from_millis(remaining.max(0) as u64))
        };
        let Ok(Ok(reply)) = tokio::time::timeout(remaining, rx).await else {
            self.cancel(&id);
            return Err(ErrorCode::PermissionExpired.into());
        };
        if reply.address.is_none() {
            self.cancel(&id);
        }
        Ok(reply)
    }

    async fn respond(
        &self,
        engine: &Engine,
        session: &str,
        reply: ComputerReply,
    ) -> Result<bool, RpcError> {
        if let Some(address) = &reply.address
            && !s1_client_core::net::remote::pairing::valid_return(address)
        {
            return Err(ErrorCode::InvalidParams.into());
        }
        let now = engine.clock().now_ms();
        let (id, ack) = {
            let mut pending = self.0.locked();
            let (id, entry) = pending
                .iter_mut()
                .find(|(_, p)| p.session.as_deref() == Some(session) && p.expires > now)
                .ok_or(ErrorCode::PermissionExpired)?;
            if !engine
                .store()
                .live_until(session, &Grants::standard(), now)
                .map_err(management::rpc_error)?
                .is_some_and(|(live, _)| live == session)
            {
                return Err(ErrorCode::PermissionExpired.into());
            }
            let send = entry.send.take().ok_or(ErrorCode::AlreadyResolved)?;
            let wants_return = reply.address.is_some();
            send.send(reply).map_err(|_| ErrorCode::Disconnected)?;
            if !wants_return {
                return Ok(false);
            }
            let (tx, ack) = oneshot::channel();
            entry.receipt = Some(tx);
            (id.clone(), ack)
        };
        let result = tokio::time::timeout(RETURN_TIMEOUT, ack).await;
        self.cancel(&id);
        result
            .map_err(|_| ErrorCode::RequestTimeout)?
            .map_err(|_| ErrorCode::Disconnected.into())
    }
}

pub(crate) async fn handle(
    engine: &Engine,
    origin: &Origin,
    request: &Request,
    session: Option<&str>,
) -> Result<serde_json::Value, RpcError> {
    if request.op == ComputerWait::NAME && session.is_none() {
        let id = request.params::<ComputerWait>()?.id;
        let reply = origin.invitations.wait(engine, id).await?;
        serde_json::to_value(reply).map_err(RpcError::internal)
    } else if request.op == ComputerRespond::NAME
        && let Some(session) = session
    {
        let reply = request.params::<ComputerRespond>()?;
        origin
            .invitations
            .respond(engine, session, reply)
            .await
            .map(serde_json::Value::Bool)
    } else {
        Err(ErrorCode::InsufficientScope.into())
    }
}
