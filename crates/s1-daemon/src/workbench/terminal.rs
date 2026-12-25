use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::rpc::StreamPacket;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use s1_protocol::RpcError;
use s1_protocol::ids::{TerminalId, ThreadId};
use s1_protocol::rpc::EventFrame;
use s1_protocol::terminal::{
    CONPTY_CURSOR_QUERY, TerminalAttachment, TerminalEvent, TerminalSummary,
};
use s1_provider::shell_env::Env;
use tokio::sync::{broadcast, mpsc};

use crate::sync::LockExt;

pub const REPLAY_BYTES: usize = 512 * 1024;
const READ_CHUNK: usize = 16 * 1024;
const LIVE_CAPACITY: usize = 1024;
const DRAIN_GRACE: Duration = Duration::from_millis(500);
#[cfg(unix)]
const FALLBACK_SHELL: &str = "/bin/zsh";

#[derive(Debug, Default)]
pub struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    pub fn push(&mut self, bytes: &[u8]) -> String {
        let mut input = std::mem::take(&mut self.pending);
        input.extend_from_slice(bytes);
        let mut out = String::with_capacity(input.len());
        let mut rest = input.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(text) => {
                    out.push_str(text);
                    break;
                }
                Err(err) => {
                    let (valid, after) = rest.split_at(err.valid_up_to());
                    out.push_str(std::str::from_utf8(valid).unwrap_or_default());
                    match err.error_len() {
                        Some(len) => {
                            out.push(char::REPLACEMENT_CHARACTER);
                            rest = &after[len..];
                        }
                        None => {
                            self.pending = after.to_vec();
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    pub fn finish(&mut self) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        self.pending.clear();
        char::REPLACEMENT_CHARACTER.to_string()
    }
}

#[derive(Debug)]
pub struct Ring {
    bytes: VecDeque<u8>,
    start: u64,
    capacity: usize,
}

impl Ring {
    pub fn new(capacity: usize) -> Self {
        Self {
            bytes: VecDeque::new(),
            start: 0,
            capacity,
        }
    }

    pub fn start(&self) -> u64 {
        self.start
    }

    pub fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }

    pub fn push(&mut self, text: &str) -> u64 {
        self.bytes.extend(text.as_bytes());
        if self.bytes.len() > self.capacity {
            let mut drop = self.bytes.len() - self.capacity;
            while self.bytes.get(drop).is_some_and(|b| is_continuation(*b)) {
                drop += 1;
            }
            self.bytes.drain(..drop);
            self.start += drop as u64;
        }
        self.end()
    }

    pub fn since(&self, after: Option<u64>) -> (u64, String, bool) {
        let offset = after
            .filter(|after| (self.start..=self.end()).contains(after))
            .map(|after| (after - self.start) as usize)
            .filter(|at| self.bytes.get(*at).is_none_or(|b| !is_continuation(*b)));
        let (from, reset) = match offset {
            Some(at) => (at, false),
            None => (0, true),
        };
        let tail: Vec<u8> = self.bytes.range(from..).copied().collect();
        (
            self.start + from as u64,
            String::from_utf8_lossy(&tail).into_owned(),
            reset,
        )
    }
}

fn is_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

#[derive(Clone, Debug)]
pub enum Chunk {
    Data { end: u64, data: Arc<str> },
    Exit(i32),
}

struct Output {
    ring: Ring,
    exited: Option<i32>,
    live: broadcast::Sender<Chunk>,
}

type SharedOutput = Arc<Mutex<Output>>;
type Input = Mutex<Box<dyn Write + Send>>;

impl Output {
    fn append(&mut self, text: &str) {
        let end = self.ring.push(text);
        let _ = self.live.send(Chunk::Data {
            end,
            data: Arc::from(text),
        });
    }

    fn exit(&mut self, code: i32) {
        self.exited = Some(code);
        let _ = self.live.send(Chunk::Exit(code));
    }
}

fn append(output: &Mutex<Output>, text: &str) {
    if text.is_empty() {
        return;
    }
    output.locked().append(text);
}

pub struct Terminal {
    id: TerminalId,
    thread_id: ThreadId,
    cwd: String,
    shell_pid: Option<u32>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    viewers: Mutex<HashMap<uuid::Uuid, Option<(u16, u16)>>>,
    writer: Arc<Input>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    output: SharedOutput,
}

pub(crate) struct Viewer {
    id: uuid::Uuid,
    attached: HashMap<TerminalId, std::sync::Weak<Terminal>>,
}

impl Default for Viewer {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            attached: HashMap::new(),
        }
    }
}

