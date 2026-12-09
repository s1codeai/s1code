use super::*;
use s1_protocol::model::GitStatus;
use std::io;
use tokio::fs;
use tokio::process::Command;

pub(super) const REQUIRED: &str =
    "Open a repository created by scripts/sandbox-repo.sh to run this scenario.";
const MARKER: &str = ".s1-fake-sandbox";
const SIGNATURE: &[u8] = b"s1-fake-sandbox-v1\n";

#[derive(Clone, Copy)]
pub(super) enum Op {
    Edit,
    Checkpoint,
    Commit,
    Push,
    Switch,
    RemoteAdvance,
    FetchAuthFailure,
    InitPlain,
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub async fn marked(path: &Path) -> bool {
    let marker = path.join(MARKER);
    fs::symlink_metadata(&marker)
        .await
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() == SIGNATURE.len() as u64)
        && fs::read(marker).await.is_ok_and(|bytes| bytes == SIGNATURE)
}

fn strip_verbatim(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(text) = path.to_str() {
            if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{unc}"));
            }
            if let Some(drive) = text.strip_prefix(r"\\?\") {
                return PathBuf::from(drive);
            }
        }
    }
    path
}

async fn canonical(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    Ok(strip_verbatim(fs::canonicalize(path).await?))
}

async fn git(cwd: &Path, args: &[&str]) -> io::Result<String> {
    let null_path = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let hooks_path = format!("core.hooksPath={null_path}");
    let mut command = Command::new("git");
    command
        .env_clear()
        .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .current_dir(cwd)
        .args([
            "-c",
            &hooks_path,
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=S1 Fake Agent",
            "-c",
            "user.email=fake@example.invalid",
        ])
        .args(args)
        .kill_on_drop(true);
    #[cfg(windows)]
    for key in ["SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP", "PATHEXT"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let output = command.output().await?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

pub(super) async fn git_status(cwd: &Path) -> Option<GitStatus> {
    let porcelain = git(
        cwd,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=all",
            "--renames",
            "-z",
        ],
    )
    .await
    .ok()?;
    parse_status(&porcelain)
}

pub(super) async fn head_sha(cwd: &Path) -> io::Result<String> {
    git(cwd, &["rev-parse", "HEAD"]).await
}

fn parse_status(porcelain: &str) -> Option<GitStatus> {
    let mut branch = None;
    let mut dirty_files = 0;
    let mut records = porcelain.split_terminator('\0');
    while let Some(record) = records.next() {
        if let Some(name) = record.strip_prefix("# branch.head ") {
            branch = Some((name != "(detached)").then(|| name.to_owned()));
        } else if record.starts_with("2 ") {
            records.next()?;
            dirty_files += 1;
        } else if matches!(record.as_bytes(), [b'1' | b'u' | b'?', b' ', ..]) {
            dirty_files += 1;
        }
    }
    Some(GitStatus {
        branch: branch?,
        dirty_files,
        ..GitStatus::default()
    })
}

pub(super) async fn sandbox_repo(cwd: &Path) -> Option<PathBuf> {
    if !marked(cwd).await {
        return None;
    }
    let workdir = canonical(cwd).await.ok()?;
    let top = git(&workdir, &["rev-parse", "--show-toplevel"])
        .await
        .ok()?;
    if canonical(&top).await.ok().as_deref() != Some(workdir.as_path()) {
        return None;
    }
    let common = git(
        &workdir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await
    .ok()?;
    let git_dir = canonical(common).await.ok()?;
    let repo = git_dir.parent()?;
    if git_dir != repo.join(".git")
        || repo.file_name()?.to_str()? != "repo"
        || !marked(repo).await
        || sandbox_origin(repo).await.is_none()
    {
        return None;
    }
    Some(repo.to_path_buf())
}

async fn sandbox_origin(repo: &Path) -> Option<PathBuf> {
    let origin = repo.parent()?.join("origin.git");
    if canonical(&origin).await.ok()? != origin
        || !fs::symlink_metadata(&origin).await.ok()?.is_dir()
        || git(&origin, &["rev-parse", "--is-bare-repository"])
            .await
            .ok()?
            != "true"
    {
        return None;
    }
    Some(origin)
}

async fn replace_file(path: &Path, stem: &str, data: &[u8], turn: u32) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;

    let temporary = path.join(format!(".{stem}.{turn}.tmp"));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .await?;
    let result = async {
        file.write_all(data).await?;
        file.flush().await?;
        fs::rename(&temporary, path.join(stem)).await
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(temporary).await;
    }
    result
}

async fn development_path(cwd: &Path, path: &str) -> io::Result<PathBuf> {
    let mut resolved = canonical(cwd).await?;
    let relative = Path::new(path);
    for part in relative.parent().into_iter().flat_map(Path::components) {
        let std::path::Component::Normal(name) = part else {
            return Err(io::Error::other("Expected a relative sandbox path"));
        };
        resolved.push(name);
        if !fs::symlink_metadata(&resolved).await?.is_dir() {
            return Err(io::Error::other("Expected a sandbox directory"));
        }
    }
    let name = relative
        .file_name()
        .ok_or_else(|| io::Error::other("Expected a sandbox file"))?;
    Ok(resolved.join(name))
}

pub(super) async fn development_read(cwd: &Path, path: &str) -> io::Result<String> {
    let path = development_path(cwd, path).await?;
    let metadata = fs::symlink_metadata(&path).await?;
    if !metadata.is_file() || metadata.len() > 128 * 1024 {
        return Err(io::Error::other("Expected a small regular sandbox file"));
    }
    fs::read_to_string(path).await
}

pub(super) async fn development_write(
    cwd: &Path,
    path: &str,
    bytes: &[u8],
    turn: u32,
) -> io::Result<()> {
    let path = development_path(cwd, path).await?;
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing sandbox directory"))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("Invalid sandbox file name"))?;
    replace_file(directory, name, bytes, turn).await
}

pub(super) async fn development_edit(
    cwd: &Path,
    path: &str,
    before: &str,
    after: &str,
    turn: u32,
) -> io::Result<(String, String)> {
    let raw = development_read(cwd, path).await?;
    let crlf = raw.contains("\r\n");
    let source = if crlf {
        raw.replace("\r\n", "\n")
    } else {
        raw.clone()
    };
    if source.contains(after) {
        return Ok((source.clone(), source));
    }
    if !source.contains(before) {
        return Err(io::Error::other("The baseline no longer matches this edit"));
    }
    let updated = source.replacen(before, after, 1);
    let written = if crlf {
        updated.replace('\n', "\r\n")
    } else {
        updated.clone()
    };
    development_write(cwd, path, written.as_bytes(), turn).await?;
    Ok((source, updated))
}

pub(super) async fn development_list(cwd: &Path, path: &str) -> io::Result<String> {
    let directory = if path == "." {
        cwd.to_path_buf()
    } else {
        development_path(cwd, path).await?
    };
    if !fs::symlink_metadata(&directory).await?.is_dir() {
        return Err(io::Error::other("Expected a sandbox directory"));
    }
    let mut entries = fs::read_dir(directory).await?;
    let mut lines = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let kind = entry.file_type().await?;
        let size = entry.metadata().await?.len();
        let name = entry.file_name();
        let suffix = if kind.is_dir() { "/" } else { "" };
        lines.push(format!("{size:>8}  {}{suffix}", name.to_string_lossy()));
    }
    lines.sort_unstable();
    Ok(lines.join("\n"))
}

