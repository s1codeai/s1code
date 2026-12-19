use std::time::Instant;

use s1_protocol::StreamId;
use s1_protocol::browser::{BrowserPatch, BrowserSource, PreviewNotice};
use s1_protocol::ops::{PreviewSubscribe, SettingsUpdate, ThreadRef};
use s1_protocol::settings::SettingsUpdateParams;

use super::preview_server::{connect, fixture};
use super::*;

async fn browser_harness() -> Harness {
    let h = paced_harness(Duration::from_secs(60), PermissionMode::FullAccess).await;
    h.engine.set_paths(DaemonPaths {
        home: h._dir.path().join(".browser-test"),
        ..DaemonPaths::default()
    });
    h
}

fn preview_token(h: &Harness) -> String {
    h.engine
        .mcp()
        .registry
        .issue(
            &h.thread.thread_id,
            "fake",
            false,
            [Capability::Browser, Capability::Orchestration].into(),
        )
        .1
}

fn tree(page: &Value) -> &str {
    page["accessibilityTree"]
        .as_str()
        .unwrap_or_else(|| panic!("missing snapshot: {page}"))
}

fn locator(page: &Value, needle: &str) -> String {
    tree(page)
        .lines()
        .find(|line| line.contains(needle))
        .and_then(|line| line.split_once(' '))
        .unwrap_or_else(|| panic!("missing {needle}: {page}"))
        .0
        .to_owned()
}

