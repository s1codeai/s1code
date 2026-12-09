use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonLaunch {
    pub program: PathBuf,
    pub home: PathBuf,
    pub log: PathBuf,
}

impl DaemonLaunch {
    pub fn new(program: PathBuf, home: PathBuf) -> Self {
        let log = home.join("logs").join("daemon.log");
        Self { program, home, log }
    }
}

tokio::task_local! {static CLIENT_HOME:PathBuf;}

pub async fn with_application_home<T>(home: PathBuf, task: impl Future<Output = T>) -> T {
    CLIENT_HOME.scope(home, task).await
}

pub fn application_home() -> Option<PathBuf> {
    let with_fake = option_env!("S1_MACOS_PACKAGE") == Some("demo")
        || (cfg!(windows)
            && (option_env!("S1_PACKAGE_FLAVOR") == Some("demo")
                || option_env!("S1_WINDOWS_PACKAGE") == Some("demo")));
    CLIENT_HOME
        .try_with(Clone::clone)
        .ok()
        .or_else(|| default_home(with_fake))
}

pub fn default_home(with_fake: bool) -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("S1_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(home));
    }
    let home = std::env::var_os("HOME");
    #[cfg(windows)]
    let home = home
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()));
    home.map(|home| PathBuf::from(home).join(home_directory(with_fake)))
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

pub fn spawn_daemon(launch: &DaemonLaunch, socket: &Path) -> std::io::Result<()> {
    if let Some(dir) = launch.log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&launch.log)?;
    let err = log.try_clone()?;
    let mut command = Command::new(&launch.program);
    command
        .arg("--home")
        .arg(&launch.home)
        .arg("--socket")
        .arg(socket)
        .arg("serve")
        .arg("--supervised")
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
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
    fn debug_builds_never_default_to_release_data() {
        assert_eq!(home_directory(false), ".s1code-dev");
        assert_eq!(home_directory(true), ".s1code-dev");
    }

    #[test]
    fn log_lives_under_home() {
        let launch = DaemonLaunch::new("/bin/true".into(), "/tmp/h".into());
        assert_eq!(launch.log, PathBuf::from("/tmp/h/logs/daemon.log"));
    }
}
