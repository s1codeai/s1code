use std::collections::BTreeMap;
use std::ffi::OsStr;
#[cfg(unix)]
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{ChildStdout, Stdio};
#[cfg(unix)]
use std::time::{Duration, Instant};

pub type Env = BTreeMap<String, String>;

#[cfg(unix)]
pub const LOGIN_SHELL_ENV_NAMES: &[&str] =
    &["PATH", "__MISE_DIFF", "FNM_MULTISHELL_PATH", "JAVA_HOME"];
#[cfg(unix)]
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(unix)]
const SLOW_LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(20);
#[cfg(unix)]
const LAUNCHCTL_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(unix)]
const DEBUG_TRAP_SHELLS: &[&str] = &["bash", "zsh", "sh", "ksh", "ksh93"];
#[cfg(unix)]
const PRINTENV_LOOKUP_COMMAND: &str = "/bin/sh -c 'command -v printenv || { [ -n \"$1\" ] && PATH=\"$1\" command -v printenv; } || printf %s /usr/bin/printenv' t3";

#[cfg(unix)]
const LISTING_START: &str = "__S1CODE_ENV_LISTING__";
#[cfg(unix)]
const LISTING_COMMAND: &str = "; /bin/echo '__S1CODE_ENV_LISTING__'; /usr/bin/env";

#[cfg(unix)]
#[derive(Debug)]
pub enum ReadError {
    Timeout,
    Failed,
}

#[cfg(all(test, windows))]
#[test]
fn windows_tilde_uses_the_native_profile_before_msys_home() {
    let env = Env::from([
        ("HOME".into(), r"C:\msys\home\developer".into()),
        ("UserProfile".into(), r"C:\Users\developer".into()),
    ]);
    assert_eq!(expand_home("~/.codex", &env), r"C:\Users\developer\.codex");
}

pub fn home_from_env(env: &Env) -> Option<&str> {
    #[cfg(windows)]
    let home = windows_env(env, "USERPROFILE")
        .filter(|home| !home.trim().is_empty())
        .or_else(|| windows_env(env, "HOME"));
    #[cfg(not(windows))]
    let home = env.get("HOME").map(String::as_str);
    home.filter(|home| !home.trim().is_empty())
}

pub fn expand_home(path: &str, env: &Env) -> String {
    expand_home_in(path, home_from_env(env).map(OsStr::new))
        .to_string_lossy()
        .into_owned()
}

pub fn expand_home_in(path: &str, home: Option<&OsStr>) -> PathBuf {
    let home = home.filter(|home| !home.is_empty()).map(Path::new);
    let relative = path.strip_prefix("~/");
    #[cfg(windows)]
    let relative = relative.or_else(|| path.strip_prefix("~\\"));
    match (home, relative) {
        (Some(home), _) if path == "~" => home.to_owned(),
        (Some(home), Some(rest)) => home.join(native_separators(rest.trim_start_matches('/'))),
        _ => PathBuf::from(path),
    }
}

#[cfg(windows)]
fn native_separators(path: &str) -> String {
    path.replace('/', "\\")
}

#[cfg(not(windows))]
const fn native_separators(path: &str) -> &str {
    path
}

pub fn inherited() -> Env {
    let env = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    #[cfg(windows)]
    let env = fix_path(env);
    env
}

pub type Wanted<'a> = &'a dyn Fn(&str) -> bool;

#[cfg(unix)]
pub fn fix_path(env: Env) -> Env {
    login_environment(env, None)
}

#[cfg(unix)]
pub fn login_environment(mut env: Env, wanted: Option<Wanted>) -> Env {
    hydrate_home(&mut env);
    hydrate_from_login_shell(&mut env, wanted);
    env
}

#[cfg(windows)]
pub fn login_environment(env: Env, _wanted: Option<Wanted>) -> Env {
    fix_path(env)
}

#[cfg(unix)]
fn trim_non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

#[cfg(unix)]
fn passwd_user() -> Option<nix::unistd::User> {
    nix::unistd::User::from_uid(nix::unistd::Uid::current())
        .ok()
        .flatten()
}

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
fn user_login_shell() -> Option<String> {
    passwd_user().and_then(|u| trim_non_empty(Some(&u.shell.display().to_string())))
}