#[tokio::test]
async fn browser_tools_require_a_mounted_scope_and_live_thread() {
    let h = harness().await;
    let outside = exposed(&h, "");
    assert!(
        !outside
            .listed()
            .await
            .iter()
            .any(|name| name.starts_with("preview_"))
    );
    let refused = outside.call("preview_status", json!({})).await;
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Unknown tool")
    );
    let disabled = preview_token(&h);
    let (client, _events) = connect(h.engine.clone()).await;
    let params = SettingsUpdateParams {
        browser: Some(BrowserPatch::AgentAccess { enabled: false }),
        ..Default::default()
    };
    client.request::<SettingsUpdate>(&params).await.unwrap();
    let refused = rpc(
        &h,
        &disabled,
        "tools/call",
        json!({"name":"preview_open","arguments":{"url":"https://example.invalid"}}),
    )
    .await;
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Unknown tool")
    );
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_agent_uses_live_refs_and_batched_steps() {
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let session = Exposed {
        h: &h,
        token: token.clone(),
        header: "s1code-tool-exposure: deferred-proxy\r\n",
    };
    let tools = session
        .call("tool_search", json!({"query":"browser"}))
        .await;
    assert!(found(&tools).contains(&"preview_open"), "{tools}");
    let url = fixture().await;
    let opened = session
        .call(
            "tool_call",
            json!({"name":"preview_open","arguments":{"url":url}}),
        )
        .await;
    let opened = tool_output(&opened["result"]);
    assert!(opened.get("owner").is_none());
    let id = &opened["tabId"];
    let click = locator(&opened, "Click me");
    let name = locator(&opened, "Name");
    assert!(!tree(&opened).contains("password1234"));
    assert!(!tree(&opened).contains("Below viewport"));
    let steps = json!([
        {"action":"click","locator":click},
        {"action":"fill","locator":name,"text":"你好"},
        {"action":"type","text":"！"},
        {"action":"press","key":"Backspace"},
        {"action":"select","locator":"role=combobox[name='Size']","text":"Large"},
        {"action":"click","locator":"#inner"},
        {"action":"click","locator":"#later"},
        {"action":"wait","locator":"#later","text":"Ready"}
    ]);
    let start = Instant::now();
    let result = call(&h, &token, "preview_act", json!({"tabId":id,"steps":steps})).await;
    eprintln!(
        "8 actions including two animation frames and a new snapshot {:?}",
        start.elapsed()
    );
    assert!(tree(&result).contains("button \"你好\""), "{result}");
    assert!(tree(&result).contains("value=\"l\""), "{result}");
    assert!(tree(&result).contains("button \"1\""), "{result}");
    for (selector, reason) in [
        (click.as_str(), "stale_ref"),
        ("#disabled", "disabled"),
        ("#password", "private_field"),
        ("text=Save", "ambiguous_locator"),
        ("#covered", "obscured"),
    ] {
        let refused = call(
            &h,
            &token,
            "preview_act",
            json!({"tabId":id,"steps":[{"action":"click","locator":selector}]}),
        )
        .await;
        assert!(
            refused["message"]
                .as_str()
                .is_some_and(|m| m.contains(reason)),
            "{selector} {refused}"
        );
    }
    let result=session.call("tool_call",json!({"name":"preview_snapshot","arguments":{"tabId":id,"includeImage":true,"fullPage":true,"logs":true}})).await;
    let page = &result["result"]["structuredContent"];
    let below = locator(page, "Below viewport");
    assert!(!tree(page).contains("Wrong"));
    assert!(!page.to_string().contains("iVBOR"));
    assert_eq!(result["result"]["content"][1]["mimeType"], "image/png");
    let page = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[{"action":"click","locator":below}]}),
    )
    .await;
    assert!(page["scroll"]["y"].as_u64().unwrap() > 0);
    let page = call(
        &h,
        &token,
        "preview_navigate",
        json!({"tabId":id,"url":format!("{url}next")}),
    )
    .await;
    assert!(tree(&page).contains("Click me"));
    assert_eq!(page["url"], format!("{url}next"));
    let result = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[{"action":"close"}]}),
    )
    .await;
    assert_eq!(result["closed"], true, "{result}");
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_updates_cannot_redirect_agent_actions_to_replaced_or_unavailable_controls() {
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let url = format!("{}dynamic", fixture().await);
    let opened = call(&h, &token, "preview_open", json!({"url":url})).await;
    let id = &opened["tabId"];
    let button = locator(&opened, "Continue");
    for (step, reason) in [
        (json!({"action":"click","locator":button}), "stale_ref"),
        (
            json!({"action":"select","locator":"#tier","text":"Premium"}),
            "option_unavailable",
        ),
        (
            json!({"action":"select","locator":"#tier","text":"Internal"}),
            "option_unavailable",
        ),
    ] {
        let result = call(
            &h,
            &token,
            "preview_act",
            json!({"tabId":id,"steps":[step]}),
        )
        .await;
        assert!(
            result["message"]
                .as_str()
                .is_some_and(|s| s.contains(reason)),
            "{result}"
        );
    }
    let view = call(&h, &token, "preview_snapshot", json!({"tabId":id})).await;
    assert_eq!(view["title"], "Panel fixture");
    assert!(tree(&view).contains("value=\"Basic\""));
    assert!(tree(&view).contains("options=[\"Basic\",\"Public\"]"));
    let result = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[
            {"action":"select","locator":"#tier","text":"Public"}
        ]}),
    )
    .await;
    assert!(tree(&result).contains("value=\"Public\""));
    let closed = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[{"action":"close"}]}),
    )
    .await;
    assert_eq!(closed["closed"], true);
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_shows_only_requested_urls_and_revokes_project_access() {
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let (client, mut events) = connect(h.engine.clone()).await;
    let thread = ThreadRef {
        thread_id: h.thread.thread_id.clone(),
    };
    client.request::<PreviewSubscribe>(&thread).await.unwrap();
    let address = fixture().await;
    let hidden = call(&h, &token, "preview_open", json!({"url":address})).await;
    assert!(hidden["tabId"].is_string(), "{hidden}");
    assert!(hidden.get("show").is_none());
    let public = format!("{address}visible");
    let shown = call(
        &h,
        &token,
        "preview_open",
        json!({"url":public,"show":true}),
    )
    .await;
    assert_eq!(shown["tabId"], hidden["tabId"]);
    assert_eq!(shown["show"], true);
    let event = tokio::time::timeout(EVENT_WAIT, events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(event.stream, StreamId::Preview(thread.thread_id));
    assert_eq!(
        serde_json::from_value::<PreviewNotice>(event.event).unwrap(),
        PreviewNotice::Show { url: public }
    );
    let status = call(&h, &token, "preview_status", json!({})).await;
    assert_eq!(status["source"], "automatic");
    assert_eq!(status["available"], true);
    assert!(status["tabs"][0].get("owner").is_none());
    client
        .request::<SettingsUpdate>(&SettingsUpdateParams {
            browser: Some(BrowserPatch::ProjectAccess {
                project_id: h.thread.project_id.clone(),
                enabled: Some(false),
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(
        !Exposed {
            h: &h,
            token,
            header: ""
        }
        .listed()
        .await
        .iter()
        .any(|name| name.starts_with("preview_"))
    );
}

#[tokio::test]
async fn browser_reports_an_unavailable_source_without_installing_or_exposing_the_path() {
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let (client, mut events) = connect(h.engine.clone()).await;
    let source = |source, value| SettingsUpdateParams {
        browser: Some(BrowserPatch::Source { source, value }),
        ..Default::default()
    };
    let path = h
        ._dir
        .path()
        .join("missing-chromium")
        .to_string_lossy()
        .into_owned();
    client
        .request::<SettingsUpdate>(&source(BrowserSource::Executable, Some(path.clone())))
        .await
        .unwrap();
    client
        .request::<PreviewSubscribe>(&ThreadRef {
            thread_id: h.thread.thread_id.clone(),
        })
        .await
        .unwrap();
    let result = call(
        &h,
        &token,
        "preview_open",
        json!({"url":"https://example.invalid"}),
    )
    .await;
    assert_eq!(result["code"], "browser_unavailable", "{result}");
    assert!(result["message"].as_str().unwrap().contains("invalid_path"));
    let notice = tokio::time::timeout(EVENT_WAIT, events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(notice.event["reason"], "invalid_path");
    let status = call(&h, &token, "preview_status", json!({})).await;
    assert_eq!(status["available"], false);
    assert_eq!(status["source"], "executable");
    assert_eq!(status["reason"], "invalid_path");
    assert!(!status.to_string().contains(&path));
    assert!(!h._dir.path().join(".browser-test/tools").exists());
    client
        .request::<SettingsUpdate>(&source(BrowserSource::Disabled, None))
        .await
        .unwrap();
    assert!(
        !Exposed {
            h: &h,
            token,
            header: ""
        }
        .listed()
        .await
        .iter()
        .any(|name| name.starts_with("preview_"))
    );
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_profiles_persist_separately_and_private_data_ends_with_the_last_tab() {
    use s1_protocol::browser::{DEFAULT_PROFILE, INCOGNITO};
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let (client, _events) = connect(h.engine.clone()).await;
    let patch = |browser| SettingsUpdateParams {
        browser: Some(browser),
        ..Default::default()
    };
    let settings = client
        .request::<SettingsUpdate>(&patch(BrowserPatch::AddProfile {
            name: "Staging".into(),
        }))
        .await
        .unwrap();
    let id = &settings.browser.profiles[0].id;
    let remove = patch(BrowserPatch::RemoveProfile { id: id.clone() });
    let origin = fixture().await;
    let open = async |profile: &str, path: &str, title: &str| {
        let page = call(
            &h,
            &token,
            "preview_open",
            json!({"url":format!("{origin}{path}"),"profile":profile,"reuseExistingTab":false}),
        )
        .await;
        assert_eq!(page["title"], title, "{page}");
        page["tabId"].clone()
    };
    let close = async |tab: Value| {
        let result = call(
            &h,
            &token,
            "preview_act",
            json!({"tabId":tab,"steps":[{"action":"close"}]}),
        )
        .await;
        assert_eq!(result["closed"], true, "{result}");
    };
    let tab = open(id, "store", "remembered cookie").await;
    assert_eq!(
        client
            .request::<SettingsUpdate>(&remove)
            .await
            .unwrap_err()
            .code,
        s1_protocol::ErrorCode::BrowserProfileInUse
    );
    close(tab).await;
    let named = open(id, "recall", "remembered cookie").await;
    let other = open(DEFAULT_PROFILE, "recall", "empty").await;
    let private = open(INCOGNITO, "store", "remembered cookie").await;
    let shared = open(INCOGNITO, "recall", "remembered cookie").await;
    close(private).await;
    close(shared).await;
    let fresh = open(INCOGNITO, "recall", "empty").await;
    for id in [fresh, named, other] {
        close(id).await;
    }
    assert!(
        client
            .request::<SettingsUpdate>(&remove)
            .await
            .unwrap()
            .browser
            .profiles
            .is_empty()
    );
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_repeated_actions_resolve_live_controls_and_redraw() {
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let url = fixture().await;
    let start = Instant::now();
    let open = call(&h, &token, "preview_open", json!({"url":url})).await;
    let id = &open["tabId"];
    assert!(open.get("owner").is_none());
    eprintln!("New browser and snapshot {:?}", start.elapsed());
    let mut times: [Vec<Duration>; 3] = Default::default();
    for i in 0..40 {
        let start = Instant::now();
        let snapshot = call(&h, &token, "preview_snapshot", json!({"tabId":id})).await;
        times[0].push(start.elapsed());
        let button = locator(&snapshot, "button");
        let start = Instant::now();
        let clicked = call(
            &h,
            &token,
            "preview_act",
            json!({"tabId":id,"steps":[{"action":"click","locator":button}]}),
        )
        .await;
        times[1].push(start.elapsed());
        assert!(tree(&clicked).contains("button \"Done\""));
        let input = locator(&clicked, "Name");
        let text = format!("新内容 {i}");
        let start = Instant::now();
        let filled = call(
            &h,
            &token,
            "preview_act",
            json!({"tabId":id,"steps":[
                {"action":"fill","locator":input,"text":text},
                {"action":"type","text":"!"},{"action":"press","key":"Backspace"},
                {"action":"wait","locator":"body > button:first-of-type","text":text}
            ]}),
        )
        .await;
        times[2].push(start.elapsed());
        assert!(
            tree(&filled).contains(&format!("button \"{text}\"")),
            "{filled}"
        );
    }
    for (mut sample, label) in times.into_iter().zip([
        "snapshot",
        "click + snapshot",
        "fill, type, backspace, wait + snapshot",
    ]) {
        sample.sort_unstable();
        eprintln!(
            "{label}: n={}, p50={:?}, p95={:?}, max={:?}",
            sample.len(),
            sample[19],
            sample[37],
            sample[39]
        );
    }
    let result = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[{"action":"close"}]}),
    )
    .await;
    assert_eq!(result["closed"], true);
}

#[tokio::test]
#[ignore = "requires an installed Chromium browser"]
async fn browser_popup_keeps_the_opener_and_tracks_live_titles() {
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let address = fixture().await;
    let page = call(&h, &token, "preview_open", json!({"url":address})).await;
    let id = &page["tabId"];
    let pressed = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[
            {"action":"click","locator":"#rename"},
            {"action":"click","locator":"#new-page"}
        ]}),
    )
    .await;
    assert_eq!(pressed["title"], "Renamed");
    assert_eq!(pressed["url"], address, "{pressed}");
    let ready = call(
        &h,
        &token,
        "preview_wait_for",
        json!({"tabId":id,"locator":"#popup-loaded"}),
    )
    .await;
    assert!(tree(&ready).contains("Popup loaded"));
    let status = call(&h, &token, "preview_status", json!({})).await;
    assert!(
        status["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|page| &page["tabId"] == id && page["title"] == "Renamed")
    );
    let new_tab = status["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|page| &page["tabId"] != id)
        .unwrap_or_else(|| panic!("missing popup {status}"))["tabId"]
        .clone();
    let next = call(&h, &token, "preview_snapshot", json!({"tabId":new_tab})).await;
    assert!(tree(&next).contains("Click me"));
    for tab_id in [json!(new_tab), id.clone()] {
        let closed = call(
            &h,
            &token,
            "preview_act",
            json!({"tabId":tab_id,"steps":[{"action":"close"}]}),
        )
        .await;
        assert_eq!(closed["closed"], true, "{closed}");
    }
}
