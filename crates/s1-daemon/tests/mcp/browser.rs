use std::time::Instant;

use s1_protocol::StreamId;
use s1_protocol::browser::{Action, BrowserPatch, Owner, PageList, Tab};
use s1_protocol::ops::{
    BrowserAct, BrowserAttach, BrowserClose, BrowserList, BrowserWatch, SettingsUpdate, ThreadRef,
};
use s1_protocol::settings::SettingsUpdateParams;

use super::preview_server::{command, connect, fixture};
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
    assert_eq!(opened["owner"], "agent", "{opened}");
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
async fn browser_shares_the_agent_tab_and_revokes_access_while_waiting() {
    let h = browser_harness().await;
    start_parent_turn(&h).await;
    let token = preview_token(&h);
    let (client, mut events) = connect(h.engine.clone()).await;
    let thread = ThreadRef {
        thread_id: h.thread.thread_id.clone(),
    };
    client.request::<BrowserWatch>(&thread).await.unwrap();
    let address = fixture().await;
    let page = call(&h, &token, "preview_open", json!({"url":address})).await;
    let id = &page["tabId"];
    let first_ref = locator(&page, "Click me");
    tokio::time::timeout(EVENT_WAIT, async {
        while let Some(frame) = events.recv().await {
            if frame.stream == StreamId::BrowserTabs(thread.thread_id.clone()) {
                let update: PageList = serde_json::from_value(frame.event).unwrap();
                if update.show.is_some() {
                    assert_eq!(json!(update.show), *id);
                    return;
                }
            }
        }
        panic!("missing presentation")
    })
    .await
    .unwrap();
    let tab = Tab {
        thread_id: h.thread.thread_id.clone(),
        tab_id: serde_json::from_value(id.clone()).unwrap(),
    };
    let before = client.request::<BrowserAttach>(&tab).await.unwrap();
    assert_eq!(before.owner, Owner::Agent);
    client
        .request::<BrowserAct>(&command(&before, Action::TakeControl))
        .await
        .unwrap();
    let private = call(&h, &token, "preview_status", json!({"tabId":id})).await;
    assert_eq!(private, json!({"tabId":id,"owner":"viewer"}));
    let blocked = call(
        &h,
        &token,
        "preview_snapshot",
        json!({"tabId":id,"includeImage":true}),
    )
    .await;
    assert_eq!(blocked["code"], "operation_failed");
    let page = client
        .request::<BrowserList>(&thread)
        .await
        .unwrap()
        .tabs
        .remove(0);
    client
        .request::<BrowserAct>(&command(&page, Action::Release))
        .await
        .unwrap();
    let stale = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[{"action":"click","locator":first_ref}]}),
    )
    .await;
    assert!(stale["message"].as_str().unwrap().contains("stale_ref"));
    let ready = call(
        &h,
        &token,
        "preview_wait_for",
        json!({"tabId":id,"text":"Click me"}),
    )
    .await;
    assert!(tree(&ready).contains("Click me"));
    let released = call(
        &h,
        &token,
        "preview_act",
        json!({"tabId":id,"steps":[{"action":"release"}]}),
    )
    .await;
    assert_eq!(released["owner"], "available");
    let wait = call(
        &h,
        &token,
        "preview_wait_for",
        json!({"tabId":id,"locator":"#unreachable","timeoutMs":10000}),
    );
    let revoke = async {
        while let Some(frame) = events.recv().await {
            if frame.stream == StreamId::Browser(tab.tab_id.clone())
                && frame.event["page"]["owner"] == "agent"
                && frame.event["page"]["generation"]
                    .as_u64()
                    .is_some_and(|n| n > page.generation + 2)
            {
                let params = SettingsUpdateParams {
                    browser: Some(BrowserPatch::ProjectAccess {
                        project_id: h.thread.project_id.clone(),
                        enabled: Some(false),
                    }),
                    ..Default::default()
                };
                client.request::<SettingsUpdate>(&params).await.unwrap();
                return;
            }
        }
        panic!("missing agent control")
    };
    let (blocked, ()) =
        tokio::time::timeout(Duration::from_secs(3), async { tokio::join!(wait, revoke) })
            .await
            .unwrap();
    assert!(
        blocked["message"]
            .as_str()
            .unwrap()
            .contains("browser_controlled"),
        "{blocked}"
    );
    assert_eq!(
        client.request::<BrowserList>(&thread).await.unwrap().tabs[0].owner,
        Owner::Available
    );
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
    client.request::<BrowserClose>(&tab).await.unwrap();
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
    assert_eq!(open["owner"], "agent");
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
    let (client, mut events) = connect(h.engine.clone()).await;
    let thread = ThreadRef {
        thread_id: h.thread.thread_id.clone(),
    };
    client.request::<BrowserWatch>(&thread).await.unwrap();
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
    let new_tab = tokio::time::timeout(EVENT_WAIT, async {
        let mut presented = None;
        while let Some(frame) = events.recv().await {
            if frame.stream != StreamId::BrowserTabs(thread.thread_id.clone()) {
                continue;
            }
            let pages: PageList = serde_json::from_value(frame.event).unwrap();
            if let Some(next) = pages.show
                && json!(next) != *id
            {
                presented = Some(next);
            }
            if pages
                .tabs
                .iter()
                .any(|t| json!(t.tab_id) == *id && t.title == "Renamed" && t.url == address)
                && let Some(new) = pages.tabs.iter().find(|t| {
                    Some(&t.tab_id) == presented.as_ref()
                        && t.title == "Panel fixture"
                        && !t.loading
                })
            {
                assert_eq!(new.url, format!("{address}new-tab"));
                return new.tab_id.clone();
            }
        }
        panic!("no popup")
    })
    .await
    .unwrap();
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