#[cfg(unix)]
fn read_login_shell(
    shell: &str,
    env: &Env,
    wanted: Option<Wanted>,
    slow_retry: &mut Option<Duration>,
) -> Option<Env> {
    let read = |timeout| {
        read_environment_from_login_shell(shell, LOGIN_SHELL_ENV_NAMES, wanted, env, timeout)
    };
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

#[cfg(unix)]
fn hydrate_from_login_shell(env: &mut Env, wanted: Option<Wanted>) {
    let mut shell_env = Env::new();
    let mut slow_retry = Some(SLOW_LOGIN_SHELL_TIMEOUT);
    for shell in login_shell_candidates(env.get("SHELL").map(String::as_str), user_login_shell()) {
        if let Some(values) = read_login_shell(&shell, env, wanted, &mut slow_retry) {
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
    fill_missing(env, shell_env);
}

#[cfg(unix)]
fn fill_missing(env: &mut Env, shell_env: Env) {
    for (name, value) in shell_env {
        if !LOGIN_SHELL_ENV_NAMES.contains(&name.as_str())
            && env.get(&name).is_none_or(String::is_empty)
        {
            env.insert(name, value);
        }
    }
}

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
fn env_capture_start(name: &str) -> String {
    format!("__T3CODE_ENV_{name}_START__")
}

#[cfg(unix)]
fn env_capture_end(name: &str) -> String {
    format!("__T3CODE_ENV_{name}_END__")
}

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
pub fn extract_environment_values(output: &str, names: &[&str]) -> Env {
    names
        .iter()
        .filter_map(|name| extract_environment_value(output, name).map(|v| ((*name).to_owned(), v)))
        .collect()
}

#[cfg(unix)]
fn probe_output(mut stdout: ChildStdout, deadline: Instant) -> Result<Vec<u8>, ReadError> {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    use std::os::fd::AsFd;

    let mut output = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .ok_or(ReadError::Timeout)?;
        let mut descriptors = [PollFd::new(stdout.as_fd(), PollFlags::POLLIN)];
        match poll(
            &mut descriptors,
            PollTimeout::try_from(left).unwrap_or(PollTimeout::MAX),
        ) {
            Ok(0) => return Err(ReadError::Timeout),
            Err(nix::errno::Errno::EINTR) => continue,
            Err(_) => return Err(ReadError::Failed),
            Ok(_) => (),
        }
        match stdout.read(&mut buffer) {
            Ok(0) => return Ok(output),
            Ok(n) if output.len() + n <= 1024 * 1024 => output.extend_from_slice(&buffer[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Ok(_) | Err(_) => return Err(ReadError::Failed),
        }
    }
}

#[cfg(unix)]
fn run_capturing(
    program: &str,
    args: &[&str],
    env: &Env,
    timeout: Duration,
) -> Result<String, ReadError> {
    use process_wrap::std::{CommandWrap, ProcessSession};
    let mut command = CommandWrap::with_new(program, |command| {
        command
            .args(args)
            .env_clear()
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
    });
    let mut child = command
        .wrap(ProcessSession)
        .spawn()
        .map_err(|_| ReadError::Failed)?
        .into_inner();
    let deadline = Instant::now() + timeout;
    let output = child
        .stdout()
        .take()
        .ok_or(ReadError::Failed)
        .and_then(|pipe| probe_output(pipe, deadline));
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return output.map(|data| String::from_utf8_lossy(&data).into_owned());
            }
            Ok(Some(_)) => return output.and(Err(ReadError::Failed)),
            Ok(None) if output.is_ok() && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10))
            }
            result => {
                let _ = child.kill();
                return output.and(Err(if result.is_err() {
                    ReadError::Failed
                } else {
                    ReadError::Timeout
                }));
            }
        }
    }
}

#[cfg(unix)]
pub fn read_environment_from_login_shell(
    shell: &str,
    names: &[&str],
    wanted: Option<Wanted>,
    env: &Env,
    timeout: Duration,
) -> Result<Env, ReadError> {
    if names.is_empty() {
        return Ok(Env::new());
    }
    let inherited_path = env.get("PATH").cloned().unwrap_or_default();
    let mut script = build_environment_capture_command(shell, names, &inherited_path);
    if wanted.is_some() {
        script.push_str(LISTING_COMMAND);
    }
    let output = run_capturing(shell, &["-ilc", &script], env, timeout)?;
    let mut values = extract_environment_values(&output, names);
    if let Some(wanted) = wanted {
        values.extend(listed_values(&output, wanted));
    }
    Ok(values)
}

