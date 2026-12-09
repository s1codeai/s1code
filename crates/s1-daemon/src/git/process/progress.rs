use std::borrow::Cow;
use std::io;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

#[cfg(unix)]
use command_fds::{CommandFdExt, FdMapping};
use regex::Regex;
use s1_protocol::git_action::{GitActionProgressKind, GitActionProgressStream};
use serde::Deserialize;
#[cfg(unix)]
use tokio::io::AsyncReadExt;
#[cfg(unix)]
use tokio::net::unix::pipe::{self, Receiver};
use tokio::process::Command;

use crate::sync::LockExt;

use super::CommitHookFailure;

#[cfg(unix)]
const TRACE_FD: i32 = 3;
const MAX_RECORD_BYTES: usize = 64 * 1024;
const MAX_OUTPUT_CHARS: usize = 1_024;

pub(in crate::git) type Reporter<'a> = &'a (dyn Fn(GitActionProgressKind) + Send + Sync);

#[cfg(unix)]
pub(super) struct TraceStream(Receiver);

#[cfg(not(unix))]
pub(super) struct TraceStream {
    path: tempfile::TempPath,
}

pub(super) fn trace_pipe(command: &mut Command) -> io::Result<TraceStream> {
    #[cfg(unix)]
    {
        let (sender, receiver) = pipe::pipe()?;
        command.env("GIT_TRACE2_EVENT", TRACE_FD.to_string());
        command
            .fd_mappings(vec![FdMapping {
                parent_fd: sender.into_blocking_fd()?,
                child_fd: TRACE_FD,
            }])
            .map_err(io::Error::other)?;
        Ok(TraceStream(receiver))
    }
    #[cfg(not(unix))]
    {
        let path = tempfile::Builder::new()
            .prefix("s1-git-trace-")
            .tempfile()?
            .into_temp_path();
        command.env("GIT_TRACE2_EVENT", path.as_os_str());
        Ok(TraceStream { path })
    }
}

static REDACTIONS: LazyLock<[(Regex, &'static str); 5]> = LazyLock::new(|| {
    [
        (
            r#"(?i)(['"])([a-z][a-z0-9+.-]*://[^\s?]*)\?[^\r\n]*['"]"#,
            "$1$2$1",
        ),
        (r"(?i)\b([a-z][a-z0-9+.-]*://[^\s?]*)\?[^\s]*", "$1"),
        (r"(?i)\b([a-z][a-z0-9+.-]*://)[^\s/?#]+@", "$1"),
        (
            r"(?i)\b(authorization:\s*(?:basic|bearer)\s+)[^\s]+",
            "${1}[redacted]",
        ),
        (
            r"\b(?:gh[pousr]_[A-Za-z0-9]+|github_pat_[A-Za-z0-9_]+)\b",
            "[redacted]",
        ),
    ]
    .map(|(pattern, replacement)| {
        let regex = match Regex::new(pattern) {
            Ok(regex) => regex,
            Err(error) => unreachable!("invalid static redaction pattern: {error}"),
        };
        (regex, replacement)
    })
});

fn redact(text: &str) -> String {
    let mut text = Cow::Borrowed(text);
    for (pattern, replacement) in REDACTIONS.iter() {
        if let Cow::Owned(redacted) = pattern.replace_all(&text, *replacement) {
            text = Cow::Owned(redacted);
        }
    }
    text.into_owned()
}

pub(super) fn public_output(bytes: &[u8], truncated: bool) -> String {
    let bytes = if truncated {
        let end = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |i| i + 1);
        &bytes[..end]
    } else {
        bytes
    };
    let mut output = redact(&String::from_utf8_lossy(bytes));
    if truncated {
        output.push_str("\n[truncated]");
    }
    output
}

#[derive(Default)]
pub(super) struct Lines {
    pending: Vec<u8>,
    discard: bool,
}

impl Lines {
    pub(super) fn write(&mut self, bytes: &[u8], mut emit: impl FnMut(&[u8])) {
        for part in bytes.split_inclusive(|byte| matches!(byte, b'\n' | b'\r')) {
            let end = part
                .last()
                .is_some_and(|byte| matches!(byte, b'\n' | b'\r'));
            let body = &part[..part.len() - usize::from(end)];
            if self.pending.len().saturating_add(body.len()) > MAX_RECORD_BYTES {
                self.discard = true;
            }
            if !self.discard {
                self.pending.extend_from_slice(body);
            }
            if end {
                self.finish(&mut emit);
            }
        }
    }

