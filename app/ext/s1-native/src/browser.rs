use std::cell::RefCell;
use std::collections::HashMap;

use nsh_core::prelude::*;
use s1_client_core::browser::{Change, Surface, context, inspection_bytes};
use s1_protocol::browser::{
    BrowserSettings, Choice, Choices, Command, Event, InspectParams, LogLine, OpenParams, Page,
    PageList, Point, Profile, Rect, Tab,
};
use s1_protocol::ids::{BrowserId, ThreadId};
use s1_protocol::ops::{
    BrowserAct, BrowserAttach, BrowserClose, BrowserDetach, BrowserInspect, BrowserList,
    BrowserLogs, BrowserOpen, BrowserUnwatch, BrowserWatch,
};
use s1_protocol::{ErrorCode, EventFrame, StreamId};

use crate::actions::done_without_detail;
use crate::bridge::{ActionResult, Bridge, view_from};
use crate::codes::{
    BrowserAppearance, BrowserFrameRate, BrowserLinkTarget, BrowserLogKind, BrowserOwner,
    BrowserSearch, BrowserViewport, FailureCode,
};
use crate::live;
use crate::rpc::{self, Fallible, fallible, thread_ref};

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
    pub recording_fps: BrowserFrameRate,
    pub show_keys: bool,
    pub show_clicks: bool,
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
            recording_fps: s.recording_fps.into(),
            show_keys: s.show_keys,
            show_clicks: s.show_clicks,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserPageView {
    pub thread_id: String,
    pub tab_id: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub failure: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub width: u32,
    pub height: u32,
    pub pixel_ratio: u32,
    pub zoom: f64,
    pub viewport: BrowserViewport,
    pub appearance: BrowserAppearance,
    pub owner: BrowserOwner,
    pub generation: f64,
    pub document: f64,
    pub recording: bool,
    pub dialog: Option<String>,
    pub prompt: Option<String>,
    pub closed: bool,
}

view_from!(Page => BrowserPageView {
    thread_id,tab_id,profile,title,url,loading,failure,can_go_back,can_go_forward,width,height,pixel_ratio,zoom,viewport,appearance,owner,generation,document,recording,dialog,prompt,closed
});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserLogView {
    pub kind: BrowserLogKind,
    pub text: String,
}
view_from!(LogLine => BrowserLogView { kind,text });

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
pub struct BrowserUpdate {
    pub page: Option<BrowserPageView>,
    pub tabs: Option<Vec<BrowserPageView>>,
    pub show: Option<String>,
    pub picture: Option<Vec<u8>>,
    pub scroll: Option<BrowserPoint>,
    pub pointer: Option<BrowserPoint>,
    pub error: Option<FailureCode>,
}

impl From<PageList> for BrowserUpdate {
    fn from(pages: PageList) -> Self {
        Self {
            tabs: Some(pages.tabs.bridge()),
            show: pages.show.bridge(),
            ..Self::default()
        }
    }
}

impl From<Page> for BrowserUpdate {
    fn from(page: Page) -> Self {
        Self {
            page: Some(page.into()),
            ..Self::default()
        }
    }
}

