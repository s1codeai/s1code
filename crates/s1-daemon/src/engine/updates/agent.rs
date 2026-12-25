use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use s1_protocol::update::{
    AgentUpdateFailure, AgentUpdateParams, AgentUpdateResult, AgentUpdateStatus,
};
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::engine::Engine;
use crate::sync::LockExt;

#[derive(Default)]
pub(crate) struct AgentUpdates {
    jobs: Mutex<HashMap<String, JoinHandle<()>>>,
    stopping: watch::Sender<bool>,
}

impl AgentUpdates {
    pub(crate) fn busy(&self) -> bool {
        self.jobs.locked().values().any(|job| !job.is_finished())
    }

    pub(in crate::engine) async fn shutdown(&self) {
        let jobs = {
            let mut jobs = self.jobs.locked();
            self.stopping.send_replace(true);
            std::mem::take(&mut *jobs)
        };
        for (id, job) in jobs {
            if let Err(error) = job.await {
                tracing::error!(agent_id = id, %error, "agent update task failed");
            }
        }
    }
}

impl Engine {
    pub(crate) async fn update_agent(
        self: &Arc<Self>,
        params: AgentUpdateParams,
    ) -> Result<AgentUpdateResult, RpcError> {
        let id = params.agent_id;
        let launcher = self.launcher();
        let spec = launcher
            .spec(&id)
            .ok_or_else(|| RpcError::new(ErrorCode::AgentNotFound).with("agent_id", id.as_str()))?;
        if !launcher.is_enabled(&id) {
            return Err(RpcError::new(ErrorCode::AgentDisabled).with("agent_id", id));
        }
        let mut jobs = self.agent_updates.jobs.locked();
        let mut stopping = self.agent_updates.stopping.subscribe();
        if *stopping.borrow() {
            return Err(ErrorCode::UpdateUnsupported.into());
        }
        jobs.retain(|_, job| !job.is_finished());
        if !jobs.contains_key(&id) {
            let request = launcher
                .maintenance_request(&id, spec.kind)
                .ok_or_else(|| {
                    RpcError::new(ErrorCode::UpdateUnsupported).with("agent_id", id.as_str())
                })?;
            let maintenance = launcher.maintenance.clone();
            maintenance.queue(&id);
            self.publish_agents();

            let engine = self.clone();
            let handle = tokio::spawn({
                let id = id.clone();
                async move {
                    let result = tokio::select! {
                        biased;
                        _ = stopping.wait_for(|stopping| *stopping) => Err(AgentUpdateFailure::Interrupted),
                        result = async {
                            let result = maintenance.run(
                                &id,
                                request,
                                engine.launcher(),
                                || engine.publish_agents(),
                            ).await;
                            engine.launcher().forget_catalogs();
                            let ids = engine.launcher().maintenance_siblings(spec.kind);
                            for id in &ids {
                                maintenance.forget(id);
                            }
                            engine.run_provider_checks(Some(ids)).await;
                            result
                        } => result
                    };
                    if let Err(failure) = &result {
                        tracing::warn!(agent_id = id, ?failure, "agent update failed");
                    } else if result == Ok(AgentUpdateStatus::Unchanged) {
                        tracing::info!(agent_id = id, "agent update left the version unchanged");
                    }
                    maintenance.finish(&id, result);
                    engine.publish_agents();
                }
            });
            jobs.insert(id, handle);
        }
        Ok(AgentUpdateResult {
            agents: self.agents(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::EnvEvent;
    use s1_protocol::model::AgentKind;
    use s1_protocol::update::VersionStatus;
    use s1_provider::{AgentRegistry, AgentSpec, Env, fake::FakeProvider};

    async fn engine() -> Arc<Engine> {
        let mut registry = AgentRegistry::empty();
        registry.upsert(AgentSpec::builtin(AgentKind::Fake));
        let launcher = crate::agent::launcher::Launcher::new(registry, Env::new())
            .with_provider(AgentKind::Fake, Arc::new(FakeProvider::default()));
        let store = crate::store::Store::open_in_memory().unwrap();
        let engine = Engine::new(Arc::new(store), Arc::new(launcher), "maintenance-test");
        assert!(engine.refresh_agents().await);
        engine
    }

    #[tokio::test]
    async fn maintenance_rpc_publishes_updates_after_the_request_returns() {
        let engine = engine().await;
        let work = engine.launcher().provider_work("fake").await;
        let mut events = engine.hub().subscribe_env();
        let reply = engine
            .update_agent(AgentUpdateParams {
                agent_id: "fake".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            reply.agents[0].update.as_ref().unwrap().status,
            AgentUpdateStatus::Queued
        );
        drop(reply);
        drop(work);
        let mut ran = false;
        loop {
            let frame = events.recv().await.unwrap();
            if let Some(EnvEvent::AgentsChanged { agents }) = frame.env_event() {
                let state = agents[0].update.as_ref().unwrap();
                ran |= state.status == AgentUpdateStatus::Running;
                if state.finished_at.is_some() {
                    assert!(ran);
                    assert_eq!(state.status, AgentUpdateStatus::Succeeded);
                    assert_eq!(
                        agents[0].version_advisory.as_ref().unwrap().status,
                        VersionStatus::Current
                    );
                    break;
                }
            }
        }
        engine.shutdown().await;
    }

    #[tokio::test]
    async fn maintenance_shutdown_interrupts_an_update_still_queued_for_work() {
        let engine = engine().await;
        let work = engine.launcher().provider_work("fake").await;
        engine
            .update_agent(AgentUpdateParams {
                agent_id: "fake".into(),
            })
            .await
            .unwrap();
        engine.shutdown().await;
        drop(work);
        let update = engine.agents().remove(0).update.unwrap();
        assert_eq!(update.status, AgentUpdateStatus::Failed);
        assert_eq!(update.failure, Some(AgentUpdateFailure::Interrupted));
        assert!(update.finished_at.is_some());
    }
}
