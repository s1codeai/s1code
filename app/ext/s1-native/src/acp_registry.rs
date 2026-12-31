use nsh_core::prelude::*;
use s1_client_core::acp_registry::Listing;
use s1_protocol::acp_registry::{AcpRegistryPrepareParams, AcpRegistryTarget};
use s1_protocol::ops::{AcpRegistryList, AcpRegistryPrepare, Empty};

use crate::codes::{FailureCode, RegistryAvailability, RegistryDistribution, RegistryFailure};
use crate::reads;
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
    pub authors: String,
    pub version: String,
    pub description: String,
    pub about_url: Option<String>,
    pub distribution: RegistryDistribution,
    pub availability: RegistryAvailability,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct RegistryCatalogView {
    pub agents: Vec<RegistryAgentView>,
    pub error: Option<RegistryFailure>,
}

async fn fetch(env_id: &str) -> Result<Vec<RegistryAgentView>, RegistryFailure> {
    let catalog = rpc::call::<AcpRegistryList>(env_id, &Empty {}).await??;
    Ok(catalog
        .agents
        .into_iter()
        .map(|agent| RegistryAgentView {
            agent_id: agent.target.agent_id,
            name: agent.name,
            authors: agent.authors.join(" "),
            version: agent.target.version,
            description: agent.description,
            about_url: agent.about_url,
            distribution: agent.target.distribution.into(),
            availability: agent.availability.into(),
        })
        .collect())
}

pub async fn list(env_id: String) -> RegistryCatalogView {
    let machine = env_id.clone();
    let read = async move {
        match fetch(&machine).await {
            Ok(agents) => RegistryCatalogView {
                agents,
                error: None,
            },
            Err(error) => RegistryCatalogView {
                agents: Vec::new(),
                error: Some(error),
            },
        }
    };
    reads::load(
        &reads::REGISTRIES,
        Some(env_id.clone()),
        Some(env_id),
        read,
        |catalog| catalog.error.is_none().then_some(1),
    )
    .await
}

pub fn search(agents: Vec<RegistryAgentView>, query: &str) -> Vec<RegistryAgentView> {
    s1_client_core::acp_registry::search(agents, query, |agent| Listing {
        id: &agent.agent_id,
        name: &agent.name,
        authors: &agent.authors,
        description: &agent.description,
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
    let answer = rpc::call::<AcpRegistryPrepare>(env_id, &params).await;
    reads::recheck_registry(env_id);
    match answer {
        Ok(result) => result.err().map(RegistryFailure::from),
        Err(failure) => Some(failure.into()),
    }
}