pub(super) async fn development_diff(cwd: &Path, path: &str) -> io::Result<String> {
    git(
        cwd,
        &[
            "--no-pager",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--",
            path,
        ],
    )
    .await
}

async fn edit(cwd: &Path, turn: u32, variant: Option<Variant>) -> io::Result<String> {
    let fixture = cwd.join("fixture");
    if !fs::symlink_metadata(&fixture).await?.is_dir() {
        return Err(io::Error::other("Expected the sandbox fixture directory"));
    }
    let contents = match variant {
        Some(Variant::Alpha) => "Edited in worktree A\n".to_owned(),
        Some(Variant::Beta) => "Edited in worktree B\n".to_owned(),
        _ => format!("Edited in turn {turn}\n"),
    };
    for (name, bytes) in [
        ("added.txt", b"New file\n".as_slice()),
        ("modify.txt", contents.as_bytes()),
        ("binary.bin", b"\x00\x80\xff"),
        ("large.txt", vec![b'x'; 256 * 1024].as_slice()),
    ] {
        replace_file(&fixture, name, bytes, turn).await?;
    }
    ignore_missing(fs::remove_file(fixture.join("delete.txt")).await)?;
    ignore_missing(fs::rename(fixture.join("before.txt"), fixture.join("after.txt")).await)?;
    Ok("Added, modified, removed, and renamed the sandbox fixtures.".into())
}

