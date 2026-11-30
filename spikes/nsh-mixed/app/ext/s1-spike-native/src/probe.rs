use nsh_core::prelude::*;

#[module]
pub struct Probe;

#[module]
impl Probe {
    pub fn build_tag() -> String {
        "r1".into()
    }

    pub fn target() -> String {
        if cfg!(target_arch = "wasm32") {
            "wasm32".into()
        } else {
            std::env::consts::OS.into()
        }
    }

    pub async fn local_socket(path: String) -> String {
        connect(path).await
    }

    pub async fn naive_signal_write() -> String {
        naive_write().await
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Default, PartialEq)]
struct NaiveProbe(u32);

#[cfg(not(target_arch = "wasm32"))]
async fn naive_write() -> String {
    let probe = global::<NaiveProbe>();
    let (sender, receiver) = tokio::sync::oneshot::channel::<String>();
    std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| probe.set(NaiveProbe(1))));
        let report = match outcome {
            Ok(()) => "wrote".to_string(),
            Err(payload) => match payload.downcast_ref::<String>() {
                Some(message) => format!("panicked:{message}"),
                None => match payload.downcast_ref::<&str>() {
                    Some(message) => format!("panicked:{message}"),
                    None => "panicked".to_string(),
                },
            },
        };
        let _ = sender.send(report);
    });
    let report = receiver.await.unwrap_or_else(|_| "dropped".into());
    format!("{report};engine_value={}", probe.get().0)
}

#[cfg(target_arch = "wasm32")]
async fn naive_write() -> String {
    "unsupported".into()
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
async fn connect(path: String) -> String {
    match tokio::net::UnixStream::connect(&path).await {
        Ok(_) => "connected".into(),
        Err(error) => format!("error:{:?}", error.kind()),
    }
}

#[cfg(target_arch = "wasm32")]
async fn connect(_path: String) -> String {
    "unsupported".into()
}
