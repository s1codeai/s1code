use std::fs::{DirBuilder, File, TryLockError};
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use s1_provider::setup::{SetupChild, command};
use s1_provider::{Env, LaunchCommand};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::time::{Instant, MissedTickBehavior};

const TAIL_BYTES: usize = 10_000;
const PROBE_BYTES: u64 = 256 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const UPDATE_SAMPLE: Duration = Duration::from_secs(1);

fn working_directory(env: &Env) -> &Path {
    s1_provider::shell_env::home_from_env(env)
        .map(Path::new)
        .filter(|home| home.is_absolute() && home.is_dir())
        .unwrap_or_else(|| Path::new(if cfg!(windows) { "." } else { "/" }))
}

pub(super) async fn probe(
    program: &Path,
    args: &[&str],
    env: &Env,
    codes: &[i32],
) -> Option<String> {
    let (code, output) = probe_output(program, args, env).await?;
    codes.contains(&code).then_some(output)
}

pub(super) async fn probe_output(
    program: &Path,
    args: &[&str],
    env: &Env,
) -> Option<(i32, String)> {
    let launch = LaunchCommand {
        program: program.to_str()?.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: env.clone(),
    };
    let command = &mut command(&launch, working_directory(env));
    let mut child = SetupChild::spawn(command.stdout(Stdio::piped())).ok()?;
    let mut stdout = child.0.stdout.take()?.take(PROBE_BYTES + 1);
    let mut output = Vec::new();
    tokio::time::timeout(PROBE_TIMEOUT, async {
        stdout.read_to_end(&mut output).await.ok()?;
        if output.len() as u64 > PROBE_BYTES {
            return None;
        }
        let code = child.0.wait().await.ok()?.code()?;
        Some((code, String::from_utf8_lossy(&output).into_owned()))
    })
    .await
    .ok()
    .flatten()
}

pub(super) fn lock_file(key: &str) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
        let uid = nix::unistd::Uid::effective().as_raw();
        let directory = std::env::temp_dir().join(format!("s1code-agent-updates-{uid}"));
        if let Err(error) = DirBuilder::new().mode(0o700).create(&directory)
            && error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(error);
        }
        let metadata = directory.symlink_metadata()?;
        if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        let digest = Sha256::digest(key.as_bytes());
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
            .open(directory.join(format!("{digest:x}")))
    }
    #[cfg(not(unix))]
    {
        let directory = std::env::temp_dir().join("s1code-agent-updates");
        if let Err(error) = DirBuilder::new().create(&directory)
            && error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(error);
        }
        let metadata = directory.symlink_metadata()?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        let digest = Sha256::digest(key.as_bytes());
        let path = directory.join(format!("{digest:x}"));
        if let Ok(existing) = path.symlink_metadata()
            && existing.file_type().is_symlink()
        {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
    }
}

pub(super) async fn machine_lock(file: File) -> io::Result<File> {
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => tokio::time::sleep(UPDATE_SAMPLE).await,
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

#[derive(Default)]
struct Output {
    tail: Vec<u8>,
    partial: [Vec<u8>; 2],
    progress: Option<String>,
}

impl Output {
    fn append(&mut self, index: usize, bytes: &[u8]) {
        append_tail(&mut self.tail, bytes, TAIL_BYTES);
        for line in bytes.split_inclusive(|byte| matches!(byte, b'\n' | b'\r')) {
            append_tail(&mut self.partial[index], line, 4096);
            if line.ends_with(b"\n") || line.ends_with(b"\r") {
                let line = std::mem::take(&mut self.partial[index]);
                self.set_progress(&line);
            }
        }
    }

    fn set_progress(&mut self, line: &[u8]) {
        let line: String = String::from_utf8_lossy(line)
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        if !line.is_empty() {
            self.progress = Some(line);
        }
    }

    fn snapshot(&self) -> Option<String> {
        let output = String::from_utf8_lossy(&self.tail);
        let start = output.len().saturating_sub(TAIL_BYTES);
        let output = output[output.ceil_char_boundary(start)..].trim();
        (!output.is_empty()).then(|| output.to_owned())
    }
}

fn append_tail(buffer: &mut Vec<u8>, bytes: &[u8], max: usize) {
    let bytes = &bytes[bytes.len().saturating_sub(max)..];
    let excess = (buffer.len() + bytes.len()).saturating_sub(max);
    buffer.drain(..excess);
    buffer.extend_from_slice(bytes);
}

pub(super) async fn run(
    launch: &LaunchCommand,
    mut sample: impl FnMut(Option<String>, Option<String>),
) -> io::Result<std::process::ExitStatus> {
    let mut child = SetupChild::spawn(
        command(launch, working_directory(&launch.env))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    let mut stdout = child.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut stderr = child.0.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut out = [0; 4096];
    let mut err = [0; 4096];
    let mut out_open = true;
    let mut err_open = true;
    let mut output = Output::default();
    let mut tick = tokio::time::interval_at(Instant::now() + UPDATE_SAMPLE, UPDATE_SAMPLE);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    while out_open || err_open {
        tokio::select! {
            read = stdout.read(&mut out), if out_open => {
                let len = read?;
                out_open = len != 0;
                output.append(0, &out[..len]);
            }
            read = stderr.read(&mut err), if err_open => {
                let len = read?;
                err_open = len != 0;
                output.append(1, &err[..len]);
            }
            _ = tick.tick() => {
                sample(output.progress.take(), output.snapshot());
            }
        }
    }
    for line in std::mem::take(&mut output.partial) {
        output.set_progress(&line);
    }
    let status = child.0.wait().await?;
    sample(output.progress.take(), output.snapshot());
    Ok(status)
}
