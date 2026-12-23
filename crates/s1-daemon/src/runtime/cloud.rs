use s1_protocol::event::{StopReason, Usage};
use s1_protocol::item::SystemCode;
use s1_protocol::model::{CloudRun, ThreadStatus};
use s1_provider::{DriverCommand, Prompt};
use serde_json::{Map, json};

use super::Runtime;
use crate::store::StoreResult;

impl Runtime {
    fn cloud_run(&self) -> Option<CloudRun> {
        self.store()
            .thread(&self.thread_id)
            .ok()
            .and_then(|thread| thread.cloud)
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

    pub(super) fn start_new_cloud_agent(&self) -> StoreResult<()> {
        let store = self.store();
        if store.thread(&self.thread_id)?.cloud.is_none() {
            return Ok(());
        }
        store.set_agent_session(&self.thread_id, None)?;
        store.set_cloud(&self.thread_id, &CloudRun::default())?;
        Ok(())
    }

    pub(super) fn note_cloud_agent(&self) {
        let Some(turn) = &self.turn else {
            return;
        };
        if self.cloud_run().is_some() {
            self.system_item(turn, SystemCode::CloudAgentContinues, Map::new());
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
