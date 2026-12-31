use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::process::capture::{self, Captured, ExchangeError, Limits, Observe};
use crate::process::{configure_group, configure_no_window, kill_group};
use crate::sync::LockExt;
use s1_provider::BoxFuture;
use tokio::process::{Child, Command};
use tokio::sync::{OnceCell, Semaphore};

mod progress;

pub(super) use progress::Reporter;
use progress::{HookProgress, TraceStream, trace_pipe};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 1_000_000;
const CONCURRENCY: usize = 8;
#[cfg(unix)]
const FORCE_KILL_AFTER: Duration = Duration::from_secs(1);
const COUNT_KEY: &str = "GIT_CONFIG_COUNT";

const REPOSITORY_SELECTORS: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

const SERVER_CONFIG: [(&str, &str); 3] = [
    ("safe.bareRepository", "explicit"),
    ("maintenance.auto", "false"),
    ("gc.auto", "0"),
];

tokio::task_local! {
    pub(crate) static SETUP_CANCEL: tokio::sync::watch::Receiver<bool>;
    pub(crate) static REPOSITORY_HOOKS: RepositoryHooks;
    static ANSWERS: Answers;
}

#[derive(PartialEq, Eq, Hash)]
struct Question {
    cwd: PathBuf,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    allow_non_zero_exit: bool,
    max_output_bytes: usize,
}

type Answers = Mutex<HashMap<Question, Arc<OnceCell<GitOutput>>>>;

pub(crate) async fn asking_once<T>(reads: impl Future<Output = T>) -> T {
    ANSWERS.scope(Answers::default(), Box::pin(reads)).await
}

#[cfg(test)]
tokio::task_local! {
    static STARTED: Mutex<Vec<String>>;
}

#[cfg(test)]
pub(crate) async fn counting_starts<T>(work: impl Future<Output = T>) -> (T, Vec<String>) {
    STARTED
        .scope(Mutex::default(), async {
            let result = work.await;
            (result, STARTED.with(|started| started.locked().clone()))
        })
        .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RepositoryHooks {
    All,
    None,
}

pub(super) fn has_scoped_rules() -> bool {
    SETUP_CANCEL.try_with(|_| ()).is_ok() || REPOSITORY_HOOKS.try_with(|_| ()).is_ok()
}

static PERMITS: Semaphore = Semaphore::const_new(CONCURRENCY);
static GH_PERMITS: Semaphore = Semaphore::const_new(4);

#[derive(Debug, thiserror::Error)]
pub enum GitProcessError {
    #[error("git operation cancelled")]
    Cancelled,
    #[error("git is not installed")]
    NotInstalled,
    #[error("git cannot run in a folder that does not exist")]
    MissingCwd,
    #[error("git could not start: {0}")]
    Spawn(io::Error),
    #[error("git could not read its input: {0}")]
    Stdin(io::Error),
    #[error("git output could not be read: {0}")]
    Read(io::Error),
    #[error("git timed out after {} ms", .0.as_millis())]
    Timeout(Duration),
    #[error("git ended without an exit code")]
    MissingExitCode,
    #[error("the repository's hooks could not be read, so git did not run")]
    HooksUnreadable,
    #[error("{}", exit_detail(*.code, .stderr))]
    Exit { code: i32, stderr: String },
}

fn exit_detail(code: i32, stderr: &str) -> String {
    if stderr.is_empty() {
        format!("git exited with code {code}")
    } else {
        stderr.to_owned()
    }
}

#[derive(Clone)]
pub struct GitOutput {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub(crate) commit_hook_failure: Option<CommitHookFailure>,
}

#[derive(Clone, Debug)]
pub(crate) struct CommitHookFailure {
    pub(crate) name: String,
    pub(crate) exit_code: i32,
}

impl std::fmt::Debug for GitOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitOutput")
            .field("code", &self.code)
            .field("stdout_truncated", &self.stdout_truncated)
            .field("stderr_truncated", &self.stderr_truncated)
            .finish_non_exhaustive()
    }
}

