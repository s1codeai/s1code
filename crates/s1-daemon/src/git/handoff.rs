mod checkout;
mod lfs;
mod modules;
pub(crate) use lfs::NOTICE as LFS_NOTICE;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::handoff::Problem;
use serde::{Deserialize, Serialize};

use super::process::{GitCommand, REPOSITORY_HOOKS, RepositoryHooks};
use super::repo;
use crate::checkpoint::snapshot::{HandoffSnapshot, handoff_snapshot};
use crate::remote::peer::handoff::MAX_BYTES;
pub(crate) use checkout::{Imported, apply};

const WORKING: &str = "refs/s1code/move/files";
const INDEX: &str = "refs/s1code/move/index";
pub(crate) const MOVED_BRANCH_PREFIX: &str = "s1code/moved/";
pub(crate) const MAX_BRANCHES: usize = 500;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Manifest {
    #[serde(skip)]
    fenced: bool,
    pub(crate) lfs: bool,
    pub(crate) branch: Option<String>,
    tip: String,
    working: String,
    index: String,
    extras: Vec<Extra>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Extra {
    anchor: String,
    pub(crate) branch: String,
    pub(crate) commit: String,
}

pub(crate) struct Carry {
    pub branch: String,
    pub checkout: Option<PathBuf>,
}

pub(crate) struct Package {
    pub(crate) manifest: Manifest,
    pub(crate) bytes: Vec<u8>,
}

async fn output(command: GitCommand) -> Result<String, Problem> {
    let result = command
        .without_credential_prompts()
        .run()
        .await
        .map_err(|err| {
            tracing::debug!(%err,"handoff git command failed");
            Problem::Git
        })?;
    if result.stdout_truncated {
        return Err(Problem::TooLarge);
    }
    String::from_utf8(result.stdout)
        .map(|text| text.trim_end_matches(['\r', '\n']).to_owned())
        .map_err(|_| Problem::Git)
}

fn command(root: &Path) -> GitCommand {
    GitCommand::new(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .config("submodule.recurse", "false")
        .config("core.fsmonitor", "false")
}

async fn git(root: &Path, args: &[&str]) -> Result<String, Problem> {
    output(command(root).args(args)).await
}

async fn ready(root: &Path) -> Result<(), Problem> {
    let dir = PathBuf::from(git(root, &["rev-parse", "--absolute-git-dir"]).await?);
    for name in [
        "MERGE_HEAD",
        "REBASE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_START",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "index.lock",
    ] {
        if dir.join(name).try_exists().map_err(|_| Problem::Git)? {
            return Err(Problem::Conflict);
        }
    }
    if !git(root, &["ls-files", "-u", "-z"]).await?.is_empty() {
        return Err(Problem::Conflict);
    }
    Ok(())
}

async fn take(root: &Path) -> Result<HandoffSnapshot, Problem> {
    ready(root).await?;
    let shot = handoff_snapshot(root).await.map_err(|err| {
        tracing::debug!(%err,"could not record handoff checkout");
        Problem::Git
    })?;
    if git(root, &["rev-parse", "HEAD"]).await? != shot.tip {
        return Err(Problem::Changed);
    }
    Ok(shot)
}

async fn make_bundle(
    root: &Path,
    manifest: &Manifest,
    remote: Option<&str>,
) -> Result<Vec<u8>, Problem> {
    let dir = tempfile::tempdir().map_err(|_| Problem::Storage)?;
    let format = git(root, &["rev-parse", "--show-object-format"]).await?;
    let objects = git(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ],
    )
    .await?;
    if !Path::new(&objects).is_absolute() || objects.contains(['\r', '\n']) {
        return Err(Problem::Git);
    }
    git(
        dir.path(),
        &["init", "-q", "--bare", &format!("--object-format={format}")],
    )
    .await?;
    std::fs::write(
        dir.path().join("objects/info/alternates"),
        format!("{objects}\n"),
    )
    .map_err(|_| Problem::Storage)?;
    let temp = || command(dir.path()).env("GIT_DIR", dir.path());
    let mut updates = format!(
        "create {WORKING} {}\ncreate {INDEX} {}\n",
        manifest.working, manifest.index
    );
    let mut refs = format!("{WORKING}\n{INDEX}\n");
    for (idx, extra) in manifest.extras.iter().enumerate() {
        let name = format!("refs/s1code/move/extra-{idx}");
        updates.push_str(&format!("create {name} {}\n", extra.anchor));
        refs.push_str(&format!("{name}\n"));
    }
    output(
        temp()
            .args(["update-ref", "--stdin"])
            .stdin(updates.into_bytes()),
    )
    .await?;
    if let Some(remote) = remote {
        let tips = git(
            root,
            &[
                "for-each-ref",
                "--format=%(objectname)",
                &format!("refs/remotes/{remote}/"),
            ],
        )
        .await?;
        for oid in tips.lines().filter(|oid| repo::valid_oid(oid)) {
            refs.push_str(&format!("^{oid}\n"));
        }
    }
    let bundle = temp()
        .args(["bundle", "create", "-", "--stdin"])
        .stdin(refs.into_bytes())
        .max_output_bytes(MAX_BYTES)
        .timeout(Duration::from_secs(120))
        .without_credential_prompts()
        .run()
        .await
        .map_err(|error| {
            tracing::debug!(%error,"could not bundle checkout");
            Problem::Git
        })?;
    if bundle.stdout_truncated {
        return Err(Problem::TooLarge);
    }
    Ok(bundle.stdout)
}

async fn extra(
    top: &Path,
    common: &Path,
    m: &mut Manifest,
    remote: Option<&str>,
    input: &Carry,
) -> Result<(), Problem> {
    let name = &input.branch;
    if m.branch.as_ref() == Some(name) || m.extras.iter().any(|e| e.branch == *name) {
        return Ok(());
    }
    if m.extras.len() >= MAX_BRANCHES {
        return Err(Problem::TooLarge);
    }
    let commit = if let Some(dir) = input.checkout.as_ref() {
        if dir == top {
            return Ok(());
        }
        if repo::common_dir(dir).await.as_deref().ok() != Some(common) {
            return Err(Problem::TrackedFolders);
        }
        let taken = take(dir).await?;
        modules::verify(dir, &taken).await?;
        m.lfs |= lfs::verify(dir, &taken, remote).await?;
        let original = git(dir, &["rev-parse", "HEAD^{tree}"]).await?;
        if original == taken.working.tree && original == taken.index.tree {
            if repo::is_ancestor(dir, &taken.tip, &m.tip).await == Some(true) {
                return Ok(());
            }
            taken.tip
        } else {
            crate::checkpoint::snapshot::branch_snapshot(dir, &taken)
                .await
                .map_err(|_| Problem::Git)?
        }
    } else {
        let reference = format!("refs/heads/{name}");
        let commit = repo::resolve_commit(top, &reference)
            .await
            .map_err(|_| Problem::Changed)?;
        m.lfs |= lfs::verify_branch(top, &commit, remote).await?;
        commit
    };
    let anchor = crate::checkpoint::snapshot::hold_branch(top, &commit)
        .await
        .map_err(|_| Problem::Git)?;
    m.extras.push(Extra {
        anchor,
        branch: name.clone(),
        commit,
    });
    Ok(())
}

pub(crate) async fn pack(root: &Path, extras: &[Carry]) -> Result<Package, Problem> {
    REPOSITORY_HOOKS
        .scope(RepositoryHooks::None, async {
            let top = repo::toplevel(root).await.ok_or(Problem::NotRepository)?;
            if !repo::has_commit(&top, "HEAD").await {
                return Err(Problem::NotRepository);
            }
            let branch = repo::current_branch(&top).await;
            let shot = take(&top).await?;
            modules::verify(&top, &shot).await?;
            let remote = repo::remote_base(&top, branch.as_deref().unwrap_or("HEAD"))
                .await
                .map(|(name, _)| name);
            let lfs = lfs::verify(&top, &shot, remote.as_deref()).await?;
            let mut manifest = Manifest {
                fenced: false,
                lfs,
                branch,
                tip: shot.tip,
                working: shot.working.commit,
                index: shot.index.commit,
                extras: Vec::new(),
            };
            let common = repo::common_dir(&top).await.map_err(|_| Problem::Git)?;
            for input in extras {
                extra(&top, &common, &mut manifest, remote.as_deref(), input).await?;
            }
            let bytes = make_bundle(&top, &manifest, remote.as_deref()).await?;
            Ok(Package { manifest, bytes })
        })
        .await
}

async fn verify_bundle(root: &Path, file: &Path) -> Result<(), Problem> {
    let verify = || {
        command(root)
            .args(["bundle", "verify"])
            .arg(file)
            .allow_non_zero_exit()
            .run()
    };
    if verify().await.is_ok_and(|out| out.success()) {
        return Ok(());
    }
    let mut remotes = repo::remotes(root).await;
    remotes.sort_by_key(|name| name != "origin");
    for remote in remotes {
        match command(root)
            .args([
                "fetch",
                "--quiet",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
                "--",
                &remote,
            ])
            .without_credential_prompts()
            .timeout(Duration::from_secs(25))
            .run()
            .await
        {
            Ok(_) => {
                if verify().await.is_ok_and(|out| out.success()) {
                    return Ok(());
                }
            }
            Err(err) => tracing::debug!(%err,"could not fetch a handoff prerequisite"),
        }
    }
    Err(Problem::MissingBase)
}

async fn unpack(root: &Path, m: &Manifest, bytes: &[u8]) -> Result<(), Problem> {
    if bytes.len() > MAX_BYTES {
        return Err(Problem::TooLarge);
    }
    if !repo::valid_oid(&m.tip)
        || !repo::valid_oid(&m.working)
        || !repo::valid_oid(&m.index)
        || m.extras.len() > MAX_BRANCHES
    {
        return Err(Problem::Invalid);
    }
    let file = tempfile::NamedTempFile::new()
        .map_err(|_| Problem::Storage)?
        .into_temp_path();
    tokio::fs::write(&file, bytes)
        .await
        .map_err(|_| Problem::Storage)?;
    let heads = output(command(root).args(["bundle", "list-heads"]).arg(&file)).await?;
    let mut expected = vec![
        format!("{} {WORKING}", m.working),
        format!("{} {INDEX}", m.index),
    ];
    for (idx, extra) in m.extras.iter().enumerate() {
        if !extra.branch.starts_with(MOVED_BRANCH_PREFIX)
            || !repo::valid_oid(&extra.commit)
            || !repo::valid_oid(&extra.anchor)
        {
            return Err(Problem::Invalid);
        }
        expected.push(format!("{} refs/s1code/move/extra-{idx}", extra.anchor));
    }
    if expected.len() != heads.lines().count()
        || !expected.iter().all(|s| heads.lines().any(|r| r == s))
    {
        return Err(Problem::Invalid);
    }
    verify_bundle(root, &file).await?;
    output(
        command(root)
            .config("fetch.fsckObjects", "true")
            .args(["bundle", "unbundle"])
            .arg(&file),
    )
    .await?;
    for extra in &m.extras {
        if git(root, &["rev-list", "--parents", "-n", "1", &extra.anchor]).await?
            != format!("{} {}", extra.anchor, extra.commit)
        {
            return Err(Problem::Invalid);
        }
    }
    for oid in [&m.working, &m.index] {
        if git(root, &["rev-list", "--parents", "-n", "1", oid]).await?
            != format!("{oid} {}", m.tip)
        {
            return Err(Problem::Invalid);
        }
    }
    Ok(())
}

impl Manifest {
    pub(crate) fn branches(&self) -> Vec<String> {
        self.extras.iter().map(|item| item.branch.clone()).collect()
    }

    pub(crate) fn fence(&mut self) {
        self.fenced = true;
    }
}
