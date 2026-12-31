use std::ffi::OsString;
use std::path::Path;
#[cfg(any(not(windows), test))]
use std::path::PathBuf;

use s1_protocol::model::AgentKind;
use s1_provider::{Env, expand_home};

#[cfg(unix)]
fn is_executable(file: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.is_file() && file.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(file: &std::fs::Metadata) -> bool {
    file.is_file()
}

pub(crate) fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|file| is_executable(&file))
}

#[cfg(windows)]
pub(crate) use s1_provider::shell_env::resolve_executable_in_path as find_executable;

#[cfg(not(windows))]
pub(crate) fn find_executable(program: &str, path_env: Option<&str>) -> Option<PathBuf> {
    if program.contains(std::path::MAIN_SEPARATOR) {
        let path = Path::new(program);
        return is_executable_file(path)
            .then(|| std::path::absolute(path).ok())
            .flatten();
    }
    executables(program, path_env?).next()
}

#[cfg(not(windows))]
pub(super) fn executables(program: &str, path: &str) -> impl Iterator<Item = PathBuf> {
    std::env::split_paths(path)
        .map(move |directory| directory.join(program))
        .filter(|candidate| is_executable_file(candidate))
        .filter_map(|found| std::path::absolute(found).ok())
}

#[cfg(windows)]
pub(crate) use s1_provider::shell_env::resolve_executable as find_executable_in_env;

#[cfg(not(windows))]
pub(crate) fn find_executable_in_env(program: &str, env: &Env) -> Option<PathBuf> {
    find_executable(program, env.get("PATH").map(String::as_str))
}

pub(crate) fn prepend_path(directory: &Path, path_env: &str) -> Option<OsString> {
    std::env::join_paths(
        std::iter::once(directory.to_owned()).chain(std::env::split_paths(path_env)),
    )
    .ok()
}

pub(crate) fn home_location(kind: AgentKind) -> Option<(&'static str, &'static str)> {
    let fallback = match kind {
        AgentKind::Claude => "~/.claude",
        AgentKind::Codex => "~/.codex",
        AgentKind::Dsh => "~/.dsh",
        AgentKind::Grok => "~/.grok",
        AgentKind::Pi => "~/.pi/agent",
        AgentKind::Opencode => "~/.local/share",
        AgentKind::Acp | AgentKind::Agy | AgentKind::Fake => return None,
    };
    Some((kind.home_variable()?, fallback))
}

pub(super) fn install_directories(kind: AgentKind) -> &'static [&'static str] {
    match kind {
        AgentKind::Claude | AgentKind::Agy | AgentKind::Codex => &[".local/bin"],
        AgentKind::Grok => &[".local/bin", ".grok/bin"],
        AgentKind::Opencode => &[".opencode/bin"],
        AgentKind::Pi => &[".pi/agent/bin"],
        AgentKind::Acp | AgentKind::Dsh | AgentKind::Fake => &[],
    }
}

pub(crate) fn agent_home(kind: AgentKind, env: &Env) -> Option<String> {
    let (variable, fallback) = home_location(kind)?;
    Some(expand_home(
        env.get(variable).map_or(fallback, String::as_str),
        env,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_program(dir: &Path, name: &str, mode: u32) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = mode;
        path
    }

    #[cfg(unix)]
    #[test]
    fn lookup_requires_an_executable_regular_file() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        write_program(first.path(), "tool", 0o644);
        let runnable = write_program(second.path(), "tool", 0o755);
        std::fs::create_dir(first.path().join("folder")).unwrap();
        let path = std::env::join_paths([first.path(), second.path()]).unwrap();
        let path = path.to_str().unwrap();
        assert_eq!(find_executable("tool", Some(path)), Some(runnable));
        assert_eq!(find_executable("folder", Some(path)), None);
        assert_eq!(find_executable("tool", None), None);
    }

    #[cfg(unix)]
    #[test]
    fn relative_path_entries_resolve_to_absolute_paths() {
        let cwd = std::env::current_dir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        write_program(dir.path(), "tool", 0o755);
        let mut relative = PathBuf::new();
        for _ in 1..cwd.components().count() {
            relative.push("..");
        }
        relative.push(dir.path().strip_prefix("/").unwrap());
        let found = find_executable("tool", relative.to_str()).unwrap();
        assert!(found.is_absolute());
        assert_eq!(found, cwd.join(&relative).join("tool"));
    }

    #[test]
    fn a_program_with_a_separator_is_checked_as_given() {
        let dir = tempfile::tempdir().unwrap();
        let program = write_program(dir.path(), "tool", 0o755);
        let program = program.to_str().unwrap();
        assert_eq!(
            find_executable(program, Some("/nowhere")),
            Some(PathBuf::from(program))
        );
    }

    #[cfg(unix)]
    #[test]
    fn prepend_puts_the_directory_first() {
        let joined = prepend_path(Path::new("/first"), "/a:/b").unwrap();
        assert_eq!(joined, OsString::from("/first:/a:/b"));
    }

    #[test]
    fn agent_home_reads_the_variable_or_the_fallback() {
        let env: Env = [("HOME".to_owned(), "/Users/me".to_owned())].into();
        assert_eq!(
            agent_home(AgentKind::Codex, &env).as_deref().map(Path::new),
            Some(PathBuf::from("/Users/me").join(".codex").as_path())
        );
        let mut configured = env.clone();
        configured.insert("CLAUDE_CONFIG_DIR".into(), "~/work".into());
        assert_eq!(
            agent_home(AgentKind::Claude, &configured)
                .as_deref()
                .map(Path::new),
            Some(PathBuf::from("/Users/me").join("work").as_path())
        );
        assert_eq!(agent_home(AgentKind::Agy, &env), None);
    }
}
