use super::Engine;
use crate::agent::maintenance::resolve_provider;
use crate::agent::path::{agent_home, find_executable_in_env};
use crate::sync::LockExt;
use s1_protocol::onboarding::*;
use s1_protocol::settings::{
    ProviderInstanceMutation, ProviderInstancePatch, SettingsUpdateParams,
};
use s1_protocol::terminal::TerminalSummary;
use s1_protocol::{AgentKind, ErrorCode, RpcError, now_ms};
use s1_provider::{
    Env, LaunchCommand,
    setup::{API_KEY_METHOD, AuthContext, SetupChild},
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

const AUTH_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SetupShell {
    Posix,
    PowerShell,
}

const SHELL: SetupShell = if cfg!(windows) {
    SetupShell::PowerShell
} else {
    SetupShell::Posix
};

impl SetupShell {
    fn command(self, words: impl Iterator<Item = String>) -> Result<String, RpcError> {
        let words = words
            .map(|word| self.quoted(word))
            .collect::<Result<Vec<_>, _>>()?
            .join(" ");
        Ok(match self {
            Self::Posix => words,
            Self::PowerShell => format!("& {words}"),
        })
    }

    fn quoted(self, word: String) -> Result<String, RpcError> {
        if word.contains(char::is_control) {
            return Err(ErrorCode::InvalidParams.into());
        }
        let plain = |c: u8| c.is_ascii_alphanumeric() || b"/-_.".contains(&c);
        if !word.is_empty() && word.bytes().all(plain) {
            return Ok(word);
        }
        let escaped = match self {
            Self::Posix => word.replace('\'', "'\"'\"'"),
            Self::PowerShell => word.replace('\'', "''"),
        };
        Ok(format!("'{escaped}'"))
    }

    fn leaving_after(self, command: &str) -> String {
        match self {
            Self::Posix => format!("{command} && exit\r"),
            Self::PowerShell => format!("{command}; if ($?) {{ exit }}\r"),
        }
    }
}

#[cfg(unix)]
fn downloaded_first(script: &str) -> String {
    match script.split_once(" | ") {
        Some((download, run)) => {
            format!(r#"script="$({download})" && printf "%s\n" "$script" | {run}"#)
        }
        None => script.to_owned(),
    }
}

#[cfg(windows)]
fn git_bash(env: &Env) -> Option<String> {
    let git = s1_provider::shell_env::resolve_executable("git", env)?;
    let bash = git.parent()?.parent()?.join(r"bin\bash.exe");
    bash.is_file().then(|| bash.to_string_lossy().into_owned())
}

struct Driver {
    kind: AgentKind,
    launch: LaunchCommand,
    script: Option<&'static str>,
    methods: &'static [&'static str],
}

impl Driver {
    fn get(engine: &Engine, id: &str) -> Result<Self, RpcError> {
        let launcher = engine.launcher();
        let spec = launcher.spec(id).ok_or(ErrorCode::AgentNotFound)?;
        let settings = engine.settings();
        let launch = launcher
            .configured_command(&spec, &settings)
            .map_err(RpcError::internal)?;
        let (script, methods) = Self::setup(spec.kind);
        let script = script.filter(|_| {
            launch.program == spec.kind.as_str() && settings.agent_or_default(id).binary().is_none()
        });
        Ok(Self {
            kind: spec.kind,
            launch,
            script,
            methods,
        })
    }

    fn setup(kind: AgentKind) -> (Option<&'static str>, &'static [&'static str]) {
        match kind {
            AgentKind::Claude => (Some(s1_claude::setup::INSTALL), s1_claude::setup::METHODS),
            AgentKind::Codex => (Some(s1_codex::setup::INSTALL), s1_codex::setup::METHODS),
            AgentKind::Agy => (Some(s1_acp::agy_setup::INSTALL), s1_acp::agy_setup::METHODS),
            AgentKind::Grok => (
                Some(s1_acp::grok_setup::INSTALL),
                s1_acp::grok_setup::METHODS,
            ),
            AgentKind::Pi => (Some(s1_pi::setup::INSTALL), &[][..]),
            AgentKind::Opencode => (Some(s1_opencode::setup::INSTALL), &[][..]),
            AgentKind::Acp | AgentKind::Dsh | AgentKind::Fake => (None, &[][..]),
        }
    }

    fn installer(&self) -> Result<LaunchCommand, RpcError> {
        let script = self.script.ok_or(ErrorCode::InvalidParams)?;
        #[cfg(unix)]
        let (program, args) = (
            "/bin/sh".into(),
            vec!["-c".into(), downloaded_first(script)],
        );
        #[cfg(windows)]
        let (program, args) = match self.kind {
            AgentKind::Codex => ("cmd.exe".into(), vec!["/C".into(), script.into()]),
            AgentKind::Opencode => (
                git_bash(&self.launch.env).ok_or(ErrorCode::InvalidParams)?,
                vec!["-c".into(), script.into()],
            ),
            AgentKind::Claude
            | AgentKind::Agy
            | AgentKind::Grok
            | AgentKind::Dsh
            | AgentKind::Pi
            | AgentKind::Acp
            | AgentKind::Fake => (
                "powershell.exe".into(),
                vec!["-NoProfile".into(), "-Command".into(), script.into()],
            ),
        };
        Ok(LaunchCommand {
            program,
            args,
            env: self.launch.env.clone(),
        })
    }

    fn install_command(&self) -> Option<String> {
        let launch = self.installer().ok()?;
        let words = std::iter::once(launch.program).chain(launch.args);
        SHELL.command(words).ok()
    }

    async fn installed(&self) -> Option<(String, String)> {
        let launch = resolve_provider(self.launch.clone()).await.ok()?;
        let path = find_executable_in_env(&launch.program, &launch.env)?;
        let version = s1_provider::cli_version(&launch).await?;
        Some((path.to_string_lossy().into_owned(), version))
    }

    async fn install(&self, state: &watch::Sender<InstallState>) -> Option<(String, String)> {
        if let Some(found) = self.installed().await {
            return Some(found);
        }
        state.send_modify(|s| {
            s.revision += 1;
            s.phase = InstallPhase::Downloading;
        });
        let launch = self.installer().ok()?;
        let home = s1_provider::shell_env::home_from_env(&launch.env)?;
        let mut cmd = s1_provider::setup::command(&launch, std::path::Path::new(home));
        let mut child = SetupChild::spawn(&mut cmd).ok()?;
        if !child.0.wait().await.ok()?.success() {
            return None;
        }
        state.send_modify(|s| {
            s.revision += 1;
            s.phase = InstallPhase::Verifying;
        });
        self.installed().await
    }

    fn credential_home(&self) -> String {
        agent_home(self.kind, &self.launch.env)
            .or_else(|| s1_provider::shell_env::home_from_env(&self.launch.env).map(str::to_owned))
            .unwrap_or_default()
    }

    fn key_variable(&self) -> Option<&'static str> {
        match self.kind {
            AgentKind::Claude => Some(s1_claude::setup::KEY_VARIABLE),
            AgentKind::Grok => Some(s1_acp::grok_setup::KEY_VARIABLE),
            AgentKind::Codex
            | AgentKind::Agy
            | AgentKind::Pi
            | AgentKind::Opencode
            | AgentKind::Acp
            | AgentKind::Dsh
            | AgentKind::Fake => None,
        }
    }

    async fn authenticate(
        &self,
        method: &str,
        mode: CallbackMode,
        cx: &mut AuthContext,
    ) -> Option<()> {
        let cwd = tempfile::tempdir().ok()?;
        let launch = resolve_provider(self.launch.clone()).await.ok()?;
        match self.kind {
            AgentKind::Claude => {
                s1_claude::setup::authenticate(&launch, method, mode, cwd.path(), cx).await
            }
            AgentKind::Codex => s1_codex::setup::authenticate(&launch, method, mode, cx).await,
            AgentKind::Agy => s1_acp::agy_setup::authenticate(&launch, cwd.path(), cx).await,
            AgentKind::Grok => s1_acp::grok_setup::authenticate(&launch, cwd.path(), cx).await,
            AgentKind::Pi
            | AgentKind::Opencode
            | AgentKind::Acp
            | AgentKind::Dsh
            | AgentKind::Fake => None,
        }
    }
}

struct Install {
    state: watch::Sender<InstallState>,
    running: Option<(Env, watch::Sender<bool>)>,
}

struct Auth {
    owner: Option<String>,
    state: watch::Sender<AuthState>,
    running: Option<AuthJob>,
}

struct AuthJob {
    saving_key: bool,
    affected: Vec<String>,
    binding: (AgentKind, String),
    cancel: watch::Sender<bool>,
    input: Option<mpsc::Sender<String>>,
}

#[derive(Default)]
pub(crate) struct Setup {
    installs: Mutex<HashMap<AgentKind, Install>>,
    auth: Mutex<HashMap<String, Auth>>,
}

impl Setup {
    pub(crate) fn busy(&self) -> bool {
        self.installs
            .locked()
            .values()
            .any(|job| job.running.is_some())
            || self.auth.locked().values().any(|job| job.running.is_some())
    }
}

fn owner() -> String {
    crate::rpc::server::SETUP_OWNER
        .try_with(Clone::clone)
        .unwrap_or_else(|_| "local".into())
}

async fn updated<T: Clone>(
    mut state: watch::Receiver<T>,
    after: Option<u32>,
    revision: impl Fn(&T) -> u32,
) -> T {
    if Some(revision(&state.borrow_and_update())) == after {
        let _ = tokio::time::timeout(Duration::from_secs(20), state.changed()).await;
    }
    state.borrow().clone()
}

impl Setup {
    pub(super) fn invalidate_auth(&self, ids: &[String]) {
        let mut flows = self.auth.locked();
        for id in ids {
            if let Some(slot) = flows.get(id)
                && let Some(job) = &slot.running
            {
                if !job.saving_key {
                    job.cancel.send_replace(true);
                }
            } else {
                flows.remove(id);
            }
        }
    }
    fn install<'a>(map: &'a mut HashMap<AgentKind, Install>, driver: &Driver) -> &'a mut Install {
        map.entry(driver.kind).or_insert_with(|| Install {
            state: watch::channel(InstallState {
                failure: None,
                driver: driver.kind,
                operation_id: None,
                phase: InstallPhase::Idle,
                revision: 0,
                version: None,
                executable_path: None,
                install_command: driver.install_command(),
            })
            .0,
            running: None,
        })
    }
    fn auth<'a>(map: &'a mut HashMap<String, Auth>, id: &str, driver: &Driver) -> &'a mut Auth {
        map.entry(id.into()).or_insert_with(|| Auth {
            owner: None,
            state: watch::channel(AuthState {
                failure: None,
                instance_id: id.into(),
                flow_id: None,
                phase: AuthPhase::Idle,
                revision: 0,
                methods: driver.methods.iter().map(|v| v.to_string()).collect(),
                authorization_url: None,
                interaction: None,
                expires_at: None,
            })
            .0,
            running: None,
        })
    }
}