    pub(super) fn finish(&mut self, mut emit: impl FnMut(&[u8])) {
        if !self.discard && !self.pending.is_empty() {
            emit(&self.pending);
        }
        self.pending.clear();
        self.discard = false;
    }
}

#[derive(Deserialize)]
struct TraceRecord {
    event: String,
    sid: String,
    child_id: Option<u64>,
    child_class: Option<String>,
    hook_name: Option<String>,
    code: Option<i32>,
}

struct Hook {
    sid: String,
    child_id: u64,
    name: String,
    started: Instant,
}

pub(super) struct HookProgress<'a> {
    report: Reporter<'a>,
    hooks: Mutex<Vec<Hook>>,
    root_sid: Mutex<Option<String>>,
    commit_hook_failure: Mutex<Option<CommitHookFailure>>,
}

impl<'a> HookProgress<'a> {
    pub(super) fn new(report: Reporter<'a>) -> Self {
        Self {
            report,
            hooks: Mutex::default(),
            root_sid: Mutex::default(),
            commit_hook_failure: Mutex::default(),
        }
    }

    #[cfg(unix)]
    pub(super) async fn read_trace(&self, mut stream: TraceStream) -> io::Result<()> {
        let mut lines = Lines::default();
        let mut bytes = vec![0; 8192];
        loop {
            let read = stream.0.read(&mut bytes).await?;
            if read == 0 {
                lines.finish(|line| self.trace(line));
                return Ok(());
            }
            lines.write(&bytes[..read], |line| self.trace(line));
        }
    }

    #[cfg(not(unix))]
    pub(super) fn drain_trace_file(&self, stream: &TraceStream) {
        if let Ok(bytes) = std::fs::read(&stream.path) {
            let mut lines = Lines::default();
            lines.write(&bytes, |line| self.trace(line));
            lines.finish(|line| self.trace(line));
        }
    }

    fn trace(&self, line: &[u8]) {
        let Ok(record) = serde_json::from_slice::<TraceRecord>(line) else {
            return;
        };
        if record.event == "version" {
            self.root_sid.locked().get_or_insert(record.sid);
            return;
        }
        let Some(child_id) = record.child_id else {
            return;
        };
        if record.event == "child_start"
            && record.child_class.as_deref() == Some("hook")
            && let Some(name) = record.hook_name.filter(|name| !name.is_empty())
        {
            let name: String = redact(&name).chars().take(MAX_OUTPUT_CHARS).collect();
            (self.report)(GitActionProgressKind::HookStarted {
                hook_name: name.clone(),
            });
            self.hooks.locked().push(Hook {
                sid: record.sid,
                child_id,
                name,
                started: Instant::now(),
            });
        } else if record.event == "child_exit" {
            let mut hooks = self.hooks.locked();
            if let Some(index) = hooks
                .iter()
                .position(|hook| hook.child_id == child_id && hook.sid == record.sid)
            {
                let hook = hooks.remove(index);
                if let Some(exit_code) = record.code.filter(|code| *code != 0)
                    && self.root_sid.locked().as_deref() == Some(hook.sid.as_str())
                    && matches!(
                        hook.name.as_str(),
                        "pre-commit" | "prepare-commit-msg" | "commit-msg"
                    )
                {
                    *self.commit_hook_failure.locked() = Some(CommitHookFailure {
                        name: hook.name.clone(),
                        exit_code,
                    });
                }
                self.finish(hook, record.code);
            }
        }
    }

    fn finish(&self, hook: Hook, exit_code: Option<i32>) {
        (self.report)(GitActionProgressKind::HookFinished {
            hook_name: hook.name,
            exit_code,
            duration_ms: u64::try_from(hook.started.elapsed().as_millis()).ok(),
        });
    }

    pub(super) fn finish_open_hooks(&self) {
        for hook in self.hooks.locked().drain(..) {
            self.finish(hook, None);
        }
    }

    pub(super) fn take_commit_hook_failure(&self) -> Option<CommitHookFailure> {
        self.commit_hook_failure.locked().take()
    }

    pub(super) fn output(&self, stream: GitActionProgressStream, line: &[u8]) {
        let raw = String::from_utf8_lossy(line);
        let text: String = redact(raw.trim()).chars().take(MAX_OUTPUT_CHARS).collect();
        if text.is_empty() {
            return;
        }
        let hook_name = self.hooks.locked().last().map(|hook| hook.name.clone());
        (self.report)(GitActionProgressKind::HookOutput {
            hook_name,
            stream,
            text,
        });
    }
}
