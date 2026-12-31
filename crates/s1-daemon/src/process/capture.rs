use std::io;
use std::process::ExitStatus;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Child;

const TRUNCATED_MARKER: &[u8] = b"\n\n[truncated]";
const READ_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ExchangeError {
    #[error("could not write process input: {0}")]
    Stdin(io::Error),
    #[error("could not collect process output: {0}")]
    Read(io::Error),
}

#[derive(Default)]
pub(crate) struct Captured {
    pub(crate) bytes: Vec<u8>,
    pub(crate) truncated: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) bytes: usize,
    pub(crate) marker: bool,
    pub(crate) keep: Option<fn(&[u8]) -> bool>,
}

pub(crate) trait Observe {
    fn chunk(&mut self, bytes: &[u8]);
    fn finish(&mut self);
}

impl Observe for () {
    fn chunk(&mut self, _: &[u8]) {}
    fn finish(&mut self) {}
}

pub(crate) async fn exchange(
    child: &mut Child,
    input: Option<Vec<u8>>,
    limits: Limits,
    stdout: &mut impl Observe,
    stderr: &mut impl Observe,
) -> Result<(ExitStatus, Captured, Captured), ExchangeError> {
    let stdin = child.stdin.take();
    let write = async move {
        if let (Some(mut pipe), Some(bytes)) = (stdin, input) {
            pipe.write_all(&bytes).await?;
            pipe.shutdown().await?;
        }
        Ok::<(), io::Error>(())
    };
    let (written, stdout, stderr) = tokio::join!(
        write,
        capture(child.stdout.take(), limits, stdout),
        capture(
            child.stderr.take(),
            Limits {
                keep: None,
                ..limits
            },
            stderr,
        ),
    );
    written.map_err(ExchangeError::Stdin)?;
    let stdout = stdout.map_err(ExchangeError::Read)?;
    let stderr = stderr.map_err(ExchangeError::Read)?;
    let status = child.wait().await.map_err(ExchangeError::Read)?;
    Ok((status, stdout, stderr))
}

impl Captured {
    fn push(&mut self, bytes: &[u8], limit: usize) {
        let room = limit.saturating_sub(self.bytes.len());
        if bytes.len() > room {
            self.truncated = true;
        }
        self.bytes
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
    }
}

pub(crate) async fn capture(
    stream: Option<impl AsyncRead + Unpin>,
    limits: Limits,
    observer: &mut impl Observe,
) -> io::Result<Captured> {
    let Some(mut stream) = stream else {
        return Ok(Captured::default());
    };
    let mut captured = Captured::default();
    let mut record = Vec::new();
    let mut chunk = vec![0; READ_CHUNK_BYTES];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        observer.chunk(&chunk[..read]);
        let Some(keep) = limits.keep else {
            captured.push(&chunk[..read], limits.bytes);
            continue;
        };
        for piece in chunk[..read].split_inclusive(|byte| *byte == 0) {
            record.extend_from_slice(piece);
            if record.last() == Some(&0) {
                if keep(&record[..record.len() - 1]) {
                    captured.push(&record, limits.bytes);
                }
                record.clear();
            }
        }
    }
    observer.finish();
    if let Some(keep) = limits.keep
        && !record.is_empty()
        && keep(&record)
    {
        captured.push(&record, limits.bytes);
    }
    if captured.truncated && limits.marker {
        captured.bytes.extend_from_slice(TRUNCATED_MARKER);
    }
    Ok(captured)
}
