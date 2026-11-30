use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ThreadId;
use s1_protocol::model::{ThreadStatus, now_ms};
use s1_protocol::ops::{
    AgentList, Empty, EnvSnapshot, Hello, HelloParams, HelloResult, MessageAccepted, MessageSend,
    PermissionResolve, ProjectCreate, RunCancel, ThreadCreate, ThreadFreshContext, ThreadUpdate,
};
use s1_protocol::permission::PermissionMode;
use s1_protocol::rpc::{Op, Request};
use s1_protocol::version::PROTOCOL_VERSION;
use s1_protocol::{ErrorCode, RpcError};
use serde_json::Value;

use crate::hub::Hub;
use crate::launcher::AgentLauncher;
use crate::runtime::{self, Command, RuntimeHandle, Shared};
use crate::store::{Enqueued, NewThread, RecoveryReport, Store};

const AGENT_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(300);
const AGENT_RECHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(30);

pub struct Engine {
    shared: Shared,
    runtimes: Mutex<HashMap<ThreadId, RuntimeHandle>>,
    name: String,
}

impl Engine {
    pub fn new(store: Arc<Store>, launcher: Arc<dyn AgentLauncher>, name: &str) -> Arc<Self> {
        Arc::new(Self {
            shared: Shared {
                store,
                hub: Arc::new(Hub::new()),
                launcher,
            },
            runtimes: Mutex::new(HashMap::new()),
            name: name.to_owned(),
        })
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.shared.store
    }

    pub fn hub(&self) -> &Arc<Hub> {
        &self.shared.hub
    }

    pub fn recover(&self) -> Result<RecoveryReport, RpcError> {
        let report = self.store().reconcile(now_ms())?;
        for thread in self.store().threads()? {
            if self.store().queue_len(&thread.thread_id)? > 0 {
                self.runtime(&thread.thread_id).send(Command::Wake);
            }
        }
        Ok(report)
    }

    fn runtime(&self, thread: &ThreadId) -> RuntimeHandle {
        self.runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(thread.clone())
            .or_insert_with(|| runtime::spawn(self.shared.clone(), thread.clone()))
            .clone()
    }

    pub async fn shutdown(&self) {
        let handles: Vec<RuntimeHandle> = self
            .runtimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .map(|(_, h)| h)
            .collect();
        for handle in handles {
            handle.shutdown().await;
        }
        self.shared.launcher.shutdown().await;
    }

    pub fn hello(&self, params: HelloParams) -> Result<HelloResult, RpcError> {
        Ok(HelloResult {
            version: PROTOCOL_VERSION.negotiate(params.version)?,
            daemon_name: self.name.clone(),
            daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
        })
    }

    pub fn env_snapshot(&self, env_seq: u64) -> Result<EnvSnapshot, RpcError> {
        Ok(EnvSnapshot {
            env_seq,
            projects: self.store().projects()?,
            threads: self.store().threads()?,
            permissions: self.store().pending_permissions()?,
            agents: self.agents(),
        })
    }

    fn agents(&self) -> Vec<s1_protocol::model::AgentInfo> {
        self.shared.launcher.agents()
    }

    pub async fn refresh_agents(&self) -> bool {
        let changed = self.shared.launcher.refresh().await;
        if changed {
            self.hub().publish_env(&EnvEvent::AgentsChanged {
                agents: self.agents(),
            });
        }
        self.agents()
            .iter()
            .all(|a| a.status.as_deref() != Some("checking"))
    }

    pub fn spawn_agent_refresh(self: &Arc<Self>) {
        let engine = self.clone();
        tokio::spawn(async move {
            loop {
                let settled = engine.refresh_agents().await;
                let delay = if settled {
                    AGENT_REFRESH_INTERVAL
                } else {
                    AGENT_RECHECK_DELAY
                };
                tokio::time::sleep(delay).await;
            }
        });
    }

