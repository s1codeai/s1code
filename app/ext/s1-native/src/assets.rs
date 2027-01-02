use nsh_core::prelude::*;
use s1_client_core::net::asset;
use s1_client_core::upload::is_local;
use s1_protocol::asset::{AssetLocation, AssetPurpose, AssetSubject, AssetUrlParams};
use s1_protocol::ids::ThreadId;

use crate::bridge::ActionResult;
use crate::codes::{FailureCode, PreviewKind};
use crate::reads::{self, Asset};
#[cfg(not(target_arch = "wasm32"))]
use crate::state::LOCAL;
use crate::uploads;
use crate::view::item::AttachmentView;
#[cfg(not(target_arch = "wasm32"))]
use crate::{live, rpc};

#[derive(Clone, Debug, JsObject)]
pub struct AssetInput {
    pub env_id: String,
    pub thread_id: Option<String>,
    pub path: Option<String>,
    pub source: Option<String>,
    pub attachment: Option<AttachmentView>,
}

#[derive(Clone, Copy, Debug, PropEnum)]
pub enum AssetAction {
    Download,
    Open,
    Reveal,
}

#[derive(Clone, Debug, JsObject)]
pub struct AssetView {
    pub url: String,
    pub host_url: String,
    pub kind: PreviewKind,
    pub mime_type: String,
    pub size_bytes: f64,
    pub expires_at: f64,
    pub refresh_at: f64,
}

impl AssetInput {
    fn subject(&self) -> Result<AssetSubject, FailureCode> {
        let thread_id = self.thread_id.clone().map(ThreadId::from_raw);
        if let Some(url) = &self.source {
            return Ok(AssetSubject::Source {
                thread_id: thread_id.ok_or(FailureCode::InvalidParams)?,
                url: url.clone(),
            });
        }
        match (&self.path, &self.attachment) {
            (Some(path), None) => Ok(AssetSubject::Workspace {
                thread_id: thread_id.ok_or(FailureCode::InvalidParams)?,
                path: path.clone(),
            }),
            (None, Some(attachment)) => {
                let (thread_id, attachment_id) = if is_local(&attachment.id) {
                    (
                        None,
                        uploads::remote_id(&attachment.id).ok_or(FailureCode::NotFound)?,
                    )
                } else {
                    (thread_id, attachment.id.clone())
                };
                Ok(AssetSubject::Attachment {
                    thread_id,
                    attachment_id,
                    name: attachment.name.clone(),
                    mime_type: attachment.mime_type.clone(),
                })
            }
            (Some(_), Some(_)) | (None, None) => Err(FailureCode::InvalidParams),
        }
    }

    fn params(&self, purpose: AssetPurpose) -> Result<AssetUrlParams, FailureCode> {
        Ok(AssetUrlParams {
            subject: self.subject()?,
            purpose,
        })
    }

    async fn asset(&self, purpose: AssetPurpose, renew: bool) -> Result<Asset, FailureCode> {
        reads::asset(&self.env_id, self.params(purpose)?, renew).await
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use s1_client_core::net::forward::Forwarding;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::Arc;
    use tokio::sync::Mutex;

    thread_local! {
        pub(super) static ROUTES: RefCell<HashMap<String, Arc<Mutex<Forwarding>>>> = RefCell::default();
    }

    pub async fn mapped(env: &str, location: &AssetLocation) -> Result<String, FailureCode> {
        if env == LOCAL {
            return Ok(location.url.clone());
        }
        let live::Session::Network(session) = rpc::session(env).map_err(|failure| failure.code)?;
        let forwarding = ROUTES.with_borrow_mut(|routes| {
            routes
                .entry(env.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(Forwarding::new(session))))
                .clone()
        });
        let location = location.clone();
        live::remote::offload_abortable(
            async move { asset::forwarded(&location, forwarding).await },
        )
        .await
        .ok_or(FailureCode::Disconnected)?
        .map_err(Into::into)
    }