impl GitOutput {
    pub fn success(&self) -> bool {
        self.code == 0
    }

    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }

    pub(super) fn public_stdout(&self) -> String {
        progress::public_output(&self.stdout, self.stdout_truncated)
    }

    pub(super) fn public_stderr(&self) -> String {
        progress::public_output(&self.stderr, self.stderr_truncated)
    }

    pub fn into_exit_error(self) -> GitProcessError {
        exit_error(self.code, &self.stderr)
    }
}

fn exit_error(code: i32, stderr: &[u8]) -> GitProcessError {
    GitProcessError::Exit {
        code,
        stderr: String::from_utf8_lossy(stderr).trim().to_owned(),
    }
}

pub(super) const APP_IDENTITY: (&str, &str) = ("s1code", "s1code@users.noreply.github.com");

#[must_use]
pub struct GitCommand {
    tool: Tool,
    cwd: PathBuf,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    stdin: Option<Vec<u8>>,
    allow_non_zero_exit: bool,
    timeout: Option<Duration>,
    max_output_bytes: usize,
    truncation_marker: bool,
    keep_record: Option<fn(&[u8]) -> bool>,
    ignore_git_config: bool,
    hooks_limited: bool,
}

#[derive(Clone, Copy)]
enum Tool {
    Git,
    Gh,
}

impl GitCommand {
    pub fn new(cwd: &Path) -> Self {
        Self {
            tool: Tool::Git,
            cwd: cwd.to_path_buf(),
            args: Vec::new(),
            env: Vec::new(),
            stdin: None,
            allow_non_zero_exit: false,
            timeout: Some(DEFAULT_TIMEOUT),
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            truncation_marker: false,
            keep_record: None,
            ignore_git_config: false,
            hooks_limited: false,
        }
    }

    pub(crate) fn gh(cwd: &Path) -> Self {
        Self {
            tool: Tool::Gh,
            ..Self::new(cwd)
        }
        .allow_non_zero_exit()
        .env("GH_DEBUG", "")
        .env("GH_PROMPT_DISABLED", "1")
    }