impl Viewer {
    pub(crate) fn id(&self) -> uuid::Uuid {
        self.id
    }

    fn attach(&mut self, terminal: &Arc<Terminal>) {
        self.attached.retain(|_, t| t.strong_count() > 0);
        self.attached
            .insert(terminal.id.clone(), Arc::downgrade(terminal));
        terminal.viewers.locked().entry(self.id).or_default();
    }

    pub(crate) fn detach(&mut self, id: &TerminalId) {
        if let Some(terminal) = self.attached.remove(id).and_then(|t| t.upgrade()) {
            terminal.leave(self.id);
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        for terminal in self.attached.values().filter_map(std::sync::Weak::upgrade) {
            terminal.leave(self.id);
        }
    }
}

fn shared_size(viewers: &HashMap<uuid::Uuid, Option<(u16, u16)>>) -> Option<(u16, u16)> {
    viewers
        .values()
        .flatten()
        .copied()
        .reduce(|(x, y), (cols, rows)| (x.min(cols), y.min(rows)))
}

impl Terminal {
    fn leave(&self, id: uuid::Uuid) {
        let mut viewers = self.viewers.locked();
        let previous = shared_size(&viewers);
        viewers.remove(&id);
        if let Some(size) = shared_size(&viewers)
            && Some(size) != previous
            && let Err(error) = self.apply_size(size)
        {
            tracing::warn!(terminal=?self.id, ?error, "could not restore the shared terminal size");
        }
    }

    fn apply_size(&self, (cols, rows): (u16, u16)) -> Result<(), RpcError> {
        self.master
            .locked()
            .resize(PtySize {
                cols,
                rows,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(RpcError::internal)
    }

    fn summary(&self, process: Option<String>) -> TerminalSummary {
        TerminalSummary {
            terminal_id: self.id.clone(),
            thread_id: self.thread_id.clone(),
            cwd: self.cwd.clone(),
            process,
            exited: self.output.locked().exited,
        }
    }

    #[cfg(unix)]
    fn foreground_leader(&self) -> Option<i32> {
        if self.output.locked().exited.is_some() {
            return None;
        }
        let leader = self.master.locked().process_group_leader()?;
        self.shell_pid
            .is_none_or(|pid| i64::from(pid) != i64::from(leader))
            .then_some(leader)
    }

    fn foreground(&self) -> Option<String> {
        #[cfg(unix)]
        {
            process_name(self.foreground_leader()?)
        }
        #[cfg(not(unix))]
        {
            let _ = (&self.master, &self.shell_pid);
            None
        }
    }

    fn occupied(&self) -> bool {
        #[cfg(unix)]
        {
            self.foreground_leader().is_some()
        }
        #[cfg(not(unix))]
        {
            self.output.locked().exited.is_none()
        }
    }

    fn kill(&self) {
        if self.output.locked().exited.is_some() {
            return;
        }
        #[cfg(unix)]
        if let Some(leader) = self.foreground_leader() {
            let _ = nix::sys::signal::killpg(
                nix::unistd::Pid::from_raw(leader),
                nix::sys::signal::Signal::SIGHUP,
            );
        }
        let _ = self.killer.locked().kill();
    }
}

#[cfg(unix)]
fn process_name(pid: i32) -> Option<String> {
    let raw = std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .or_else(|| {
            std::process::Command::new("ps")
                .args(["-o", "comm=", "-p", &pid.to_string()])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        })?;
    let name = raw.trim();
    let name = name.rsplit('/').next().unwrap_or(name);
    let name = name.trim_start_matches('-');
    (!name.is_empty()).then(|| name.to_owned())
}

fn default_shell_command(env: &Env) -> CommandBuilder {
    #[cfg(windows)]
    {
        use s1_provider::shell_env::resolve_executable;

        if let Some(pwsh) = resolve_executable("pwsh.exe", env)
            .or_else(|| resolve_executable("powershell.exe", env))
        {
            return CommandBuilder::new(pwsh);
        }
        let comspec = env
            .get("COMSPEC")
            .cloned()
            .or_else(|| std::env::var("COMSPEC").ok())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| r"C:\Windows\System32\cmd.exe".to_owned());
        CommandBuilder::new(comspec)
    }
    #[cfg(unix)]
    {
        let shell = env
            .get("SHELL")
            .map(String::as_str)
            .filter(|shell| !shell.trim().is_empty());
        if let Some(shell) = shell.or_else(|| {
            Path::new(FALLBACK_SHELL)
                .is_file()
                .then_some(FALLBACK_SHELL)
        }) && Path::new(shell)
            .file_name()
            .is_some_and(|name| name == "zsh")
        {
            let mut command = CommandBuilder::new(shell);
            command.args(["-l", "-o", "nopromptsp"]);
            return command;
        }
        CommandBuilder::new_default_prog()
    }
}

#[derive(Default)]
pub struct Terminals {
    sessions: Mutex<HashMap<TerminalId, Arc<Terminal>>>,
}

impl Terminals {
    pub fn open(
        &self,
        thread_id: ThreadId,
        cwd: &Path,
        env: &Env,
        cols: u16,
        rows: u16,
    ) -> Result<TerminalSummary, RpcError> {
        let command = default_shell_command(env);
        self.open_pty(thread_id, cwd, env, (cols, rows), command)
    }

