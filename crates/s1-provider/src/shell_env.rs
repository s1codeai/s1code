use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub type Env = BTreeMap<String, String>;

pub const LOGIN_SHELL_ENV_NAMES: &[&str] =
    &["PATH", "__MISE_DIFF", "FNM_MULTISHELL_PATH", "JAVA_HOME"];
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);
const SLOW_LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(20);
const LAUNCHCTL_TIMEOUT: Duration = Duration::from_secs(2);
const DEBUG_TRAP_SHELLS: &[&str] = &["bash", "zsh", "sh", "ksh", "ksh93"];
const PRINTENV_LOOKUP_COMMAND: &str = "/bin/sh -c 'command -v printenv || { [ -n \"$1\" ] && PATH=\"$1\" command -v printenv; } || printf %s /usr/bin/printenv' t3";

#[derive(Debug)]
pub enum ReadError {
    Timeout,
    Failed,
}

pub fn expand_home(path: &str, env: &Env) -> String {
    expand_home_in(path, env.get("HOME").map(OsStr::new))
        .to_string_lossy()
        .into_owned()
}

pub fn expand_home_in(path: &str, home: Option<&OsStr>) -> PathBuf {
    let home = home.filter(|home| !home.is_empty()).map(Path::new);
    match (home, path.strip_prefix("~/")) {
        (Some(home), _) if path == "~" => home.to_owned(),
        (Some(home), Some(rest)) => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
    }
}

pub fn inherited() -> Env {
    std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect()
}

pub fn fix_path(mut env: Env) -> Env {
    hydrate_home(&mut env);
    hydrate_path(&mut env);
    env
}

fn trim_non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn passwd_user() -> Option<nix::unistd::User> {
    nix::unistd::User::from_uid(nix::unistd::Uid::current())
        .ok()
        .flatten()
}

fn hydrate_home(env: &mut Env) {
    if env.get("HOME").is_some_and(|h| !h.trim().is_empty()) {
        return;
    }
    if let Some(user) = passwd_user() {
        let dir = user.dir.display().to_string();
        if !dir.is_empty() {
            env.insert("HOME".into(), dir);
        }
    }
}

pub fn login_shell_candidates(shell: Option<&str>, user_shell: Option<String>) -> Vec<String> {
    let fallback = if cfg!(target_os = "macos") {
        Some("/bin/zsh".to_owned())
    } else if cfg!(target_os = "linux") {
        Some("/bin/bash".to_owned())
    } else {
        None
    };
    let mut seen = Vec::new();
    for candidate in [trim_non_empty(shell), user_shell, fallback]
        .into_iter()
        .flatten()
    {
        if !seen.contains(&candidate) {
            seen.push(candidate);
        }
    }
    seen
}

fn user_login_shell() -> Option<String> {
    passwd_user().and_then(|u| trim_non_empty(Some(&u.shell.display().to_string())))
}

fn read_login_shell(shell: &str, env: &Env, slow_retry: &mut Option<Duration>) -> Option<Env> {
    let read =
        |timeout| read_environment_from_login_shell(shell, LOGIN_SHELL_ENV_NAMES, env, timeout);
    let error = match read(LOGIN_SHELL_TIMEOUT) {
        Ok(values) => return Some(values),
        Err(error) => error,
    };
    tracing::warn!(shell = %shell, ?error, "failed to read PATH from login shell");
    let timeout = slow_retry.take_if(|_| matches!(error, ReadError::Timeout))?;
    read(timeout)
        .inspect_err(|error| {
            tracing::warn!(shell = %shell, ?error, "failed to read PATH from slow login shell")
        })
        .ok()
}

fn hydrate_path(env: &mut Env) {
    let mut shell_env = Env::new();
    let mut slow_retry = Some(SLOW_LOGIN_SHELL_TIMEOUT);
    for shell in login_shell_candidates(env.get("SHELL").map(String::as_str), user_login_shell()) {
        if let Some(values) = read_login_shell(&shell, env, &mut slow_retry) {
            shell_env = values;
        }
        if shell_env.contains_key("PATH") {
            break;
        }
    }
    let launchctl_path = if cfg!(target_os = "macos") && !shell_env.contains_key("PATH") {
        read_path_from_launchctl(env)
    } else {
        None
    };
    apply_login_shell_environment(env, &shell_env, launchctl_path);
}

