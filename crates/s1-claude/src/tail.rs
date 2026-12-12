use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_provider::Env;
use s1_provider::output::Utf8Carry;
use tokio::sync::oneshot;

pub const POLL: Duration = Duration::from_millis(250);
const MAX_LOCATE_ATTEMPTS: usize = 40;
const MAX_READ_BYTES: u64 = 256 * 1024;

#[cfg(unix)]
pub fn task_output_root(env: &Env, cwd: &Path) -> PathBuf {
    let uid = nix::unistd::getuid().as_raw();
    let fallback = if cfg!(target_os = "macos") {
        "/tmp".to_owned()
    } else {
        ["TMPDIR", "TMP", "TEMP"]
            .iter()
            .find_map(|k| env.get(*k).filter(|v| !v.is_empty()).cloned())
            .unwrap_or_else(|| "/tmp".to_owned())
    };
    let base = env
        .get("CLAUDE_CODE_TMPDIR")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or(fallback);
    cwd.join(base).join(format!("claude-{uid}"))
}

#[cfg(windows)]
pub fn task_output_root(env: &Env, cwd: &Path) -> PathBuf {
    let base = ["CLAUDE_CODE_TMPDIR", "TEMP", "TMP"]
        .iter()
        .find_map(|name| {
            env.get(*name)
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
        })
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    cwd.join(base).join("claude")
}

fn locate(root: &Path, session_id: &str, task_id: &str) -> Option<PathBuf> {
    for id in [session_id, task_id] {
        if id.is_empty()
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return None;
        }
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let candidate = entry
            .path()
            .join(session_id)
            .join("tasks")
            .join(format!("{task_id}.output"));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

#[derive(Default)]
struct Reader {
    offset: u64,
    pending: Utf8Carry,
}

impl Reader {
    fn read(&mut self, path: &Path) -> String {
        let size = std::fs::metadata(path)
            .map(|m| m.len())
            .unwrap_or(self.offset);
        if size < self.offset {
            self.offset = 0;
            self.pending.clear();
        }
        if size <= self.offset {
            return String::new();
        }
        let start = if size - self.offset > MAX_READ_BYTES {
            size - MAX_READ_BYTES
        } else {
            self.offset
        };
        let Ok(mut file) = std::fs::File::open(path) else {
            return String::new();
        };
        if file.seek(SeekFrom::Start(start)).is_err() {
            return String::new();
        }
        let mut bytes = Vec::new();
        if file.take(size - start).read_to_end(&mut bytes).is_err() {
            return String::new();
        }
        let skipped = start > self.offset;
        self.offset = start + bytes.len() as u64;
        let mut first = 0;
        if skipped {
            self.pending.clear();
            while bytes.get(first).is_some_and(|b| b & 0xc0 == 0x80) {
                first += 1;
            }
        }
        let text = self.pending.push(&bytes[first..]);
        if skipped { format!("\n{text}") } else { text }
    }

    fn flush(&mut self) -> String {
        self.pending.flush()
    }
}

pub struct TailHandle {
    root: PathBuf,
    session_id: String,
    task_id: String,
    stop: Option<oneshot::Sender<()>>,
}

impl TailHandle {
    pub fn finish(self, offset: u64) -> String {
        let path = locate(&self.root, &self.session_id, &self.task_id);
        self.stop();
        let Some(path) = path else {
            return String::new();
        };
        let mut reader = Reader {
            offset,
            ..Reader::default()
        };
        let mut rest = reader.read(&path);
        rest.push_str(&reader.flush());
        rest
    }

    pub fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

pub fn spawn_tail<F>(root: PathBuf, session_id: String, task_id: String, on_chunk: F) -> TailHandle
where
    F: Fn(String) + Send + 'static,
{
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    let handle = TailHandle {
        root: root.clone(),
        session_id: session_id.clone(),
        task_id: task_id.clone(),
        stop: Some(stop_tx),
    };
    tokio::spawn(async move {
        let mut stopped = false;
        let mut file = None;
        for attempt in 0..MAX_LOCATE_ATTEMPTS {
            file = locate(&root, &session_id, &task_id);
            if file.is_some() || attempt + 1 >= MAX_LOCATE_ATTEMPTS {
                break;
            }
            if pause(&mut stop_rx, &mut stopped).await {
                return;
            }
        }
        let Some(path) = file else {
            return;
        };
        let mut reader = Reader::default();
        let mut last = stopped;
        loop {
            let text = reader.read(&path);
            if !text.is_empty() {
                on_chunk(text);
            }
            if last {
                let rest = reader.flush();
                if !rest.is_empty() {
                    on_chunk(rest);
                }
                return;
            }
            last = pause(&mut stop_rx, &mut stopped).await;
        }
    });
    handle
}

async fn pause(stop: &mut oneshot::Receiver<()>, stopped: &mut bool) -> bool {
    if *stopped {
        return true;
    }
    tokio::select! {
        _ = &mut *stop => {
            *stopped = true;
            true
        }
        _ = tokio::time::sleep(POLL) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn root_prefers_claude_tmpdir() {
        let env: Env = [("CLAUDE_CODE_TMPDIR".to_owned(), " /var/x ".to_owned())]
            .into_iter()
            .collect();
        let root = task_output_root(&env, Path::new("/work"));
        assert!(root.starts_with("/var/x"));
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("claude-")
        );
        let relative: Env = [("CLAUDE_CODE_TMPDIR".to_owned(), "tmp".to_owned())]
            .into_iter()
            .collect();
        assert!(task_output_root(&relative, Path::new("/work")).starts_with("/work/tmp"));
    }

    #[tokio::test]
    async fn tails_a_growing_file_until_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = dir.path().join("-work").join("sess").join("tasks");
        std::fs::create_dir_all(&tasks).unwrap();
        let file = tasks.join("t1.output");
        std::fs::write(&file, "line 1\n").unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = spawn_tail(
            dir.path().to_path_buf(),
            "sess".into(),
            "t1".into(),
            move |chunk| {
                let _ = tx.send(chunk);
            },
        );
        let first = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first, "line 1\n");
        std::fs::write(&file, "line 1\nline 2 \u{4e2d}").unwrap();
        handle.stop();
        let mut rest = String::new();
        while let Ok(Some(chunk)) = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            rest.push_str(&chunk);
        }
        assert_eq!(rest, "line 2 \u{4e2d}");
    }
}
