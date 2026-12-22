#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_arch = "wasm32"))]
mod ports;

use crate::bridge::{Bridge, view_from};
use crate::codes::{
    BrowserAppearance, BrowserIssue, BrowserLinkTarget, BrowserSearch, BrowserSource,
    BrowserViewport, FailureCode,
};
use crate::{live, rpc};
use nsh_core::prelude::*;
use s1_protocol::browser::{BrowserSettings, Inspection, Point, PreviewNotice, Profile, Rect};
use s1_protocol::ops::{PreviewSubscribe, PreviewUnsubscribe};
use s1_protocol::{ErrorCode, EventFrame, StreamId};
use std::cell::RefCell;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserProfileView {
    pub id: String,
    pub name: String,
}

view_from!(Profile => BrowserProfileView { id,name });

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserAccessView {
    pub project_id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserSettingsView {
    pub agent_access: bool,
    pub project_access: Vec<BrowserAccessView>,
    pub profiles: Vec<BrowserProfileView>,
    pub default_profile: String,
    pub link_target: BrowserLinkTarget,
    pub floating_preview: bool,
    pub search_engine: BrowserSearch,
    pub custom_search_url: String,
    pub viewport: BrowserViewport,
    pub zoom: f64,
    pub appearance: BrowserAppearance,
    pub source: BrowserSource,
    pub executable: String,
    pub endpoint: String,
}

impl From<BrowserSettings> for BrowserSettingsView {
    fn from(s: BrowserSettings) -> Self {
        Self {
            agent_access: s.agent_access,
            project_access: s
                .project_access
                .into_iter()
                .map(|(id, enabled)| BrowserAccessView {
                    project_id: id.into_string(),
                    enabled,
                })
                .collect(),
            profiles: s.profiles.bridge(),
            default_profile: s.default_profile,
            link_target: s.link_target.into(),
            floating_preview: s.floating_preview,
            search_engine: s.search_engine.into(),
            custom_search_url: s.custom_search_url,
            viewport: s.viewport.into(),
            zoom: f64::from(s.zoom),
            appearance: s.appearance.into(),
            source: s.source.into(),
            executable: s.executable,
            endpoint: s.endpoint,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserPoint {
    pub x: f64,
    pub y: f64,
}
view_from!(Point => BrowserPoint {x,y});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
view_from!(Rect => BrowserRect {x,y,width,height});

#[derive(Debug, Default, Clone, PartialEq, JsObject)]
pub struct BrowserHit {
    pub tag: String,
    pub name: String,
    pub selector: String,
    pub context: String,
    pub rect: Option<BrowserRect>,
    pub scroll: Option<BrowserPoint>,
    pub fixed: bool,
    pub ancestor: u32,
    pub png: Option<Vec<u8>>,
    pub error: Option<FailureCode>,
}

#[derive(Debug, Default, Clone, PartialEq, JsObject)]
pub struct BrowserPlace {
    pub url: String,
    pub file: Option<String>,
    pub machine: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserTarget {
    pub env_id: String,
    pub thread_id: String,
    pub tab_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct BrowserNotice {
    pub show: Option<String>,
    pub unavailable: Option<BrowserIssue>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserMapping {
    pub local: f64,
    pub remote: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserPorts {
    pub mappings: Vec<BrowserMapping>,
    pub error: Option<FailureCode>,
}

type Key = (String, String);

thread_local! {
    static NOTICES: RefCell<crate::topics::Keyed<Key, BrowserNotice>> = RefCell::default();
}

pub fn address(env: &str, input: &str) -> Option<String> {
    crate::state::with_store(env, |store| store.env().settings().browser.address(input))?
        .map(Into::into)
}

pub fn inspect(place: &BrowserPlace, width: u32, height: u32, data: &str) -> Option<BrowserHit> {
    if data.len() > 8192 || s1_protocol::browser::web_url(&place.url).is_none() {
        return None;
    }
    let hit: Inspection = serde_json::from_str(data).ok()?;
    let rect = &hit.rect;
    if hit.png.is_some()
        || hit.tag.is_empty()
        || hit.tag.len() > 192
        || hit.name.len() > 480
        || hit.selector.len() > 640
        || hit.styles.len() > 2000
        || !(0.0..f64::from(width)).contains(&rect.x)
        || !(0.0..f64::from(height)).contains(&rect.y)
        || rect.width <= 0.
        || rect.height <= 0.
        || rect.x + rect.width > f64::from(width) + 1.
        || rect.y + rect.height > f64::from(height) + 1.
    {
        return None;
    }
    Some(BrowserHit {
        context: s1_client_core::browser::context(
            s1_client_core::browser::Place {
                url: &place.url,
                file: place.file.as_deref(),
                machine: place.machine.as_deref(),
            },
            width,
            height,
            &hit,
        ),
        rect: Some(hit.rect.into()),
        tag: hit.tag,
        name: hit.name,
        selector: hit.selector,
        fixed: hit.fixed,
        ancestor: u32::from(hit.ancestor),
        scroll: Some(BrowserPoint {
            x: hit.scroll_x,
            y: hit.scroll_y,
        }),
        ..Default::default()
    })
}

pub fn forward(env: String, port: u16, listener: Callback<BrowserPorts>) -> Stop {
    #[cfg(not(target_arch = "wasm32"))]
    if port != 0 && env != crate::state::LOCAL && crate::actions::capabilities(&env).preview_forward
    {
        return ports::subscribe(env, port, listener);
    }
    let _ = (env, port);
    listener.post(BrowserPorts {
        mappings: vec![],
        error: Some(FailureCode::Unsupported),
    });
    Stop::new(|| {})
}

fn attach(key: Key, subscribe: bool) {
    let Some(session) = live::session(&key.0) else {
        return;
    };
    crate::background::run(async move {
        if NOTICES.with_borrow(|topics| topics.has(&key)) != subscribe {
            return;
        }
        let params = rpc::thread_ref(key.1);
        let result = if subscribe {
            session.request::<PreviewSubscribe>(&params).await
        } else {
            session.request::<PreviewUnsubscribe>(&params).await
        };
        if let Err(error) = result
            && error.code != ErrorCode::Disconnected
        {
            eprintln!(
                "preview notifications failed for {}: {}",
                params.thread_id, error.code
            );
        }
    });
}

pub fn subscribe(env: String, thread: String, listener: Callback<BrowserNotice>) -> Stop {
    let key = (env, thread);
    let (first, id) =
        NOTICES.with_borrow_mut(|topics| (!topics.has(&key), topics.add(key.clone(), listener)));
    if first {
        attach(key.clone(), true);
    }
    Stop::new(move || {
        let last = NOTICES.with_borrow_mut(|topics| {
            topics.remove(&key, id);
            !topics.has(&key)
        });
        if last {
            attach(key, false);
        }
    })
}

pub fn on_frame(env: &str, frame: &EventFrame) -> bool {
    use serde::Deserialize;
    match &frame.stream {
        StreamId::ForwardPorts =>
        {
            #[cfg(not(target_arch = "wasm32"))]
            match Vec::<u16>::deserialize(&frame.event) {
                Ok(ports) => ports::update(env.to_owned(), ports),
                Err(error) => eprintln!("invalid preview port list for {env}: {error}"),
            }
        }
        StreamId::Preview(thread) => {
            let notice = match PreviewNotice::deserialize(&frame.event) {
                Ok(PreviewNotice::Show { url }) => BrowserNotice {
                    show: s1_protocol::browser::web_url(&url).map(Into::into),
                    unavailable: None,
                },
                Ok(PreviewNotice::Unavailable { reason }) => BrowserNotice {
                    unavailable: Some(reason.into()),
                    show: None,
                },
                Err(error) => {
                    eprintln!("invalid preview notification for {thread}: {error}");
                    return true;
                }
            };
            NOTICES.with_borrow(|topics| {
                topics.post(&(env.to_owned(), thread.to_string()), || notice)
            });
        }
        StreamId::Env | StreamId::Thread(_) | StreamId::Terminal(_) => return false,
    }
    true
}

pub fn reattach(env: &str) {
    let keys = NOTICES.with_borrow(|topics| {
        topics
            .keys()
            .filter(|(id, _)| id == env)
            .cloned()
            .collect::<Vec<_>>()
    });
    for key in keys {
        attach(key, true);
    }
    #[cfg(not(target_arch = "wasm32"))]
    ports::resume(env);
}

pub fn forget(env: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    ports::disconnect(env);
    #[cfg(target_arch = "wasm32")]
    let _ = env;
}

#[derive(Clone, Debug, JsObject)]
pub struct BrowserNoteTarget {
    pub offset: u32,
    pub label: String,
    pub context: String,
    pub png: Option<Vec<u8>>,
}

#[derive(Clone, Debug, JsObject)]
pub struct BrowserNoteInput {
    pub text: String,
    pub selections: Vec<BrowserNoteTarget>,
}

pub fn stage_notes(
    target: BrowserTarget,
    notes: Vec<BrowserNoteInput>,
    options: crate::view::thread::MessageOptions,
) -> Result<(), rpc::Failure> {
    use crate::uploads;
    use s1_client_core::browser::{NoteTarget, append_note};
    use s1_client_core::draft::Draft;
    use s1_protocol::attachment::{Attachment, check_upload};

    let valid = crate::state::with_store(&target.env_id, |store| {
        store
            .env()
            .thread(&target.thread_id.clone().into())
            .is_some_and(|thread| !thread.archived)
    });
    if valid != Some(true) || target.tab_id.is_empty() || notes.is_empty() {
        return Err(FailureCode::BrowserClosed.into());
    }
    let mut draft = Draft::default();
    let mut images = Vec::new();
    let rejected = |_| FailureCode::AttachmentRejected;
    for (index, note) in notes.into_iter().enumerate() {
        let multi = note.selections.len() > 1;
        let selections = note.selections.into_iter().enumerate().map(|(i, pick)| {
            let number = if multi {
                format!("{}.{}", index + 1, i + 1)
            } else {
                (index + 1).to_string()
            };
            if let Some(png) = pick.png {
                images.push((format!("selection-{number}.png"), png));
            }
            NoteTarget {
                offset: pick.offset,
                label: format!("{number} · {}", pick.label),
                context: pick.context,
            }
        });
        append_note(&mut draft, &target.tab_id, &note.text, selections)
            .map_err(|_| FailureCode::InvalidParams)?;
    }
    let mut files = Vec::with_capacity(images.len());
    for (name, png) in &images {
        let size_bytes = png.len() as u64;
        files.push(Attachment {
            kind: check_upload("image/png", size_bytes).map_err(rejected)?,
            id: String::new(),
            name: name.clone(),
            mime_type: "image/png".into(),
            size_bytes,
            source: None,
        });
    }
    draft.admits(&files).map_err(rejected)?;
    uploads::admits(files.iter().map(|file| file.size_bytes).sum()).map_err(rejected)?;
    for (file, (_, png)) in files.into_iter().zip(images) {
        draft
            .add_attachment(uploads::add(&target.env_id, file, Some(png.into())))
            .map_err(rejected)?;
    }
    crate::actions::stage_separate(&target.env_id, target.thread_id.into(), draft, options)
}

#[derive(Clone, Debug, JsObject, Default, PartialEq)]
pub struct BrowserRuntimeView {
    pub candidates: Vec<String>,
    pub location: Option<String>,
    pub installed: bool,
    pub previous_version: Option<String>,
    pub version: String,
    pub issue: Option<BrowserIssue>,
    pub missing: Vec<String>,
    pub error: Option<FailureCode>,
}

rpc::fallible!(BrowserRuntimeView);

pub async fn runtime(env: String, action: String) -> BrowserRuntimeView {
    use crate::rpc::Fallible;
    use s1_protocol::ops::BrowserRuntime;
    let Ok(params) = serde_json::from_str(&action) else {
        return BrowserRuntimeView::failed(FailureCode::InvalidParams.into());
    };
    rpc::read::<BrowserRuntime, _>(&env, &params, |status| BrowserRuntimeView {
        candidates: status.candidates,
        location: status.location,
        version: status.version,
        installed: status.installed,
        previous_version: status.previous_version,
        issue: status.issue.map(Into::into),
        missing: status.missing,
        error: None,
    })
    .await
}

pub async fn safari_version() -> Option<String> {
    #[cfg(target_os = "macos")]
    return run_on_main_thread(macos::safari_version)
        .await
        .ok()
        .flatten();
    #[cfg(not(target_os = "macos"))]
    None
}

pub async fn snapshot(view: nsh_core::element::NodeRef, rect: BrowserRect) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    return macos::snapshot(view, rect).await;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, rect);
        None
    }
}

pub async fn options(
    view: nsh_core::element::NodeRef,
    zoom: f64,
    appearance: BrowserAppearance,
    refresh: bool,
) -> bool {
    #[cfg(target_os = "macos")]
    return macos::options(view, zoom, appearance, refresh).await;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, zoom, appearance, refresh);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::BrowserPlace;
    use serde_json::json;

    #[test]
    fn page_messages_cannot_attach_images_or_select_outside_the_webview() {
        let inspect = |url: &str, width, height, data: &str| {
            let place = BrowserPlace {
                url: url.into(),
                ..Default::default()
            };
            super::inspect(&place, width, height, data)
        };
        let url = "https://example.org/docs?q=private#private";
        let mut data = json!({
            "rect": {"x":5,"y":10,"width":40,"height":20}, "tag":"button", "name":"Save",
            "selector":"#save", "styles":"color: blue", "scroll_x":0, "scroll_y":7,
        });
        let selection = inspect(url, 100, 60, &data.to_string()).unwrap();
        assert!(selection.context.contains("https://example.org/docs"));
        assert!(!selection.context.contains("private"));
        assert!(selection.png.is_none());
        assert!(inspect("file:///tmp/doc", 100, 60, &data.to_string()).is_none());
        assert!(inspect("https://user:token@example.org", 100, 60, &data.to_string()).is_none());
        assert!(inspect(url, 0, 60, &data.to_string()).is_none());
        assert!(inspect(url, 100, 27, &data.to_string()).is_none());
        data["png"] = json!("iVBORw0KGgo=");
        assert!(inspect(url, 100, 60, &data.to_string()).is_none());
        data["png"] = json!(null);
        data["rect"]["x"] = json!(-1);
        assert!(inspect(url, 100, 60, &data.to_string()).is_none());
    }
}
