use super::*;
use s1_protocol::model::GitStatus;
use std::io;
use tokio::fs;
use tokio::process::Command;

const MARKER: &str = ".s1-fake-sandbox";
const SIGNATURE: &[u8] = b"s1-fake-sandbox-v1\n";

async fn marked(path: &Path) -> bool {
    let marker = path.join(MARKER);
    fs::symlink_metadata(&marker)
        .await
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() == SIGNATURE.len() as u64)
        && fs::read(marker).await.is_ok_and(|bytes| bytes == SIGNATURE)
}

async fn git(cwd: &Path, args: &[&str]) -> io::Result<String> {
    let output = Command::new("git")
        .env_clear()
        .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .current_dir(cwd)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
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
        .kill_on_drop(true)
        .output()
        .await?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

async fn git_status(cwd: &Path) -> Option<GitStatus> {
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
    })
}

pub(super) async fn sandbox_repo(cwd: &Path) -> Option<PathBuf> {
    if !marked(cwd).await {
        return None;
    }
    let workdir = fs::canonicalize(cwd).await.ok()?;
    let top = git(&workdir, &["rev-parse", "--show-toplevel"])
        .await
        .ok()?;
    if Path::new(&top) != workdir {
        return None;
    }
    let common = git(
        &workdir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await
    .ok()?;
    let git_dir = fs::canonicalize(common).await.ok()?;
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
    if fs::canonicalize(&origin).await.ok()? != origin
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

async fn edit(cwd: &Path, turn: u32, variant: Option<&str>) -> io::Result<String> {
    let fixture = cwd.join("fixture");
    if !fs::symlink_metadata(&fixture).await?.is_dir() {
        return Err(io::Error::other("Expected the sandbox fixture directory"));
    }
    let contents = match variant {
        Some("alpha") => "Edited in worktree A\n".to_owned(),
        Some("beta") => "Edited in worktree B\n".to_owned(),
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
    match fs::remove_file(fixture.join("delete.txt")).await {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    match fs::rename(fixture.join("before.txt"), fixture.join("after.txt")).await {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    Ok("Added, modified, removed, and renamed the sandbox fixtures.".into())
}

impl Turn<'_> {
    pub(super) async fn sandbox(&mut self, scenario: &str) -> Result<(), Stop> {
        let Some(repo) = sandbox_repo(self.cwd).await else {
            self.emit(DriverEvent::GitStatus(None));
            return self
                .message(
                    "Open a repository created by scripts/sandbox-repo.sh to run this scenario.",
                )
                .await;
        };
        let cwd = self.cwd.display().to_string();
        let (label, outcome) = match scenario {
            "/edit" => (
                "Edit sandbox files",
                edit(self.cwd, self.n, self.prompt.split_whitespace().nth(1)).await,
            ),
            "/commit" => (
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
            "/push" if self.prompt.split_whitespace().nth(1) == Some("rejected") => (
                "git push",
                Err(io::Error::other(
                    "Updates were rejected (non-fast-forward).",
                )),
            ),
            _ => (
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
