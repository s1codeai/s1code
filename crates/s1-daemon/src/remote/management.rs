use super::*;
use s1_protocol::{
    ErrorCode, Op, RpcError,
    ops::{
        AccessGet, ComputerClaim, ComputerFinish, ConnectProof, DeviceAccessSet, DeviceLeave,
        DeviceRevoke, DevicesList, Empty, NetworkAccessConfigure, OtherSessionsRevoke, PairIssue,
        PairRevoke, SessionRevoke, SharingConfigure,
    },
};

pub(super) fn rpc_error(error: AuthError) -> RpcError {
    match error {
        AuthError::Device => RpcError::new(ErrorCode::NotFound),
        AuthError::Store(err) => {
            tracing::error!(%err,"remote administration failed");
            RpcError::new(ErrorCode::Internal)
        }
        AuthError::Scope | AuthError::AgentsOff | AuthError::SharingOff => {
            RpcError::new(ErrorCode::InsufficientScope)
        }
        AuthError::ApprovalPending
        | AuthError::Denied
        | AuthError::Removed
        | AuthError::Invalid
        | AuthError::Request
        | AuthError::Proof(_) => RpcError::new(ErrorCode::InvalidParams),
        AuthError::Unavailable => RpcError::new(ErrorCode::Disconnected),
    }
}
async fn issue(
    engine: &Engine,
    origin: &Origin,
    options: &PairOptions,
    caller: Option<&Grants>,
) -> Result<PairingGrant, RpcError> {
    if options.serve_port == Some(0) || (!options.tailscale && options.serve_port.is_some()) {
        return Err(RpcError::new(ErrorCode::InvalidParams));
    }
    if options.ttl_seconds == Some(0) || options.label.as_ref().is_some_and(|s| s.len() > 256) {
        return Err(ErrorCode::InvalidParams.into());
    }
    if options.tailscale && caller.is_some() {
        return Err(ErrorCode::LocalOwnerRequired.into());
    }
    let default = if options.read_only {
        Grants::read_only()
    } else if options.owner {
        Grants::owner()
    } else {
        Grants::standard()
    };
    let grants = if options.scopes.is_empty() {
        match caller {
            Some(held) => held
                .intersect(&default)
                .ok_or(ErrorCode::InsufficientScope)?,
            None => default,
        }
    } else {
        if caller.is_some_and(|held| options.scopes.iter().any(|scope| !held.contains(*scope))) {
            return Err(ErrorCode::InsufficientScope.into());
        }
        Grants::from_scopes(&options.scopes)
    };
    let served = if options.tailscale {
        Some(
            origin
                .serve
                .enable(
                    options.serve_port.unwrap_or(443),
                    origin.address,
                    &origin.identity.id.to_string(),
                )
                .await
                .map_err(|reason| {
                    RpcError::new(ErrorCode::TailnetUnavailable).with("reason", reason.as_str())
                })?,
        )
    } else {
        None
    };
    let mut grant = origin
        .grant(engine, &grants, options, GrantKind::Client)
        .map_err(rpc_error)?;
    if let Some((url, ready)) = served {
        grant.endpoints.retain(|e| e.origin != url);
        grant.endpoints.insert(
            0,
            ShareEndpoint {
                origin: url.clone(),
                state: if ready {
                    ShareState::Ready
                } else {
                    ShareState::HttpsPending
                },
            },
        );
        grant.origin = url;
        grant.https_pending = !ready;
    }
    Ok(grant)
}
pub(crate) async fn admin(
    engine: &Engine,
    request: &s1_protocol::Request,
    caller: Option<(&str, &Grants)>,
) -> Result<serde_json::Value, s1_protocol::RpcError> {
    use s1_protocol::ops::{ServeConfigure, TailnetAccessConfigure};
    let origin = engine.remote.get().ok_or(ErrorCode::Disconnected)?;
    match request.op.as_str() {
        ConnectProof::NAME => {
            let p = request.params::<ConnectProof>()?;
            let proof = origin
                .connect
                .link_proof(engine, origin, &p.relay, &p.challenge)?;
            serde_json::to_value(proof)
        }
        s1_protocol::ops::ConnectInstall::NAME => {
            let config = request.params::<s1_protocol::ops::ConnectInstall>()?;
            let relay = config.relay_issuer.clone();
            let _gate = origin.connect.gate.lock().await;
            origin.connect.install(engine, origin, &relay, config)?;
            serde_json::to_value(Empty {})
        }
        s1_protocol::ops::ConnectHost::NAME => {
            let action = request.params::<s1_protocol::ops::ConnectHost>()?;
            let mut status = origin.connect.control(engine, origin, action).await?;
            if let Some((_, grants)) = caller {
                if !grants.contains(Scope::AccessRead) && !grants.contains(Scope::AccessWrite) {
                    status.devices.clear();
                }
                status.can_link = grants.contains(Scope::RelayConfigure);
                status.can_manage_devices = grants.contains(Scope::AccessWrite);
                status.can_change_policy = grants.contains(Scope::RelayWrite);
            }
            serde_json::to_value(status)
        }
        ComputerClaim::NAME => {
            let (session, grants) = caller.ok_or(ErrorCode::InsufficientScope)?;
            if grants.level() != AccessLevel::Standard {
                return Err(ErrorCode::InsufficientScope.into());
            }
            origin
                .invitations
                .claim(engine, session, request.params::<ComputerClaim>()?)?;
            serde_json::to_value(Empty {})
        }
        ComputerFinish::NAME if caller.is_none() => {
            origin
                .invitations
                .finish(request.params::<ComputerFinish>()?)?;
            serde_json::to_value(Empty {})
        }
        PairIssue::NAME => {
            let grant = issue(
                engine,
                origin,
                &request.params::<PairIssue>()?,
                caller.map(|(_, g)| g),
            )
            .await?;
            serde_json::to_value(grant)
        }
        NetworkAccessConfigure::NAME => {
            network_access_permission(engine, caller.is_none())?;
            let options = request.params::<NetworkAccessConfigure>()?;
            origin.network_access.configure(options.enabled)?;
            serde_json::to_value(Empty {})
        }
        TailnetAccessConfigure::NAME => {
            let options = request.params::<TailnetAccessConfigure>()?;
            origin.tailnet.configure(options.enabled).await?;
            serde_json::to_value(Empty {})
        }
        ServeConfigure::NAME => {
            if caller.is_some() {
                return Err(ErrorCode::LocalOwnerRequired.into());
            }
            configure_serve(origin, request.params::<ServeConfigure>()?).await?;
            serde_json::to_value(Empty {})
        }
        _other => return devices(engine, origin, request, caller),
    }
    .map_err(RpcError::internal)
}