async fn switch(cwd: &Path) -> io::Result<String> {
    let current = git(cwd, &["branch", "--show-current"]).await?;
    let target = if current == "main" {
        "alternate"
    } else {
        "main"
    };
    git(cwd, &["switch", "--quiet", target]).await?;
    Ok(format!("Switched the sandbox to {target}."))
}

async fn remote_advance(repo: &Path, turn: u32) -> io::Result<String> {
    let origin = sandbox_origin(repo)
        .await
        .ok_or_else(|| io::Error::other("Sandbox origin is missing"))?;
    let root = repo
        .parent()
        .ok_or_else(|| io::Error::other("Sandbox root is missing"))?;
    let clone = root.join(format!(".remote-advance-{turn}"));
    let (Some(origin), Some(target)) = (origin.to_str(), clone.to_str()) else {
        return Err(io::Error::other("Invalid sandbox path"));
    };
    let _ = fs::remove_dir_all(&clone).await;
    let name = format!("remote-{turn}.txt");
    let result = async {
        git(
            root,
            &["clone", "--quiet", "--branch", "main", "--", origin, target],
        )
        .await?;
        fs::write(
            clone.join(&name),
            format!("Pushed elsewhere in turn {turn}\n"),
        )
        .await?;
        git(&clone, &["add", "--", &name]).await?;
        git(
            &clone,
            &["commit", "--quiet", "-m", "Advance the sandbox origin"],
        )
        .await?;
        git(
            &clone,
            &["push", "--quiet", "origin", "HEAD:refs/heads/main"],
        )
        .await?;
        Ok(format!(
            "Pushed {name} to main on the sandbox origin without touching this checkout."
        ))
    }
    .await;
    let _ = fs::remove_dir_all(&clone).await;
    result
}

async fn init_plain(repo: &Path) -> io::Result<String> {
    let plain = repo
        .parent()
        .ok_or_else(|| io::Error::other("Sandbox root is missing"))?
        .join("plain");
    fs::create_dir_all(&plain).await?;
    if fs::symlink_metadata(plain.join(".git")).await.is_ok() {
        return Err(io::Error::other("The plain folder is already a repository"));
    }
    fs::write(plain.join("notes.txt"), b"Not a Git repository yet\n").await?;
    Ok(format!("Created {} without Git.", plain.display()))
}

async fn fetch_auth_failure(repo: &Path) -> io::Result<String> {
    let origin = sandbox_origin(repo)
        .await
        .ok_or_else(|| io::Error::other("Sandbox origin is missing"))?;
    let remote = git(repo, &["remote", "get-url", "origin"]).await?;
    if canonical(repo.join(&remote)).await.ok().as_ref() != Some(&origin) {
        return Err(io::Error::other("Expected the local sandbox origin"));
    }
    const KEY: &str = "remote.origin.uploadpack";
    const AUTH_FAILURE: &str =
        "sh -c 'echo \"fatal: Authentication failed for sandbox\" >&2; exit 1'";
    match git(repo, &["config", "--get", KEY]).await {
        Ok(value) if value == AUTH_FAILURE => {
            git(repo, &["config", "--unset", KEY]).await?;
            Ok("Restored the sandbox origin's fetch connection.".into())
        }
        Ok(_) => Err(io::Error::other(
            "The sandbox origin already uses a custom upload-pack",
        )),
        Err(_) => {
            git(repo, &["config", "--local", KEY, AUTH_FAILURE]).await?;
            Ok("Sandbox origin fetches will fail authentication.".into())
        }
    }
}