pub fn apply_login_shell_environment(
    env: &mut Env,
    shell_env: &Env,
    fallback_path: Option<String>,
) {
    let shell_path = shell_env.get("PATH").cloned();
    let multishell = shell_path
        .as_ref()
        .and_then(|_| shell_env.get("FNM_MULTISHELL_PATH").cloned());
    let stale_multishell = multishell
        .as_ref()
        .and_then(|_| env.get("FNM_MULTISHELL_PATH").cloned());
    let without_stale = |path: Option<String>| -> Option<String> {
        match (&stale_multishell, &multishell) {
            (Some(stale), Some(current)) if stale != current => path.map(|p| {
                p.split(':')
                    .filter(|e| *e != stale && !e.starts_with(&format!("{stale}/")))
                    .collect::<Vec<_>>()
                    .join(":")
            }),
            _ => path,
        }
    };
    let merged = merge_path_entries(
        without_stale(shell_path.clone().or(fallback_path)).as_deref(),
        without_stale(env.get("PATH").cloned()).as_deref(),
    );
    if let Some(merged) = merged {
        env.insert("PATH".into(), merged);
    }
    if shell_path.is_some()
        && let Some(diff) = shell_env.get("__MISE_DIFF")
    {
        env.insert("__MISE_DIFF".into(), diff.clone());
    }
    if let Some(multishell) = multishell {
        env.insert("FNM_MULTISHELL_PATH".into(), multishell);
    }
    if !env.get("JAVA_HOME").is_some_and(|v| !v.is_empty())
        && let Some(java) = shell_env.get("JAVA_HOME")
    {
        env.insert("JAVA_HOME".into(), java.clone());
    }
}

pub fn merge_path_entries(preferred: Option<&str>, inherited: Option<&str>) -> Option<String> {
    let mut merged: Vec<&str> = Vec::new();
    for value in [preferred, inherited].into_iter().flatten() {
        for entry in value.split(':') {
            if entry.is_empty() || merged.contains(&entry) {
                continue;
            }
            merged.push(entry);
        }
    }
    (!merged.is_empty()).then(|| merged.join(":"))
}

fn env_capture_start(name: &str) -> String {
    format!("__T3CODE_ENV_{name}_START__")
}

fn env_capture_end(name: &str) -> String {
    format!("__T3CODE_ENV_{name}_END__")
}

fn posix_resolve(entry: &str, cwd: &Path) -> String {
    let joined = if entry.starts_with('/') {
        PathBuf::from(entry)
    } else {
        cwd.join(entry)
    };
    let mut parts: Vec<String> = Vec::new();
    for component in joined.to_string_lossy().split('/') {
        match component {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_owned()),
        }
    }
    format!("/{}", parts.join("/"))
}

