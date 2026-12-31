use crate::{
    bridge::ActionResult,
    codes::FailureCode,
    live::{Session, remote},
    rpc,
    state::LOCAL,
};
use nsh_core::prelude::*;
use s1_client_core::net::remote::pairing;
use s1_protocol::{
    ops::{
        ComputerFinish, ComputerRespond, ComputerWait, Empty, EnvironmentDescribe, PairIssue,
        PairRevoke, TailnetAccessConfigure,
    },
    remote::{
        ComputerAddress, ComputerReceipt, ComputerReply, DeviceRef, NetworkAccessOptions,
        PairOptions,
    },
};

#[derive(Clone, Copy, PartialEq, PropEnum)]
pub enum ComputerAccess {
    OneWay,
    Both,
    EnableTailnet,
}

pub async fn revoke(id: String) {
    if let Err(failure) = rpc::call::<PairRevoke>(LOCAL, &DeviceRef { id }).await
        && failure.code != FailureCode::NotFound
    {
        eprintln!(
            "Could not revoke unused computer invitation: {:?}",
            failure.code
        );
    }
}

pub async fn wait(id: String) -> ActionResult {
    let local = match rpc::session(LOCAL) {
        Ok(session) => session,
        Err(err) => return ActionResult::failed(err.code),
    };
    let returns = match remote::perform(pairing::Returns::capture()).await {
        Ok(returns) => returns,
        Err(failure) => {
            revoke(id).await;
            return ActionResult::failed(remote::code(failure));
        }
    };
    let host = match local.request::<EnvironmentDescribe>(&Empty {}).await {
        Ok(host) => host,
        Err(err) => return ActionResult::failed(err.code),
    };
    let address = match local
        .request::<ComputerWait>(&DeviceRef { id: id.clone() })
        .await
    {
        Ok(ComputerReply {
            address: Some(address),
        }) => address,
        Ok(ComputerReply { address: None }) => return ActionResult::ok(),
        Err(err) => return ActionResult::failed(err.code),
    };
    let result = remote::accept_return(address, host.label, returns).await;
    let receipt = ComputerReceipt {
        id,
        connected: result.ok,
    };
    if let Err(err) = local.request::<ComputerFinish>(&receipt).await {
        eprintln!("Computer connection receipt failed: {}", err.code);
        if result.ok {
            return ActionResult {
                id: result.id,
                ..ActionResult::failed(err.code)
            };
        }
    }
    result
}

async fn send_return(remote: &Session, access: ComputerAccess) -> Result<(), FailureCode> {
    let local = rpc::session(LOCAL).map_err(|e| e.code)?;
    if access == ComputerAccess::EnableTailnet {
        local
            .request::<TailnetAccessConfigure>(&NetworkAccessOptions { enabled: true })
            .await
            .map_err(|e| FailureCode::from(e.code))?;
    }
    let host = local
        .request::<EnvironmentDescribe>(&Empty {})
        .await
        .map_err(|e| FailureCode::from(e.code))?;
    let grant = local
        .request::<PairIssue>(&PairOptions {
            owner: true,
            ttl_seconds: Some(60),
            ..Default::default()
        })
        .await
        .map_err(|e| FailureCode::from(e.code))?;
    let address = ComputerAddress {
        environment_id: host.environment_id,
        origins: pairing::computer_origins(&grant.endpoints),
        code: grant.code,
    };
    let result = if pairing::valid_return(&address) {
        match remote
            .request::<ComputerRespond>(&ComputerReply {
                address: Some(address),
            })
            .await
        {
            Ok(true) => Ok(()),
            Ok(false) => Err(FailureCode::RemoteEndpointUnavailable),
            Err(e) => Err(e.code.into()),
        }
    } else {
        Err(FailureCode::RemoteEndpointUnavailable)
    };
    revoke(grant.id).await;
    result
}

pub async fn respond(env: String, access: ComputerAccess) -> ActionResult {
    let result = match rpc::session(&env) {
        Err(e) => Err(e.code),
        Ok(session) if access == ComputerAccess::OneWay => session
            .request::<ComputerRespond>(&ComputerReply::default())
            .await
            .map(|_| ())
            .map_err(|e| e.code.into()),
        Ok(session) => send_return(&session, access).await,
    };
    match result {
        Ok(()) => ActionResult::with_id(env),
        Err(code) => ActionResult {
            id: Some(env),
            ..ActionResult::failed(code)
        },
    }
}