    pub(super) async fn run(input: AssetInput, action: AssetAction) -> Result<(), FailureCode> {
        let path = if input.env_id == LOCAL && !matches!(action, AssetAction::Download) {
            let asset = input.asset(AssetPurpose::Download, true).await?;
            std::path::PathBuf::from(asset.location.local_path.ok_or(FailureCode::NotFound)?)
        } else {
            let name = match (&input.path, &input.attachment) {
                (Some(path), None) => path,
                (None, Some(file)) => &file.name,
                (Some(_), Some(_)) | (None, None) => return Err(FailureCode::InvalidParams),
            };
            let mut dialog = file_dialog().file_name(s1_client_core::attachment::file_name(name));
            if let Some(home) = std::env::home_dir() {
                dialog = dialog.directory(home.join("Downloads"));
            }
            let Some(path) = dialog
                .save_file()
                .await
                .map_err(|_| FailureCode::Internal)?
            else {
                return Ok(());
            };
            let Asset { mut location, url } = input.asset(AssetPurpose::Download, true).await?;
            location.url = url;
            let destination = path.clone();
            live::remote::offload(async move { asset::save(&location, &destination).await })
                .await
                .ok_or(FailureCode::Disconnected)??;
            path
        };
        match action {
            AssetAction::Download => Ok(()),
            AssetAction::Open => open_path(path).await.map_err(|_| FailureCode::Internal),
            AssetAction::Reveal => reveal_path(path).await.map_err(|_| FailureCode::Internal),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::mapped;

#[cfg(target_arch = "wasm32")]
pub async fn mapped(_env: &str, location: &AssetLocation) -> Result<String, FailureCode> {
    Ok(location.url.clone())
}

pub fn disconnect(env: &str) {
    #[cfg(target_arch = "wasm32")]
    streams::disconnect(env);
    #[cfg(not(target_arch = "wasm32"))]
    native::ROUTES.with_borrow_mut(|routes| routes.remove(env));
}

impl From<Asset> for AssetView {
    fn from(Asset { location, url }: Asset) -> Self {
        Self {
            refresh_at: asset::refresh_at(&location) as f64,
            expires_at: location.expires_at as f64,
            url,
            host_url: location.url,
            kind: location.kind.into(),
            mime_type: location.mime_type,
            size_bytes: location.size_bytes as f64,
        }
    }
}

#[derive(Clone, Debug, JsObject)]
pub struct RecentAsset {
    pub value: AssetView,
    pub fresh: bool,
}

pub fn recent(input: AssetInput, purpose: AssetPurpose) -> Option<RecentAsset> {
    let (asset, fresh) = reads::recent_asset(&input.env_id, &input.params(purpose).ok()?)?;
    Some(RecentAsset {
        value: asset.into(),
        fresh,
    })
}

pub async fn view(input: AssetInput, purpose: AssetPurpose, renew: bool) -> Option<AssetView> {
    Some(input.asset(purpose, renew).await.ok()?.into())
}

pub async fn path(input: AssetInput) -> Option<String> {
    let asset = input.asset(AssetPurpose::Download, false).await;
    asset.ok()?.location.local_path
}

pub async fn action(input: AssetInput, action: AssetAction) -> ActionResult {
    #[cfg(not(target_arch = "wasm32"))]
    match native::run(input, action).await {
        Ok(()) => ActionResult::ok(),
        Err(code) => ActionResult::failed(code),
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (input, action);
        ActionResult::failed(FailureCode::Unsupported)
    }
}

#[derive(Debug, Clone, JsObject)]
pub struct AssetStreamRequest {
    pub env_id: String,
    pub url: String,
    pub range: Option<String>,
    pub if_range: Option<String>,
    pub head: bool,
}

#[cfg(target_arch = "wasm32")]
mod streams {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use super::*;
    use crate::live::Session;
    use s1_client_core::net::asset::AssetStream;

    #[derive(Default)]
    struct Connections {
        next: u32,
        active: HashMap<u32, (String, Rc<AssetStream>)>,
    }

    thread_local! {
        static STREAMS: RefCell<Connections> = RefCell::default();
    }

    pub(super) fn disconnect(env: &str) {
        STREAMS.with_borrow_mut(|streams| streams.active.retain(|_, (id, _)| id != env));
    }

    pub async fn open(request: AssetStreamRequest) -> Option<u32> {
        if request.env_id == crate::state::LOCAL {
            return None;
        }
        let Session::Network(session) = crate::rpc::session(&request.env_id).ok()? else {
            return None;
        };
        let pipe = asset::request_stream(
            &session,
            &request.url,
            request.range.as_deref(),
            request.if_range.as_deref(),
            request.head,
        )
        .await
        .ok()?;
        STREAMS.with_borrow_mut(|streams| {
            streams.next = streams.next.wrapping_add(1);
            streams
                .active
                .insert(streams.next, (request.env_id, Rc::new(pipe)));
            Some(streams.next)
        })
    }

    pub async fn next(id: u32) -> Option<Vec<u8>> {
        let stream = STREAMS
            .with_borrow(|streams| streams.active.get(&id).map(|(_, stream)| stream.clone()))?;
        let data = stream.read().await.ok();
        if data.as_ref().is_none_or(Vec::is_empty) {
            close(id);
        }
        data
    }

    pub fn close(id: u32) {
        STREAMS.with_borrow_mut(|streams| streams.active.remove(&id));
    }
}

#[cfg(target_arch = "wasm32")]
pub use streams::{close, next, open};