#[cfg(unix)]
fn listed_values(output: &str, wanted: Wanted) -> Env {
    output
        .rsplit_once(LISTING_START)
        .into_iter()
        .flat_map(|(_, listing)| listing.lines())
        .filter_map(|line| line.split_once('='))
        .filter(|(name, value)| !value.is_empty() && wanted(name))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

#[cfg(unix)]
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

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_probe_owns_a_session_without_the_calling_terminal() {
        const PROBE: &str = "S1_TEST_LOGIN_PROBE_SESSION";
        if std::env::var_os(PROBE).is_some() {
            assert_eq!(nix::unistd::getsid(None).unwrap(), nix::unistd::getpid());
            println!("detached probe");
            return;
        }
        let mut env = inherited();
        env.insert(PROBE.into(), "1".into());
        let executable = std::env::current_exe().unwrap();
        let output = run_capturing(
            executable.to_str().unwrap(),
            &[
                "--exact",
                "shell_env::tests::a_login_probe_owns_a_session_without_the_calling_terminal",
                "--nocapture",
            ],
            &env,
            LOGIN_SHELL_TIMEOUT,
        )
        .unwrap();
        assert!(output.contains("detached probe"));
    }

    #[test]
    fn a_background_job_holding_stdout_cannot_extend_the_login_probe_deadline() {
        use std::os::fd::OwnedFd;
        let (pipe, held) = std::io::pipe().unwrap();
        let stdout = ChildStdout::from(OwnedFd::from(pipe));
        let result = probe_output(stdout, Instant::now() + Duration::from_millis(20));
        drop(held);
        assert!(matches!(result, Err(ReadError::Timeout)));
    }

    #[test]
    fn a_login_probe_rejects_an_oversized_profile() {
        assert!(matches!(
            run_capturing(
                "/bin/dd",
                &["if=/dev/zero", "bs=1024", "count=1025"],
                &inherited(),
                LOGIN_SHELL_TIMEOUT
            ),
            Err(ReadError::Failed)
        ));
    }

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
        let Ok(values) = read_environment_from_login_shell(
            "/bin/sh",
            &["PATH"],
            None,
            &env,
            LOGIN_SHELL_TIMEOUT,
        ) else {
            return;
        };
        assert!(values.get("PATH").is_some_and(|p| p.contains('/')));
    }

    #[test]
    fn wanted_variables_come_from_the_shell_profile_and_never_replace_inherited_ones() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join(".profile"),
            "export RELAY_API_KEY='a=b c'\nexport KEPT_API_KEY=profile\nexport EMPTY_API_KEY=\nexport OTHER=1\nPRIVATE_API_KEY=unexported\n",
        )
        .unwrap();
        let mut env = Env::from([
            ("HOME".into(), home.path().display().to_string()),
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("KEPT_API_KEY".into(), "inherited".into()),
        ]);
        let wanted = |name: &str| name.ends_with("_API_KEY");
        let values = read_environment_from_login_shell(
            "/bin/sh",
            &["PATH"],
            Some(&wanted),
            &env,
            SLOW_LOGIN_SHELL_TIMEOUT,
        )
        .unwrap();
        assert_eq!(values["RELAY_API_KEY"], "a=b c");
        for name in ["EMPTY_API_KEY", "PRIVATE_API_KEY", "OTHER"] {
            assert!(!values.contains_key(name), "{name}");
        }
        fill_missing(&mut env, values);
        assert_eq!(env["RELAY_API_KEY"], "a=b c");
        assert_eq!(env["KEPT_API_KEY"], "inherited");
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

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn normalizes_path_and_uses_user_profile_as_home() {
        let env = fix_path(Env::from([
            (
                "Path".into(),
                r#""C:\Program Files\Node";c:\program files\node;;D:\bin"#.into(),
            ),
            ("UserProfile".into(), r"C:\Users\test".into()),
        ]));
        assert_eq!(env["PATH"], r"C:\Program Files\Node;D:\bin");
        assert_eq!(
            expand_home(r"~\bin\claude", &env),
            r"C:\Users\test\bin\claude"
        );
    }

    #[test]
    fn resolves_shims_in_pathext_order_ignoring_posix_siblings() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let posix = first.path().join("agent");
        let script = first.path().join("agent.PS1");
        let batch = first.path().join("agent.CMD");
        let exe = second.path().join("agent.EXE");
        for file in [&posix, &script, &batch, &exe] {
            std::fs::write(file, "").unwrap();
        }
        let path = std::env::join_paths([first.path(), second.path()]).unwrap();
        let env = Env::from([
            ("Path".into(), path.into_string().unwrap()),
            ("PathExt".into(), ".EXE;.PS1;.CMD".into()),
        ]);
        assert_eq!(resolve_executable("agent", &env), Some(script));
        assert_eq!(resolve_executable("agent.CMD", &env), Some(batch));
        assert_eq!(
            resolve_executable(second.path().join("agent").to_str().unwrap(), &env),
            Some(exe)
        );
    }
}

