use std::collections::HashMap;
use std::io;
use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use http_body_util::BodyExt;
use s1_provider::{LaunchCommand, StartError};
use serde_json::Value;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::http::{Client, SseParser};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);

type Routes = Arc<Mutex<HashMap<String, mpsc::UnboundedSender<Value>>>>;

pub struct ManagedServer {
    pub client: Client,
    pub version: String,
    routes: Routes,
    child: Mutex<Option<Child>>,
    sse_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl ManagedServer {
    pub async fn spawn(command: &LaunchCommand) -> Result<Arc<Self>, StartError> {
        Self::spawn_in(command, None).await
    }

    pub async fn spawn_in(
        command: &LaunchCommand,
        cwd: Option<&Path>,
    ) -> Result<Arc<Self>, StartError> {
        let port = free_loopback_port().map_err(|e| StartError::Failed(e.to_string()))?;
        let password = random_password().map_err(|e| StartError::Failed(e.to_string()))?;
        let auth = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("opencode:{password}"))
        );

        let mut env = command.env.clone();
        env.insert("OPENCODE_SERVER_PASSWORD".into(), password);

        let mut cmd = Command::new(&command.program);
        cmd.args([
            "serve",
            "--hostname",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ])
        .args(&command.args)
        .env_clear()
        .envs(&env)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }

        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                StartError::NotInstalled(format!("{} not found", command.program))
            } else {
                StartError::Failed(e.to_string())
            }
        })?;

        let client = Client::new(port, auth);
        let version = match wait_ready(&client, &mut child).await {
            Ok(version) => version,
            Err(err) => {
                let _ = child.kill().await;
                return Err(err);
            }
        };

        if !version.starts_with("2.") {
            let _ = child.kill().await;
            return Err(StartError::Failed(format!(
                "OpenCode 2.x required, found {version}"
            )));
        }

        let routes: Routes = Arc::default();
        let sse_task = spawn_sse_router(client.clone(), routes.clone());

        Ok(Arc::new(Self {
            client,
            version,
            routes,
            child: Mutex::new(Some(child)),
            sse_task: Mutex::new(Some(sse_task)),
        }))
    }

    pub fn from_existing(client: Client, version: String) -> Arc<Self> {
        let routes: Routes = Arc::default();
        let sse_task = spawn_sse_router(client.clone(), routes.clone());
        Arc::new(Self {
            client,
            version,
            routes,
            child: Mutex::new(None),
            sse_task: Mutex::new(Some(sse_task)),
        })
    }

    pub fn subscribe(&self, session_id: &str) -> mpsc::UnboundedReceiver<Value> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.routes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session_id.to_owned(), tx);
        rx
    }

    pub fn unsubscribe(&self, session_id: &str) {
        self.routes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(session_id);
    }

    pub fn is_alive(&self) -> bool {
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => true,
        }
    }

    pub async fn shutdown(&self) {
        if let Some(handle) = self
            .sse_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            handle.abort();
        }
        let child = self.child.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut child) = child {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

fn spawn_sse_router(client: Client, routes: Routes) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if let Ok(mut body) = client.open_sse("/api/event").await {
                let mut parser = SseParser::default();
                while let Some(frame) = body.frame().await {
                    let Ok(frame) = frame else {
                        break;
                    };
                    if let Some(data) = frame.data_ref() {
                        for event in parser.push(data) {
                            dispatch_event(&routes, event);
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
}

fn dispatch_event(routes: &Routes, event: Value) {
    let session_id = event["data"]["sessionID"]
        .as_str()
        .or_else(|| event["data"]["form"]["sessionID"].as_str());
    let Some(session_id) = session_id else {
        return;
    };
    let sender = routes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(session_id)
        .cloned();
    if let Some(tx) = sender {
        let _ = tx.send(event);
    }
}

async fn wait_ready(client: &Client, child: &mut Child) -> Result<String, StartError> {
    let deadline = tokio::time::Instant::now() + STARTUP_TIMEOUT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(StartError::Failed(format!(
                "opencode serve exited early with {status}"
            )));
        }
        if let Ok((status, body)) = client.get_json("/api/info").await
            && status.is_success()
            && let Some(version) = body["version"].as_str()
        {
            return Ok(version.to_owned());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(StartError::Failed("opencode serve timed out".into()));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn free_loopback_port() -> io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

fn random_password() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}