async fn checkpoint(cwd: &Path, turn: u32) -> io::Result<String> {
    let fixture = cwd.join("fixture");
    if !fs::symlink_metadata(&fixture).await?.is_dir() {
        return Err(io::Error::other("Expected the sandbox fixture directory"));
    }
    replace_file(
        &fixture,
        "modify.txt",
        format!("Checkpoint turn {turn}\n").as_bytes(),
        turn,
    )
    .await?;
    replace_file(
        &fixture,
        &format!("turn-{turn}.txt"),
        format!("Written in turn {turn}\n").as_bytes(),
        turn,
    )
    .await?;
    let mut stale = vec![fixture.join("delete.txt")];
    if let Some(previous) = turn.checked_sub(1) {
        stale.push(fixture.join(format!("turn-{previous}.txt")));
    }
    for path in stale {
        ignore_missing(fs::remove_file(path).await)?;
    }
    let ignored = cwd.join("target");
    fs::create_dir_all(&ignored).await?;
    replace_file(
        &ignored,
        "checkpoint.log",
        format!("Ignored output from turn {turn}\n").as_bytes(),
        turn,
    )
    .await?;
    Ok(format!(
        "Turn {turn}: modified modify.txt, added turn-{turn}.txt, removed stale files, and wrote ignored target/checkpoint.log."
    ))
}

impl Turn<'_> {
    pub(super) async fn sandbox(&mut self, op: Op) -> Result<(), Stop> {
        let Some(repo) = sandbox_repo(self.cwd).await else {
            self.emit(DriverEvent::GitStatus(None));
            return self.message(REQUIRED).await;
        };
        let cwd = self.cwd.display().to_string();
        let (label, outcome) = match op {
            Op::Edit => (
                "Edit sandbox files",
                edit(self.cwd, self.n, self.variant).await,
            ),
            Op::Checkpoint => (
                "Write checkpoint fixtures",
                checkpoint(self.cwd, self.n).await,
            ),
            Op::Commit => (
                "git commit",
                async {
                    git(self.cwd, &["add", "-A", "--", "fixture"]).await?;
                    git(
                        self.cwd,
                        &[
                            "commit",
                            "--only",
                            "-m",
                            "Apply fake sandbox edits",
                            "--",
                            "fixture",
                        ],
                    )
                    .await?;
                    Ok("Committed sandbox edits.".into())
                }
                .await,
            ),
            Op::Switch => ("git switch", switch(self.cwd).await),
            Op::RemoteAdvance => ("git push", remote_advance(&repo, self.n).await),
            Op::FetchAuthFailure => ("git config", fetch_auth_failure(&repo).await),
            Op::InitPlain => ("mkdir", init_plain(&repo).await),
            Op::Push if self.variant == Some(Variant::Rejected) => (
                "git push",
                Err(io::Error::other(
                    "Updates were rejected (non-fast-forward).",
                )),
            ),
            Op::Push => (
                "git push",
                async {
                    let origin = sandbox_origin(&repo)
                        .await
                        .ok_or_else(|| io::Error::other("Sandbox origin is missing"))?;
                    let origin = origin
                        .to_str()
                        .ok_or_else(|| io::Error::other("Invalid sandbox origin path"))?;
                    let branch = git(self.cwd, &["branch", "--show-current"]).await?;
                    if !matches!(branch.as_str(), "main" | "alternate") {
                        return Err(io::Error::other(
                            "Expected the main or alternate sandbox branch",
                        ));
                    }
                    git(
                        self.cwd,
                        &["push", origin, &format!("HEAD:refs/heads/{branch}")],
                    )
                    .await?;
                    Ok(format!("Pushed the {branch} branch to the sandbox origin."))
                }
                .await,
            ),
        };
        self.emit(DriverEvent::GitStatus(git_status(self.cwd).await));
        match outcome {
            Ok(output) => self.command(&cwd, label, &output, 0).await,
            Err(error) => self.command(&cwd, label, &error.to_string(), 1).await,
        }
    }
}
