use std::sync::Arc;
use std::time::{Duration, Instant};

use s1_client_core::net::DaemonClient;
use s1_daemon::engine::{DaemonPaths, Engine};
use s1_daemon::store::Store;
use s1_protocol::browser::*;
use s1_protocol::ops::*;
use s1_protocol::{ErrorCode, EventFrame, StreamId, ThreadId};
use tokio::sync::mpsc;

mod common;
#[path = "common/browser.rs"]
mod server;
use server::{command, connect, fixture};

const WAIT: Duration = Duration::from_secs(12);

struct World {
    engine: Arc<Engine>,
    client: DaemonClient,
    events: mpsc::UnboundedReceiver<EventFrame>,
    thread: ThreadId,
    _home: tempfile::TempDir,
}

async fn setup() -> World {
    let home = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let engine = Engine::new(store, common::fake_launcher(Duration::ZERO), "browser");
    engine.set_paths(DaemonPaths {
        home: home.path().into(),
        ..DaemonPaths::default()
    });
    let (client, events) = connect(engine.clone()).await;
    let dir = home.path().join("project");
    std::fs::create_dir(&dir).unwrap();
    let project = client
        .request::<ProjectCreate>(&ProjectCreateParams {
            workspace_root: dir.display().to_string(),
            name: None,
            default_agent_id: None,
        })
        .await
        .unwrap();
    let thread = client
        .request::<ThreadCreate>(&ThreadCreateParams {
            workspace_strategy: None,
            project_id: project.project_id,
            agent_id: "fake".into(),
            title: None,
            permission_mode: None,
            model_id: None,
            effort: None,
            service_tier: None,
            interaction_mode: None,
        })
        .await
        .unwrap()
        .thread_id;
    World {
        engine,
        client,
        events,
        thread,
        _home: home,
    }
}

impl World {
    async fn until(&mut self, tab: &Tab, mut test: impl FnMut(Event) -> bool) {
        tokio::time::timeout(WAIT, async {
            while let Some(frame) = self.events.recv().await {
                if frame.stream == StreamId::Browser(tab.tab_id.clone())
                    && test(serde_json::from_value(frame.event).unwrap())
                {
                    return;
                }
            }
            panic!("browser stream ended");
        })
        .await
        .expect("browser event");
    }

    async fn open(&mut self) -> (Page, Tab) {
        let address = fixture().await;
        let started = Instant::now();
        let opened = self
            .client
            .request::<BrowserOpen>(&OpenParams {
                thread_id: self.thread.clone(),
                profile: Some(INCOGNITO.into()),
                address: address.clone(),
                width: 720,
                height: 540,
                pixel_ratio: 1,
            })
            .await
            .unwrap();
        let tab = Tab {
            thread_id: self.thread.clone(),
            tab_id: opened.tab_id,
        };
        self.client.request::<BrowserAttach>(&tab).await.unwrap();
        let mut loaded = None;
        let mut painted = false;
        self.until(&tab, |event| {
            match event {
                Event::Page { page } => {
                    if !page.loading && page.title == "Panel fixture" && page.url == address {
                        loaded = Some(page);
                    }
                }
                Event::Paint { jpeg, .. } => {
                    assert!(jpeg.starts_with("/9j/"));
                    painted = true;
                }
                Event::Pointer { .. } => (),
            }
            loaded.is_some() && painted
        })
        .await;
        eprintln!("cold open to title and first frame {:?}", started.elapsed());
        (loaded.unwrap(), tab)
    }
}

async fn click(client: &DaemonClient, page: &Page, y: f64) {
    for (phase, buttons) in [(PointerPhase::Down, 1), (PointerPhase::Up, 0)] {
        client
            .request::<BrowserAct>(&command(
                page,
                Action::Pointer {
                    point: Point { x: 50., y },
                    phase,
                    button: MouseButton::Left,
                    count: 1,
                    buttons,
                    modifiers: 0,
                },
            ))
            .await
            .unwrap();
    }
}