impl Engine {
    pub(crate) async fn install_state(&self, p: StateQuery) -> Result<InstallState, RpcError> {
        let driver = Driver::get(self, &p.instance_id)?;
        let rx = Setup::install(&mut self.setup.installs.locked(), &driver)
            .state
            .subscribe();
        let mut state = updated(rx, p.after_revision, |s| s.revision).await;
        state.install_command = driver.install_command();
        Ok(state)
    }

    pub(crate) fn start_install(self: &Arc<Self>, id: &str) -> Result<InstallState, RpcError> {
        let driver = Driver::get(self, id)?;
        driver.installer()?;
        let mut map = self.setup.installs.locked();
        let slot = Setup::install(&mut map, &driver);
        if let Some((env, _)) = &slot.running {
            return if env == &driver.launch.env {
                Ok(slot.state.borrow().clone())
            } else {
                Err(ErrorCode::ThreadBusy.into())
            };
        }
        let (cancel, mut cancelled) = watch::channel(false);
        slot.running = Some((driver.launch.env.clone(), cancel));
        let state = slot.state.clone();
        state.send_modify(|s| {
            s.failure = None;
            s.operation_id = Some(uuid::Uuid::new_v4().to_string());
            s.phase = InstallPhase::Verifying;
            s.revision += 1;
            s.version = None;
            s.executable_path = None;
            s.install_command = driver.install_command();
        });
        let initial = state.borrow().clone();
        let engine = self.clone();
        let instance = id.to_owned();
        tokio::spawn(async move {
            let siblings = engine.launcher().maintenance_siblings(driver.kind);
            let work = async {
                let found = driver.install(&state).await;
                engine.launcher().forget_catalogs();
                engine.run_provider_checks(Some(siblings.clone())).await;
                found.filter(|_| engine.launcher().installed(&instance) != Some(false))
            };
            let (phase, result, failure) = tokio::select! {
                biased;
                _=cancelled.changed()=>(InstallPhase::Cancelled,None,None),
                outcome=tokio::time::timeout(INSTALL_TIMEOUT,work)=>match outcome{
                    Ok(Some(executable))=>(InstallPhase::Succeeded,Some(executable),None),
                    Ok(None)=> {
                        let failure=if state.borrow().phase==InstallPhase::Verifying{SetupFailure::VerificationFailed}else{SetupFailure::InstallFailed};
                        (InstallPhase::Failed,None,Some(failure))
                    }
                    Err(_)=>(InstallPhase::Failed,None,Some(SetupFailure::TimedOut))
                }
            };
            {
                let mut map = engine.setup.installs.locked();
                state.send_modify(|s| {
                    s.revision += 1;
                    s.phase = phase;
                    s.failure = failure;
                    if let Some((path, version)) = result {
                        s.executable_path = Some(path);
                        s.version = Some(version);
                    }
                });
                if let Some(slot) = map.get_mut(&driver.kind) {
                    slot.running = None;
                }
            }
            if phase == InstallPhase::Cancelled {
                engine.run_provider_checks(Some(siblings)).await;
            }
        });
        Ok(initial)
    }

