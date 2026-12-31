use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use s1_client_core::Link;
use s1_client_core::net::{self, DaemonLaunch, SessionConfig};
use s1_protocol::RpcError;
use s1_protocol::ids::ClientMsgId;
use tokio::sync::{mpsc, oneshot};

use super::{Live, Session, install, watch};
use crate::actions;
use crate::bridge::ActionResult;
use crate::codes::FailureCode;
use crate::state::LOCAL;
use crate::topics::watched_threads;

pub fn client_msg_id() -> ClientMsgId {
    ClientMsgId::new()
}

pub fn history_failed(error: RpcError) -> ActionResult {
    actions::failed(error.into())
}

#[cfg(debug_assertions)]
fn dev_candidates(list: &mut Vec<PathBuf>, executable: &str) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    list.push(root.join("target/debug").join(executable));
    list.push(root.join("target/release").join(executable));
}

#[cfg(not(debug_assertions))]
fn dev_candidates(_list: &mut Vec<PathBuf>, _executable: &str) {}

fn candidates(executable: &str) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    {
        list.push(dir.join(executable));
    }
    dev_candidates(&mut list, executable);
    list
}

struct LocalTask {
    shutdown: oneshot::Sender<()>,
    finished: oneshot::Receiver<()>,
}

thread_local! {
    static TASK: RefCell<Option<LocalTask>> = const { RefCell::new(None) };
    static ENABLED: Cell<Option<bool>> = const { Cell::new(None) };
    static SWITCH: Rc<futures::lock::Mutex<()>> = Rc::new(futures::lock::Mutex::new(()));
}

pub fn local_enabled() -> Result<bool, FailureCode> {
    if let Some(enabled) = ENABLED.get() {
        return Ok(enabled);
    }
    let enabled = net::remote::local_enabled().map_err(super::remote::code)?;
    ENABLED.set(Some(enabled));
    Ok(enabled)
}

fn socket(home: &Path) -> PathBuf {
    std::env::var_os("S1_SOCKET")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| net::default_socket_path(home))
}

pub fn connect_local() -> ActionResult {
    match local_enabled() {
        Ok(true) => (),
        Ok(false) => return ActionResult::ok(),
        Err(code) => return ActionResult::failed(code),
    }
    let switch = SWITCH.with(Clone::clone);
    if switch.try_lock().is_none() || TASK.with_borrow(Option::is_some) {
        return ActionResult::ok();
    }
    start_session()
}

fn start_session() -> ActionResult {
    let Some(home) = net::application_home() else {
        return ActionResult::failed(FailureCode::HomeUnknown);
    };
    let executable = format!("s1-daemon{}", std::env::consts::EXE_SUFFIX);
    let program = net::find_program(&candidates(&executable), &executable)
        .unwrap_or_else(|| PathBuf::from(executable));
    let Ok(app) = std::env::current_exe() else {
        return ActionResult::failed(FailureCode::SessionStartFailed);
    };
    let config = SessionConfig {
        socket: socket(&home),
        launch: Some(DaemonLaunch::new(program, home).owned_by(app)),
        client_name: "s1code".into(),
        client_version: s1_protocol::update::VERSION.into(),
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ActionResult::failed(FailureCode::SessionStartFailed);
    };
    let (session, inbox) = net::channel();
    let (tx, rx) = mpsc::channel(128);
    let (shutdown, signal) = oneshot::channel();
    let (done, finished) = oneshot::channel();
    let thread = std::thread::Builder::new()
        .name("s1-session".into())
        .spawn(move || {
            runtime.block_on(net::run_until(config, inbox, tx, async {
                let _ = signal.await;
            }));
            let _ = done.send(());
        });
    if thread.is_err() {
        return ActionResult::failed(FailureCode::SessionStartFailed);
    }
    TASK.replace(Some(LocalTask { shutdown, finished }));
    let store = super::with_live(LOCAL, |live| std::mem::take(&mut live.store)).unwrap_or_default();
    let generation = install(
        LOCAL,
        Live {
            remote: None,
            generation: 0,
            store,
            link: Link::Connecting,
            session: Some(Session::Network(session)),
        },
    );
    for thread in watched_threads(LOCAL) {
        watch(LOCAL, &thread);
    }
    crate::background::run(super::remote::pump(LOCAL.into(), generation, rx));
    ActionResult::ok()
}

pub fn retry_local() -> ActionResult {
    if let Some(Session::Network(session)) = super::session(LOCAL) {
        session.retry_local();
        ActionResult::ok()
    } else {
        connect_local()
    }
}

#[derive(Clone, Copy)]
enum LocalChange {
    SetEnabled(bool),
    Quit,
}

pub async fn stop_local_for_quit() -> ActionResult {
    change_local_environment(LocalChange::Quit, apply_change, start_session, || {}).await
}

pub async fn set_local_enabled(enabled: bool) -> ActionResult {
    change_local_environment(
        LocalChange::SetEnabled(enabled),
        apply_change,
        start_session,
        nsh_core::element::desktop::restart,
    )
    .await
}

