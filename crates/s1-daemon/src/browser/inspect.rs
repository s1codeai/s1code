use s1_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};

use super::cdp::Session;
use super::tab::Tab;
use crate::sync::LockExt;

pub(super) async fn shot(session: &Session, params: Value) -> Result<String, RpcError> {
    let mut value = session.call("Page.captureScreenshot", params).await?;
    match value["data"].take() {
        Value::String(data) => Ok(data),
        _other => Err(ErrorCode::BrowserFailed.into()),
    }
}

impl Tab {
    pub(super) async fn world(&self, document: u64) -> Result<i64, RpcError> {
        let mut world = self.world.lock().await;
        if let Some((epoch, id)) = *world
            && epoch == document
        {
            return Ok(id);
        }
        let frame = self.main_frame.locked().clone();
        let value = self
            .session
            .call(
                "Page.createIsolatedWorld",
                json!({
                    "frameId":frame, "worldName":"s1code-browser"
                }),
            )
            .await?;
        let id = value["executionContextId"]
            .as_i64()
            .ok_or(ErrorCode::BrowserStale)?;
        self.session
            .evaluate(include_str!("automation.js"), Some(id))
            .await?;
        self.check_document(document)?;
        *world = Some((document, id));
        Ok(id)
    }

    pub(super) fn check_document(&self, document: u64) -> Result<(), RpcError> {
        self.available()?;
        if self.state.borrow().page.document != document {
            return Err(ErrorCode::BrowserStale.into());
        }
        Ok(())
    }

    pub(super) async fn isolated(
        &self,
        document: u64,
        script: &str,
        data: Value,
    ) -> Result<Value, RpcError> {
        let context = self.world(document).await?;
        let result = self
            .session
            .evaluate(&format!("({script})({data})"), Some(context))
            .await;
        self.check_document(document)?;
        if result.is_err() {
            let mut world = self.world.lock().await;
            if *world == Some((document, context)) {
                *world = None;
            }
        }
        result
    }

    pub(super) async fn capture(&self, params: Value) -> Result<String, RpcError> {
        let _viewport = self.viewport.lock().await;
        shot(&self.session, params).await
    }

    pub(super) async fn screenshot(&self) -> Result<String, RpcError> {
        let data = self
            .capture(json!({"format":"png","fromSurface":true}))
            .await?;
        if data.len() > 12 * 1024 * 1024 {
            return Err(ErrorCode::AttachmentRejected.into());
        }
        Ok(data)
    }
}
