use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::git::process::GitCommand;
use crate::git::repo::{GitError, common_dir, current_branch, git, git_with_deadline, head};
use crate::worktree::directory::exists_or_inaccessible;

const BRANCH_PREFIX_MAX_BYTES: usize = 23;

pub(crate) async fn remove_registration(cwd: &Path, path: &str) -> Result<String, GitError> {
    let args = [
        "-c",
        "status.showUntrackedFiles=normal",
        "worktree",
        "remove",
        "--",
        path,
    ];
    git_with_deadline(cwd, &args, Some(std::time::Duration::from_secs(5 * 60))).await
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub(crate) lock_reason: String,
}

impl Worktree {
    pub fn new(path: PathBuf, branch: String) -> Self {
        Self {
            path,
            branch,
            lock_reason: format!("s1code-create-{}", uuid::Uuid::new_v4()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Registered {
    pub(crate) path: PathBuf,
    pub(crate) branch: Option<String>,
    pub(crate) lock: Option<String>,
    pub(crate) prunable: bool,
}

pub(crate) async fn registered(cwd: &Path) -> Result<Vec<Registered>, GitError> {
    let listing = git(cwd, &["worktree", "list", "--porcelain", "-z"]).await?;
    Ok(parse_registered(&listing))
}

fn parse_registered(listing: &str) -> Vec<Registered> {
    listing
        .split("\0\0")
        .filter_map(|record| {
            let mut fields = record.split('\0');
            let path = fields.next()?.strip_prefix("worktree ")?;
            let mut entry = Registered {
                path: PathBuf::from(path),
                branch: None,
                lock: None,
                prunable: false,
            };
            for field in fields {
                if let Some(branch) = field.strip_prefix("branch ") {
                    entry.branch = Some(branch.to_owned());
                } else if field == "locked" {
                    entry.lock = Some(String::new());
                } else if let Some(reason) = field.strip_prefix("locked ") {
                    entry.lock = Some(reason.to_owned());
                }
                entry.prunable |= field == "prunable" || field.starts_with("prunable ");
            }
            Some(entry)
        })
        .collect()
}

pub async fn worktree_paths(cwd: &Path) -> Vec<PathBuf> {
    registered(cwd)
        .await
        .map(|entries| entries.into_iter().map(|entry| entry.path).collect())
        .unwrap_or_default()
}

fn branch_prefix(branch: &str) -> String {
    let flat = branch.replace('/', "-");
    let mut end = flat.len().min(BRANCH_PREFIX_MAX_BYTES);
    while !flat.is_char_boundary(end) {
        end -= 1;
    }
    flat[..end].to_owned()
}

pub fn managed_path(
    worktrees: &Path,
    project_root: &Path,
    common_dir: &Path,
    branch: &str,
) -> PathBuf {
    let digest = Sha256::digest(format!("{}\0{branch}", common_dir.display()).as_bytes());
    let hash: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let folder = project_root.file_name().map_or_else(
        || "project".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let base = worktrees
        .join(folder)
        .join(format!("{}-{hash}", branch_prefix(branch)));
    let mut candidate = base.clone();
    let mut suffix = 2;
    while std::fs::symlink_metadata(&candidate).is_ok() {
        candidate = PathBuf::from(format!("{}-{suffix}", base.display()));
        suffix += 1;
    }
    candidate
}

pub async fn add(
    repository: &Path,
    worktree: &Worktree,
    oid: &str,
    track: Option<&str>,
    sparse_patterns: Option<&[u8]>,
) -> Result<(), GitError> {
    create_branch(repository, worktree, oid).await?;
    checkout_branch(repository, worktree, track, sparse_patterns).await
}

pub(crate) fn setup_ref(identity: &str) -> String {
    format!("refs/s1code/setup/{identity}")
}

pub(crate) async fn create_claimed_branch(
    repository: &Path,
    tree: &Worktree,
    oid: &str,
) -> Result<(), GitError> {
    let reference = format!("refs/heads/{}", tree.branch);
    git(repository, &["check-ref-format", "--branch", &tree.branch]).await?;
    let marker = setup_ref(&tree.lock_reason);
    let transaction =
        format!("start\ncreate {reference} {oid}\ncreate {marker} {oid}\nprepare\ncommit\n");
    GitCommand::new(repository)
        .args(["update-ref", "--stdin"])
        .stdin(transaction.into_bytes())
        .run()
        .await
        .map_err(GitError::Process)?;
    Ok(())
}

async fn create_branch(repository: &Path, worktree: &Worktree, oid: &str) -> Result<(), GitError> {
    if worktree.branch.starts_with('-') || oid.starts_with('-') {
        return Err(GitError::Failed(
            "Ref names cannot start with '-'.".to_owned(),
        ));
    }
    git(
        repository,
        &["branch", "--no-track", "--", &worktree.branch, oid],
    )
    .await?;
    Ok(())
}

pub(crate) async fn checkout_branch(
    repository: &Path,
    worktree: &Worktree,
    track: Option<&str>,
    sparse_patterns: Option<&[u8]>,
) -> Result<(), GitError> {
    if let Some(base) = track.filter(|base| base.starts_with("refs/remotes/")) {
        let base_key = format!("branch.{}.s1codeBaseUpstream", worktree.branch);
        if git(repository, &["config", "--local", &base_key, base])
            .await
            .is_ok()
        {
            let upstream = format!("--set-upstream-to={base}");
            let _ = git(repository, &["branch", &upstream, "--", &worktree.branch]).await;
        }
    }
    add_registered(repository, worktree, sparse_patterns).await
}

pub(crate) async fn add_registered(
    repository: &Path,
    worktree: &Worktree,
    sparse_patterns: Option<&[u8]>,
) -> Result<(), GitError> {
    let path = worktree.path.to_string_lossy();
    let mut args = vec![
        "worktree",
        "add",
        "--lock",
        "--reason",
        worktree.lock_reason.as_str(),
    ];
    if sparse_patterns.is_some() {
        args.push("--no-checkout");
    }
    args.extend(["--", &path, &worktree.branch]);
    git(repository, &args).await?;
    if let Some(patterns) = sparse_patterns {
        GitCommand::new(&worktree.path)
            .args(["sparse-checkout", "set", "--no-cone", "--stdin"])
            .stdin(patterns.to_vec())
            .without_credential_prompts()
            .run()
            .await
            .map_err(GitError::Process)?;
        git(&worktree.path, &["checkout"]).await?;
    }
    Ok(())
}

async fn owns_registration(repository: &Path, worktree: &Worktree) -> bool {
    let Ok(entries) = registered(repository).await else {
        return false;
    };
    let want = std::fs::canonicalize(&worktree.path).unwrap_or_else(|_| worktree.path.clone());
    entries.iter().any(|entry| {
        (entry.path == worktree.path
            || std::fs::canonicalize(&entry.path).is_ok_and(|path| path == want))
            && entry.lock.as_deref() == Some(worktree.lock_reason.as_str())
    })
}

fn read_pointer(path: &Path) -> Option<String> {
    const LIMIT: u64 = 8192;
    #[cfg(not(unix))]
    if path.symlink_metadata().ok()?.file_type().is_symlink() {
        return None;
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK,
    );
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut value = String::new();
    file.take(LIMIT + 1).read_to_string(&mut value).ok()?;
    (value.len() as u64 <= LIMIT).then_some(value)
}

pub(crate) fn admin_directory(path: &Path, common: &Path) -> Option<PathBuf> {
    let pointer = read_pointer(&path.join(".git"))?;
    let admin = path
        .join(pointer.trim().strip_prefix("gitdir: ")?)
        .canonicalize()
        .ok()?;
    let registrations = common.join("worktrees").canonicalize().ok()?;
    if admin.parent() != Some(&registrations) {
        return None;
    }
    let backlink = read_pointer(&admin.join("gitdir"))?;
    let gitfile = admin.join(backlink.trim());
    let canonical_path = path.canonicalize().ok()?;
    (gitfile.file_name()? == ".git" && gitfile.parent()?.canonicalize().ok()? == canonical_path)
        .then(|| crate::worktree::directory::strip_verbatim_prefix(admin))
}

pub(crate) fn stale_admin_directory(path: &Path, common: &Path) -> Option<PathBuf> {
    let registrations = common.join("worktrees");
    if !registrations.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let gitfile = path.join(".git");
    if exists_or_inaccessible(&gitfile) {
        return None;
    }
    let mut matching = None;
    for entry in registrations.read_dir().ok()? {
        let entry = entry.ok()?;
        if !entry.file_type().ok()?.is_dir() {
            continue;
        }
        let admin = entry.path();
        let Some(backlink) = read_pointer(&admin.join("gitdir")) else {
            continue;
        };
        let target = admin.join(backlink.trim());
        if target.file_name().is_some_and(|name| name == ".git")
            && target
                .parent()
                .and_then(crate::worktree::directory::real_location)
                .as_deref()
                == Some(path)
        {
            if matching.is_some() {
                return None;
            }
            matching = Some(admin);
        }
    }
    let admin = matching?;
    if is_locked(&admin) {
        return None;
    }
    Some(admin)
}

pub(crate) fn is_locked(admin: &Path) -> bool {
    exists_or_inaccessible(&admin.join("locked"))
}

pub(crate) fn has_submodule_metadata(admin: &Path) -> bool {
    exists_or_inaccessible(&admin.join("modules"))
}

pub(crate) fn clear_stale_registration(path: &Path, common: &Path) -> Result<(), GitError> {
    let admin = stale_admin_directory(path, common).ok_or_else(|| {
        GitError::Failed("Could not verify the stale worktree registration".into())
    })?;
    std::fs::remove_dir_all(admin).map_err(|error| GitError::Failed(error.to_string()))
}

pub(crate) fn linked_branch_hint(path: &Path) -> Option<Option<String>> {
    let pointer = read_pointer(&path.join(".git"))?;
    let admin = path.join(pointer.trim().strip_prefix("gitdir: ")?);
    let common = admin.parent()?.parent()?;
    let admin = admin_directory(path, common)?;
    let head = read_pointer(&admin.join("HEAD"))?;
    Some(
        head.trim()
            .strip_prefix("ref: refs/heads/")
            .map(str::to_owned),
    )
}

const PROVISION_MARKER: &str = "s1code-provision";

pub(crate) fn has_provision(admin: &Path, identity: &str) -> bool {
    read_pointer(&admin.join(PROVISION_MARKER)).as_deref() == Some(identity)
}

pub(crate) async fn mark_provision(repository: &Path, worktree: &Worktree) -> bool {
    let Ok(common) = common_dir(repository).await else {
        return false;
    };
    if !owns_registration(repository, worktree).await {
        return false;
    }
    let Some(admin) = admin_directory(&worktree.path, &common) else {
        return false;
    };
    match std::fs::File::create_new(admin.join(PROVISION_MARKER)) {
        Ok(mut marker) => marker.write_all(worktree.lock_reason.as_bytes()).is_ok(),
        Err(_) => has_provision(&admin, &worktree.lock_reason),
    }
}

pub(crate) async fn rollback(repository: &Path, worktree: &Worktree, oid: &str) -> bool {
    if head(&worktree.path).await.as_deref().ok() != Some(oid)
        || current_branch(&worktree.path).await.as_deref() != Some(&worktree.branch)
    {
        return false;
    }
    let Ok(common) = common_dir(repository).await else {
        return false;
    };
    let Some(admin) = admin_directory(&worktree.path, &common) else {
        return false;
    };
    if has_submodule_metadata(&admin) {
        return false;
    }
    if owns_registration(repository, worktree).await {
        if !mark_provision(repository, worktree).await || !unlock(repository, worktree).await {
            return false;
        }
    } else if !has_provision(&admin, &worktree.lock_reason) || is_locked(&admin) {
        return false;
    }
    remove_registration(repository, &worktree.path.to_string_lossy())
        .await
        .is_ok()
}

pub async fn unlock(repository: &Path, worktree: &Worktree) -> bool {
    if !owns_registration(repository, worktree).await {
        return false;
    }
    match git(
        repository,
        &["worktree", "unlock", "--", &worktree.path.to_string_lossy()],
    )
    .await
    {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(path = %worktree.path.display(), "worktree unlock failed: {error}");
            false
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::git::repo::{has_commit, local_branches, remote_base};

    pub async fn repository(dir: &Path) -> PathBuf {
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ][..],
        ] {
            git(&repo, args).await.unwrap();
        }
        repo
    }

    #[tokio::test]
    async fn adds_a_branch_worktree_from_head() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repository(dir.path()).await;
        let base = head(&repo).await.unwrap();
        let worktree = Worktree::new(dir.path().join("child"), "s1code/child".into());
        add(&repo, &worktree, &base, None, None).await.unwrap();
        assert_eq!(head(&worktree.path).await.unwrap(), base);
        assert_eq!(
            current_branch(&worktree.path).await.as_deref(),
            Some("s1code/child")
        );
        assert!(matches!(
            add(&repo, &worktree, &base, None, None).await,
            Err(GitError::Failed(_))
        ));
        assert!(
            local_branches(&repo)
                .await
                .contains(&"s1code/child".to_owned())
        );
        assert!(owns_registration(&repo, &worktree).await);
        unlock(&repo, &worktree).await;
        assert!(!owns_registration(&repo, &worktree).await);
        assert!(has_commit(&repo, "main").await);
        assert!(!has_commit(&repo, "nope").await);
        assert_eq!(remote_base(&repo, "main").await, None);
    }

    #[test]
    fn registered_entries_read_branch_lock_and_prunable() {
        let listing = "worktree /r\0HEAD a\0branch refs/heads/main\0\0worktree /w\0HEAD b\0branch refs/heads/s1code/x\0locked s1code-create-1\0\0worktree /gone\0HEAD c\0detached\0locked\0prunable gitdir file points to non-existent location\0\0";
        assert_eq!(
            parse_registered(listing),
            [
                Registered {
                    path: PathBuf::from("/r"),
                    branch: Some("refs/heads/main".into()),
                    lock: None,
                    prunable: false,
                },
                Registered {
                    path: PathBuf::from("/w"),
                    branch: Some("refs/heads/s1code/x".into()),
                    lock: Some("s1code-create-1".into()),
                    prunable: false,
                },
                Registered {
                    path: PathBuf::from("/gone"),
                    branch: None,
                    lock: Some(String::new()),
                    prunable: true,
                },
            ]
        );
    }

    #[test]
    fn only_the_prunable_attribute_marks_an_entry_prunable() {
        let listing = "worktree /a\0prunable\0\0worktree /b\0prunable-later\0\0";
        let prunable: Vec<bool> = parse_registered(listing)
            .iter()
            .map(|entry| entry.prunable)
            .collect();
        assert_eq!(prunable, [true, false]);
    }

    #[test]
    fn managed_paths_follow_t3() {
        let dir = tempfile::tempdir().unwrap();
        let path = managed_path(
            dir.path(),
            Path::new("/w/app"),
            Path::new("/w/app/.git"),
            "feature/a-very-long-branch-name",
        );
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(path.starts_with(dir.path().join("app")));
        assert!(name.starts_with("feature-a-very-long-bra-"));
        assert_eq!(name.len(), 23 + 1 + 16);
        std::fs::create_dir_all(&path).unwrap();
        let next = managed_path(
            dir.path(),
            Path::new("/w/app"),
            Path::new("/w/app/.git"),
            "feature/a-very-long-branch-name",
        );
        assert!(next.to_string_lossy().ends_with("-2"));
    }
}
