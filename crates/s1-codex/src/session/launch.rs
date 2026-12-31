use std::sync::Arc;

use s1_provider::{SessionConfig, StartError};
use serde_json::Value;

use super::{Input, Policy};
use crate::errors;
use crate::pool::{ModelChoice, Pool};
use crate::rpc::{AppServer, Route, RpcError};
use crate::wire;

pub enum Launch {
    Started(Value),
    Compacting,
    Failed(String),
    Lost,
}

pub(super) fn start_error_detail(error: StartError) -> String {
    match error {
        StartError::NotInstalled(detail)
        | StartError::AuthRequired(detail)
        | StartError::Failed(detail) => detail,
    }
}

pub(super) struct LaunchTask {
    pub(super) pool: Arc<Pool>,
    pub(super) id: u64,
    pub(super) config: SessionConfig,
    pub(super) cwd: String,
    pub(super) server: Arc<AppServer>,
    pub(super) native_id: String,
    pub(super) model: Option<String>,
    pub(super) effort: Option<String>,
    pub(super) service_tier: Option<String>,
    pub(super) policy: Policy,
    pub(super) route: Route,
    pub(super) attached: bool,
    pub(super) generation: u64,
    pub(super) input: Vec<Value>,
    pub(super) compact: bool,
}

pub(super) fn launch_outcome(
    result: Result<Value, RpcError>,
    started: fn(Value) -> Launch,
) -> Launch {
    match result {
        Ok(value) => started(value),
        Err(RpcError::Remote { code, message })
            if errors::is_active_writer_error(code, &message) =>
        {
            Launch::Failed(wire::THREAD_IN_USE_MESSAGE.to_owned())
        }
        Err(RpcError::Remote { message, .. }) => Launch::Failed(message),
        Err(_) => Launch::Lost,
    }
}

impl LaunchTask {
    pub(super) async fn run(self) {
        let outcome = self.start().await;
        let _ = self.route.send(Input::Launched {
            generation: self.generation,
            outcome,
        });
    }

    async fn start(&self) -> Launch {
        let (server, thread_id) = if self.attached {
            (self.server.clone(), self.native_id.clone())
        } else {
            match self
                .pool
                .open_thread(
                    &self.config,
                    &self.route,
                    Some(&self.native_id),
                    ModelChoice::Known(self.model.clone()),
                )
                .await
            {
                Ok(opened) => {
                    self.pool
                        .attach(self.id, opened.server.id(), &opened.native_id);
                    let _ = self.route.send(Input::Attached {
                        server: opened.server.clone(),
                        native_id: opened.native_id.clone(),
                        events: opened.events,
                    });
                    (opened.server, opened.native_id)
                }
                Err(error) => return Launch::Failed(start_error_detail(error)),
            }
        };
        if self.compact {
            let started = server
                .request_deadline(
                    "thread/compact/start",
                    wire::thread_id_params(&thread_id),
                    None,
                )
                .await;
            return launch_outcome(started, |_| Launch::Compacting);
        }
        let summary = match server
            .request_deadline("config/read", wire::config_read_params(&self.cwd), None)
            .await
        {
            Ok(result) => wire::configured_reasoning_summary(&result).unwrap_or("auto"),
            Err(RpcError::Unresponsive(_)) => return Launch::Lost,
            Err(_) => "auto",
        };
        let runtime = s1_provider::RuntimeInfo {
            harness: "Codex",
            model: self.model.as_deref(),
            model_name: None,
            effort: self.effort.as_deref(),
        };
        let instructions: Vec<_> = self
            .config
            .instructions
            .iter()
            .cloned()
            .chain([runtime.instruction()])
            .collect();
        let params = wire::turn_start_params(wire::TurnStart {
            thread_id: &thread_id,
            input: self.input.clone(),
            cwd: &self.cwd,
            model: self.model.as_deref(),
            effort: self.effort.as_deref(),
            service_tier: self.service_tier.as_deref(),
            summary,
            mode: self.policy.mode,
            extra_roots: &self.config.extra_roots,
            interaction_mode: self.policy.interaction,
            additional_context: wire::additional_context(&instructions),
        });
        let started = server.request_deadline("turn/start", params, None).await;
        launch_outcome(started, Launch::Started)
    }
}
