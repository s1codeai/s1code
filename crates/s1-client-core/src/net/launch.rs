use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonLaunch {
    pub program: PathBuf,
    pub home: PathBuf,
    pub log: PathBuf,
    pub app: Option<PathBuf>,
}

impl DaemonLaunch {
    pub fn new(program: PathBuf, home: PathBuf) -> Self {
        let log = home.join("logs").join("daemon.log");
        Self {
            program,
            home,
            log,
            app: None,
        }
    }

    pub fn owned_by(self, app: PathBuf) -> Self {
        Self {
            app: Some(app),
            ..self
        }
    }

    pub(super) fn reserve_start(&self) -> io::Result<Option<File>> {
        std::fs::create_dir_all(&self.home)?;
        let guard = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.home.join(s1_protocol::platform::CLIENT_LAUNCH_LOCK))?;
        if !try_exclusive(&guard)? || occupied(&self.home.join(s1_protocol::platform::DAEMON_LOCK))?
        {
            return Ok(None);
        }
        #[cfg(unix)]
        if occupied(
            &self
                .home
                .join("runtime")
                .join(s1_protocol::platform::SERVICE_LAUNCHER_LOCK),
        )? {
            return Ok(None);
        }
        Ok(Some(guard))
    }
}

fn occupied(path: &Path) -> io::Result<bool> {
    match File::open(path) {
        Ok(file) => Ok(!try_exclusive(&file)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn try_exclusive(file: &File) -> io::Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

tokio::task_local! {static CLIENT_HOME:PathBuf;}

pub async fn with_application_home<T>(home: PathBuf, task: impl Future<Output = T>) -> T {
    CLIENT_HOME.scope(home, task).await
}

pub fn application_home() -> Option<PathBuf> {
    let with_fake = demo_package(
        option_env!("S1_PACKAGE_FLAVOR"),
        option_env!("S1_MACOS_PACKAGE"),
        option_env!("S1_WINDOWS_PACKAGE"),
    );
    CLIENT_HOME
        .try_with(Clone::clone)
        .ok()
        .or_else(|| default_home(with_fake))
}

fn demo_package(flavor: Option<&str>, mac: Option<&str>, windows: Option<&str>) -> bool {
    flavor == Some("demo") || mac == Some("demo") || (cfg!(windows) && windows == Some("demo"))
}

pub fn default_home(with_fake: bool) -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("S1_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(home));
    }
    std::env::home_dir().map(|home| home.join(home_directory(with_fake)))
}

fn home_directory(with_fake: bool) -> &'static str {
    if cfg!(debug_assertions) {
        ".s1code-dev"
    } else if with_fake {
        ".s1code-demo"
    } else {
        ".s1code"
    }
}

pub fn find_program(candidates: &[PathBuf], name: &str) -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("S1_DAEMON_BIN").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(explicit));
    }
    if let Some(found) = candidates.iter().find(|p| p.is_file()) {
        return Some(found.clone());
    }
    let suffix = std::env::consts::EXE_SUFFIX;
    let executable = if cfg!(windows) && !name.to_ascii_lowercase().ends_with(suffix) {
        std::borrow::Cow::Owned(format!("{name}{suffix}"))
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(executable.as_ref()))
            .find(|p| p.is_file())
    })
}

fn serve_command(launch: &DaemonLaunch, socket: &Path) -> Command {
    let mut command = Command::new(&launch.program);
    command
        .arg("--home")
        .arg(&launch.home)
        .arg("--socket")
        .arg(socket)
        .args(["serve", "--supervised"]);
    if let Some(app) = &launch.app {
        command.arg("--app").arg(app);
    }
    command
}

pub fn spawn_daemon(launch: &DaemonLaunch, socket: &Path) -> std::io::Result<()> {
    if let Some(dir) = launch.log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&launch.log)?;
    let err = log.try_clone()?;
    let mut command = serve_command(launch, socket);
    command.stdin(Stdio::null()).stdout(log).stderr(err);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(s1_protocol::platform::BACKGROUND_PROCESS_FLAGS);
    }
    let mut child = command.spawn()?;
    std::thread::Builder::new()
        .name("s1-daemon-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_clients_reserve_only_one_start_per_home() {
        let home = tempfile::tempdir().unwrap();
        let launch = DaemonLaunch::new("test".into(), home.path().into());
        let guard = launch.reserve_start().unwrap().unwrap();
        assert!(launch.reserve_start().unwrap().is_none());
        drop(guard);
        assert!(launch.reserve_start().unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_restarting_service_owns_the_gap_between_daemons() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("runtime")).unwrap();
        let owner = File::create(
            home.path()
                .join("runtime")
                .join(s1_protocol::platform::SERVICE_LAUNCHER_LOCK),
        )
        .unwrap();
        owner.try_lock().unwrap();
        let launch = DaemonLaunch::new("test".into(), home.path().into());
        assert!(launch.reserve_start().unwrap().is_none());
    }

    #[test]
    fn first_existing_candidate_wins() {
        let dir = tempfile::tempdir().unwrap();
        let present = dir.path().join("s1-daemon");
        std::fs::write(&present, b"").unwrap();
        let missing = dir.path().join("nope");
        if std::env::var_os("S1_DAEMON_BIN").is_none() {
            assert_eq!(
                find_program(&[missing, present.clone()], "s1-daemon-unlikely-name"),
                Some(present)
            );
        }
    }

    #[test]
    fn a_portable_demo_uses_the_demo_profile_on_every_desktop() {
        assert!(demo_package(Some("demo"), None, None));
        assert!(demo_package(None, Some("demo"), None));
        assert!(!demo_package(Some("production"), None, None));
        assert!(!demo_package(None, None, None));
    }

    #[test]
    fn debug_builds_never_default_to_release_data() {
        assert_eq!(home_directory(false), ".s1code-dev");
        assert_eq!(home_directory(true), ".s1code-dev");
    }

    #[test]
    fn only_an_app_launch_names_its_owner() {
        let launch = DaemonLaunch::new("s1-daemon".into(), "/h".into());
        let tail = |launch: &DaemonLaunch| {
            serve_command(launch, Path::new("/h/d.sock"))
                .get_args()
                .skip_while(|arg| *arg != "serve")
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(tail(&launch), ["serve", "--supervised"]);
        assert_eq!(
            tail(&launch.owned_by("/a/s1code".into())),
            ["serve", "--supervised", "--app", "/a/s1code"]
        );
    }

    #[test]
    fn log_lives_under_home() {
        let launch = DaemonLaunch::new("/bin/true".into(), "/tmp/h".into());
        assert_eq!(launch.log, PathBuf::from("/tmp/h/logs/daemon.log"));
    }
}
