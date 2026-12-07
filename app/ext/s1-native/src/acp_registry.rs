use nsh_core::prelude::*;
use s1_protocol::acp_registry::{AcpRegistryPrepareParams, AcpRegistryTarget};
use s1_protocol::ops::{AcpRegistryList, AcpRegistryPrepare, Empty};

use crate::codes::{FailureCode, RegistryAvailability, RegistryDistribution, RegistryFailure};
use crate::rpc::{self, Failure};

impl From<Failure> for RegistryFailure {
    fn from(failure: Failure) -> Self {
        match failure.code {
            FailureCode::Disconnected => Self::Disconnected,
            _ => Self::RegistryUnavailable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct RegistryAgentView {
    pub agent_id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub about_url: Option<String>,
    pub distribution: RegistryDistribution,
    pub availability: RegistryAvailability,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RegistryCatalogView {
    pub agents: Vec<RegistryAgentView>,
    pub total: u32,
    pub stale: bool,
    pub error: Option<RegistryFailure>,
}

async fn load(env_id: &str, query: &str) -> Result<RegistryCatalogView, RegistryFailure> {
    let catalog = rpc::call::<AcpRegistryList>(env_id, &Empty {}).await??;
    let total = catalog.agents.len() as u32;
    let stale = catalog.stale;
    let agents = s1_client_core::acp_registry::search(catalog, query)
        .into_iter()
        .map(|agent| RegistryAgentView {
            agent_id: agent.target.agent_id,
            name: agent.name,
            version: agent.target.version,
            description: agent.description,
            about_url: agent.about_url,
            distribution: agent.target.distribution.into(),
            availability: agent.availability.into(),
        })
        .collect();
    Ok(RegistryCatalogView {
        agents,
        total,
        stale,
        error: None,
    })
}

pub async fn search(env_id: &str, query: &str) -> RegistryCatalogView {
    load(env_id, query)
        .await
        .unwrap_or_else(|error| RegistryCatalogView {
            error: Some(error),
            ..RegistryCatalogView::default()
        })
}

pub async fn prepare(
    env_id: &str,
    agent_id: String,
    version: String,
    distribution: RegistryDistribution,
    install: bool,
) -> Option<RegistryFailure> {
    let target = AcpRegistryTarget {
        agent_id,
        version,
        distribution: distribution.into(),
    };
    let params = AcpRegistryPrepareParams { target, install };
    match rpc::call::<AcpRegistryPrepare>(env_id, &params).await {
        Ok(result) => result.err().map(RegistryFailure::from),
        Err(failure) => Some(failure.into()),
    }
}
