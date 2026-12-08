use super::Engine;
use s1_protocol::update::{
    AgentUpdateParams, AgentUpdateResult, DaemonRelease, DaemonReleaseQuery, DaemonUpdateAccepted,
    DaemonUpdateParams,
};
use s1_protocol::{ErrorCode, RpcError};

impl Engine {
    pub(crate) async fn update_agent(
        &self,
        _params: AgentUpdateParams,
    ) -> Result<AgentUpdateResult, RpcError> {
        Err(ErrorCode::UpdateUnsupported.into())
    }

    pub(crate) async fn daemon_release(
        &self,
        _params: DaemonReleaseQuery,
    ) -> Result<Option<DaemonRelease>, RpcError> {
        Err(ErrorCode::UpdateUnsupported.into())
    }

    pub(crate) async fn update_daemon(
        &self,
        _params: DaemonUpdateParams,
    ) -> Result<DaemonUpdateAccepted, RpcError> {
        Err(ErrorCode::UpdateUnsupported.into())
    }
}
