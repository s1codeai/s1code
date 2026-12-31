use std::collections::HashMap;
use std::io;
use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use http_body_util::BodyExt;
#[cfg(windows)]
use s1_provider::process::agent_command;
use s1_provider::process::{AgentChild, GroupWatch, spawn_watched, stop_group};
use s1_provider::{LaunchCommand, StartError};
use serde_json::Value;
#[cfg(unix)]
use tokio::process::Command;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep, timeout};

use crate::http::{Client, SseParser};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const TERMINATE_GRACE: Duration = Duration::from_secs(1);
const RECONNECT_INTERVAL: Duration = Duration::from_millis(250);
const READY_POLL: Duration = Duration::from_millis(100);
#[cfg(unix)]
const GROUP_WATCH_SCRIPT: &str = concat!(
    "read -r _ <&4 || exit 1\n",
    "exec 4<&-\n",
    "{ trap '' TERM; read -r _ <&3; kill -TERM 0; sleep 1; kill -KILL 0; } </dev/null >/dev/null 2>&1 &\n",
    "command -v -- \"$1\" >/dev/null || exit 127\n",
    "exec \"$@\" 3<&-",
);

#[derive(Default)]
struct Routes {
    roots: HashMap<String, mpsc::UnboundedSender<StreamEvent>>,
    owners: HashMap<String, String>,
}

pub enum StreamEvent {
    Native(Value),
    Reconnected,
}

pub struct ManagedServer {
    pub client: Client,
    pub version: String,
    routes: Arc<Mutex<Routes>>,
    activity: watch::Sender<Option<usize>>,
    connected: watch::Receiver<bool>,
    stopped: watch::Receiver<bool>,
}

pub(crate) struct Lease(Arc<ManagedServer>);

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.activity.send_modify(|count| {
            if let Some(count) = count {
                *count -= 1;
            }
        });
    }
}

impl Drop for ManagedServer {
    fn drop(&mut self) {
        self.activity.send_replace(None);
    }
}

impl ManagedServer {
    pub async fn spawn(command: &LaunchCommand) -> Result<Arc<Self>, StartError> {
        Self::spawn_in(command, None).await
    }

    pub async fn spawn_in(
        command: &LaunchCommand,
        cwd: Option<&Path>,
    ) -> Result<Arc<Self>, StartError> {
        let temp = if cwd.is_none() {
            Some(tempfile::tempdir()?)
        } else {
            None
        };
        let cwd = cwd.or_else(|| temp.as_ref().map(tempfile::TempDir::path));
        let (mut child, watchdog, client) = spawn_process(command, cwd)
            .map_err(|error| s1_provider::start_error(&command.program, error))?;
        let version = match wait_ready(&client, &mut child).await {
            Ok(version) => version,
            Err(error) => {
                stop_group(&mut child, TERMINATE_GRACE).await;
                return Err(error);
            }
        };
        if !crate::probe::supported(&version) {
            stop_group(&mut child, TERMINATE_GRACE).await;
            return Err(crate::probe::unsupported(&version));
        }
        let (activity, active) = watch::channel(Some(0));
        let (stopped_tx, stopped) = watch::channel(false);
        let ownership = activity.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = child.wait() => {}
                _ = wait_for_idle(&ownership, active) => stop_group(&mut child, TERMINATE_GRACE).await,
            }
            ownership.send_replace(None);
            drop(watchdog);
            drop(temp);
            stopped_tx.send_replace(true);
        });
        Ok(Self::with_lifecycle(client, version, activity, stopped))
    }

    pub fn from_existing(client: Client, version: String) -> Arc<Self> {
        let (activity, mut active) = watch::channel(Some(0));
        let (stopped_tx, stopped) = watch::channel(false);
        tokio::spawn(async move {
            let _ = active.wait_for(Option::is_none).await;
            stopped_tx.send_replace(true);
        });
        Self::with_lifecycle(client, version, activity, stopped)
    }

    fn with_lifecycle(
        client: Client,
        version: String,
        activity: watch::Sender<Option<usize>>,
        stopped: watch::Receiver<bool>,
    ) -> Arc<Self> {
        let routes = Arc::new(Mutex::new(Routes::default()));
        let (connected_tx, connected) = watch::channel(false);
        tokio::spawn(route_stream(
            client.clone(),
            routes.clone(),
            connected_tx,
            stopped.clone(),
        ));
        Arc::new(Self {
            client,
            version,
            routes,
            activity,
            connected,
            stopped,
        })
    }

    pub(crate) fn borrow(self: &Arc<Self>) -> Option<Lease> {
        if *self.stopped.borrow() || self.connected.has_changed().is_err() {
            return None;
        }
        self.activity
            .send_if_modified(|count| match count {
                Some(count) => {
                    *count += 1;
                    true
                }
                None => false,
            })
            .then(|| Lease(self.clone()))
    }

    pub(crate) fn lease(self: &Arc<Self>) -> Result<Lease, StartError> {
        self.borrow()
            .ok_or_else(|| StartError::Failed("OpenCode server exited".into()))
    }

    pub(crate) async fn wait_connected(&self) -> Result<(), StartError> {
        let mut connected = self.connected.clone();
        match timeout(STARTUP_TIMEOUT, connected.wait_for(|ready| *ready)).await {
            Ok(Ok(_)) => Ok(()),
            _ => Err(StartError::Failed(
                "OpenCode event stream unavailable".into(),
            )),
        }
    }

    pub fn subscribe(&self, session_id: &str) -> mpsc::UnboundedReceiver<StreamEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut routes = lock(&self.routes);
        if !*self.stopped.borrow() && self.connected.has_changed().is_ok() {
            routes.roots.insert(session_id.to_owned(), tx);
        }
        rx
    }

    pub(crate) fn restore_children(
        &self,
        root: &str,
        children: &std::collections::HashSet<String>,
    ) {
        let mut routes = lock(&self.routes);
        for child in children {
            routes.owners.insert(child.clone(), root.to_owned());
        }
    }

    pub fn unsubscribe(&self, session_id: &str) {
        let mut routes = lock(&self.routes);
        routes.roots.remove(session_id);
        routes.owners.retain(|_, owner| owner != session_id);
    }

    pub async fn shutdown(&self) {
        self.activity.send_replace(None);
        let _ = self.stopped.clone().wait_for(|done| *done).await;
    }
}