#[cfg(windows)]
fn windows_env<'a>(env: &'a Env, name: &str) -> Option<&'a str> {
    env.get(name)
        .or_else(|| {
            env.iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
}

#[cfg(windows)]
pub fn fix_path(env: Env) -> Env {
    let mut env: Env = env
        .into_iter()
        .map(|(key, value)| (key.to_ascii_uppercase(), value))
        .collect();
    if !env.get("HOME").is_some_and(|home| !home.trim().is_empty())
        && let Some(profile) = home_from_env(&env).map(str::to_owned)
    {
        env.insert("HOME".into(), profile);
    }
    let path = merge_path_entries(env.get("PATH").map(String::as_str), None);
    if let Some(path) = path {
        env.insert("PATH".into(), path);
    } else {
        env.remove("PATH");
    }
    env
}

#[cfg(windows)]
pub fn merge_path_entries(preferred: Option<&str>, inherited: Option<&str>) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    let paths: Vec<_> = [preferred, inherited]
        .into_iter()
        .flatten()
        .flat_map(windows_path_entries)
        .filter(|path| seen.insert(path.to_string_lossy().to_lowercase()))
        .collect();
    (!paths.is_empty())
        .then(|| std::env::join_paths(paths).ok()?.into_string().ok())
        .flatten()
}

#[cfg(windows)]
fn windows_path_entries(path: &str) -> impl Iterator<Item = PathBuf> + '_ {
    std::env::split_paths(path).filter_map(|path| {
        let entry = path.to_str()?.trim();
        (!entry.is_empty()).then(|| PathBuf::from(entry))
    })
}

#[cfg(windows)]
pub fn resolve_executable(program: &str, env: &Env) -> Option<PathBuf> {
    resolve_windows_executable(
        program,
        windows_env(env, "PATH"),
        windows_env(env, "PATHEXT"),
    )
}

#[cfg(windows)]
pub fn resolve_executable_in_path(program: &str, path: Option<&str>) -> Option<PathBuf> {
    resolve_windows_executable(program, path, std::env::var("PATHEXT").ok().as_deref())
}

#[cfg(windows)]
fn resolve_windows_executable(
    program: &str,
    path: Option<&str>,
    extensions: Option<&str>,
) -> Option<PathBuf> {
    let program = Path::new(program);
    let name = program.file_name()?.to_str()?;
    let extensions = extensions.unwrap_or(".COM;.EXE;.BAT;.CMD;.PS1");
    let extensions: Vec<_> = extensions
        .split(';')
        .map(|ext| ext.trim().trim_start_matches('.'))
        .filter(|ext| !ext.is_empty() && ext.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .collect();
    let find = |directory: &Path| {
        let explicit = directory.join(name);
        if program.extension().is_some() && explicit.is_file() {
            return std::path::absolute(explicit).ok();
        }
        if program.extension().is_some() {
            return None;
        }
        extensions.iter().find_map(|ext| {
            let candidate = directory.join(format!("{name}.{ext}"));
            candidate
                .is_file()
                .then(|| std::path::absolute(candidate).ok())
                .flatten()
        })
    };
    if let Some(parent) = program.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        return find(parent).or_else(|| {
            (program.extension().is_none() && program.is_file())
                .then(|| std::path::absolute(program).ok())
                .flatten()
        });
    }
    windows_path_entries(path.unwrap_or_default()).find_map(|dir| find(&dir))
}