pub fn build_environment_capture_command(
    shell: &str,
    names: &[&str],
    inherited_path: &str,
) -> String {
    let executable = Path::new(shell)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let is_nushell = executable.starts_with("nu");
    let syntax: Option<(&str, &str)> = match executable.as_str() {
        "bash" | "zsh" | "sh" | "ksh" | "ksh93" | "dash" | "ash" => {
            Some(("__T3CODE_PRINTENV=$(", " || "))
        }
        "fish" => Some(("set -l __T3CODE_PRINTENV (", "; or ")),
        _ => None,
    };
    let supports_fallback = syntax.is_some();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let resolved = inherited_path
        .split(':')
        .filter(|e| !e.is_empty())
        .map(|e| posix_resolve(e, &cwd))
        .collect::<Vec<_>>()
        .join(":");
    let lookup_printenv = format!(
        "{PRINTENV_LOOKUP_COMMAND} '{}'",
        resolved.replace('\'', "'\\''")
    );
    let (assignment, or_else) = syntax.unwrap_or(("__T3CODE_PRINTENV=$(", " || "));
    let resolve_printenv = format!("{assignment}{lookup_printenv}); ");
    let capture = names
        .iter()
        .map(|name| {
            if is_nushell {
                let default_value = if *name == "PATH" {
                    "if ($env.PATH? | describe | str starts-with 'list') { $env.PATH | each {|p| if ($p | str starts-with '~') { $p | path expand --no-symlink } else { $p } } | str join (char esep) } else { $env.PATH? | default '' }".to_owned()
                } else {
                    format!("$env.{name}? | default ''")
                };
                let value = format!(
                    "if $env.{name}? == null {{ '' }} else if $env.ENV_CONVERSIONS?.{name}?.to_string? != null {{ $env.{name} | do $env.ENV_CONVERSIONS.{name}.to_string $env.{name} }} else {{ {default_value} }}"
                );
                return format!(
                    "print '{}'; print ({value}); print '{}'",
                    env_capture_start(name),
                    env_capture_end(name)
                );
            }
            let printenv = if supports_fallback {
                format!("printenv {name}{or_else}\"$__T3CODE_PRINTENV\" {name}{or_else}true")
            } else {
                format!("printenv {name} || true")
            };
            format!(
                "printf '%s\\n' '{}'; {printenv}; printf '%s\\n' '{}'",
                env_capture_start(name),
                env_capture_end(name)
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let command = if supports_fallback {
        format!("{resolve_printenv}{capture}")
    } else {
        capture
    };
    if DEBUG_TRAP_SHELLS.contains(&executable.as_str()) {
        format!("(trap - DEBUG) 2>/dev/null && trap - DEBUG; {command}")
    } else {
        command
    }
}

fn extract_environment_value(output: &str, name: &str) -> Option<String> {
    let start_marker = env_capture_start(name);
    let end_marker = env_capture_end(name);
    let start = output.find(&start_marker)? + start_marker.len();
    let end = start + output[start..].find(&end_marker)?;
    let mut value = &output[start..end];
    value = value
        .strip_prefix("\r\n")
        .or_else(|| value.strip_prefix('\n'))
        .unwrap_or(value);
    value = value
        .strip_suffix("\r\n")
        .or_else(|| value.strip_suffix('\n'))
        .unwrap_or(value);
    (!value.is_empty()).then(|| value.to_owned())
}

pub fn extract_environment_values(output: &str, names: &[&str]) -> Env {
    names
        .iter()
        .filter_map(|name| extract_environment_value(output, name).map(|v| ((*name).to_owned(), v)))
        .collect()
}

fn run_capturing(
    program: &str,
    args: &[&str],
    env: &Env,
    timeout: Duration,
) -> Result<String, ReadError> {
    use std::os::unix::process::CommandExt;
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|_| ReadError::Failed)?;
    let mut stdout = child.stdout.take().ok_or(ReadError::Failed)?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => break None,
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return Err(ReadError::Failed),
        }
    };
    let Some(status) = status else {
        let pid = nix::unistd::Pid::from_raw(child.id() as i32);
        let _ = nix::sys::signal::killpg(pid, nix::sys::signal::Signal::SIGKILL);
        let _ = child.wait();
        return Err(ReadError::Timeout);
    };
    let output = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(ReadError::Failed);
    }
    Ok(String::from_utf8_lossy(&output).into_owned())
}

pub fn read_environment_from_login_shell(
    shell: &str,
    names: &[&str],
    env: &Env,
    timeout: Duration,
) -> Result<Env, ReadError> {
    if names.is_empty() {
        return Ok(Env::new());
    }
    let inherited_path = env.get("PATH").cloned().unwrap_or_default();
    let script = build_environment_capture_command(shell, names, &inherited_path);
    let output = run_capturing(shell, &["-ilc", &script], env, timeout)?;
    Ok(extract_environment_values(&output, names))
}

