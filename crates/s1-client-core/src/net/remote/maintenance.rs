use super::{
    Failure, Hop, Http, Route, Saved, Status, Wake, bounded, dial_socket, hello_failure, renew,
};
use crate::net::session::{MaintenanceCall, SessionInbox, Watched, exchange, greet};
use s1_protocol::ops::{DaemonReleaseGet, DaemonUpdate};
use s1_protocol::update::{DaemonUpdateAccepted, ProtocolMismatchData};
use s1_protocol::{ErrorCode, Op, PROTOCOL_VERSION, ProtocolVersion, RpcError};
use s1_transport::Connection;
use std::time::Duration;
use tokio::sync::watch;

pub(super) async fn diagnose<'a>(
    client: &Http,
    entry: &mut Saved,
    candidates: impl Iterator<Item = &'a Route>,
    status: &mut Status,
    recovery: &mut Option<Route>,
) -> Failure {
    let mut failure = Failure::DaemonUpdateRequired;
    for route in candidates {
        let mut hop = Hop::Ticket;
        match open(client, entry, route, &mut hop).await {
            Ok((_, data)) => {
                status.route_outcome(route, Hop::Hello, Some(Failure::DaemonUpdateRequired));
                status.server_version = Some(data.daemon_version.clone());
                status.maintenance = Some(data);
                *recovery = Some(route.clone());
                return Failure::DaemonUpdateRequired;
            }
            Err(error) => {
                status.route_outcome(route, hop, Some(error));
                if matches!(
                    error,
                    Failure::ClientUpdateRequired | Failure::IdentityMismatch
                ) {
                    return error;
                }
                if matches!(
                    error,
                    Failure::ApprovalPending
                        | Failure::Authentication
                        | Failure::EndpointUnavailable
                        | Failure::Timeout
                ) {
                    failure = error;
                }
            }
        }
    }
    failure
}

async fn open(
    client: &Http,
    entry: &mut Saved,
    route: &Route,
    hop: &mut Hop,
) -> Result<(Connection, ProtocolMismatchData), Failure> {
    *hop = Hop::Ticket;
    renew(client, entry, route).await?;
    let (mut conn, _) = dial_socket(client, entry, route, hop, true).await?;
    *hop = Hop::Hello;
    let data = bounded(
        handshake(&mut conn, &entry.id, PROTOCOL_VERSION),
        Duration::from_secs(15),
    )
    .await?;
    Ok((conn, data))
}

pub(crate) async fn handshake(
    conn: &mut Connection,
    id: &str,
    protocol: ProtocolVersion,
) -> Result<ProtocolMismatchData, Failure> {
    let error = greet(
        conn,
        "s1code",
        s1_protocol::update::VERSION,
        Some(id),
        protocol,
    )
    .await
    .err()
    .ok_or(Failure::EndpointUnavailable)?;
    if error.code != ErrorCode::ProtocolMismatch {
        return Err(hello_failure(error));
    }
    let data = ProtocolMismatchData::from_error(error).map_err(|_| Failure::InvalidResponse)?;
    match super::major_mismatch(protocol.major, data.protocol_version.major) {
        Some(Failure::DaemonUpdateRequired) => Ok(data),
        Some(error) => Err(error),
        None => Err(Failure::InvalidResponse),
    }
}

pub(super) enum Next {
    Wake,
    Restarting,
    Closed,
}

pub(super) async fn wait(
    entry: &mut Saved,
    route: &Route,
    wake: &mut watch::Receiver<Wake>,
    inbox: &mut SessionInbox,
    watched: &mut Watched,
) -> Next {
    loop {
        let call = tokio::select! {
            changed = wake.changed() => return if changed.is_ok() { Next::Wake } else { Next::Closed },
            call = inbox.maintenance(watched) => call,
        };
        let Some(call) = call else {
            return Next::Closed;
        };
        if call.reply.is_closed() {
            continue;
        }
        let result = request(entry, route, &call).await;
        let restarting = result.as_ref().is_ok_and(|(restarting, _)| *restarting);
        let _ = call.reply.send(result.map(|(_, value)| value));
        if restarting {
            return Next::Restarting;
        }
    }
}

async fn request(
    entry: &mut Saved,
    route: &Route,
    call: &MaintenanceCall,
) -> Result<(bool, serde_json::Value), RpcError> {
    let params = if call.request.op == DaemonUpdate::NAME {
        Some(call.request.params::<DaemonUpdate>()?)
    } else if call.request.op == DaemonReleaseGet::NAME {
        None
    } else {
        return Err(ErrorCode::HandshakeRequired.into());
    };
    let (mut conn, data) = async { open(&super::http()?, entry, route, &mut Hop::Ticket).await }
        .await
        .map_err(rpc_error)?;
    if params.is_some() && data.update.daemon_update_denied {
        return Err(ErrorCode::InsufficientScope.into());
    }
    let response = tokio::select! {
        reply = exchange(&mut conn, &call.request) => reply?,
        () = super::delay(crate::updates::RECONNECT_TIMEOUT) => return Err(ErrorCode::Disconnected.into()),
    };
    let value = response.into_result()?;
    let restarting = if let Some(params) = params {
        let accepted: DaemonUpdateAccepted =
            serde_json::from_value(value.clone()).map_err(RpcError::internal)?;
        !params.stage_only
            && crate::updates::accepted_update_id(&accepted, &params.target_version).is_some()
    } else {
        false
    };
    Ok((restarting, value))
}

fn rpc_error(error: Failure) -> RpcError {
    let code = if error == Failure::Permission {
        ErrorCode::InsufficientScope
    } else if matches!(
        error,
        Failure::Unsupported | Failure::ClientUpdateRequired | Failure::DaemonUpdateRequired
    ) {
        ErrorCode::ProtocolMismatch
    } else {
        ErrorCode::Disconnected
    };
    RpcError::new(code).with("reason", error.to_string())
}
