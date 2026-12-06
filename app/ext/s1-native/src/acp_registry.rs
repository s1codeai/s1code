use nsh_core::prelude::*;
use s1_protocol::acp_registry::{
    AcpRegistryAvailability, AcpRegistryDistribution, AcpRegistryFailure, AcpRegistryPrepareParams,
    AcpRegistryTarget,
};
use s1_protocol::ops::{AcpRegistryList, AcpRegistryPrepare, Empty};

use crate::session;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum RegistryDistribution {
    Binary,
    Npx,
    Uvx,
}

impl From<AcpRegistryDistribution> for RegistryDistribution {
    fn from(distribution: AcpRegistryDistribution) -> Self {
        match distribution {
            AcpRegistryDistribution::Binary => Self::Binary,
            AcpRegistryDistribution::Npx => Self::Npx,
            AcpRegistryDistribution::Uvx => Self::Uvx,
        }
    }
}

impl From<RegistryDistribution> for AcpRegistryDistribution {
    fn from(distribution: RegistryDistribution) -> Self {
        match distribution {
            RegistryDistribution::Binary => Self::Binary,
            RegistryDistribution::Npx => Self::Npx,
            RegistryDistribution::Uvx => Self::Uvx,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum RegistryAvailability {
    Installed,
    NeedsInstall,
    RunnerUnavailable,
}

impl From<AcpRegistryAvailability> for RegistryAvailability {
    fn from(availability: AcpRegistryAvailability) -> Self {
        match availability {
            AcpRegistryAvailability::Installed => Self::Installed,
            AcpRegistryAvailability::NeedsInstall => Self::NeedsInstall,
            AcpRegistryAvailability::RunnerUnavailable => Self::RunnerUnavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum RegistryFailure {
    Disconnected,
    RegistryUnavailable,
    CatalogChanged,
    ConfirmationRequired,
    RunnerUnavailable,
    DownloadFailed,
    ChecksumMismatch,
    ArchiveInvalid,
    InstallFailed,
}

impl From<AcpRegistryFailure> for RegistryFailure {
    fn from(failure: AcpRegistryFailure) -> Self {
        match failure {
            AcpRegistryFailure::RegistryUnavailable => Self::RegistryUnavailable,
            AcpRegistryFailure::CatalogChanged => Self::CatalogChanged,
            AcpRegistryFailure::ConfirmationRequired => Self::ConfirmationRequired,
            AcpRegistryFailure::RunnerUnavailable => Self::RunnerUnavailable,
            AcpRegistryFailure::DownloadFailed => Self::DownloadFailed,
            AcpRegistryFailure::ChecksumMismatch => Self::ChecksumMismatch,
            AcpRegistryFailure::ArchiveInvalid => Self::ArchiveInvalid,
            AcpRegistryFailure::InstallFailed => Self::InstallFailed,
        }
    }
}

impl From<s1_protocol::RpcError> for RegistryFailure {
    fn from(error: s1_protocol::RpcError) -> Self {
        match error.code {
            s1_protocol::ErrorCode::Disconnected => Self::Disconnected,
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

async fn load(query: &str) -> Result<RegistryCatalogView, RegistryFailure> {
    let session = session::current().ok_or(RegistryFailure::Disconnected)?;
    let catalog = session.request::<AcpRegistryList>(&Empty {}).await??;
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

pub async fn search(query: &str) -> RegistryCatalogView {
    load(query)
        .await
        .unwrap_or_else(|error| RegistryCatalogView {
            error: Some(error),
            ..RegistryCatalogView::default()
        })
}

pub async fn prepare(
    agent_id: String,
    version: String,
    distribution: RegistryDistribution,
    install: bool,
) -> Option<RegistryFailure> {
    let Some(session) = session::current() else {
        return Some(RegistryFailure::Disconnected);
    };
    let target = AcpRegistryTarget {
        agent_id,
        version,
        distribution: distribution.into(),
    };
    match session
        .request::<AcpRegistryPrepare>(&AcpRegistryPrepareParams { target, install })
        .await
    {
        Ok(result) => result.err().map(RegistryFailure::from),
        Err(error) => Some(error.into()),
    }
}