fn lock(routes: &Mutex<Routes>) -> MutexGuard<'_, Routes> {
    routes.lock().unwrap_or_else(PoisonError::into_inner)
}

fn spawn_process(
    command: &LaunchCommand,
    cwd: Option<&Path>,
) -> io::Result<(AgentChild, GroupWatch, Client)> {
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    let password = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random);
    let auth = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("opencode:{password}"))
    );
    #[cfg(unix)]
    let mut cmd = {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", GROUP_WATCH_SCRIPT, "s1-opencode", &command.program]);
        cmd
    };
    #[cfg(windows)]
    let mut cmd = agent_command(&command.program, &command.env);
    cmd.args([
        "serve",
        "--hostname",
        "127.0.0.1",
        "--port",
        &port.to_string(),
    ])
    .args(&command.args)
    .env_clear()
    .envs(&command.env)
    .env_remove("OPENCODE_SERVER_PASSWORD")
    .env("OPENCODE_PASSWORD", password)
    .kill_on_drop(true)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let (child, owner) = spawn_watched(&mut cmd)?;
    Ok((child, owner, Client::new(port, auth)))
}

async fn wait_for_idle(
    ownership: &watch::Sender<Option<usize>>,
    mut active: watch::Receiver<Option<usize>>,
) {
    loop {
        let state = *active.borrow_and_update();
        match state {
            None => return,
            Some(0) => {
                if timeout(IDLE_TIMEOUT, active.changed()).await.is_err()
                    && ownership.send_if_modified(|count| {
                        if *count == Some(0) {
                            *count = None;
                            true
                        } else {
                            false
                        }
                    })
                {
                    return;
                }
            }
            Some(_) => {
                if active.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

async fn route_stream(
    client: Client,
    routes: Arc<Mutex<Routes>>,
    connected: watch::Sender<bool>,
    mut stopped: watch::Receiver<bool>,
) {
    tokio::select! {
        _ = stopped.wait_for(|done| *done) => {}
        _ = follow_stream(&client, &routes, &connected) => {}
    }
    drop(connected);
    *lock(&routes) = Routes::default();
}

async fn follow_stream(client: &Client, routes: &Mutex<Routes>, connected: &watch::Sender<bool>) {
    let mut reconnecting = false;
    let mut deadline = Instant::now() + STARTUP_TIMEOUT;
    loop {
        if let Ok(Ok(mut body)) =
            tokio::time::timeout_at(deadline, client.open_sse("/api/event")).await
        {
            connected.send_replace(true);
            if reconnecting {
                for sender in lock(routes).roots.values() {
                    let _ = sender.send(StreamEvent::Reconnected);
                }
            }
            let opened = Instant::now();
            let mut received = false;
            let mut parser = SseParser::default();
            while let Some(Ok(frame)) = body.frame().await {
                if let Some(data) = frame.data_ref() {
                    received = true;
                    for event in parser.push(data) {
                        dispatch_event(routes, event);
                    }
                }
            }
            connected.send_replace(false);
            if !reconnecting || received || opened.elapsed() >= STARTUP_TIMEOUT {
                deadline = Instant::now() + STARTUP_TIMEOUT;
            }
            reconnecting = true;
        }
        if Instant::now() >= deadline {
            return;
        }
        sleep(RECONNECT_INTERVAL).await;
    }
}

fn dispatch_event(routes: &Mutex<Routes>, event: Value) {
    let data = &event["data"];
    if matches!(
        event["type"].as_str(),
        Some("shell.exited" | "shell.deleted")
    ) {
        for sender in lock(routes).roots.values() {
            let _ = sender.send(StreamEvent::Native(event.clone()));
        }
        return;
    }
    let Some(session_id) = data["sessionID"]
        .as_str()
        .or_else(|| data["form"]["sessionID"].as_str())
        .or_else(|| data["info"]["sessionID"].as_str())
    else {
        return;
    };
    let mut routes = lock(routes);
    if event["type"] == "session.created"
        && let Some(parent) = data["parentID"].as_str()
    {
        let owner = routes
            .owners
            .get(parent)
            .map(String::as_str)
            .unwrap_or(parent);
        if routes.roots.contains_key(owner) {
            let owner = owner.to_owned();
            routes.owners.insert(session_id.to_owned(), owner);
        }
    }
    let owner = routes
        .owners
        .get(session_id)
        .map(String::as_str)
        .unwrap_or(session_id);
    if let Some(tx) = routes.roots.get(owner) {
        let _ = tx.send(StreamEvent::Native(event));
    }
}

async fn wait_ready(client: &Client, child: &mut AgentChild) -> Result<String, StartError> {
    timeout(STARTUP_TIMEOUT, async {
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                let detail = format!("opencode serve exited early with {status}");
                return Err(if status.code() == Some(127) {
                    StartError::NotInstalled(detail)
                } else {
                    StartError::Failed(detail)
                });
            }
            if let Ok((status, body)) = client.get_json("/api/info").await
                && status.is_success()
                && let Some(version) = body["version"].as_str()
            {
                return Ok(version.to_owned());
            }
            sleep(READY_POLL).await;
        }
    })
    .await
    .map_err(|_| StartError::Failed("opencode serve timed out".into()))?
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use nix::unistd::Pid;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn server_idle_timeout_starts_after_its_last_lease() {
        let (ownership, active) = watch::channel(Some(1));
        let idle = tokio::spawn({
            let ownership = ownership.clone();
            async move { wait_for_idle(&ownership, active).await }
        });
        tokio::time::advance(IDLE_TIMEOUT).await;
        assert!(!idle.is_finished());

        ownership.send_replace(Some(0));
        tokio::task::yield_now().await;
        tokio::time::advance(IDLE_TIMEOUT / 2).await;
        assert!(!idle.is_finished());

        ownership.send_replace(Some(1));
        tokio::time::advance(IDLE_TIMEOUT).await;
        assert!(!idle.is_finished());

        ownership.send_replace(Some(0));
        idle.await.unwrap();
        assert_eq!(*ownership.borrow(), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires a locally installed opencode 2.x CLI"]
    async fn managed_process_exit_closes_subscriptions() {
        let temp = tempfile::tempdir().unwrap();
        let mut env: s1_provider::Env = std::env::vars().collect();
        for key in [
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_STATE_HOME",
        ] {
            env.insert(key.into(), temp.path().join(key).display().to_string());
        }
        env.insert(
            "OPENCODE_SERVER_PASSWORD".into(),
            "unused-inherited-password".into(),
        );
        let launch = LaunchCommand {
            program: "opencode".into(),
            env,
            ..LaunchCommand::default()
        };
        let server = ManagedServer::spawn_in(&launch, Some(temp.path()))
            .await
            .unwrap();
        server.wait_connected().await.unwrap();
        let mut subscription = server.subscribe("session");
        let (_, info) = server.client.get_json("/api/info").await.unwrap();
        let pid = info["pid"].as_i64().unwrap() as i32;
        assert_eq!(
            nix::unistd::getpgid(Some(Pid::from_raw(pid)))
                .unwrap()
                .as_raw(),
            pid
        );
        nix::sys::signal::killpg(Pid::from_raw(pid), nix::sys::signal::Signal::SIGTERM).unwrap();
        assert!(
            timeout(STARTUP_TIMEOUT, subscription.recv())
                .await
                .unwrap()
                .is_none()
        );
        assert!(server.borrow().is_none());
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn watchdog_terminates_a_server_after_owner_pipe_closes() {
        let temp = tempfile::tempdir().unwrap();
        let program = s1_provider::testing::install_script(
            temp.path(),
            "opencode",
            "#!/bin/sh\nexec /bin/sleep 60\n",
        );
        let launch = LaunchCommand {
            program: program.display().to_string(),
            env: std::env::vars().collect(),
            ..LaunchCommand::default()
        };
        let (mut child, owner, _) = spawn_process(&launch, Some(temp.path())).unwrap();
        drop(owner);
        let result = timeout(TERMINATE_GRACE + Duration::from_secs(3), child.wait()).await;
        if result.is_err() {
            stop_group(&mut child, TERMINATE_GRACE).await;
        }
        assert!(!result.unwrap().unwrap().success());
    }
}