async fn change_local_environment(
    change: LocalChange,
    apply: impl AsyncFnOnce(LocalChange) -> Result<(), FailureCode>,
    restore_session: impl FnOnce() -> ActionResult,
    restart: impl FnOnce(),
) -> ActionResult {
    let switch = SWITCH.with(Clone::clone);
    let _guard = switch.lock().await;
    match local_enabled() {
        Ok(current) if matches!(change, LocalChange::SetEnabled(next) if current == next) => {
            return ActionResult::ok();
        }
        Ok(false) if matches!(change, LocalChange::Quit) => {
            return ActionResult::failed(FailureCode::Unsupported);
        }
        Err(error) => return ActionResult::failed(error),
        Ok(_) => (),
    }
    let task = TASK.take();
    let had_session = task.is_some();
    if let Some(task) = task {
        let _ = task.shutdown.send(());
        if let Err(error) = task.finished.await {
            eprintln!("local session exited unexpectedly: {error}");
        }
    }
    if let Err(code) = apply(change).await {
        if had_session {
            let restored = restore_session();
            if !restored.ok {
                return restored;
            }
        }
        return ActionResult::failed(code);
    }
    if let LocalChange::SetEnabled(enabled) = change {
        ENABLED.set(Some(enabled));
        restart();
    }
    ActionResult::ok()
}

async fn apply_change(change: LocalChange) -> Result<(), FailureCode> {
    let home = net::application_home().ok_or(FailureCode::HomeUnknown)?;
    let socket = socket(&home);
    super::remote::worker()
        .map_err(super::remote::code)?
        .spawn(net::with_application_home(home, async move {
            let LocalChange::SetEnabled(enabled) = change else {
                return net::stop_local_for_quit(&socket)
                    .await
                    .map_err(|error| FailureCode::from(error.code));
            };
            if !enabled {
                net::stop_local_daemon(&socket)
                    .await
                    .map_err(|error| FailureCode::from(error.code))?;
            }
            net::remote::set_local_enabled(enabled)
                .await
                .map_err(super::remote::code)
        }))
        .await
        .map_err(|_| FailureCode::SessionStartFailed)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn quitting_does_not_disable_the_next_local_start_or_restart_the_app() {
        let home = tempfile::tempdir().unwrap();
        net::with_application_home(home.path().to_owned(), async {
            let result = change_local_environment(
                LocalChange::Quit,
                async |_| Ok(()),
                || panic!("quit must not start a replacement"),
                || panic!("quit must not restart the application"),
            )
            .await;
            assert!(result.ok && local_enabled().unwrap());
            assert!(!home.path().join("environments/local.json").exists());
        })
        .await;
    }

    #[tokio::test]
    async fn a_refused_stop_releases_the_old_session_before_restoring_it() {
        for change in [LocalChange::Quit, LocalChange::SetEnabled(false)] {
            check_refused_stop(change).await;
        }
    }

    async fn check_refused_stop(change: LocalChange) {
        let home = tempfile::tempdir().unwrap();
        net::with_application_home(home.path().to_owned(), async {
            let (shutdown, stopping) = oneshot::channel();
            let (stopped, finished) = oneshot::channel();
            let retired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let done = retired.clone();
            let old = tokio::spawn(async move {
                stopping.await.unwrap();
                done.store(true, std::sync::atomic::Ordering::Release);
                stopped.send(()).unwrap();
            });
            TASK.replace(Some(LocalTask { shutdown, finished }));
            let restored = Cell::new(false);
            let result = change_local_environment(
                change,
                async |_| {
                    assert!(retired.load(std::sync::atomic::Ordering::Acquire));
                    Err(FailureCode::UnknownOp)
                },
                || {
                    restored.set(true);
                    ActionResult::ok()
                },
                || panic!("a refusal must keep the app running"),
            )
            .await;
            old.await.unwrap();
            assert_eq!(result.code, Some(FailureCode::UnknownOp));
            assert!(restored.get() && local_enabled().unwrap());
            assert!(!home.path().join("environments/local.json").exists());
        })
        .await;
    }

    #[tokio::test]
    async fn disabled_local_startup_only_restores_remote_environments() {
        let home = tempfile::tempdir().unwrap();
        net::with_application_home(home.path().to_owned(), async {
            net::remote::set_local_enabled(false).await.unwrap();
            let id = "6dd49b5c-c3eb-44fc-a507-d156b0d808e4";
            std::fs::write(home.path().join("environment-id"), id).unwrap();
            assert!(!crate::client::Client::local_environment_enabled());
            assert!(connect_local().ok);
            crate::state::begin_discovery(Some(true)).unwrap();
            assert!(crate::state::STATE.with_borrow(|s| s.discovery_ready && !s.primary_expected));
            assert!(TASK.with_borrow(Option::is_none));
            assert!(crate::topics::environment_list().is_empty());
            assert!(!crate::state::known(LOCAL));
            assert!(crate::updates::view().machines.is_empty());
            assert_eq!(
                crate::onboarding::first_run(true, false).decision,
                crate::codes::FirstRunDecision::App
            );
            assert_eq!(
                crate::state::primary_action(id).unwrap().code,
                Some(FailureCode::AlreadyExists)
            );
            assert!(
                crate::connect::join(id.into(), "device".into(), false)
                    .await
                    .code
                    == Some(FailureCode::AlreadyExists)
            );
            assert!(set_local_enabled(false).await.ok);
            assert!(!net::default_socket_path(home.path()).exists());
            let result = change_local_environment(
                LocalChange::SetEnabled(true),
                apply_change,
                start_session,
                || {
                    assert!(net::remote::local_enabled().unwrap());
                    assert!(local_enabled().unwrap());
                },
            )
            .await;
            assert!(result.ok && net::remote::local_enabled().unwrap());
        })
        .await;
    }
}
