use super::{
    Failure, Hop, Http, Route, Saved, Status, Wake, bounded, dial_socket, hello_failure, renew,
};
use crate::net::session::{MaintenanceCall, SessionInbox, Watched, exchange, greet};
use s1_protocol::ops::{DaemonReleaseGet, DaemonUpdate};
use s1_protocol::update::{DaemonUpdateAccepted, ProtocolMismatchData};
use s1_protocol::{ErrorCode, Op, PROTOCOL_VERSION, ProtocolVersion, Request, RpcError};
use s1_transport::Connection;
use std::time::Duration;
use tokio::sync::{oneshot, watch};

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
                        | Failure::RequestDenied
                        | Failure::DeviceRemoved
                        | Failure::SharingOff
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
    let mut conn = dial_socket(client, entry, route, hop, true).await?;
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
        return Err(hello_failure(&error));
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
        let MaintenanceCall {
            request: rpc,
            reply,
        } = call;
        if let Some(next) = complete(wake.clone(), request(entry, route, &rpc), reply).await {
            return next;
        }
    }
}

async fn complete(
    mut lifecycle: watch::Receiver<Wake>,
    response: impl Future<Output = Result<(bool, serde_json::Value), RpcError>>,
    reply: oneshot::Sender<Result<serde_json::Value, RpcError>>,
) -> Option<Next> {
    let result = tokio::select! {
        biased;
        state = lifecycle.wait_for(|state| !state.online) => {
            return Some(if state.is_ok() { Next::Wake } else { Next::Closed });
        }
        result = response => result,
    };
    let next = match &result {
        Ok((true, _)) => Some(Next::Restarting),
        Err(error)
            if matches!(
                error.code,
                ErrorCode::Disconnected | ErrorCode::ProtocolMismatch
            ) =>
        {
            Some(Next::Wake)
        }
        Ok((false, _)) | Err(_) => None,
    };
    let _ = reply.send(result.map(|(_, value)| value));
    next
}

async fn request(
    entry: &mut Saved,
    route: &Route,
    rpc: &Request,
) -> Result<(bool, serde_json::Value), RpcError> {
    let params = if rpc.op == DaemonUpdate::NAME {
        Some(rpc.params::<DaemonUpdate>()?)
    } else if rpc.op == DaemonReleaseGet::NAME {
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
        reply = exchange(&mut conn, rpc) => reply?,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::future;

    #[tokio::test(start_paused = true)]
    async fn removing_a_machine_closes_an_inflight_maintenance_request() {
        let (owner, wake) = watch::channel(Wake::default());
        let (reply, received) = oneshot::channel();
        let response = async {
            drop(owner);
            future::pending().await
        };
        let result = tokio::time::timeout(Duration::from_secs(1), complete(wake, response, reply))
            .await
            .unwrap();
        assert!(matches!(result, Some(Next::Closed)));
        assert!(received.await.is_err());
    }

    #[tokio::test]
    async fn a_changed_endpoint_returns_to_normal_discovery() {
        let (_owner, wake) = watch::channel(Wake::default());
        let (reply, received) = oneshot::channel();
        let response = future::ready(Err(ErrorCode::Disconnected.into()));
        assert!(matches!(
            complete(wake, response, reply).await,
            Some(Next::Wake)
        ));
        assert_eq!(
            received.await.unwrap().unwrap_err().code,
            ErrorCode::Disconnected
        );
    }
}