    pub fn open_login(
        &self,
        cwd: &Path,
        launch: &s1_provider::LaunchCommand,
        cols: u16,
        rows: u16,
    ) -> Result<TerminalSummary, RpcError> {
        #[cfg(windows)]
        let command = {
            let resolved = s1_provider::shell_env::resolve_executable(&launch.program, &launch.env)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_else(|| launch.program.clone());
            let lower = resolved.to_ascii_lowercase();
            if lower.ends_with(".cmd") || lower.ends_with(".bat") {
                let comspec = launch
                    .env
                    .get("COMSPEC")
                    .cloned()
                    .or_else(|| std::env::var("COMSPEC").ok())
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or_else(|| r"C:\Windows\System32\cmd.exe".to_owned());
                let mut command = CommandBuilder::new(comspec);
                command.arg("/C");
                command.arg(&resolved);
                command.args(&launch.args);
                command
            } else {
                let mut command = CommandBuilder::new(&resolved);
                command.args(&launch.args);
                command
            }
        };
        #[cfg(not(windows))]
        let command = {
            let mut command = CommandBuilder::new(&launch.program);
            command.args(&launch.args);
            command
        };
        self.open_pty(ThreadId::new(), cwd, &launch.env, (cols, rows), command)
    }

    fn open_pty(
        &self,
        thread_id: ThreadId,
        cwd: &Path,
        env: &Env,
        (cols, rows): (u16, u16),
        mut command: CommandBuilder,
    ) -> Result<TerminalSummary, RpcError> {
        let size = PtySize {
            rows: rows.max(1),
            cols: cols.max(1),
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = native_pty_system()
            .openpty(size)
            .map_err(RpcError::internal)?;
        command.env_clear();
        for (key, value) in env {
            command.env(key, value);
        }
        #[cfg(windows)]
        for key in ["SYSTEMROOT", "WINDIR", "COMSPEC"] {
            if !env
                .keys()
                .any(|existing| existing.eq_ignore_ascii_case(key))
                && let Some(value) = std::env::var_os(key)
            {
                command.env(key, value);
            }
        }
        #[cfg(unix)]
        if env.get("SHELL").is_none_or(|shell| shell.trim().is_empty()) {
            command.env("SHELL", FALLBACK_SHELL);
        }
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.cwd(cwd);
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(RpcError::internal)?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader().map_err(RpcError::internal)?;
        let writer = Arc::new(Mutex::new(
            pair.master.take_writer().map_err(RpcError::internal)?,
        ));
        let dsr_writer = cfg!(windows).then(|| Arc::downgrade(&writer));
        let output = Arc::new(Mutex::new(Output {
            ring: Ring::new(REPLAY_BYTES),
            exited: None,
            live: broadcast::channel(LIVE_CAPACITY).0,
        }));
        let session = Arc::new(Terminal {
            id: TerminalId::new(),
            thread_id,
            cwd: cwd.display().to_string(),
            shell_pid: child.process_id(),
            master: Mutex::new(pair.master),
            viewers: Mutex::default(),
            writer,
            killer: Mutex::new(child.clone_killer()),
            output: output.clone(),
        });
        let (drained_tx, drained_rx) = std::sync::mpsc::channel::<()>();
        let reading = output.clone();
        std::thread::Builder::new()
            .name("s1-terminal-read".into())
            .spawn(move || pump(reader, &reading, drained_tx, dsr_writer))
            .map_err(RpcError::internal)?;
        let waiting = output;
        std::thread::Builder::new()
            .name("s1-terminal-wait".into())
            .spawn(move || {
                let code = child
                    .wait()
                    .map(|status| i32::try_from(status.exit_code()).unwrap_or(i32::MAX))
                    .unwrap_or(-1);
                let _ = drained_rx.recv_timeout(DRAIN_GRACE);
                waiting.locked().exit(code);
            })
            .map_err(RpcError::internal)?;
        let summary = session.summary(None);
        self.sessions.locked().insert(session.id.clone(), session);
        Ok(summary)
    }

    fn get(&self, id: &TerminalId) -> Result<Arc<Terminal>, RpcError> {
        self.sessions
            .locked()
            .get(id)
            .cloned()
            .ok_or_else(|| RpcError::not_found("terminal", id))
    }

    pub(crate) fn occupied(&self) -> bool {
        self.sessions.locked().values().any(|s| s.occupied())
    }

    pub fn list(&self, thread_id: &ThreadId) -> Vec<TerminalSummary> {
        let mut sessions: Vec<Arc<Terminal>> = self
            .sessions
            .locked()
            .values()
            .filter(|s| &s.thread_id == thread_id)
            .cloned()
            .collect();
        sessions.sort_by(|a, b| a.id.cmp(&b.id));
        sessions.iter().map(|s| s.summary(s.foreground())).collect()
    }

    pub fn write(&self, id: &TerminalId, data: &str) -> Result<(), RpcError> {
        let session = self.get(id)?;
        if session.output.locked().exited.is_some() {
            return Err(RpcError::invalid_params("terminal exited"));
        }
        let mut writer = session.writer.locked();
        writer
            .write_all(data.as_bytes())
            .and_then(|()| writer.flush())
            .map_err(RpcError::internal)
    }

    pub fn resize(&self, id: &TerminalId, cols: u16, rows: u16) -> Result<(), RpcError> {
        let session = self.get(id)?;
        if session.output.locked().exited.is_some() {
            return Ok(());
        }
        let size = (cols.max(1), rows.max(1));
        let mut viewers = session.viewers.locked();
        let before = shared_size(&viewers);
        let viewer = crate::rpc::server::TERMINAL_VIEWER.try_with(|id| *id).ok();
        let Some(entry) = viewer.and_then(|id| viewers.get_mut(&id)) else {
            return if before.is_none() {
                session.apply_size(size)
            } else {
                Ok(())
            };
        };
        let old = entry.replace(size);
        let next = shared_size(&viewers);
        if next != before
            && let Err(error) = session.apply_size(next.unwrap_or(size))
        {
            if let Some(id) = viewer {
                viewers.insert(id, old);
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn size(&self, id: &TerminalId) -> Result<(u16, u16), RpcError> {
        let session = self.get(id)?;
        let size = session
            .master
            .locked()
            .get_size()
            .map_err(RpcError::internal)?;
        Ok((size.cols, size.rows))
    }

    pub fn close(&self, id: &TerminalId) -> Result<(), RpcError> {
        let session = self
            .sessions
            .locked()
            .remove(id)
            .ok_or_else(|| RpcError::not_found("terminal", id))?;
        session.kill();
        Ok(())
    }

    pub fn close_thread(&self, thread_id: &ThreadId) {
        let removed: Vec<Arc<Terminal>> = {
            let mut sessions = self.sessions.locked();
            let ids: Vec<TerminalId> = sessions
                .values()
                .filter(|s| &s.thread_id == thread_id)
                .map(|s| s.id.clone())
                .collect();
            ids.iter().filter_map(|id| sessions.remove(id)).collect()
        };
        for session in removed {
            session.kill();
        }
    }

    pub fn close_all(&self) {
        let removed: Vec<Arc<Terminal>> = self.sessions.locked().drain().map(|(_, s)| s).collect();
        for session in removed {
            session.kill();
        }
    }

    pub(crate) fn attach(
        &self,
        id: &TerminalId,
        after: Option<u64>,
        out: mpsc::Sender<StreamPacket>,
        viewer: &mut Viewer,
    ) -> Result<(TerminalAttachment, impl Future<Output = ()> + Send + use<>), RpcError> {
        let session = self.get(id)?;
        viewer.attach(&session);
        let process = session.foreground();
        let (attachment, live, exited) = {
            let output = session.output.locked();
            let live = output.live.subscribe();
            let (start, data, reset) = output.ring.since(after);
            let attachment = TerminalAttachment {
                terminal: TerminalSummary {
                    terminal_id: session.id.clone(),
                    thread_id: session.thread_id.clone(),
                    cwd: session.cwd.clone(),
                    process,
                    exited: output.exited,
                },
                start,
                data,
                reset,
            };
            (attachment, live, output.exited)
        };
        let cursor = attachment.end();
        let output = session.output.clone();
        let id = id.clone();
        let task = async move {
            if exited.is_none() {
                forward(output, id, live, cursor, out).await;
            }
        };
        Ok((attachment, task))
    }
}

fn conpty_start(
    reader: &mut dyn Read,
    writer: std::sync::Weak<Input>,
    decoder: &mut Utf8Stream,
) -> String {
    let mut prefix = [0; CONPTY_CURSOR_QUERY.len()];
    for (i, expected) in CONPTY_CURSOR_QUERY.bytes().enumerate() {
        if let Err(error) = reader.read_exact(&mut prefix[i..=i]) {
            if error.kind() != std::io::ErrorKind::UnexpectedEof {
                tracing::debug!(%error, "could not read ConPTY startup");
            }
            return decoder.push(&prefix[..i]);
        }
        if prefix[i] != expected {
            return decoder.push(&prefix[..=i]);
        }
    }
    let Some(writer) = writer.upgrade() else {
        return String::new();
    };
    let mut input = writer.locked();
    if let Err(error) = input.write_all(b"\x1b[1;1R").and_then(|()| input.flush()) {
        tracing::warn!(%error, "could not report the initial ConPTY cursor");
        return decoder.push(&prefix);
    }
    String::new()
}

fn pump(
    mut reader: Box<dyn Read + Send>,
    output: &Mutex<Output>,
    drained: std::sync::mpsc::Sender<()>,
    dsr_writer: Option<std::sync::Weak<Input>>,
) {
    let mut decoder = Utf8Stream::default();
    if let Some(writer) = dsr_writer {
        append(output, &conpty_start(reader.as_mut(), writer, &mut decoder));
    }
    let mut buf = vec![0u8; READ_CHUNK];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => append(output, &decoder.push(&buf[..n])),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    append(output, &decoder.finish());
    let _ = drained.send(());
}

async fn forward(
    output: SharedOutput,
    id: TerminalId,
    mut live: broadcast::Receiver<Chunk>,
    mut cursor: u64,
    out: mpsc::Sender<StreamPacket>,
) {
    let send = async |seq: u64, event: TerminalEvent| {
        out.send(StreamPacket::Event(EventFrame::terminal(
            id.clone(),
            seq,
            &event,
        )))
        .await
        .is_ok()
    };
    loop {
        match live.recv().await {
            Ok(Chunk::Data { end, data }) => {
                if end > cursor {
                    cursor = end;
                    if !send(
                        end,
                        TerminalEvent::Output {
                            data: data.to_string(),
                        },
                    )
                    .await
                    {
                        return;
                    }
                }
            }
            Ok(Chunk::Exit(code)) => {
                send(cursor, TerminalEvent::Exited { code }).await;
                return;
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                let (data, end, exited) = {
                    let current = output.locked();
                    let (_, data, _) = current.ring.since(Some(cursor));
                    (data, current.ring.end(), current.exited)
                };
                if end > cursor {
                    cursor = end;
                    if !send(end, TerminalEvent::Output { data }).await {
                        return;
                    }
                }
                if let Some(code) = exited {
                    send(cursor, TerminalEvent::Exited { code }).await;
                    return;
                }
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conpty_gets_one_startup_reply_and_viewers_never_replay_the_answered_query() {
        #[derive(Clone, Default)]
        struct Capture(Arc<Mutex<Vec<u8>>>);
        impl Write for Capture {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.locked().write(bytes)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let run = |first: &'static [u8], next: &'static [u8], windows: bool| {
            let reply = Capture::default();
            let writer: Arc<Input> = Arc::new(Mutex::new(Box::new(reply.clone())));
            let reader = Box::new(first.chain(next));
            let output = Mutex::new(Output {
                ring: Ring::new(1024),
                exited: None,
                live: broadcast::channel(8).0,
            });
            let (drained, _) = std::sync::mpsc::channel();
            pump(
                reader,
                &output,
                drained,
                windows.then(|| Arc::downgrade(&writer)),
            );
            let data = output.locked().ring.since(None).1;
            let sent = reply.0.locked().clone();
            (data, sent)
        };
        let expected = ("hello\x1b[6n".into(), b"\x1b[1;1R".to_vec());
        let packet = b"\x1b[6nhello\x1b[6n";
        for split in 0..=packet.len() {
            assert_eq!(
                run(&packet[..split], &packet[split..], true),
                expected,
                "split {split}"
            );
        }
        assert_eq!(run(b"\x1b[6", b"", true), ("\x1b[6".into(), vec![]));
        assert_eq!(
            run(b"\x1b[", b"mhello\x1b[6n", true),
            ("\x1b[mhello\x1b[6n".into(), vec![])
        );
        assert_eq!(
            run(b"\x1b[6n", b"hello", false),
            ("\x1b[6nhello".into(), vec![])
        );
    }

    #[cfg(unix)]
    #[test]
    fn zsh_login_disables_the_partial_line_marker_only_for_zsh() {
        for shell in ["/bin/zsh", "/opt/homebrew/bin/zsh", "zsh"] {
            let command = default_shell_command(&Env::from([("SHELL".into(), shell.into())]));
            assert_eq!(command.get_argv(), &[shell, "-l", "-o", "nopromptsp"]);
        }
        for shell in ["/bin/bash", "/bin/fish", "/tmp/other-zsh"] {
            let command = default_shell_command(&Env::from([("SHELL".into(), shell.into())]));
            assert!(command.is_default_prog());
        }
    }

    #[test]
    fn utf8_stream_keeps_split_sequences_whole() {
        let text = "a→é😀z";
        let bytes = text.as_bytes();
        for split in 0..=bytes.len() {
            let mut stream = Utf8Stream::default();
            let mut out = stream.push(&bytes[..split]);
            out.push_str(&stream.push(&bytes[split..]));
            assert_eq!(out, text, "split at {split}");
        }
        let mut stream = Utf8Stream::default();
        let mut out = String::new();
        for byte in bytes {
            out.push_str(&stream.push(std::slice::from_ref(byte)));
        }
        assert_eq!(out, text);
        assert!(stream.finish().is_empty());
    }

    #[test]
    fn utf8_stream_replaces_invalid_bytes() {
        let mut stream = Utf8Stream::default();
        assert_eq!(stream.push(b"a\xffb"), "a\u{fffd}b");
        assert_eq!(stream.push(b"c\xe2\x86"), "c");
        assert_eq!(stream.finish(), "\u{fffd}");
    }

    #[test]
    fn ring_keeps_the_newest_bytes_on_char_boundaries() {
        let mut ring = Ring::new(8);
        assert_eq!(ring.push("abcd"), 4);
        assert_eq!(ring.push("éé"), 8);
        assert_eq!(ring.since(None), (0, "abcdéé".into(), true));
        assert_eq!(ring.push("x"), 9);
        assert_eq!(ring.start(), 1);
        assert_eq!(ring.push("😀"), 13);
        let (start, data, reset) = ring.since(None);
        assert!(reset);
        assert_eq!(start, ring.start());
        assert_eq!(data, "éx😀");
        assert_eq!(start + data.len() as u64, ring.end());
    }

    #[test]
    fn ring_replays_after_a_cursor_or_resets() {
        let mut ring = Ring::new(16);
        ring.push("hello ");
        ring.push("wörld");
        assert_eq!(ring.since(Some(6)), (6, "wörld".into(), false));
        assert_eq!(
            ring.since(Some(ring.end())),
            (ring.end(), String::new(), false)
        );
        assert!(ring.since(Some(8)).2);
        assert!(ring.since(Some(99)).2);
        ring.push("0123456789");
        assert!(ring.start() > 0);
        let (start, _, reset) = ring.since(Some(0));
        assert!(reset);
        assert_eq!(start, ring.start());
    }
}
