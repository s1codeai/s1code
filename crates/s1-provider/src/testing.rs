pub mod live;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::ids::ItemId;
use serde_json::Value;
use tokio::io::{BufReader, DuplexStream, ReadHalf, WriteHalf};
#[cfg(unix)]
use tokio::{
    io::AsyncReadExt,
    net::{UnixListener, UnixStream},
};

use crate::driver::{DriverCommand, DriverEvent, DriverHandle, Prompt};
use crate::stdio::JsonLines;

pub const WAIT: Duration = Duration::from_secs(15);
const PIPE_BYTES: usize = 64 * 1024;

pub type ClientWriter = WriteHalf<DuplexStream>;
pub type ClientReader = BufReader<ReadHalf<DuplexStream>>;

pub struct AgentEnd(JsonLines<WriteHalf<DuplexStream>, BufReader<ReadHalf<DuplexStream>>>);

pub fn pipe() -> (AgentEnd, ClientWriter, ClientReader) {
    let (client, agent) = tokio::io::duplex(PIPE_BYTES);
    let (client_reader, client_writer) = tokio::io::split(client);
    let (agent_reader, agent_writer) = tokio::io::split(agent);
    let agent = JsonLines::new(agent_writer, BufReader::new(agent_reader));
    (
        AgentEnd(agent),
        client_writer,
        BufReader::new(client_reader),
    )
}

impl AgentEnd {
    pub async fn read(&mut self) -> Value {
        self.try_read().await.expect("driver closed its output")
    }

    pub async fn try_read(&mut self) -> Option<Value> {
        self.0
            .next_strict()
            .await
            .expect("driver wrote one JSON line")
    }

    pub async fn write(&mut self, value: &Value) {
        self.0.send(value).await.expect("driver still reads");
    }

    pub async fn drain(&mut self) {
        while let Ok(Some(_)) = self.0.next().await {}
    }
}

#[cfg(unix)]
pub fn install_script(dir: &Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    let current = std::fs::read_to_string(&path).ok();
    let executable =
        std::fs::metadata(&path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0);
    if current.as_deref() == Some(contents) && executable {
        return path;
    }
    let mut writer = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            r#"cat > "$1.$$" && chmod 755 "$1.$$" && mv -f "$1.$$" "$1""#,
            "install-script",
        ])
        .arg(&path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("script writer starts");
    std::io::Write::write_all(
        &mut writer.stdin.take().expect("script writer reads stdin"),
        contents.as_bytes(),
    )
    .expect("script writer accepts the script");
    let status = writer.wait().expect("script writer finishes");
    assert!(status.success(), "script writer installs {name}: {status}");
    path
}

pub async fn next(handle: &mut DriverHandle) -> DriverEvent {
    next_within(handle, WAIT).await
}

pub async fn next_within(handle: &mut DriverHandle, wait: Duration) -> DriverEvent {
    tokio::time::timeout(wait, handle.events.recv())
        .await
        .expect("driver event in time")
        .expect("driver still alive")
}

pub async fn until(
    handle: &mut DriverHandle,
    done: impl Fn(&DriverEvent) -> bool,
) -> Vec<DriverEvent> {
    until_within(handle, WAIT, done).await
}

pub async fn until_within(
    handle: &mut DriverHandle,
    wait: Duration,
    mut done: impl FnMut(&DriverEvent) -> bool,
) -> Vec<DriverEvent> {
    let mut events = Vec::new();
    loop {
        let event = next_within(handle, wait).await;
        let stop = done(&event);
        events.push(event);
        if stop {
            return events;
        }
    }
}

pub fn user_prompt(text: &str) -> Prompt {
    Prompt {
        messages: vec![ItemId::new()],
        text: text.into(),
        ..Prompt::default()
    }
}

pub fn turn_ended(event: &DriverEvent) -> bool {
    matches!(event, DriverEvent::TurnEnded { .. })
}

pub async fn ready(handle: &mut DriverHandle) -> String {
    match next(handle).await {
        DriverEvent::Ready { native_id } => native_id,
        other => panic!("expected Ready, got {other:?}"),
    }
}

pub async fn shutdown(mut handle: DriverHandle) {
    handle.send(DriverCommand::Shutdown);
    let closed = tokio::time::timeout(WAIT, async {
        while handle.events.recv().await.is_some() {}
    })
    .await;
    assert!(closed.is_ok(), "event channel closes after shutdown");
}

#[cfg(unix)]
pub struct Lifelines(UnixListener);

#[cfg(unix)]
impl Lifelines {
    pub fn bind(path: &Path) -> Self {
        Self(UnixListener::bind(path).expect("lifeline socket binds"))
    }

    pub async fn next(&self) -> Lifeline {
        let (stream, _) = tokio::time::timeout(WAIT, self.0.accept())
            .await
            .expect("process connects in time")
            .expect("lifeline socket accepts");
        Lifeline(stream)
    }
}

#[cfg(unix)]
pub struct Lifeline(UnixStream);

#[cfg(unix)]
impl Lifeline {
    pub async fn pulse(&mut self) -> bool {
        let mut byte = [0u8; 1];
        let read = tokio::time::timeout(WAIT, self.0.read(&mut byte))
            .await
            .expect("lifeline activity in time")
            .expect("lifeline stays readable");
        read > 0
    }

    pub async fn until(&mut self, done: impl Fn() -> bool) {
        while !done() {
            assert!(
                self.pulse().await,
                "process exited before the condition held"
            );
        }
    }

    pub async fn ended(mut self) {
        while self.pulse().await {}
    }
}
