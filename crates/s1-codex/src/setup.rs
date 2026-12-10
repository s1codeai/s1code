use crate::{rpc::AppServer, wire};
use s1_protocol::onboarding::{CallbackMode, Interaction};
use s1_provider::{LaunchCommand, setup::AuthContext};
use serde_json::json;
use std::sync::Arc;

#[cfg(unix)]
pub const INSTALL: &str =
    "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh";
#[cfg(windows)]
pub const INSTALL: &str = "npm install -g @openai/codex";
pub const METHODS: &[&str] = &["chatgpt", "apiKey"];

struct Login {
    server: Arc<AppServer>,
    pending: Option<String>,
}
impl Drop for Login {
    fn drop(&mut self) {
        let server = self.server.clone();
        let pending = self.pending.take();
        tokio::spawn(async move {
            if let Some(id) = pending {
                let _ = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    server.request("account/login/cancel", json!({"loginId":id})),
                )
                .await;
            }
            server.shutdown_quietly("Sign-in finished").await;
        });
    }
}

pub async fn authenticate(
    launch: &LaunchCommand,
    method: &str,
    mode: CallbackMode,
    cx: &mut AuthContext,
) -> Option<()> {
    let server = AppServer::spawn(&launch.program, &launch.args, &launch.env).ok()?;
    let mut login = Login {
        server: server.clone(),
        pending: None,
    };
    server
        .initialize(wire::probe_initialize_params(env!("CARGO_PKG_VERSION")))
        .await
        .ok()?;
    if method == "apiKey" {
        cx.waiting(
            Interaction::Credentials {
                id: "apiKey".into(),
                field: "apiKey".into(),
                secret: true,
            },
            None,
        );
        let key =
            tokio::select! { key=cx.input.recv()=>key?, _=server.wait_terminated()=>return None };
        server
            .request("account/login/start", json!({"type":"apiKey","apiKey":key}))
            .await
            .ok()?;
    } else {
        let mut completed = server.login_completed.subscribe();
        let browser = mode == CallbackMode::Server;
        let kind = if browser {
            "chatgpt"
        } else {
            "chatgptDeviceCode"
        };
        let result = server
            .request("account/login/start", json!({"type":kind}))
            .await
            .map_err(|error| {
                let text = error.message().to_ascii_lowercase();
                if !browser
                    && (text.contains("device code login is not enabled")
                        || text.contains("device code request failed with status 403")
                        || text.contains("device code request failed with status 404"))
                {
                    cx.state.send_modify(|s| {
                        s.failure = Some(s1_protocol::onboarding::SetupFailure::DeviceCodeDisabled);
                        s.revision += 1;
                    });
                }
            })
            .ok()?;
        let id = result["loginId"].as_str()?;
        login.pending = Some(id.into());
        if result["type"] != kind {
            return None;
        }
        let url = result[if browser {
            "authUrl"
        } else {
            "verificationUrl"
        }]
        .as_str()?;
        if url.len() > 16_384 || !(url.starts_with("https://") || url.starts_with("http://")) {
            return None;
        }
        let interaction = if browser {
            Interaction::Browser {
                id: "browser".into(),
                url: url.into(),
                accepts_callback: false,
            }
        } else {
            let code = result["userCode"].as_str()?.trim();
            if code.is_empty() || code.len() > 256 {
                return None;
            }
            Interaction::DeviceCode {
                id: "deviceCode".into(),
                url: url.into(),
                user_code: code.into(),
            }
        };
        cx.waiting(interaction, Some(url.into()));
        loop {
            let update = tokio::select! { result=completed.recv()=>result.ok()?, _=server.wait_terminated()=>return None };
            if update["loginId"] == id {
                login.pending = None;
                if update["success"] != true {
                    return None;
                }
                break;
            }
        }
    }
    cx.verifying();
    let account = server
        .request("account/read", json!({"refreshToken":false}))
        .await
        .ok()?;
    (!account["account"].is_null()).then_some(())
}