    pub(crate) async fn cancel_install(&self, p: InstallCancel) -> Result<InstallState, RpcError> {
        let driver = Driver::get(self, &p.instance_id)?;
        let mut rx = {
            let mut map = self.setup.installs.locked();
            let slot = Setup::install(&mut map, &driver);
            if slot.state.borrow().operation_id.as_deref() != Some(&p.operation_id) {
                return Err(ErrorCode::InvalidParams.into());
            }
            if let Some((_, stop)) = &slot.running {
                stop.send_replace(true);
            }
            slot.state.subscribe()
        };
        let s = rx
            .wait_for(|s| {
                s.operation_id.as_deref() != Some(&p.operation_id)
                    || matches!(
                        s.phase,
                        InstallPhase::Succeeded | InstallPhase::Failed | InstallPhase::Cancelled
                    )
            })
            .await
            .map_err(RpcError::internal)?;
        if s.operation_id.as_ref() != Some(&p.operation_id) {
            return Err(ErrorCode::AlreadyResolved.into());
        }
        Ok(s.clone())
    }

    pub(crate) async fn welcome_terminal(
        &self,
        p: SetupTerminal,
    ) -> Result<TerminalSummary, RpcError> {
        let id = &p.terminal.instance_id;
        let driver = Driver::get(self, id)?;
        let (env, input) = match p.step {
            TerminalStep::TerminalInstall => {
                let input = driver.install_command().ok_or(ErrorCode::InvalidParams)?;
                (driver.launch.env, input)
            }
            TerminalStep::TerminalSignIn => {
                let mut launch = self.launcher().login(id).await?;
                let home = self.home();
                if driver.kind == AgentKind::Pi
                    && let Some(dir) = super::configured_home(&home)
                {
                    let menu = s1_pi::setup::sign_in_args(dir).map_err(RpcError::internal)?;
                    launch.args.extend(menu);
                }
                let words = std::iter::once(launch.program).chain(launch.args);
                (launch.env, SHELL.command(words)?)
            }
        };
        let cwd = s1_provider::shell_env::home_from_env(&env)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| self.home());
        let terminals = self.terminals().clone();
        super::blocking(move || {
            let term = terminals.open(
                s1_protocol::ThreadId::new(),
                &cwd,
                &env,
                p.terminal.cols,
                p.terminal.rows,
            )?;
            let input = SHELL.leaving_after(&input);
            if let Err(err) = terminals.write(&term.terminal_id, &input) {
                terminals.close(&term.terminal_id)?;
                return Err(err);
            }
            Ok(term)
        })
        .await?
    }

    pub(crate) async fn auth_state(&self, p: StateQuery) -> Result<AuthState, RpcError> {
        let driver = Driver::get(self, &p.instance_id)?;
        let rx = Setup::auth(&mut self.setup.auth.locked(), &p.instance_id, &driver)
            .state
            .subscribe();
        updated(rx, p.after_revision, |s| s.revision).await;
        let mut map = self.setup.auth.locked();
        let slot = Setup::auth(&mut map, &p.instance_id, &driver);
        let mut state = slot.state.borrow().clone();
        if slot.owner.as_ref().is_some_and(|o| o != &owner()) {
            state.flow_id = None;
            state.authorization_url = None;
            state.interaction = None;
            state.expires_at = None;
        }
        state.methods = driver.methods.iter().map(|m| m.to_string()).collect();
        Ok(state)
    }

    pub(crate) fn auth_in_progress(&self, instance: &str) -> bool {
        self.setup.auth.locked().values().any(|slot| {
            slot.running
                .as_ref()
                .is_some_and(|job| job.affected.iter().any(|id| id == instance))
        })
    }

    pub(super) fn sharing_credentials(&self, id: &str) -> Vec<String> {
        match Driver::get(self, id) {
            Ok(driver) => self.sharing_auth(&driver, id),
            Err(_) => vec![id.to_owned()],
        }
    }

    fn sharing_auth(&self, driver: &Driver, id: &str) -> Vec<String> {
        let settings = self.settings();
        let home = driver.credential_home();
        self.launcher()
            .specs(&settings)
            .into_iter()
            .filter(|spec| spec.kind == driver.kind)
            .filter(|spec| {
                spec.id == id
                    || Driver::get(self, &spec.id)
                        .is_ok_and(|other| other.credential_home() == home)
            })
            .map(|s| s.id)
            .collect()
    }

    async fn release_for_auth(&self, instances: &[String]) -> Option<()> {
        let threads = self.store().threads().ok()?;
        for (id, handle) in self.live_runtimes() {
            if threads
                .iter()
                .any(|t| t.thread_id == id && instances.contains(&t.agent_id))
            {
                handle.release_for_auth(instances.to_vec()).await.ok()?;
            }
        }
        Some(())
    }

    pub(crate) fn start_auth(self: &Arc<Self>, p: AuthStart) -> Result<AuthState, RpcError> {
        let driver = Driver::get(self, &p.instance_id)?;
        let method = p
            .method_id
            .as_deref()
            .or_else(|| driver.methods.first().copied())
            .filter(|m| driver.methods.contains(m))
            .ok_or(ErrorCode::InvalidParams)?
            .to_owned();
        let mut map = self.setup.auth.locked();
        if let Some(slot) = map.get(&p.instance_id)
            && slot.running.is_some()
            && slot.owner.as_ref() == Some(&owner())
        {
            return Ok(slot.state.borrow().clone());
        }
        let affected = self.sharing_auth(&driver, &p.instance_id);
        let binding = (driver.kind, driver.credential_home());
        if map
            .values()
            .any(|a| a.running.as_ref().is_some_and(|r| r.binding == binding))
        {
            return Err(ErrorCode::ThreadBusy.into());
        }
        let slot = Setup::auth(&mut map, &p.instance_id, &driver);
        if slot.running.is_some() {
            return Err(ErrorCode::ThreadBusy.into());
        }
        let (input, rx) = mpsc::channel(1);
        let (cancel, mut cancelled) = watch::channel(false);
        slot.owner = Some(owner());
        slot.running = Some(AuthJob {
            saving_key: false,
            affected: affected.clone(),
            binding,
            cancel,
            input: Some(input),
        });
        slot.state.send_modify(|s| {
            s.revision += 1;
            s.phase = AuthPhase::Starting;
            s.failure = None;
            s.flow_id = Some(uuid::Uuid::new_v4().to_string());
            s.interaction = None;
            s.authorization_url = None;
            s.expires_at = Some(now_ms() + AUTH_TIMEOUT.as_millis() as i64);
            s.methods = driver.methods.iter().map(|v| v.to_string()).collect();
        });
        let initial = slot.state.borrow().clone();
        let mut cx = AuthContext {
            state: slot.state.clone(),
            input: rx,
        };
        let engine = self.clone();
        tokio::spawn(async move {
            let (phase, failure) = tokio::select! {
                biased;
                _=cancelled.changed()=>(AuthPhase::Cancelled,None),
                failure=engine.sign_in(&driver, &method, p.callback_mode, &affected, &mut cx)=>match failure{
                    None=>(AuthPhase::Succeeded,None),
                    Some(failure)=>(AuthPhase::Failed,Some(failure))
                }
            };
            {
                let mut map = engine.setup.auth.locked();
                cx.state.send_modify(|s| {
                    s.revision += 1;
                    s.phase = phase;
                    s.failure = failure;
                    s.interaction = None;
                    s.authorization_url = None;
                    s.expires_at = None;
                });
                if let Some(slot) = map.get_mut(&p.instance_id) {
                    slot.running = None;
                }
            }
            if phase == AuthPhase::Cancelled {
                engine.run_provider_checks(Some(affected)).await;
            }
        });
        Ok(initial)
    }

    async fn use_key(
        self: &Arc<Self>,
        id: &str,
        driver: &Driver,
        key: Option<String>,
    ) -> Option<()> {
        let Some(variable) = driver.key_variable() else {
            return Some(());
        };
        let mut environment = self.settings().agent_or_default(id).env;
        let unchanged = match key {
            Some(key) => environment.insert(variable.into(), key.clone()) == Some(key),
            None => environment.remove(variable).is_none(),
        };
        if unchanged {
            return Some(());
        }
        let saving = |on: bool| {
            if let Some(slot) = self.setup.auth.locked().get_mut(id)
                && let Some(job) = &mut slot.running
            {
                job.saving_key = on;
            }
        };
        saving(true);
        let saved = self
            .update_settings(SettingsUpdateParams {
                provider_instance_mutation: Some(ProviderInstanceMutation::Patch {
                    instance_id: id.into(),
                    driver: driver.kind,
                    patch: ProviderInstancePatch {
                        environment: Some(environment),
                        ..ProviderInstancePatch::default()
                    },
                }),
                ..SettingsUpdateParams::default()
            })
            .await;
        saving(false);
        saved
            .inspect_err(|error| tracing::error!(agent = id, ?error, "could not save the API key"))
            .ok()
            .map(drop)
    }

    async fn sign_in(
        self: &Arc<Self>,
        driver: &Driver,
        method: &str,
        mode: CallbackMode,
        affected: &[String],
        cx: &mut AuthContext,
    ) -> Option<SetupFailure> {
        let id = cx.state.borrow().instance_id.clone();
        let signed_out = self.launcher().signed_in(&id) == Some(false);
        let flow = async {
            self.release_for_auth(affected).await?;
            if method == API_KEY_METHOD && driver.key_variable().is_some() {
                let key = cx.api_key().await?;
                return self.use_key(&id, driver, Some(key)).await;
            }
            driver.authenticate(method, mode, cx).await?;
            self.use_key(&id, driver, None).await
        };
        let finished = tokio::time::timeout(AUTH_TIMEOUT, flow).await;
        let failure = match finished {
            Ok(Some(())) => None,
            Ok(None) => {
                let state = cx.state.borrow();
                Some(
                    state
                        .failure
                        .unwrap_or(if state.phase == AuthPhase::Verifying {
                            SetupFailure::VerificationFailed
                        } else {
                            SetupFailure::SignInFailed
                        }),
                )
            }
            Err(_) => Some(SetupFailure::TimedOut),
        };
        cx.verifying();
        self.launcher().forget_catalogs();
        self.run_provider_checks(Some(affected.to_vec())).await;
        match (failure, self.launcher().signed_in(&id)) {
            (None, Some(false)) => Some(SetupFailure::VerificationFailed),
            (Some(_), Some(true)) if signed_out => None,
            (failure, _) => failure,
        }
    }

    fn with_auth<T>(
        &self,
        flow: &AuthFlow,
        f: impl FnOnce(&mut AuthJob, &watch::Sender<AuthState>) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        let mut map = self.setup.auth.locked();
        let slot = map
            .get_mut(&flow.instance_id)
            .ok_or(ErrorCode::InvalidParams)?;
        let job = slot.running.as_mut().ok_or(ErrorCode::AlreadyResolved)?;
        if slot.owner.as_ref() != Some(&owner())
            || slot.state.borrow().flow_id.as_deref() != Some(&flow.flow_id)
            || slot.state.borrow().expires_at.is_none_or(|t| t <= now_ms())
        {
            return Err(ErrorCode::InvalidParams.into());
        }
        f(job, &slot.state)
    }

    pub(crate) fn respond_auth(&self, p: AuthRespond) -> Result<AuthState, RpcError> {
        self.with_auth(&p.flow, |job, state| {
            let value = {
                let s = state.borrow();
                let Some(Interaction::Credentials { id, field, .. }) = &s.interaction else {
                    return Err(ErrorCode::InvalidParams.into());
                };
                if id != &p.interaction_id || p.values.len() != 1 {
                    return Err(ErrorCode::InvalidParams.into());
                }
                p.values.get(field).ok_or(ErrorCode::InvalidParams)?.trim()
            };
            submit(job, state, value)
        })
    }
    pub(crate) fn complete_auth(&self, p: AuthComplete) -> Result<AuthState, RpcError> {
        self.with_auth(&p.flow, |job, state| {
            if !matches!(
                state.borrow().interaction,
                Some(Interaction::Browser {
                    accepts_callback: true,
                    ..
                })
            ) {
                return Err(ErrorCode::InvalidParams.into());
            }
            submit(job, state, p.callback_url.trim())
        })
    }
    pub(crate) async fn cancel_auth(&self, flow: AuthFlow) -> Result<AuthState, RpcError> {
        let mut rx = self.with_auth(&flow, |job, state| {
            job.cancel.send_replace(true);
            Ok(state.subscribe())
        })?;
        let s = rx
            .wait_for(|s| {
                s.flow_id.as_ref() != Some(&flow.flow_id)
                    || matches!(
                        s.phase,
                        AuthPhase::Cancelled | AuthPhase::Failed | AuthPhase::Succeeded
                    )
            })
            .await
            .map_err(RpcError::internal)?;
        if s.flow_id.as_ref() != Some(&flow.flow_id) {
            return Err(ErrorCode::AlreadyResolved.into());
        }
        Ok(s.clone())
    }
}