    pub fn keep_records(mut self, keep: fn(&[u8]) -> bool) -> Self {
        self.keep_record = Some(keep);
        self
    }

    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.args.push(arg.as_ref().to_os_string());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args
            .extend(args.into_iter().map(|arg| arg.as_ref().to_os_string()));
        self
    }

    pub fn env(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.env
            .push((key.as_ref().to_os_string(), value.as_ref().to_os_string()));
        self
    }

    pub fn signed_by_app(self) -> Self {
        let (name, email) = APP_IDENTITY;
        self.env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", email)
            .env("GIT_COMMITTER_NAME", name)
            .env("GIT_COMMITTER_EMAIL", email)
    }

    pub fn without_credential_prompts(self) -> Self {
        self.env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_ASKPASS", "")
    }

    pub(super) fn config(self, key: &str, value: &str) -> Self {
        let count = self
            .env
            .iter()
            .rev()
            .find(|(key, _)| key == COUNT_KEY)
            .map(|(_, value)| value.clone())
            .or_else(|| std::env::var_os(COUNT_KEY))
            .as_deref()
            .and_then(OsStr::to_str)
            .and_then(config_count)
            .filter(|count| count.checked_add(1 + SERVER_CONFIG.len()).is_some())
            .unwrap_or_default();
        self.env(format!("GIT_CONFIG_KEY_{count}"), key)
            .env(format!("GIT_CONFIG_VALUE_{count}"), value)
            .env(COUNT_KEY, (count + 1).to_string())
    }

    pub(super) fn hooks_limited(mut self) -> Self {
        self.hooks_limited = true;
        self
    }

    fn repository_hooks_off(&self) -> bool {
        matches!(self.tool, Tool::Git)
            && !self.hooks_limited
            && REPOSITORY_HOOKS
                .try_with(|hooks| *hooks == RepositoryHooks::None)
                .unwrap_or(false)
    }

    pub(super) fn override_config(mut self, key: &str, value: &str) -> Self {
        self.args
            .splice(..0, ["-c".into(), format!("{key}={value}").into()]);
        self
    }

    pub fn stdin(mut self, bytes: Vec<u8>) -> Self {
        self.stdin = Some(bytes);
        self
    }

    pub(super) fn all_config_files(mut self) -> Self {
        self.ignore_git_config = true;
        self
    }

    pub fn allow_non_zero_exit(mut self) -> Self {
        self.allow_non_zero_exit = true;
        self
    }

    #[cfg(test)]
    pub(super) fn deadline(&self) -> Option<Duration> {
        self.timeout
    }

    pub fn unbounded(mut self) -> Self {
        self.timeout = None;
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn max_output_bytes(mut self, bytes: usize) -> Self {
        self.max_output_bytes = bytes;
        self
    }

    pub fn append_truncation_marker(mut self) -> Self {
        self.truncation_marker = true;
        self
    }

    fn command(&self) -> Command {
        let mut command = Command::new(match self.tool {
            Tool::Git => "git",
            Tool::Gh => "gh",
        });
        command
            .args(&self.args)
            .current_dir(&self.cwd)
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for name in REPOSITORY_SELECTORS {
            command.env_remove(name);
        }
        if self.ignore_git_config {
            command.env_remove("GIT_CONFIG");
        }
        command.env("LANGUAGE", "C");
        for (key, value) in &self.env {
            command.env(key, value);
        }
        if matches!(self.tool, Tool::Git) {
            self.apply_config_env(&mut command);
        }
        command
    }

    fn apply_config_env(&self, command: &mut Command) {
        let inherited = self
            .env
            .iter()
            .rev()
            .find(|(key, _)| key == COUNT_KEY)
            .map(|(_, value)| value.clone())
            .or_else(|| std::env::var_os(COUNT_KEY));
        for (key, value) in server_config_env(inherited.as_deref()) {
            command.env(key, value);
        }
    }

    pub async fn run(self) -> Result<GitOutput, GitProcessError> {
        let Some(answer) = self.shared_answer() else {
            return self.start().await;
        };
        answer.get_or_try_init(|| self.start()).await.cloned()
    }

    fn start(self) -> BoxFuture<Result<GitOutput, GitProcessError>> {
        Box::pin(self.run_with_progress(None))
    }

    fn shared_answer(&self) -> Option<Arc<OnceCell<GitOutput>>> {
        if !matches!(self.tool, Tool::Git) || self.stdin.is_some() || self.keep_record.is_some() {
            return None;
        }
        ANSWERS
            .try_with(|answers| {
                let question = Question {
                    cwd: self.cwd.clone(),
                    args: self.args.clone(),
                    env: self.env.clone(),
                    allow_non_zero_exit: self.allow_non_zero_exit,
                    max_output_bytes: self.max_output_bytes,
                };
                answers.locked().entry(question).or_default().clone()
            })
            .ok()
    }

    pub(super) fn sibling(&self) -> Self {
        Self {
            tool: self.tool,
            env: self.env.clone(),
            ..Self::new(&self.cwd)
        }
    }

    pub(super) async fn run_with_progress(
        self,
        reporter: Option<Reporter<'_>>,
    ) -> Result<GitOutput, GitProcessError> {
        let this = if self.repository_hooks_off() {
            Box::pin(super::push_guard::without_repository_hooks(self)).await?
        } else {
            self
        };
        this.run_limited(reporter).await
    }

    async fn run_limited(
        self,
        reporter: Option<Reporter<'_>>,
    ) -> Result<GitOutput, GitProcessError> {
        let permits = match self.tool {
            Tool::Git => &PERMITS,
            Tool::Gh => &GH_PERMITS,
        };
        let mut cancellation = SETUP_CANCEL.try_with(Clone::clone).ok();
        let _permit = match cancellation.as_mut() {
            Some(token) => tokio::select! {
                permit = permits.acquire() => permit,
                _ = token.wait_for(|cancel| *cancel) => return Err(GitProcessError::Cancelled),
            },
            None => permits.acquire().await,
        };
        if cancellation.as_ref().is_some_and(|token| *token.borrow()) {
            return Err(GitProcessError::Cancelled);
        }
        if self.args.first().is_some_and(|arg| arg == "update-ref") {
            cancellation = None;
        }
        #[cfg(test)]
        let _ = STARTED.try_with(|started| {
            let words: Vec<_> = self.args.iter().map(|arg| arg.to_string_lossy()).collect();
            started.locked().push(words.join(" "));
        });
        let grouped = cancellation.is_some();
        let mut command = self.command();
        if grouped {
            configure_group(&mut command);
        } else {
            configure_no_window(&mut command);
        }
        let trace = reporter
            .map(|_| trace_pipe(&mut command))
            .transpose()
            .map_err(GitProcessError::Spawn)?;
        let mut child = command.spawn().map_err(|err| spawn_error(err, &self.cwd))?;
        drop(command);
        let result = {
            let output = Box::pin(exchange(
                &mut child,
                self.stdin,
                Limits {
                    bytes: self.max_output_bytes,
                    marker: self.truncation_marker,
                    keep: self.keep_record,
                },
                trace.zip(reporter),
            ));
            let timed = async {
                match self.timeout {
                    Some(timeout) => tokio::time::timeout(timeout, output)
                        .await
                        .map_err(|_| GitProcessError::Timeout(timeout))?,
                    None => output.await,
                }
            };
            match cancellation.as_mut() {
                Some(token) => tokio::select! {
                    result = timed => result,
                    _ = token.wait_for(|cancel| *cancel) => Err(GitProcessError::Cancelled),
                },
                None => timed.await,
            }
        };
        if matches!(
            result,
            Err(GitProcessError::Timeout(_) | GitProcessError::Cancelled)
        ) {
            if grouped {
                kill_group(&mut child).await;
            } else {
                terminate(&mut child).await;
            }
        }
        let Exchange {
            status,
            stdout,
            stderr,
            commit_hook_failure,
        } = result?;
        let code = status.code().ok_or(GitProcessError::MissingExitCode)?;
        if code != 0 && !self.allow_non_zero_exit {
            return Err(exit_error(code, &stderr.bytes));
        }
        Ok(GitOutput {
            code,
            stdout: stdout.bytes,
            stderr: stderr.bytes,
            stdout_truncated: stdout.truncated,
            stderr_truncated: stderr.truncated,
            commit_hook_failure,
        })
    }
}