    pub async fn handle(&self, request: &Request) -> Result<Value, RpcError> {
        match request.op.as_str() {
            Hello::NAME => to_value(self.hello(request.params::<Hello>()?)),
            AgentList::NAME => to_value(Ok(self.agents())),
            ProjectCreate::NAME => {
                let params = request.params::<ProjectCreate>()?;
                let root = canonical_dir(&params.workspace_root)?;
                let name = params.name.unwrap_or_else(|| {
                    Path::new(&root)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.clone())
                });
                let project = self.store().create_project(
                    &root,
                    &name,
                    params.default_agent_id.as_deref(),
                    now_ms(),
                )?;
                self.hub().publish_env(&EnvEvent::ProjectUpserted {
                    project: project.clone(),
                });
                to_value(Ok(project))
            }
            ThreadCreate::NAME => {
                let params = request.params::<ThreadCreate>()?;
                self.store().project(&params.project_id)?;
                if self
                    .shared
                    .launcher
                    .registry()
                    .get(&params.agent_id)
                    .is_none()
                {
                    return Err(
                        RpcError::new(ErrorCode::AgentNotFound).with("agent_id", params.agent_id)
                    );
                }
                let thread = self.store().create_thread(
                    NewThread {
                        project_id: params.project_id,
                        parent_thread_id: None,
                        title: params.title.unwrap_or_default(),
                        agent_id: params.agent_id,
                        model_id: params.model_id,
                        permission_mode: params
                            .permission_mode
                            .unwrap_or(PermissionMode::ApprovalRequired),
                        orchestration_enabled: params.orchestration,
                    },
                    now_ms(),
                )?;
                self.hub().publish_env(&EnvEvent::ThreadUpserted {
                    thread: thread.clone(),
                });
                to_value(Ok(thread))
            }
            ThreadUpdate::NAME => {
                let params = request.params::<ThreadUpdate>()?;
                let before = self.store().thread(&params.thread_id)?;
                if params
                    .agent_id
                    .as_ref()
                    .is_some_and(|a| *a != before.agent_id)
                {
                    if before.status.is_busy() {
                        return Err(RpcError::new(ErrorCode::ThreadBusy));
                    }
                    self.runtime(&params.thread_id).fresh_context().await?;
                }
                let thread = self.store().update_thread(&params, now_ms())?;
                if let Some(mode) = params
                    .permission_mode
                    .filter(|m| *m != before.permission_mode)
                {
                    self.runtime(&params.thread_id)
                        .send(Command::ModeChanged(mode));
                }
                self.hub().publish_env(&EnvEvent::ThreadUpserted {
                    thread: thread.clone(),
                });
                to_value(Ok(thread))
            }
            MessageSend::NAME => {
                let params = request.params::<MessageSend>()?;
                let thread = self.store().thread(&params.thread_id)?;
                let busy =
                    thread.status.is_busy() || self.store().queue_len(&thread.thread_id)? > 0;
                let accepted = match self.store().enqueue_message(
                    &params.thread_id,
                    &params.client_msg_id,
                    &params.text,
                    now_ms(),
                )? {
                    Enqueued::New(entry) => MessageAccepted {
                        item_id: entry.item_id,
                        queued: busy,
                        duplicate: false,
                    },
                    Enqueued::Duplicate(item_id) => MessageAccepted {
                        item_id,
                        queued: false,
                        duplicate: true,
                    },
                };
                self.runtime(&params.thread_id).send(Command::Wake);
                to_value(Ok(accepted))
            }
            RunCancel::NAME => {
                let params = request.params::<RunCancel>()?;
                self.store().thread(&params.thread_id)?;
                self.runtime(&params.thread_id).send(Command::Cancel);
                to_value(Ok(Empty {}))
            }
            ThreadFreshContext::NAME => {
                let params = request.params::<ThreadFreshContext>()?;
                self.store().thread(&params.thread_id)?;
                self.runtime(&params.thread_id).fresh_context().await?;
                to_value(Ok(Empty {}))
            }
            PermissionResolve::NAME => {
                let params = request.params::<PermissionResolve>()?;
                let (permission, status) = self.store().permission(&params.request_id)?;
                if status != "pending" {
                    return Err(RpcError::new(ErrorCode::AlreadyResolved));
                }
                self.runtime(&permission.thread_id)
                    .resolve(params.request_id, params.decision, None)
                    .await?;
                to_value(Ok(Empty {}))
            }
            other => Err(RpcError::new(ErrorCode::UnknownOp).with("op", other)),
        }
    }

    pub fn thread_status(&self, thread: &ThreadId) -> Option<ThreadStatus> {
        self.store().thread(thread).ok().map(|t| t.status)
    }
}

fn to_value<T: serde::Serialize>(result: Result<T, RpcError>) -> Result<Value, RpcError> {
    result.and_then(|v| serde_json::to_value(v).map_err(RpcError::internal))
}

fn canonical_dir(path: &str) -> Result<String, RpcError> {
    let canonical =
        std::fs::canonicalize(path).map_err(|_| RpcError::not_found("directory", path))?;
    if !canonical.is_dir() {
        return Err(RpcError::invalid_params(
            "workspace_root is not a directory",
        ));
    }
    Ok(canonical.display().to_string())
}