fn devices(
    engine: &Engine,
    origin: &Origin,
    request: &s1_protocol::Request,
    caller: Option<(&str, &Grants)>,
) -> Result<serde_json::Value, RpcError> {
    match request.op.as_str() {
        AccessGet::NAME => {
            request.params::<AccessGet>()?;
            serde_json::to_value(snapshot(engine, origin, caller)?)
        }
        PairRevoke::NAME => {
            let p = request.params::<PairRevoke>()?;
            engine
                .store()
                .revoke_link(&p.id, engine.clock().now_ms())
                .map_err(rpc_error)?;
            origin.invitations.cancel(&p.id);
            serde_json::to_value(Empty {})
        }
        SessionRevoke::NAME | OtherSessionsRevoke::NAME => {
            let target = if request.op == SessionRevoke::NAME {
                Some(request.params::<SessionRevoke>()?)
            } else {
                request.params::<OtherSessionsRevoke>()?;
                None
            };
            engine
                .store()
                .revoke_sessions(
                    caller.map(|(id, _)| id),
                    target.as_ref(),
                    engine.clock().now_ms(),
                )
                .map_err(rpc_error)?;
            if target.is_none() {
                origin.invitations.clear();
            }
            origin.sessions_changed();
            serde_json::to_value(Empty {})
        }
        DevicesList::NAME => {
            request.params::<DevicesList>()?;
            serde_json::to_value(origin.devices(engine).map_err(rpc_error)?)
        }
        DeviceRevoke::NAME => {
            let p = request.params::<DeviceRevoke>()?;
            engine
                .store()
                .remove_device(caller.map(|(id, _)| id), &p.id, engine.clock().now_ms())
                .map_err(rpc_error)?;
            origin.sessions_changed();
            serde_json::to_value(Empty {})
        }
        DeviceAccessSet::NAME => {
            let p = request.params::<DeviceAccessSet>()?;
            if caller.is_some_and(|(_, held)| p.scopes.iter().any(|scope| !held.contains(*scope))) {
                return Err(ErrorCode::InsufficientScope.into());
            }
            engine
                .store()
                .device_access(
                    caller.map(|(id, _)| id),
                    &p.id,
                    &Grants::from_scopes(&p.scopes),
                    engine.clock().now_ms(),
                )
                .map_err(rpc_error)?;
            origin.sessions_changed();
            serde_json::to_value(Empty {})
        }
        SharingConfigure::NAME => {
            let p = request.params::<SharingConfigure>()?;
            if p.enabled.is_some() && caller.is_some() {
                return Err(ErrorCode::LocalOwnerRequired.into());
            }
            engine
                .store()
                .configure_sharing(p.enabled, p.agents)
                .map_err(rpc_error)?;
            origin.sessions_changed();
            serde_json::to_value(Empty {})
        }
        DeviceLeave::NAME => {
            request.params::<DeviceLeave>()?;
            let (session, _) = caller.ok_or(ErrorCode::InvalidParams)?;
            engine
                .store()
                .leave(session, engine.clock().now_ms())
                .map_err(rpc_error)?;
            origin.sessions_changed();
            serde_json::to_value(Empty {})
        }
        other => return Err(RpcError::new(ErrorCode::UnknownOp).with("op", other)),
    }
    .map_err(RpcError::internal)
}