fn server_config_env(inherited: Option<&OsStr>) -> Vec<(String, String)> {
    let start = match inherited.map(OsStr::to_str) {
        None => 0,
        Some(Some("")) => 0,
        Some(Some(text)) => match config_count(text) {
            Some(count) => count,
            None => return Vec::new(),
        },
        Some(None) => return Vec::new(),
    };
    let mut env = Vec::with_capacity(SERVER_CONFIG.len() * 2 + 1);
    for (offset, (key, value)) in SERVER_CONFIG.iter().enumerate() {
        let index = start + offset;
        env.push((format!("GIT_CONFIG_KEY_{index}"), (*key).to_owned()));
        env.push((format!("GIT_CONFIG_VALUE_{index}"), (*value).to_owned()));
    }
    env.push((
        COUNT_KEY.to_owned(),
        (start + SERVER_CONFIG.len()).to_string(),
    ));
    env
}

fn config_count(text: &str) -> Option<usize> {
    let number = text.trim_start_matches([' ', '\t', '\r', '\n', '\x0b', '\x0c']);
    if let Some(zeros) = number.strip_prefix('-') {
        return (!zeros.is_empty() && zeros.bytes().all(|byte| byte == b'0')).then_some(0);
    }
    let digits = number.strip_prefix('+').unwrap_or(number);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn spawn_error(err: io::Error, cwd: &Path) -> GitProcessError {
    match err.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory if !cwd.is_dir() => {
            GitProcessError::MissingCwd
        }
        io::ErrorKind::NotFound => GitProcessError::NotInstalled,
        _ => GitProcessError::Spawn(err),
    }
}

struct Exchange {
    status: std::process::ExitStatus,
    stdout: Captured,
    stderr: Captured,
    commit_hook_failure: Option<CommitHookFailure>,
}

struct StreamLines<'p, 'a> {
    progress: &'p HookProgress<'a>,
    stream: s1_protocol::git_action::GitActionProgressStream,
    lines: progress::Lines,
}

impl<'p, 'a> StreamLines<'p, 'a> {
    fn new(
        progress: &'p HookProgress<'a>,
        stream: s1_protocol::git_action::GitActionProgressStream,
    ) -> Self {
        Self {
            progress,
            stream,
            lines: progress::Lines::default(),
        }
    }
}

impl Observe for StreamLines<'_, '_> {
    fn chunk(&mut self, bytes: &[u8]) {
        let (progress, stream) = (self.progress, self.stream);
        self.lines
            .write(bytes, |line| progress.output(stream, line));
    }