fn submit(
    job: &mut AuthJob,
    state: &watch::Sender<AuthState>,
    value: &str,
) -> Result<AuthState, RpcError> {
    if value.is_empty() || value.len() > 4096 || value.contains(char::is_whitespace) {
        return Err(ErrorCode::InvalidParams.into());
    }
    let input = job.input.take().ok_or(ErrorCode::AlreadyResolved)?;
    input
        .try_send(value.into())
        .map_err(|_| ErrorCode::AlreadyResolved)?;
    state.send_modify(|s| {
        s.revision += 1;
        s.phase = AuthPhase::Verifying;
        s.interaction = None;
    });
    Ok(state.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_command_runs_and_leaves_in_each_shell() {
        let words = |program: &str| {
            [program, "auth", "login", "it's here"]
                .map(str::to_owned)
                .into_iter()
        };
        for (shell, program, expected) in [
            (
                SetupShell::Posix,
                "/home/a b/bin/opencode",
                r#"'/home/a b/bin/opencode' auth login 'it'"'"'s here' && exit"#,
            ),
            (
                SetupShell::PowerShell,
                r"C:\Users\A B\.opencode\bin\opencode.exe",
                r"& 'C:\Users\A B\.opencode\bin\opencode.exe' auth login 'it''s here'; if ($?) { exit }",
            ),
        ] {
            let command = shell.command(words(program)).unwrap();
            assert_eq!(shell.leaving_after(&command), format!("{expected}\r"));
            assert!(shell.command(words("bad\nname")).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_installer_that_could_not_be_downloaded_fails_instead_of_doing_nothing() {
        for (script, expected) in [
            ("false | sh", 1),
            ("echo 'exit 3' | sh", 3),
            ("echo true | sh", 0),
            ("echo 'exit $CODE' | CODE=4 sh", 4),
        ] {
            let status = std::process::Command::new("/bin/sh")
                .args(["-c", &downloaded_first(script)])
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(expected), "{script}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_provider_installers_pass_unescaped_commands() {
        for (kind, expected) in [
            (
                AgentKind::Claude,
                Some("irm https://claude.ai/install.ps1 | iex"),
            ),
            (
                AgentKind::Agy,
                Some("irm https://antigravity.google/cli/install.ps1 | iex"),
            ),
            (
                AgentKind::Grok,
                Some("irm https://x.ai/cli/unified/install.ps1 | iex"),
            ),
            (AgentKind::Codex, Some("npm install -g @openai/codex")),
            (AgentKind::Acp, None),
            (AgentKind::Dsh, None),
            (AgentKind::Fake, None),
            (AgentKind::Pi, Some("irm https://pi.dev/install.ps1 | iex")),
        ] {
            let (script, methods) = Driver::setup(kind);
            let driver = Driver {
                kind,
                launch: LaunchCommand::default(),
                script,
                methods,
            };
            if let Some(expected) = expected {
                let launch = driver.installer().unwrap();
                if kind == AgentKind::Codex {
                    assert_eq!(launch.program, "cmd.exe");
                    assert_eq!(launch.args, ["/C", expected]);
                } else {
                    assert_eq!(launch.program, "powershell.exe", "{kind:?}");
                    assert_eq!(
                        launch.args,
                        ["-NoProfile", "-Command", expected],
                        "{kind:?}"
                    );
                }
            } else {
                assert_eq!(
                    driver.installer().unwrap_err().code,
                    ErrorCode::InvalidParams,
                    "{kind:?}"
                );
            }
        }
    }
}
