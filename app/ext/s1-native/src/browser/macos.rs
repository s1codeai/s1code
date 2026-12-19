use base64::{Engine as _, engine::general_purpose::STANDARD};
use nsh_core::element::NodeRef;
use nsh_core::prelude::run_on_main_thread;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString, ns_string};

use super::BrowserRect;
use crate::codes::BrowserAppearance;

#[swift_bridge::bridge]
mod ffi {
    extern "Swift" {
        fn s1_snapshot(
            window: isize,
            node: usize,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
            done: Box<dyn FnOnce(String)>,
        );
        fn s1_page_options(
            window: isize,
            node: usize,
            zoom: f64,
            appearance: i8,
            refresh: bool,
        ) -> bool;
    }
}

pub(super) fn safari_version() -> Option<String> {
    let url = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(ns_string!("com.apple.Safari"))?;
    let bundle = NSBundle::bundleWithURL(&url)?;
    let version = bundle.objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))?;
    Some(version.downcast_ref::<NSString>()?.to_string())
}

fn address(view: NodeRef) -> Option<(isize, usize)> {
    let holder = nsh_platform_macos::native_view(MainThreadMarker::new()?, view.0)?;
    Some((
        holder.window()?.windowNumber(),
        Retained::as_ptr(&holder) as usize,
    ))
}

pub(super) async fn snapshot(view: NodeRef, rect: BrowserRect) -> Option<Vec<u8>> {
    let (sender, png) = futures::channel::oneshot::channel();
    run_on_main_thread(move || {
        let (window, node) = address(view)?;
        ffi::s1_snapshot(
            window,
            node,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            Box::new(move |bytes| {
                let _ = sender.send(bytes);
            }),
        );
        Some(())
    })
    .await
    .ok()??;
    let data = png.await.ok()?;
    if data.is_empty() {
        return None;
    }
    let bytes = STANDARD.decode(data).ok()?;
    (bytes.len() as u64 <= s1_protocol::attachment::MAX_IMAGE_BYTES
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
    .then_some(bytes)
}

pub(super) async fn options(
    view: NodeRef,
    zoom: f64,
    appearance: BrowserAppearance,
    refresh: bool,
) -> bool {
    let theme = match appearance {
        BrowserAppearance::System => 0,
        BrowserAppearance::Light => 1,
        BrowserAppearance::Dark => 2,
    };
    run_on_main_thread(move || {
        address(view).is_some_and(|(window, node)| {
            ffi::s1_page_options(window, node, zoom / 100., theme, refresh)
        })
    })
    .await
    .unwrap_or(false)
}