    fn finish(&mut self) {
        let (progress, stream) = (self.progress, self.stream);
        self.lines.finish(|line| progress.output(stream, line));
    }
}

fn exchange_error(error: ExchangeError) -> GitProcessError {
    match error {
        ExchangeError::Stdin(e) => GitProcessError::Stdin(e),
        ExchangeError::Read(e) => GitProcessError::Read(e),
    }
}

async fn exchange(
    child: &mut Child,
    input: Option<Vec<u8>>,
    limits: Limits,
    trace: Option<(TraceStream, Reporter<'_>)>,
) -> Result<Exchange, GitProcessError> {
    use s1_protocol::git_action::GitActionProgressStream::{Stderr, Stdout};

    let collected = |(status, stdout, stderr)| Exchange {
        status,
        stdout,
        stderr,
        commit_hook_failure: None,
    };
    let Some((trace, reporter)) = trace else {
        return capture::exchange(child, input, limits, &mut (), &mut ())
            .await
            .map(collected)
            .map_err(exchange_error);
    };
    let progress = HookProgress::new(reporter);
    let mut stdout = StreamLines::new(&progress, Stdout);
    let mut stderr = StreamLines::new(&progress, Stderr);
    let output = capture::exchange(child, input, limits, &mut stdout, &mut stderr);
    #[cfg(unix)]
    let result = {
        tokio::pin!(output);
        tokio::select! {
            biased;
            result = progress.read_trace(trace) => {
                if let Err(error) = result {
                    tracing::debug!(%error, "Git hook trace unavailable");
                }
                output.await
            }
            result = &mut output => result,
        }
    };
    #[cfg(not(unix))]
    let result = {
        let result = output.await;
        progress.drain_trace_file(&trace);
        result
    };
    progress.finish_open_hooks();
    result
        .map(collected)
        .map_err(exchange_error)
        .map(|mut output| {
            output.commit_hook_failure = progress.take_commit_hook_failure();
            output
        })
}

async fn terminate(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id().and_then(|id| i32::try_from(id).ok()) {
        let _ = nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(pid),
            nix::sys::signal::Signal::SIGTERM,
        );
        if tokio::time::timeout(FORCE_KILL_AFTER, child.wait())
            .await
            .is_ok()
        {
            return;
        }
    }
    let _ = child.kill().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn repository() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        GitCommand::new(dir.path())
            .args(["init", "-q", "-b", "main"])
            .run()
            .await
            .unwrap();
        dir
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).trim().to_owned()
    }

    #[test]
    fn a_command_stays_small_in_the_reads_that_wait_for_it() {
        let size = size_of_val(&GitCommand::new(Path::new(".")).run());
        assert!(size <= 1024, "{size}");
    }

    #[test]
    fn config_count_follows_git_strtoul() {
        assert_eq!(config_count("2"), Some(2));
        assert_eq!(config_count(" \t+3"), Some(3));
        assert_eq!(config_count("-0"), Some(0));
        assert_eq!(config_count("-1"), None);
        assert_eq!(config_count("2x"), None);
        assert_eq!(config_count("+"), None);
    }

    #[test]
    fn server_config_appends_after_inherited_entries() {
        let fresh = server_config_env(None);
        assert!(fresh.contains(&("GIT_CONFIG_KEY_0".into(), "safe.bareRepository".into())));
        assert!(fresh.contains(&("GIT_CONFIG_VALUE_2".into(), "0".into())));
        assert!(fresh.contains(&(COUNT_KEY.into(), "3".into())));
        let after = server_config_env(Some(OsStr::new("2")));
        assert!(after.contains(&("GIT_CONFIG_KEY_2".into(), "safe.bareRepository".into())));
        assert!(after.contains(&(COUNT_KEY.into(), "5".into())));
        assert!(server_config_env(Some(OsStr::new("bad"))).is_empty());
    }

    #[test]
    fn command_unsets_inherited_repository_selectors() {
        let command = GitCommand::new(Path::new("/"))
            .env("GIT_INDEX_FILE", "/tmp/index")
            .command();
        let envs: Vec<_> = command.as_std().get_envs().collect();
        assert!(envs.contains(&(OsStr::new("GIT_DIR"), None)));
        assert!(envs.contains(&(OsStr::new("GIT_WORK_TREE"), None)));
        assert!(envs.contains(&(OsStr::new("LANGUAGE"), Some(OsStr::new("C")))));
        assert!(envs.contains(&(OsStr::new("GIT_INDEX_FILE"), Some(OsStr::new("/tmp/index")))));
    }

    #[tokio::test]
    async fn runs_with_server_config_without_touching_user_config() {
        let repo = repository().await;
        for (key, value) in [
            ("safe.bareRepository", "explicit"),
            ("gc.auto", "0"),
            ("maintenance.auto", "false"),
        ] {
            let output = GitCommand::new(repo.path())
                .args(["config", "--get", key])
                .run()
                .await
                .unwrap();
            assert_eq!(text(&output.stdout), value);
        }
        let local = GitCommand::new(repo.path())
            .args(["config", "--local", "--get", "gc.auto"])
            .allow_non_zero_exit()
            .run()
            .await
            .unwrap();
        assert!(!local.success());
    }

    #[tokio::test]
    async fn reports_non_zero_exits_unless_allowed() {
        let repo = repository().await;
        let args = ["rev-parse", "--verify", "--quiet", "nope^{commit}"];
        let err = GitCommand::new(repo.path())
            .args(args)
            .run()
            .await
            .unwrap_err();
        assert!(matches!(err, GitProcessError::Exit { code: 1, .. }));
        let output = GitCommand::new(repo.path())
            .args(args)
            .allow_non_zero_exit()
            .run()
            .await
            .unwrap();
        assert_eq!(output.code, 1);
    }

    #[tokio::test]
    async fn passes_stdin_through() {
        let repo = repository().await;
        let output = GitCommand::new(repo.path())
            .args(["hash-object", "--stdin"])
            .stdin(b"hi\n".to_vec())
            .run()
            .await
            .unwrap();
        assert_eq!(
            text(&output.stdout),
            "45b983be36b73c0788dc9cbcb76cbb80fc7bb057"
        );
    }

    #[tokio::test]
    async fn truncates_output_at_the_limit() {
        let repo = repository().await;
        let output = GitCommand::new(repo.path())
            .args(["--version"])
            .max_output_bytes(4)
            .run()
            .await
            .unwrap();
        assert_eq!(output.stdout, b"git ");
        assert!(output.stdout_truncated);
        let marked = GitCommand::new(repo.path())
            .args(["--version"])
            .max_output_bytes(4)
            .append_truncation_marker()
            .run()
            .await
            .unwrap();
        assert_eq!(marked.stdout, b"git \n\n[truncated]");
    }

    #[tokio::test]
    async fn times_out_and_stops_git() {
        let repo = repository().await;
        let err = GitCommand::new(repo.path())
            .args(["-c", "alias.hang=!sleep 2", "hang"])
            .timeout(Duration::from_millis(100))
            .run()
            .await
            .unwrap_err();
        assert!(matches!(err, GitProcessError::Timeout(_)));
    }

    #[tokio::test]
    async fn names_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        let err = GitCommand::new(&dir.path().join("gone"))
            .args(["status"])
            .run()
            .await
            .unwrap_err();
        assert!(matches!(err, GitProcessError::MissingCwd));
    }

    #[tokio::test]
    async fn kept_records_count_against_the_output_limit_alone() {
        let input: Vec<u8> = (0..5000)
            .flat_map(|n| {
                let tag = if n % 1000 == 7 { 'k' } else { 'H' };
                format!("{tag} {n:0>60}\0").into_bytes()
            })
            .collect();
        let limits = Limits {
            bytes: 1024,
            marker: false,
            keep: Some(|record: &[u8]| record.first() == Some(&b'k')),
        };
        let captured = capture::capture(Some(input.as_slice()), limits, &mut ())
            .await
            .unwrap();
        assert!(!captured.truncated);
        let kept: Vec<&[u8]> = captured
            .bytes
            .split(|byte| *byte == 0)
            .filter(|record| !record.is_empty())
            .collect();
        assert_eq!(kept.len(), 5);
        assert!(kept.iter().all(|record| record.starts_with(b"k ")));
    }
}