fn network_access_permission(engine: &Engine, owner: bool) -> Result<(), ErrorCode> {
    if !owner {
        return Err(ErrorCode::LocalOwnerRequired);
    }
    engine.restart_unavailable().map_or(Ok(()), Err)
}

fn snapshot(
    engine: &Engine,
    origin: &Origin,
    caller: Option<(&str, &Grants)>,
) -> Result<AccessSnapshot, RpcError> {
    let local = Grants::standard();
    let (current, grants) = caller.map_or((None, &local), |(id, g)| (Some(id), g));
    let mut snapshot = engine
        .store()
        .access_snapshot(current, grants, engine.clock().now_ms(), &|session| {
            origin.sockets.locked().contains_key(session)
        })
        .map_err(rpc_error)?;
    let sharing = engine.store().sharing().map_err(rpc_error)?;
    snapshot.sharing = sharing.enabled;
    snapshot.agents = Some(sharing.agents);
    snapshot.endpoints = origin.share_endpoints(engine).map_err(rpc_error)?.1;
    snapshot.can_configure_serve = caller.is_none();
    if grants.contains(Scope::RelayConfigure) || caller.is_none() {
        snapshot.tailnet_access = origin.tailnet.preference();
    }
    snapshot.network_access = origin
        .network_access
        .snapshot(
            origin.address,
            origin.dual_stack,
            network_access_permission(engine, caller.is_none()).is_ok(),
        )
        .map_err(RpcError::internal)?;
    Ok(snapshot)
}

async fn configure_serve(origin: &Origin, options: ServeOptions) -> Result<(), RpcError> {
    if options.port == Some(0) {
        return Err(ErrorCode::InvalidParams.into());
    }
    let result = if options.enabled {
        origin
            .serve
            .enable(
                options.port.unwrap_or(443),
                origin.address,
                &origin.identity.id.to_string(),
            )
            .await
            .map(|_| ())
    } else {
        origin.serve.disable(origin.address).await
    };
    result.map_err(|e| RpcError::new(ErrorCode::TailnetUnavailable).with("reason", e.as_str()))?;
    Ok(())
}
