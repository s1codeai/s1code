use std::path::Path;

use s1_protocol::event::{StopReason, Usage};
use s1_protocol::model::{CloudRun, ThreadStatus, ThreadSummary};
use s1_provider::{DriverCommand, Prompt};
use serde_json::{Map, json};

use super::Runtime;
use crate::cloud_files;

impl Runtime {
    fn cloud_run(&self) -> Option<CloudRun> {
        self.store()
            .thread(&self.thread_id)
            .ok()
            .and_then(|thread| thread.cloud)
    }

    pub(super) fn works_in_own_checkout(&self, thread: &ThreadSummary) -> bool {
        thread.worktree_path.as_deref().is_some_and(|path| {
            self.shared
                .engine
                .upgrade()
                .is_some_and(|engine| engine.is_managed_checkout(Path::new(path)))
        })
    }

    pub(super) fn follows_cloud_agent(&self) -> bool {
        self.turn.is_some()
            && self.cloud_run().is_some()
            && matches!(self.store().agent_session(&self.thread_id), Ok(Some(_)))
    }

    pub(super) fn on_cloud_agent(&self, url: String) {
        match self
            .store()
            .set_cloud(&self.thread_id, &CloudRun { url: Some(url) })
        {
            Ok(thread) => self.shared.hub.thread_upserted(&thread),
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "cloud agent save failed");
            }
        }
    }

    pub(super) fn on_cloud_file(&self, path: &str, bytes: &[u8]) {
        let Some(engine) = self.shared.engine.upgrade() else {
            return;
        };
        let host = match self.store().cloud_host(&self.thread_id) {
            Ok(host) => host,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "cloud agent read failed");
                return;
            }
        };
        if let Some(host) = host
            && let Err(error) = cloud_files::keep(&engine.home(), &host, path, bytes)
        {
            tracing::warn!(thread = %self.thread_id, path, %error, "cloud file copy failed");
        }
    }

    pub(super) async fn follow_cloud_agent(&mut self) {
        let turn = match self.store().open_turn(&self.thread_id) {
            Ok(Some(turn)) if self.turn.is_none() => turn.id,
            Ok(_) => return,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "open turn read failed");
                return;
            }
        };
        self.turn = Some(turn.clone());
        self.set_status(ThreadStatus::Running);
        if let Err((error, code)) = self.ensure_conn().await {
            self.system_item(
                &turn,
                code,
                Map::from_iter([("error".into(), json!(error.code.as_str()))]),
            );
            self.end_turn(StopReason::Failed, None, Usage::default());
            return;
        }
        let reattach = Prompt {
            wake: true,
            ..Prompt::default()
        };
        if !self.driver(DriverCommand::Prompt(reattach)) {
            self.on_driver_closed();
        }
    }
}