impl From<Change> for BrowserUpdate {
    fn from(change: Change) -> Self {
        Self {
            page: change.page.bridge(),
            scroll: change.picture.as_ref().and_then(|p| p.scroll).bridge(),
            picture: change.picture.map(|p| p.bytes),
            pointer: change.pointer.bridge(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, JsObject)]
pub struct BrowserLogsView {
    pub lines: Vec<BrowserLogView>,
    pub error: Option<FailureCode>,
}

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
fallible!(BrowserUpdate, BrowserLogsView, BrowserHit);

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserTarget {
    pub env_id: String,
    pub thread_id: String,
    pub tab_id: String,
    pub generation: f64,
    pub document: f64,
}

pub async fn open(
    env: &str,
    thread: String,
    address: String,
    profile: Option<String>,
    width: u32,
    height: u32,
    pixel_ratio: u32,
) -> BrowserUpdate {
    rpc::read::<BrowserOpen, _>(
        env,
        &OpenParams {
            thread_id: thread.into(),
            address,
            profile,
            pixel_ratio,
            width,
            height,
        },
        BrowserUpdate::from,
    )
    .await
}

pub async fn list(env: &str, thread: String) -> BrowserUpdate {
    rpc::read::<BrowserList, _>(env, &thread_ref(thread), BrowserUpdate::from).await
}

pub async fn close(env: &str, thread: String, tab: String) -> ActionResult {
    done_without_detail(
        rpc::call::<BrowserClose>(
            env,
            &Tab {
                thread_id: thread.into(),
                tab_id: tab.into(),
            },
        )
        .await,
    )
}

pub async fn logs(env: &str, thread: String, tab: String) -> BrowserLogsView {
    rpc::read::<BrowserLogs, _>(
        env,
        &Tab {
            thread_id: thread.into(),
            tab_id: tab.into(),
        },
        |rows| BrowserLogsView {
            lines: rows.bridge(),
            error: None,
        },
    )
    .await
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserOption {
    pub label: String,
    pub selected: bool,
    pub disabled: bool,
}
view_from!(Choice => BrowserOption{label,selected,disabled});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BrowserChoices {
    pub token: String,
    pub options: Vec<BrowserOption>,
}
view_from!(Choices => BrowserChoices{token,options});

#[derive(Debug, Default, Clone, PartialEq, JsObject)]
pub struct BrowserReply {
    pub clipboard: Option<String>,
    pub recording_path: Option<String>,
    pub choices: Option<BrowserChoices>,
    pub error: Option<FailureCode>,
}

fallible!(BrowserReply);

pub async fn act(target: BrowserTarget, action: String) -> BrowserReply {
    let Ok(action) = serde_json::from_str(&action) else {
        return BrowserReply {
            error: Some(FailureCode::InvalidParams),
            ..BrowserReply::default()
        };
    };
    let cmd = Command {
        thread_id: target.thread_id.into(),
        tab_id: target.tab_id.into(),
        document: target.document as u64,
        generation: target.generation as u64,
        action,
    };
    rpc::read::<BrowserAct, _>(&target.env_id, &cmd, |reply| BrowserReply {
        clipboard: reply.clipboard,
        recording_path: reply.recording_path,
        choices: reply.choices.bridge(),
        error: None,
    })
    .await
}

pub async fn inspect(
    target: BrowserTarget,
    point: Option<BrowserPoint>,
    region: Option<BrowserRect>,
    capture: bool,
    ancestor: u32,
) -> BrowserHit {
    let tab_id = BrowserId::from(target.tab_id);
    let key = (target.env_id.clone(), StreamId::Browser(tab_id.clone()));
    let page = FEEDS.with_borrow(|feeds| {
        feeds
            .entries
            .get(&key)
            .and_then(|f| f.surface.page().cloned())
    });
    let Some(page) = page.filter(|p| {
        p.document == target.document as u64 && p.thread_id.as_str() == target.thread_id
    }) else {
        return BrowserHit::failed(FailureCode::BrowserStale.into());
    };
    let params = InspectParams {
        thread_id: target.thread_id.into(),
        tab_id,
        document: page.document,
        point: point.map(|p| Point { x: p.x, y: p.y }),
        region: region.map(|r| Rect {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }),
        capture,
        ancestor: ancestor.min(32) as u8,
    };
    let mut hit = match rpc::call::<BrowserInspect>(&target.env_id, &params).await {
        Ok(hit) => hit,
        Err(error) => return BrowserHit::failed(error),
    };
    let png = match inspection_bytes(hit.png.take()) {
        Ok(png) => png,
        Err(error) => return BrowserHit::failed(error.into()),
    };
    BrowserHit {
        context: context(&page.url, page.width, page.height, &hit),
        tag: hit.tag,
        name: hit.name,
        selector: hit.selector,
        rect: Some(hit.rect.into()),
        scroll: Some(BrowserPoint {
            x: hit.scroll_x,
            y: hit.scroll_y,
        }),
        fixed: hit.fixed,
        ancestor: u32::from(hit.ancestor),
        png,
        error: None,
    }
}

type Key = (String, StreamId);

struct Feed {
    thread: ThreadId,
    epoch: u64,
    received: bool,
    surface: Surface,
}

#[derive(Default)]
struct Feeds {
    serial: u64,
    listeners: crate::topics::Keyed<Key, BrowserUpdate>,
    entries: HashMap<Key, Feed>,
}

thread_local! {
    static FEEDS:RefCell<Feeds> = RefCell::new(Feeds::default());
}

pub fn subscribe(
    env: String,
    thread: String,
    tab: Option<String>,
    listener: Callback<BrowserUpdate>,
) -> Stop {
    let thread = ThreadId::from(thread);
    let stream = match tab {
        Some(id) => StreamId::Browser(id.into()),
        None => StreamId::BrowserTabs(thread.clone()),
    };
    let key = (env, stream);
    let id = FEEDS.with_borrow_mut(|feeds| {
        let id = feeds.listeners.add(key.clone(), listener);
        feeds.entries.entry(key.clone()).or_insert_with(|| Feed {
            thread: thread.clone(),
            epoch: 0,
            received: false,
            surface: Surface::default(),
        });
        id
    });
    attach(key.clone());
    Stop::new(move || {
        let last = FEEDS.with_borrow_mut(|feeds| {
            feeds.listeners.remove(&key, id);
            !feeds.listeners.has(&key) && feeds.entries.remove(&key).is_some()
        });
        if last && let Some(session) = live::session(&key.0) {
            crate::background::run(async move {
                if FEEDS.with_borrow(|feeds| feeds.entries.contains_key(&key)) {
                    return;
                }
                let result = match key.1 {
                    StreamId::Browser(tab_id) => {
                        session
                            .request::<BrowserDetach>(&Tab {
                                thread_id: thread,
                                tab_id,
                            })
                            .await
                    }
                    StreamId::BrowserTabs(thread_id) => {
                        session
                            .request::<BrowserUnwatch>(&s1_protocol::ops::ThreadRef { thread_id })
                            .await
                    }
                    StreamId::Env | StreamId::Terminal(_) | StreamId::Thread(_) => unreachable!(),
                };
                if let Err(e) = result
                    && e.code != ErrorCode::Disconnected
                {
                    eprintln!("browser detach failed: {}", e.code);
                }
            });
        }
    })
}

fn attach(key: Key) {
    let Some((epoch, thread)) = FEEDS.with_borrow_mut(|feeds| {
        let feed = feeds.entries.get_mut(&key)?;
        feeds.serial += 1;
        feed.epoch = feeds.serial;
        feed.received = false;
        feed.surface = Surface::default();
        Some((feed.epoch, feed.thread.clone()))
    }) else {
        return;
    };
    crate::background::run(async move {
        let result = match &key.1 {
            StreamId::Browser(tab_id) => rpc::call::<BrowserAttach>(
                &key.0,
                &Tab {
                    thread_id: thread,
                    tab_id: tab_id.clone(),
                },
            )
            .await
            .map(BrowserUpdate::from),
            StreamId::BrowserTabs(_) => rpc::call::<BrowserWatch>(
                &key.0,
                &s1_protocol::ops::ThreadRef { thread_id: thread },
            )
            .await
            .map(BrowserUpdate::from),
            StreamId::Env | StreamId::Terminal(_) | StreamId::Thread(_) => unreachable!(),
        };
        FEEDS.with_borrow(|feeds| {
            if feeds
                .entries
                .get(&key)
                .is_some_and(|f| f.epoch == epoch && !f.received)
            {
                feeds
                    .listeners
                    .post(&key, || result.unwrap_or_else(BrowserUpdate::failed));
            }
        });
    });
}

pub fn on_frame(env: &str, frame: &EventFrame) -> bool {
    use serde::Deserialize;
    if !matches!(
        frame.stream,
        StreamId::BrowserTabs(_) | StreamId::Browser(_)
    ) {
        return false;
    }
    let key = (env.to_owned(), frame.stream.clone());
    FEEDS.with_borrow_mut(|feeds| {
        let Some(feed) = feeds.entries.get_mut(&key) else {
            return;
        };
        let event = match frame.stream {
            StreamId::BrowserTabs(_) => PageList::deserialize(&frame.event)
                .map(|list| Some(list.into()))
                .map_err(s1_protocol::RpcError::internal),
            StreamId::Browser(_) => Event::deserialize(&frame.event)
                .map_err(s1_protocol::RpcError::internal)
                .and_then(|event| feed.surface.apply(frame.seq, event))
                .map(|change| change.map(BrowserUpdate::from)),
            StreamId::Env | StreamId::Thread(_) | StreamId::Terminal(_) => unreachable!(),
        };
        match event {
            Ok(Some(view)) => {
                if view.tabs.is_some() || view.page.is_some() {
                    feed.received = true;
                }
                feeds.listeners.post(&key, || view);
            }
            Ok(None) => (),
            Err(error) => feeds
                .listeners
                .post(&key, || BrowserUpdate::failed(error.into())),
        }
    });
    true
}

pub fn reattach(env: &str) {
    let keys = FEEDS.with_borrow(|feeds| {
        feeds
            .entries
            .keys()
            .filter(|(id, _)| id == env)
            .cloned()
            .collect::<Vec<_>>()
    });
    for key in keys {
        attach(key)
    }
}

pub fn forget(env: &str) {
    FEEDS.with_borrow_mut(|feeds| feeds.entries.retain(|(id, _), _| id != env));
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

    let key = (
        target.env_id.clone(),
        StreamId::Browser(target.tab_id.clone().into()),
    );
    let bound = FEEDS.with_borrow(|feeds| {
        feeds
            .entries
            .get(&key)
            .is_some_and(|feed| feed.thread.as_str() == target.thread_id)
    });
    if !bound || !crate::actions::capabilities(&target.env_id).browser {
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