fn read_path_from_launchctl(env: &Env) -> Option<String> {
    run_capturing(
        "/bin/launchctl",
        &["getenv", "PATH"],
        env,
        LAUNCHCTL_TIMEOUT,
    )
    .ok()
    .and_then(|out| trim_non_empty(Some(&out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_a_leading_tilde_only() {
        let mut env = Env::new();
        assert_eq!(expand_home("~/bin/x", &env), "~/bin/x");
        env.insert("HOME".into(), "/Users/me/".into());
        assert_eq!(expand_home("~", &env), "/Users/me/");
        assert_eq!(expand_home("~/bin/x", &env), "/Users/me/bin/x");
        assert_eq!(expand_home("~other/x", &env), "~other/x");
        assert_eq!(expand_home("/opt/x", &env), "/opt/x");
        assert_eq!(expand_home("~/", &env), "/Users/me/");
    }

    #[cfg(unix)]
    #[test]
    fn expands_against_a_home_that_is_not_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let home = OsStr::from_bytes(b"/Users/m\xffe");
        assert_eq!(
            expand_home_in("~/repo", Some(home)),
            Path::new(home).join("repo")
        );
        assert_eq!(expand_home_in("~", Some(home)), Path::new(home));
        assert_eq!(expand_home_in("~/repo", None), Path::new("~/repo"));
    }

    #[test]
    fn capture_command_for_zsh_matches_t3() {
        let command = build_environment_capture_command("/bin/zsh", &["PATH"], "/usr/bin:/bin");
        assert_eq!(
            command,
            "(trap - DEBUG) 2>/dev/null && trap - DEBUG; __T3CODE_PRINTENV=$(/bin/sh -c 'command -v printenv || { [ -n \"$1\" ] && PATH=\"$1\" command -v printenv; } || printf %s /usr/bin/printenv' t3 '/usr/bin:/bin'); printf '%s\\n' '__T3CODE_ENV_PATH_START__'; printenv PATH || \"$__T3CODE_PRINTENV\" PATH || true; printf '%s\\n' '__T3CODE_ENV_PATH_END__'"
        );
    }

    #[test]
    fn extracts_marked_values_and_treats_empty_as_unset() {
        let output = "noise\n__T3CODE_ENV_PATH_START__\n/a:/b\n__T3CODE_ENV_PATH_END__\n__T3CODE_ENV_JAVA_HOME_START__\n__T3CODE_ENV_JAVA_HOME_END__\n";
        let values = extract_environment_values(output, &["PATH", "JAVA_HOME", "__MISE_DIFF"]);
        assert_eq!(values.get("PATH").map(String::as_str), Some("/a:/b"));
        assert!(!values.contains_key("JAVA_HOME"));
        assert!(!values.contains_key("__MISE_DIFF"));
    }

    #[test]
    fn shell_entries_come_first_without_duplicates() {
        assert_eq!(
            merge_path_entries(
                Some("/u/.local/bin:/opt/homebrew/bin:/usr/bin"),
                Some("/usr/bin:/bin::/usr/bin")
            ),
            Some("/u/.local/bin:/opt/homebrew/bin:/usr/bin:/bin".into())
        );
        assert_eq!(merge_path_entries(None, None), None);
    }

    #[test]
    fn applies_shell_environment_like_os_jank() {
        let mut env: Env = [
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("JAVA_HOME".into(), "/jdk".into()),
        ]
        .into_iter()
        .collect();
        let shell: Env = [
            ("PATH".into(), "/u/.local/bin:/usr/bin".into()),
            ("__MISE_DIFF".into(), "diff".into()),
            ("JAVA_HOME".into(), "/other".into()),
        ]
        .into_iter()
        .collect();
        apply_login_shell_environment(&mut env, &shell, None);
        assert_eq!(env["PATH"], "/u/.local/bin:/usr/bin:/bin");
        assert_eq!(env["__MISE_DIFF"], "diff");
        assert_eq!(env["JAVA_HOME"], "/jdk");
    }

    #[test]
    fn candidates_dedupe_and_fall_back() {
        let list = login_shell_candidates(Some(" /bin/zsh "), Some("/bin/zsh".into()));
        assert_eq!(list.first().map(String::as_str), Some("/bin/zsh"));
        assert_eq!(list.iter().filter(|s| *s == "/bin/zsh").count(), 1);
    }

    #[test]
    fn reads_path_from_a_real_login_shell() {
        let env = inherited();
        let Ok(values) =
            read_environment_from_login_shell("/bin/sh", &["PATH"], &env, LOGIN_SHELL_TIMEOUT)
        else {
            return;
        };
        assert!(values.get("PATH").is_some_and(|p| p.contains('/')));
    }

    #[test]
    #[ignore]
    fn fix_path_from_a_launchd_like_environment() {
        let home = std::env::var("HOME").unwrap_or_default();
        let env: Env = [
            ("HOME".to_owned(), home),
            ("SHELL".to_owned(), "/bin/zsh".to_owned()),
            (
                "PATH".to_owned(),
                "/usr/bin:/bin:/usr/sbin:/sbin".to_owned(),
            ),
        ]
        .into_iter()
        .collect();
        let started = std::time::Instant::now();
        let fixed = fix_path(env);
        println!("elapsed={:?}\nPATH={}", started.elapsed(), fixed["PATH"]);
    }
}