fn pick(page: &Page) -> InspectParams {
    InspectParams {
        thread_id: page.thread_id.clone(),
        tab_id: page.tab_id.clone(),
        document: page.document,
        point: Some(Point { x: 50., y: 45. }),
        region: None,
        capture: true,
        ancestor: 0,
    }
}

#[tokio::test]
async fn rejects_external_schemes_without_launching_a_browser() {
    let h = setup().await;
    for address in [
        "javascript:alert(1)",
        "file:///etc/hosts",
        "chrome://version",
    ] {
        let error = h
            .client
            .request::<BrowserOpen>(&OpenParams {
                thread_id: h.thread.clone(),
                address: address.into(),
                profile: None,
                width: 720,
                height: 540,
                pixel_ratio: 1,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::BrowserBlocked);
    }
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_live_input_handoff_resize_and_recording() {
    let mut h = setup().await;
    let (page, tab) = h.open().await;
    let logs = h.client.request::<BrowserLogs>(&tab).await.unwrap();
    assert!(
        logs.iter()
            .any(|line| line.kind == LogKind::Network && line.text == format!("200  {}", page.url)),
        "missing main document response: {logs:?}"
    );
    let hit = h
        .client
        .request::<BrowserInspect>(&pick(&page))
        .await
        .unwrap();
    assert_eq!(hit.name, "Click me");
    assert_eq!(hit.ancestor, 0);
    let mut outer = pick(&page);
    outer.capture = false;
    outer.ancestor = 2;
    let parent = h.client.request::<BrowserInspect>(&outer).await.unwrap();
    assert_eq!((parent.tag.as_str(), parent.ancestor), ("body", 1));
    assert!(parent.png.is_none() && !parent.fixed);
    assert_eq!(hit.tag, "button");
    assert_eq!(hit.rect.width, 200.);
    assert!(hit.png.unwrap().starts_with("iVBOR"));
    let mut wrong = tab.clone();
    wrong.thread_id = ThreadId::new();
    assert_eq!(
        h.client
            .request::<BrowserAttach>(&wrong)
            .await
            .unwrap_err()
            .code,
        ErrorCode::BrowserClosed
    );
    h.client
        .request::<BrowserAct>(&command(&page, Action::TakeControl))
        .await
        .unwrap();
    let (other, _events) = connect(h.engine.clone()).await;
    let locked = other.request::<BrowserAttach>(&tab).await.unwrap();
    assert_eq!(locked.owner, Owner::Viewer);
    assert!(locked.url.is_empty() && locked.title.is_empty());
    assert_eq!(
        other.request::<BrowserLogs>(&tab).await.unwrap_err().code,
        ErrorCode::BrowserControlled
    );
    assert_eq!(
        other.request::<BrowserClose>(&tab).await.unwrap_err().code,
        ErrorCode::BrowserControlled
    );
    assert_eq!(
        other
            .request::<BrowserAct>(&command(&locked, Action::Text { text: "bad".into() }))
            .await
            .unwrap_err()
            .code,
        ErrorCode::BrowserControlled
    );
    assert_eq!(
        h.client
            .request::<BrowserAct>(&command(&page, Action::Release))
            .await
            .unwrap_err()
            .code,
        ErrorCode::BrowserStale
    );
    let page = h.client.request::<BrowserAttach>(&tab).await.unwrap();
    assert_eq!(page.owner, Owner::You);
    h.client
        .request::<BrowserAct>(&command(&page, Action::Record { start: true }))
        .await
        .unwrap();
    click(&h.client, &page, 40.).await;
    let hit = h
        .client
        .request::<BrowserInspect>(&pick(&page))
        .await
        .unwrap();
    assert_eq!(hit.name, "Done");
    click(&h.client, &page, 140.).await;
    h.client
        .request::<BrowserAct>(&command(
            &page,
            Action::Text {
                text: "中文输入".into(),
            },
        ))
        .await
        .unwrap();
    h.client.request::<BrowserDetach>(&tab).await.unwrap();
    h.client.request::<BrowserAttach>(&tab).await.unwrap();
    h.until(&tab, |e| matches!(e, Event::Paint { .. })).await;
    assert_eq!(
        h.client
            .request::<BrowserInspect>(&pick(&page))
            .await
            .unwrap()
            .name,
        "中文输入"
    );
    let recording = h
        .client
        .request::<BrowserAct>(&command(&page, Action::Record { start: false }))
        .await
        .unwrap()
        .recording_path
        .unwrap();
    let data = std::fs::read(recording).unwrap();
    assert!(data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) && data.len() > 100);
    h.client
        .request::<BrowserAct>(&command(
            &page,
            Action::Resize {
                viewport: Viewport::Phone,
                width: 390,
                height: 844,
                pixel_ratio: 2,
                zoom: 100,
            },
        ))
        .await
        .unwrap();
    h.until(
        &tab,
        |event| matches!(event,Event::Page{page} if page.width==390&&page.height==844),
    )
    .await;
    assert_eq!(
        h.client
            .request::<BrowserInspect>(&pick(&page))
            .await
            .unwrap_err()
            .code,
        ErrorCode::BrowserStale
    );
    h.client.request::<BrowserClose>(&tab).await.unwrap();
    let list = h
        .client
        .request::<BrowserList>(&ThreadRef {
            thread_id: h.thread,
        })
        .await
        .unwrap();
    assert!(list.tabs.is_empty());
    h.engine.shutdown().await;
}

impl World {
    async fn profile_page(&mut self, profile: &str, address: String, title: &str) -> Tab {
        let opened = self
            .client
            .request::<BrowserOpen>(&OpenParams {
                address,
                thread_id: self.thread.clone(),
                profile: Some(profile.into()),
                width: 720,
                height: 540,
                pixel_ratio: 1,
            })
            .await
            .unwrap();
        let tab = Tab {
            thread_id: self.thread.clone(),
            tab_id: opened.tab_id,
        };
        self.client.request::<BrowserAttach>(&tab).await.unwrap();
        self.until(
            &tab,
            |event| matches!(event,Event::Page{page} if page.title==title && !page.loading),
        )
        .await;
        tab
    }
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_profiles_persist_separately_and_incognito_ends_with_the_last_tab() {
    use s1_protocol::settings::SettingsUpdateParams;
    let mut h = setup().await;
    let patch = |browser| SettingsUpdateParams {
        browser: Some(browser),
        ..Default::default()
    };
    let settings = h
        .client
        .request::<SettingsUpdate>(&patch(BrowserPatch::AddProfile {
            name: "Test".into(),
        }))
        .await
        .unwrap();
    let id = &settings.browser.profiles[0].id;
    let remove = patch(BrowserPatch::RemoveProfile { id: id.clone() });
    let origin = fixture().await;
    let store = format!("{origin}store");
    let read = format!("{origin}recall");
    let tab = h.profile_page(id, store.clone(), "remembered cookie").await;
    assert_eq!(
        h.client
            .request::<SettingsUpdate>(&remove)
            .await
            .unwrap_err()
            .code,
        ErrorCode::BrowserProfileInUse
    );
    h.client.request::<BrowserClose>(&tab).await.unwrap();
    let saved = h.profile_page(id, read.clone(), "remembered cookie").await;
    let other = h.profile_page(DEFAULT_PROFILE, read.clone(), "empty").await;
    let private = h.profile_page(INCOGNITO, store, "remembered cookie").await;
    let shared = h
        .profile_page(INCOGNITO, read.clone(), "remembered cookie")
        .await;
    h.client.request::<BrowserClose>(&private).await.unwrap();
    h.client.request::<BrowserClose>(&shared).await.unwrap();
    let fresh = h.profile_page(INCOGNITO, read, "empty").await;
    for tab in [fresh, other, saved] {
        h.client.request::<BrowserClose>(&tab).await.unwrap();
    }
    assert!(
        h.client
            .request::<SettingsUpdate>(&remove)
            .await
            .unwrap()
            .browser
            .profiles
            .is_empty()
    );
}
