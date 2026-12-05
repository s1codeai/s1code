use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;

use nix::dir::{Dir, Type};
use nix::fcntl::{AtFlags, OFlag, openat};
use nix::sys::stat::{Mode, SFlag, fstat, fstatat};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use s1_protocol::event::EnvEvent;
use s1_protocol::ids::ProjectId;
use s1_protocol::model::{CreationSource, ProjectSummary, ThreadSummary, now_ms};
use s1_protocol::worktree::{
    BUILD_CACHE_DIRECTORIES, ManagedWorktree, WorktreeBudgetReport, WorktreeBulkEntry,
    WorktreeBulkParams, WorktreeCacheEntry, WorktreeCacheReport, WorktreeCacheTarget,
    WorktreeCleanupCause, WorktreeCleanupReport, WorktreeCleanupRules, WorktreeCleanupTrigger,
    WorktreeDiskPressure, WorktreeKeepWhen, WorktreeList, WorktreeMember, WorktreeProtection,
    WorktreeRemoval, WorktreeRemovalOutcome,
};
use s1_protocol::{ErrorCode, RpcError};
use sha2::{Digest, Sha256};

use crate::engine::Engine;
use crate::git::{process::GitCommand, worktree};
use crate::store::worktree::DeletedWorktree;
use crate::worktrees_directory::{managed_location, real_location, resolve};

const DAY_MS: i64 = 86_400_000;
const REPORT_LIMIT: usize = 200;
const INSPECTION_LIMIT: usize = 65_536;
const DIRECTORY_FLAGS: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_CLOEXEC)
    .union(OFlag::O_DIRECTORY)
    .union(OFlag::O_NOFOLLOW);

pub(crate) type CleanupRequest =
    tokio::sync::oneshot::Sender<Result<WorktreeCleanupReport, RpcError>>;

#[derive(Default)]
pub(crate) struct WorktreeSizes(Mutex<SizeCache>);

#[derive(Default)]
struct SizeCache {
    generation: u64,
    entries: BTreeMap<PathBuf, SizeEntry>,
}

struct SizeEntry {
    at: Instant,
    with_caches: bool,
    usage: Option<DiskUsage>,
}

#[derive(Clone, Copy)]
struct DiskUsage {
    allocated: u64,
    reclaimable: Option<u64>,
}

struct BudgetCheckout {
    path: PathBuf,
    activity: i64,
    usage: Option<DiskUsage>,
}

fn budget_bytes(entries: &[BudgetCheckout]) -> u64 {
    entries
        .iter()
        .filter_map(|entry| entry.usage)
        .fold(0, |total, usage| total.saturating_add(usage.allocated))
}

impl WorktreeSizes {
    pub(crate) fn clear(&self) {
        let mut cache = self.0.lock().unwrap_or_else(|error| error.into_inner());
        cache.entries.clear();
        cache.generation = cache.generation.wrapping_add(1);
    }

    pub(crate) fn invalidate(&self, path: &Path) {
        let mut cache = self.0.lock().unwrap_or_else(|error| error.into_inner());
        cache.entries.remove(path);
        cache.generation = cache.generation.wrapping_add(1);
    }

    async fn get(&self, path: &Path, with_caches: bool) -> Option<DiskUsage> {
        let generation = {
            let cache = self.0.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(entry) = cache.entries.get(path)
                && (!with_caches || entry.with_caches)
                && entry.at.elapsed() < Duration::from_secs(60)
            {
                return entry.usage;
            }
            cache.generation
        };
        let path = path.to_owned();
        let root = path.clone();
        let scan = tokio::task::spawn_blocking(move || scan_checkout(&root, true))
            .await
            .ok()
            .and_then(Result::ok);
        let measured = if let Some(scan) = scan {
            let reclaimable = if with_caches {
                ignored_caches(&path, scan.caches).await.map(|folders| {
                    folders
                        .iter()
                        .fold(0u64, |sum, folder| sum.saturating_add(folder.bytes))
                })
            } else {
                None
            };
            Some(DiskUsage {
                allocated: scan.bytes,
                reclaimable,
            })
        } else {
            None
        };
        let mut cache = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if cache.generation == generation {
            if cache.entries.len() >= 512 {
                cache
                    .entries
                    .retain(|_, entry| entry.at.elapsed() < Duration::from_secs(60));
                while cache.entries.len() >= 512 {
                    cache.entries.pop_first();
                }
            }
            cache.entries.insert(
                path,
                SizeEntry {
                    at: Instant::now(),
                    with_caches,
                    usage: measured,
                },
            );
        }
        measured
    }
}

#[derive(Default)]
struct Candidate {
    project: Option<ProjectSummary>,
    members: Vec<ThreadSummary>,
    deleted: Option<DeletedWorktree>,
    interrupted_branch: Option<String>,
    removal_incomplete: bool,
}

#[derive(Clone, Copy)]
struct BulkSelection<'a> {
    project: &'a ProjectId,
    ticket: Option<&'a str>,
}

#[derive(Clone, Copy)]
enum RemovalIntent<'a> {
    Manual,
    Sweep,
    Bulk(BulkSelection<'a>),
    Budget(u32),
}

impl RemovalIntent<'_> {
    fn non_force(self) -> bool {
        matches!(self, Self::Manual | Self::Bulk(_))
    }

    fn cause(
        self,
        candidate: &Candidate,
        inspection: &Inspection,
        rules: &WorktreeCleanupRules,
    ) -> Option<WorktreeCleanupCause> {
        match self {
            Self::Manual | Self::Bulk(_) => Some(WorktreeCleanupCause::Manual),
            Self::Sweep => rule_cause(
                candidate,
                inspection.same_head,
                inspection.worktree.unmerged,
                rules,
            ),
            Self::Budget(expected) => {
                (rules.storage_budget_gb == Some(expected)).then_some(WorktreeCleanupCause::Budget)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum CacheAuthorization<'a> {
    Manual(Option<&'a ProjectId>),
    Idle(u32),
    Budget(u32),
}

impl CacheAuthorization<'_> {
    fn matches(self, candidate: &Candidate, rules: &WorktreeCleanupRules) -> bool {
        match self {
            Self::Manual(project) => project.is_none_or(|expected| {
                candidate
                    .project
                    .as_ref()
                    .is_some_and(|project| &project.project_id == expected)
            }),
            Self::Idle(days) => {
                rules.cache_after_days == Some(days)
                    && candidate_activity(candidate).is_some_and(|activity| {
                        now_ms().saturating_sub(activity) >= i64::from(days) * DAY_MS
                    })
            }
            Self::Budget(gb) => rules.storage_budget_gb == Some(gb),
        }
    }
}

struct Inspection {
    worktree: ManagedWorktree,
    same_head: bool,
    identity: Option<CheckoutIdentity>,
}

impl Inspection {
    fn ticket(&self) -> Option<String> {
        let identity = self.identity.as_ref()?;
        let mut hash = Sha256::new();
        for part in [
            self.worktree.path.as_str(),
            self.worktree.branch.as_deref().unwrap_or_default(),
            self.worktree
                .checked_base_ref
                .as_deref()
                .unwrap_or_default(),
            identity.head.as_str(),
            identity.base.as_str(),
            identity.registration.owner.as_str(),
        ] {
            hash.update(part.as_bytes());
            hash.update([0]);
        }
        for member in &self.worktree.threads {
            hash.update(member.thread_id.as_str().as_bytes());
            hash.update([0]);
        }
        for (device, inode) in [
            identity.registration.admin_id,
            identity.registration.checkout_id,
        ] {
            hash.update(device.to_be_bytes());
            hash.update(inode.to_be_bytes());
        }
        Some(format!("{:x}", hash.finalize()))
    }
}

#[derive(PartialEq, Eq)]
struct CheckoutIdentity {
    common: PathBuf,
    registration: Registration,
    head: String,
    base: String,
}

#[derive(PartialEq, Eq)]
struct Registration {
    admin: PathBuf,
    admin_id: (u64, u64),
    checkout_id: (u64, u64),
    owner: String,
}

fn registration(path: &Path, common: &Path, owner: &str) -> Option<Registration> {
    let admin = worktree::admin_directory(path, common)?;
    if !worktree::has_provision(&admin, owner) {
        return None;
    }
    let admin_metadata = std::fs::symlink_metadata(&admin).ok()?;
    let checkout_metadata = std::fs::symlink_metadata(path).ok()?;
    (admin_metadata.is_dir() && checkout_metadata.is_dir()).then_some(Registration {
        admin,
        admin_id: (admin_metadata.dev(), admin_metadata.ino()),
        checkout_id: (checkout_metadata.dev(), checkout_metadata.ino()),
        owner: owner.to_owned(),
    })
}

fn lineage_owner(members: &[ThreadSummary]) -> Option<&ThreadSummary> {
    let by_id: BTreeMap<_, _> = members
        .iter()
        .map(|thread| (&thread.thread_id, thread))
        .collect();
    let mut roots = members.iter().filter(|thread| {
        thread
            .parent_thread_id
            .as_ref()
            .is_none_or(|parent| !by_id.contains_key(parent))
    });
    let owner = roots.next()?;
    if roots.next().is_some() {
        return None;
    }
    for member in members {
        let mut current = member;
        let mut visited = BTreeSet::new();
        while current.thread_id != owner.thread_id {
            if !matches!(
                current.creation_source,
                CreationSource::SideChat | CreationSource::Mcp | CreationSource::Provider
            ) || !visited.insert(&current.thread_id)
            {
                return None;
            }
            current = by_id.get(current.parent_thread_id.as_ref()?)?;
        }
    }
    Some(owner)
}

fn disk_severe(free: u64, total: u64, already_severe: bool) -> bool {
    let limit = (5 * 1024 * 1024 * 1024).min(total / 20);
    let threshold = if already_severe { limit * 5 / 4 } else { limit };
    free < threshold
}

fn sample_disk_pressure(
    roots: BTreeSet<PathBuf>,
    previous: Option<&WorktreeDiskPressure>,
) -> Option<WorktreeDiskPressure> {
    #[cfg(all(debug_assertions, feature = "fake-agent"))]
    if std::env::var_os("S1_FAKE_AGENT").is_some()
        && std::env::var_os("S1_FAKE_DISK_PRESSURE").is_some()
    {
        return roots.first().map(|path| WorktreeDiskPressure {
            path: path.display().to_string(),
            free_bytes: 2 * 1024 * 1024 * 1024,
        });
    }
    roots
        .iter()
        .filter_map(|root| {
            let path = root.ancestors().find(|path| path.is_dir())?;
            let stats = nix::sys::statvfs::statvfs(path).ok()?;
            let block_size = stats.fragment_size();
            let total = allocated_blocks(stats.blocks(), block_size);
            let free = allocated_blocks(stats.blocks_available(), block_size);
            let path = root.to_string_lossy().into_owned();
            disk_severe(
                free,
                total,
                previous.is_some_and(|prior| prior.path == path),
            )
            .then_some(WorktreeDiskPressure {
                path,
                free_bytes: free,
            })
        })
        .min_by_key(|pressure| pressure.free_bytes)
}

fn allocated_blocks(blocks: impl Into<u64>, size: impl Into<u64>) -> u64 {
    blocks.into().saturating_mul(size.into())
}

fn path_key(path: &Path) -> PathBuf {
    if is_symlink(path) {
        return path.to_owned();
    }
    real_location(path).unwrap_or_else(|| path.to_owned())
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink())
}

fn operation_in_progress(admin: &Path) -> bool {
    [
        "MERGE_HEAD",
        "MERGE_AUTOSTASH",
        "rebase-merge",
        "rebase-apply",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_LOG",
        "sequencer",
    ]
    .iter()
    .any(|state| exists_or_inaccessible(&admin.join(state)))
}

fn exists_or_inaccessible(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

#[derive(Default)]
struct CheckoutScan {
    bytes: u64,
    nested: bool,
    caches: Vec<CacheDirectory>,
}

struct CacheDirectory {
    relative: PathBuf,
    bytes: u64,
    identity: (nix::libc::dev_t, nix::libc::ino_t),
}

fn scan_directory(
    fd: &std::os::fd::OwnedFd,
    relative: &Path,
    root_device: nix::libc::dev_t,
    depth: usize,
    remaining: &mut usize,
    measure: bool,
) -> Result<CheckoutScan, WorktreeProtection> {
    use WorktreeProtection::InspectionFailed;
    if depth > 256 {
        return Err(InspectionFailed);
    }
    let metadata = fstat(fd).map_err(|_| InspectionFailed)?;
    if metadata.st_dev != root_device {
        return Err(InspectionFailed);
    }
    let mut result = CheckoutScan::default();
    if measure {
        result.bytes = (metadata.st_blocks.max(0) as u64).saturating_mul(512);
    }
    let mut bare_markers = 0;
    let mut local_nested = false;
    let mut dir = Dir::from_fd(fd.try_clone().map_err(|_| InspectionFailed)?)
        .map_err(|_| InspectionFailed)?;
    for entry in dir.iter() {
        let entry = entry.map_err(|_| InspectionFailed)?;
        let name = entry.file_name();
        let bytes = name.to_bytes();
        if bytes == b"." || bytes == b".." {
            continue;
        }
        *remaining = remaining.checked_sub(1).ok_or(InspectionFailed)?;
        if bytes.eq_ignore_ascii_case(b".git") {
            local_nested |= depth != 0;
        } else if bytes.eq_ignore_ascii_case(b"HEAD") {
            bare_markers |= 1;
        } else if bytes.eq_ignore_ascii_case(b"objects") {
            bare_markers |= 2;
        } else if bytes.eq_ignore_ascii_case(b"refs") {
            bare_markers |= 4;
        }
        local_nested |= bare_markers == 7;
        if !measure && local_nested {
            result.nested = true;
            return Ok(result);
        }
        if !measure && depth == 0 && bytes.eq_ignore_ascii_case(b".git") {
            continue;
        }
        let metadata = if measure || entry.file_type().is_none() {
            Some(fstatat(fd, name, AtFlags::AT_SYMLINK_NOFOLLOW).map_err(|_| InspectionFailed)?)
        } else {
            None
        };
        let directory = metadata.as_ref().map_or_else(
            || entry.file_type() == Some(Type::Directory),
            |stat| stat.st_mode & SFlag::S_IFMT.bits() == SFlag::S_IFDIR.bits(),
        );
        if directory {
            let child =
                openat(fd, name, DIRECTORY_FLAGS, Mode::empty()).map_err(|_| InspectionFailed)?;
            let child_relative = relative.join(OsStr::from_bytes(bytes));
            let mut child_scan = scan_directory(
                &child,
                &child_relative,
                root_device,
                depth + 1,
                remaining,
                measure,
            )?;
            result.nested |= child_scan.nested;
            if !measure && result.nested {
                return Ok(result);
            }
            result.bytes = result.bytes.saturating_add(child_scan.bytes);
            if measure
                && !child_scan.nested
                && !local_nested
                && name
                    .to_str()
                    .ok()
                    .is_some_and(|name| BUILD_CACHE_DIRECTORIES.contains(&name))
            {
                let metadata = fstat(&child).map_err(|_| InspectionFailed)?;
                result.caches.push(CacheDirectory {
                    relative: child_relative,
                    bytes: child_scan.bytes,
                    identity: (metadata.st_dev, metadata.st_ino),
                });
            }
            result.caches.append(&mut child_scan.caches);
        } else if let Some(metadata) = metadata.filter(|_| measure) {
            result.bytes = result
                .bytes
                .saturating_add((metadata.st_blocks.max(0) as u64).saturating_mul(512));
        }
    }
    if local_nested {
        result.nested = true;
        result.caches.clear();
    }
    Ok(result)
}

fn scan_checkout(path: &Path, measure: bool) -> Result<CheckoutScan, WorktreeProtection> {
    use WorktreeProtection::InspectionFailed;
    let fd =
        nix::fcntl::open(path, DIRECTORY_FLAGS, Mode::empty()).map_err(|_| InspectionFailed)?;
    let device = fstat(&fd).map_err(|_| InspectionFailed)?.st_dev;
    scan_directory(&fd, Path::new(""), device, 0, &mut 1_000_000, measure)
}

async fn ignored_caches(
    path: &Path,
    mut candidates: Vec<CacheDirectory>,
) -> Option<Vec<CacheDirectory>> {
    if candidates.is_empty() {
        return Some(candidates);
    }
    const MAX_LIST: usize = 16 * 1024 * 1024;
    let mut input = Vec::new();
    for directory in &candidates {
        let bytes = directory.relative.as_os_str().as_bytes();
        if input.len().saturating_add(bytes.len() + 3) >= MAX_LIST {
            return None;
        }
        input.extend_from_slice(b"./");
        input.extend_from_slice(bytes);
        input.push(0);
    }
    let ignored = GitCommand::new(path)
        .args(["check-ignore", "-z", "--stdin"])
        .stdin(input)
        .allow_non_zero_exit()
        .max_output_bytes(MAX_LIST)
        .run()
        .await
        .ok()?;
    if ignored.stdout_truncated || !matches!(ignored.code, 0 | 1) {
        return None;
    }
    let ignored: BTreeSet<_> = ignored
        .stdout
        .split(|byte| *byte == 0)
        .map(|name| name.strip_prefix(b"./").unwrap_or(name))
        .collect();
    let index = GitCommand::new(path)
        .args(["ls-files", "-z"])
        .max_output_bytes(MAX_LIST)
        .run()
        .await
        .ok()?;
    if index.stdout_truncated {
        return None;
    }
    let tracked: BTreeSet<_> = index.stdout.split(|byte| *byte == 0).collect();
    candidates.sort_by(|left, right| left.relative.cmp(&right.relative));
    let mut eligible: Vec<CacheDirectory> = Vec::new();
    for folder in candidates {
        let raw = folder.relative.as_os_str().as_bytes();
        if !ignored.contains(raw) || tracked.contains(raw) {
            continue;
        }
        let mut prefix = raw.to_vec();
        prefix.push(b'/');
        if tracked
            .range::<[u8], _>((
                std::ops::Bound::Included(prefix.as_slice()),
                std::ops::Bound::Unbounded,
            ))
            .next()
            .is_some_and(|file| file.starts_with(&prefix))
            || eligible
                .last()
                .is_some_and(|parent| folder.relative.starts_with(&parent.relative))
        {
            continue;
        }
        eligible.push(folder);
    }
    Some(eligible)
}

fn remove_cache_directory(
    root: &std::os::fd::OwnedFd,
    folder: &CacheDirectory,
    recovered: &mut u64,
) -> Result<(), WorktreeProtection> {
    use WorktreeProtection::*;
    use nix::unistd::{UnlinkatFlags, unlinkat};
    let mut parent = root.try_clone().map_err(|_| InspectionFailed)?;
    let relative_parent = folder.relative.parent().ok_or(InspectionFailed)?;
    for component in relative_parent.iter() {
        parent = openat(&parent, component, DIRECTORY_FLAGS, Mode::empty())
            .map_err(|_| ChangedSinceCheck)?;
        let metadata = fstat(&parent).map_err(|_| InspectionFailed)?;
        let mut contents = Dir::from_fd(parent.try_clone().map_err(|_| InspectionFailed)?)
            .map_err(|_| InspectionFailed)?;
        let mut bare_markers = 0;
        for (index, entry) in contents.iter().enumerate() {
            if index > 1_000_000 {
                return Err(InspectionFailed);
            }
            let entry = entry.map_err(|_| InspectionFailed)?;
            let name = entry.file_name().to_bytes();
            if name.eq_ignore_ascii_case(b".git") {
                return Err(NestedRepository);
            }
            if name.eq_ignore_ascii_case(b"HEAD") {
                bare_markers |= 1;
            }
            if name.eq_ignore_ascii_case(b"objects") {
                bare_markers |= 2;
            }
            if name.eq_ignore_ascii_case(b"refs") {
                bare_markers |= 4;
            }
        }
        if bare_markers == 7 {
            return Err(NestedRepository);
        }
        if metadata.st_dev != folder.identity.0 {
            return Err(InspectionFailed);
        }
    }
    let name = folder.relative.file_name().ok_or(InspectionFailed)?;
    let directory =
        openat(&parent, name, DIRECTORY_FLAGS, Mode::empty()).map_err(|_| ChangedSinceCheck)?;
    let metadata = fstat(&directory).map_err(|_| InspectionFailed)?;
    if (metadata.st_dev, metadata.st_ino) != folder.identity {
        return Err(ChangedSinceCheck);
    }
    let current = scan_directory(
        &directory,
        Path::new(""),
        folder.identity.0,
        1,
        &mut 1_000_000,
        false,
    )?;
    if current.nested {
        return Err(NestedRepository);
    }
    let device = folder.identity.0;
    if let Err(error) = unlink_contents(&directory, device, 1, &mut 1_000_000, recovered) {
        tracing::warn!(%error, path = %folder.relative.display(), "build cache removal incomplete");
        return Err(InspectionFailed);
    }
    unlinkat(&parent, name, UnlinkatFlags::RemoveDir).map_err(|_| InspectionFailed)?;
    *recovered = recovered.saturating_add((metadata.st_blocks.max(0) as u64).saturating_mul(512));
    Ok(())
}

fn unlink_contents(
    directory: &std::os::fd::OwnedFd,
    device: nix::libc::dev_t,
    depth: usize,
    limit: &mut usize,
    recovered: &mut u64,
) -> Result<(), nix::errno::Errno> {
    use nix::errno::Errno;
    use nix::unistd::{UnlinkatFlags, unlinkat};
    if depth > 256 {
        return Err(Errno::EOVERFLOW);
    }
    if ["HEAD", "objects", "refs"].iter().all(|name| {
        !matches!(
            fstatat(directory, *name, AtFlags::AT_SYMLINK_NOFOLLOW),
            Err(Errno::ENOENT)
        )
    }) {
        return Err(Errno::EXDEV);
    }
    let mut entries = Dir::from_fd(directory.try_clone().map_err(|_| Errno::EBADF)?)?;
    for entry in entries.iter() {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        if depth == 0 && name.to_bytes() == b".git" {
            continue;
        }
        *limit = limit.checked_sub(1).ok_or(Errno::EOVERFLOW)?;
        let metadata = fstatat(directory, name, AtFlags::AT_SYMLINK_NOFOLLOW)?;
        if metadata.st_dev != device || name.to_bytes().eq_ignore_ascii_case(b".git") {
            return Err(Errno::EXDEV);
        }
        if metadata.st_mode & SFlag::S_IFMT.bits() == SFlag::S_IFDIR.bits() {
            let child = openat(directory, name, DIRECTORY_FLAGS, Mode::empty())?;
            let opened = fstat(&child)?;
            if (metadata.st_dev, metadata.st_ino) != (opened.st_dev, opened.st_ino) {
                return Err(Errno::ESTALE);
            }
            unlink_contents(&child, device, depth + 1, limit, recovered)?;
            unlinkat(directory, name, UnlinkatFlags::RemoveDir)?;
        } else {
            unlinkat(directory, name, UnlinkatFlags::NoRemoveDir)?;
        }
        if metadata.st_nlink == 1
            || metadata.st_mode & SFlag::S_IFMT.bits() == SFlag::S_IFDIR.bits()
        {
            *recovered =
                recovered.saturating_add((metadata.st_blocks.max(0) as u64).saturating_mul(512));
        }
    }
    Ok(())
}

pub(crate) async fn inspect_repositories(path: &Path) -> Option<WorktreeProtection> {
    use WorktreeProtection::*;
    let path = path.to_owned();
    match tokio::task::spawn_blocking(move || scan_checkout(&path, false)).await {
        Ok(Ok(scan)) => scan.nested.then_some(NestedRepository),
        Ok(Err(reason)) => Some(reason),
        Err(_) => Some(InspectionFailed),
    }
}

fn erase_worktree(path: &Path, expected: (u64, u64)) -> std::io::Result<()> {
    use nix::unistd::{UnlinkatFlags, unlinkat};
    use std::io::Write;
    let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
    let parent = nix::fcntl::open(parent, DIRECTORY_FLAGS, Mode::empty())?;
    let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
    let checkout = openat(&parent, name, DIRECTORY_FLAGS, Mode::empty())?;
    let metadata = std::fs::File::from(checkout.try_clone()?).metadata()?;
    if (metadata.dev(), metadata.ino()) != expected {
        return Err(ErrorKind::InvalidData.into());
    }
    let identity = fstat(&checkout)?;
    let gitfile = {
        let gitfile = openat(
            &checkout,
            ".git",
            OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )?;
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::from(gitfile)
            .take(8193)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 8192 || !bytes.starts_with(b"gitdir: ") {
            return Err(ErrorKind::InvalidData.into());
        }
        bytes
    };
    unlink_contents(&checkout, identity.st_dev, 0, &mut 1_000_000, &mut 0)?;
    let current = fstatat(&parent, name, AtFlags::AT_SYMLINK_NOFOLLOW)?;
    if (identity.st_dev, identity.st_ino) != (current.st_dev, current.st_ino) {
        return Err(ErrorKind::InvalidData.into());
    }
    unlinkat(&checkout, ".git", UnlinkatFlags::NoRemoveDir)?;
    if let Err(error) = unlinkat(&parent, name, UnlinkatFlags::RemoveDir) {
        let file = openat(
            &checkout,
            ".git",
            OFlag::O_WRONLY | OFlag::O_NOFOLLOW | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_CLOEXEC,
            Mode::S_IRUSR | Mode::S_IWUSR,
        )?;
        std::fs::File::from(file).write_all(&gitfile)?;
        return Err(error.into());
    }
    Ok(())
}

async fn repair_deleted_files(path: &Path) {
    let _ = GitCommand::new(path)
        .args(["checkout-index", "--all", "--quiet"])
        .allow_non_zero_exit()
        .run()
        .await;
}

async fn inspect_files(path: &Path, rules: &WorktreeCleanupRules) -> Option<WorktreeProtection> {
    use WorktreeProtection::*;
    let untracked = if rules.worktree_keep_when == WorktreeKeepWhen::TrackedChanges {
        "--untracked-files=no"
    } else {
        "--untracked-files=all"
    };
    let mut args = vec![
        "status",
        "--porcelain=v1",
        untracked,
        "--ignore-submodules=none",
        "-z",
    ];
    if rules.worktree_keep_when == WorktreeKeepWhen::AnyLocalFiles {
        args.push("--ignored=matching");
    }
    let output = match GitCommand::new(path)
        .args(&args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .max_output_bytes(INSPECTION_LIMIT)
        .run()
        .await
    {
        Ok(output) if !output.stdout_truncated => output,
        _ => return Some(InspectionFailed),
    };
    let mut ignored = false;
    for record in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        if let Some(name) = record.strip_prefix(b"!! ") {
            ignored |= !(name == b"node_modules/" || name.ends_with(b"/node_modules/"));
        } else {
            return Some(Dirty);
        }
    }
    if ignored {
        return Some(IgnoredFiles);
    }
    match GitCommand::new(path)
        .args(["ls-files", "-v", "--stage", "-z"])
        .run()
        .await
    {
        Ok(index) if !index.stdout_truncated => {
            let uncertain = index.stdout.split(|byte| *byte == 0).any(|record| {
                record
                    .first()
                    .is_some_and(|flag| *flag == b'S' || flag.is_ascii_lowercase())
                    || record.get(2..9) == Some(b"160000 ")
            });
            uncertain.then_some(InspectionFailed)
        }
        _ => Some(InspectionFailed),
    }
}

fn push_cache_entry(report: &mut WorktreeCacheReport, entry: WorktreeCacheEntry) {
    report.recovered_bytes = report.recovered_bytes.saturating_add(entry.recovered_bytes);
    if report.entries.len() < REPORT_LIMIT {
        report.entries.push(entry);
    }
}

impl Engine {
    pub(crate) fn managed_worktree_roots(&self) -> BTreeSet<PathBuf> {
        let settings = self.settings();
        let default = self.default_worktrees_root();
        std::iter::once("")
            .chain(std::iter::once(settings.worktrees_directory.as_str()))
            .chain(
                settings
                    .previous_worktrees_directories
                    .iter()
                    .map(String::as_str),
            )
            .filter_map(|setting| resolve(setting, &default).ok())
            .collect()
    }

    async fn worktree_candidates(&self) -> Result<BTreeMap<PathBuf, Candidate>, RpcError> {
        let roots = self.managed_worktree_roots();
        let managed = |path: &Path| {
            roots
                .iter()
                .any(|root| managed_location(path, root).is_some())
        };
        let projects = self.store().projects()?;
        let mut candidates = BTreeMap::<PathBuf, Candidate>::new();
        for project in projects.iter().filter(|project| !project.is_scratch()) {
            let root = Path::new(&project.workspace_root);
            for path in worktree::worktree_paths(root).await {
                if managed(&path) {
                    candidates.entry(path_key(&path)).or_default().project = Some(project.clone());
                }
            }
        }
        for thread in self.store().threads()? {
            let Some(path) = thread.worktree_path.as_deref().map(Path::new) else {
                continue;
            };
            let key = path_key(path);
            let incomplete = self
                .store()
                .worktree_provision(&key)?
                .is_some_and(|owner| owner.removal_incomplete);
            if (thread.worktree_removed && !incomplete) || !managed(&key) {
                continue;
            }
            let Some(project) = projects
                .iter()
                .find(|project| project.project_id == thread.project_id)
            else {
                continue;
            };
            if project.is_scratch() {
                continue;
            }
            let candidate = candidates.entry(key).or_default();
            candidate.removal_incomplete = incomplete;
            if candidate.members.is_empty() {
                candidate.project = Some(project.clone());
            }
            candidate.members.push(thread);
        }
        for deleted in self.store().deleted_worktrees()? {
            let key = path_key(Path::new(&deleted.path));
            if !managed(&key) {
                continue;
            }
            let incomplete = self
                .store()
                .worktree_provision(&key)?
                .is_some_and(|owner| owner.removal_incomplete);
            let candidate = candidates.entry(key).or_default();
            candidate.removal_incomplete = incomplete;
            if candidate.members.is_empty()
                && let Some(project) = projects.iter().find(|project| {
                    project.project_id == deleted.project_id && !project.is_scratch()
                })
            {
                candidate.project = Some(project.clone());
            }
            candidate.deleted = Some(deleted);
        }
        let claims = self.store().worktree_claims()?;
        let pending: BTreeSet<_> = claims
            .iter()
            .filter(|claim| !claim.interrupted)
            .map(|claim| claim.tree.path.clone())
            .collect();
        for claim in claims.into_iter().filter(|claim| claim.interrupted) {
            if !managed(&claim.tree.path) {
                continue;
            }
            let candidate = candidates.entry(claim.tree.path).or_default();
            if candidate.project.is_none() {
                candidate.project = projects
                    .iter()
                    .find(|project| Path::new(&project.workspace_root) == claim.repository)
                    .cloned();
            }
            candidate.interrupted_branch = Some(claim.tree.branch);
        }
        for root in roots {
            let Ok(repositories) = std::fs::read_dir(root) else {
                continue;
            };
            for repository in repositories
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            {
                let Ok(checkouts) = std::fs::read_dir(repository.path()) else {
                    continue;
                };
                for checkout in checkouts.flatten() {
                    if checkout
                        .file_type()
                        .is_ok_and(|kind| kind.is_dir() || kind.is_symlink())
                    {
                        candidates.entry(checkout.path()).or_default();
                    }
                }
            }
        }
        candidates.retain(|path, entry| {
            (entry.removal_incomplete
                || entry.interrupted_branch.is_some()
                || exists_or_inaccessible(path))
                && (!pending.contains(path) || !entry.members.is_empty())
                && path.to_str().is_some()
        });
        Ok(candidates)
    }

    fn owned_worktree(&self, path: &Path) -> Result<Candidate, RpcError> {
        let removal_incomplete = self
            .store()
            .worktree_provision(path)?
            .is_some_and(|owner| owner.removal_incomplete);
        let members: Vec<_> = self
            .store()
            .threads()?
            .into_iter()
            .filter(|thread| {
                (!thread.worktree_removed || removal_incomplete)
                    && thread
                        .worktree_path
                        .as_deref()
                        .is_some_and(|raw| path_key(Path::new(raw)) == path)
            })
            .collect();
        let deleted = self
            .store()
            .deleted_worktrees()?
            .into_iter()
            .find(|entry| path_key(Path::new(&entry.path)) == path);
        let project_id = members
            .first()
            .map(|thread| &thread.project_id)
            .or_else(|| deleted.as_ref().map(|thread| &thread.project_id));
        let project = project_id
            .and_then(|id| self.store().project(id).ok())
            .filter(|project| !project.is_scratch());
        let interrupted_branch = self
            .store()
            .worktree_claims()?
            .into_iter()
            .find(|claim| claim.interrupted && claim.tree.path == path)
            .map(|claim| claim.tree.branch);
        Ok(Candidate {
            project,
            members,
            deleted,
            interrupted_branch,
            removal_incomplete,
        })
    }

    fn thread_protection(
        &self,
        candidate: &Candidate,
    ) -> Result<Option<WorktreeProtection>, RpcError> {
        use WorktreeProtection::*;
        if candidate.members.len() > 1 && lineage_owner(&candidate.members).is_none() {
            return Ok(Some(Shared));
        }
        for thread in &candidate.members {
            if thread.worktree_setup.is_some()
                || thread.status.is_busy()
                || self.store().queue_len(&thread.thread_id)? > 0
            {
                return Ok(Some(Running));
            }
        }
        let open = candidate
            .members
            .iter()
            .map(|thread| &thread.thread_id)
            .chain(candidate.deleted.iter().map(|thread| &thread.thread_id))
            .any(|id| {
                self.terminals()
                    .list(id)
                    .iter()
                    .any(|terminal| terminal.exited.is_none())
            });
        Ok(open.then_some(TerminalOpen))
    }

    async fn inspect_worktree(
        &self,
        path: &Path,
        candidate: &Candidate,
        intent: RemovalIntent<'_>,
    ) -> Result<Inspection, RpcError> {
        use WorktreeProtection::*;
        let mut entry = ManagedWorktree {
            path: path.display().to_string(),
            project_id: candidate
                .project
                .as_ref()
                .map(|project| project.project_id.clone()),
            project_name: candidate
                .project
                .as_ref()
                .map(|project| project.name.clone()),
            branch: candidate.interrupted_branch.clone(),
            branch_verified: false,
            removal_incomplete: candidate.removal_incomplete,
            cache_protection: None,
            allocated_bytes: None,
            reclaimable_bytes: None,
            provisioned: false,
            threads: candidate
                .members
                .iter()
                .map(|thread| WorktreeMember {
                    thread_id: thread.thread_id.clone(),
                    title: thread.title.clone(),
                })
                .collect(),
            orphan: candidate.members.is_empty() && candidate.deleted.is_none(),
            dirty_files: None,
            ahead: None,
            behind: None,
            unmerged: None,
            checked_base_ref: None,
            protection: None,
        };
        let mut same_head = false;
        let mut identity = None;
        let mut rules = self.settings().worktree_cleanup;
        let sweep = matches!(intent, RemovalIntent::Sweep);
        entry.protection = 'inspection: {
            if sweep && !entry.orphan {
                if candidate.members.is_empty() && !rules.worktree_on_delete {
                    break 'inspection Some(NoRule);
                }
                if let Some(reason) = self.thread_protection(candidate)? {
                    break 'inspection Some(reason);
                }
                let git_rule = lineage_owner(&candidate.members).is_some_and(|thread| {
                    rules.worktree_on_merge
                        || rules.worktree_unchanged
                            && (thread.archived || thread.organization.settled())
                });
                if !git_rule && retention_cause(candidate, &rules).is_none() {
                    break 'inspection Some(NoRule);
                }
            }
            if is_symlink(path) {
                break 'inspection Some(Symlink);
            }
            if !self
                .managed_worktree_roots()
                .iter()
                .any(|root| managed_location(path, root).is_some())
            {
                break 'inspection Some(OutsideManaged);
            }
            if candidate.interrupted_branch.is_some() {
                break 'inspection Some(CreationInterrupted);
            }
            if candidate.removal_incomplete && !exists_or_inaccessible(path) {
                break 'inspection Some(RemovalIncomplete);
            }
            let Some(project) = &candidate.project else {
                break 'inspection Some(Orphan);
            };
            let root = Path::new(&project.workspace_root);
            let Ok(common) = worktree::common_dir(root).await else {
                break 'inspection Some(NotLinked);
            };
            let Some(admin) = worktree::admin_directory(path, &common) else {
                break 'inspection Some(NotLinked);
            };
            let Ok(Some(status)) = self.git_at(path).live_status().await else {
                break 'inspection Some(InspectionFailed);
            };
            entry.branch = status.branch;
            entry.branch_verified = true;
            entry.dirty_files = Some(status.dirty_files);
            entry.ahead = Some(status.ahead);
            entry.behind = Some(status.behind);
            if candidate.members.is_empty() && candidate.deleted.is_none() {
                break 'inspection Some(Orphan);
            }
            let Some(owner) = self.store().worktree_provision(path)? else {
                break 'inspection Some(External);
            };
            let Some(registration) = registration(path, &common, &owner.identity) else {
                break 'inspection Some(External);
            };
            if registration.admin != admin {
                break 'inspection Some(ChangedSinceCheck);
            }
            entry.provisioned = true;
            if !sweep && let Some(reason) = self.thread_protection(candidate)? {
                break 'inspection Some(reason);
            }
            if self
                .store()
                .projects()?
                .iter()
                .any(|project| path_key(Path::new(&project.workspace_root)).starts_with(path))
            {
                break 'inspection Some(ContainsProject);
            }
            if exists_or_inaccessible(&admin.join("locked")) {
                break 'inspection Some(Locked);
            }
            if operation_in_progress(&admin) {
                break 'inspection Some(OperationInProgress);
            }
            let Ok(head) = worktree::head(path).await else {
                break 'inspection Some(InspectionFailed);
            };
            let Ok(default) = self.git_at(root).default_branch(true).await else {
                break 'inspection Some(DefaultBranchUnknown);
            };
            let reference = default.reference();
            entry.checked_base_ref = Some(reference.clone());
            let base = if let Some(remote) = &default.remote {
                worktree::fetch_remote_base(root, remote, &default.name)
                    .await
                    .map(|(oid, _)| oid)
            } else {
                worktree::resolve_commit(root, &reference).await
            };
            let Ok(base) = base else {
                break 'inspection Some(DefaultBranchUnknown);
            };
            same_head = head == base;
            entry.unmerged = GitCommand::new(root)
                .args(["merge-base", "--is-ancestor", &head, &base])
                .allow_non_zero_exit()
                .run()
                .await
                .ok()
                .and_then(|out| match out.code {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                });
            if sweep && rule_cause(candidate, same_head, entry.unmerged, &rules).is_none() {
                break 'inspection Some(NoRule);
            }
            if intent.non_force() && rules.worktree_keep_when == WorktreeKeepWhen::TrackedChanges {
                rules.worktree_keep_when = WorktreeKeepWhen::UncommittedChanges;
            }
            if let Some(reason) = inspect_files(path, &rules).await {
                break 'inspection Some(reason);
            }
            if candidate
                .members
                .iter()
                .map(|thread| &thread.thread_id)
                .chain(candidate.deleted.iter().map(|thread| &thread.thread_id))
                .any(|id| self.mcp().rosters.get(id).is_some())
            {
                break 'inspection Some(SessionOpen);
            }
            if let Some(reason) = inspect_repositories(path).await {
                break 'inspection Some(reason);
            }
            match entry.unmerged {
                Some(false) => {}
                Some(true) => break 'inspection Some(Unmerged),
                None => break 'inspection Some(InspectionFailed),
            }
            identity = Some(CheckoutIdentity {
                common,
                registration,
                head,
                base,
            });
            None
        };
        Ok(Inspection {
            worktree: entry,
            same_head,
            identity,
        })
    }

    pub(crate) async fn managed_worktrees(&self) -> Result<WorktreeList, RpcError> {
        let mut worktrees = Vec::new();
        for (path, candidate) in self.worktree_candidates().await? {
            let mut entry = self
                .inspect_worktree(&path, &candidate, RemovalIntent::Manual)
                .await?
                .worktree;
            if entry.removal_incomplete && entry.protection.is_none() {
                entry.protection = Some(WorktreeProtection::RemovalIncomplete);
            }
            if let Some(usage) = self.worktree_sizes.get(&path, entry.provisioned).await {
                entry.allocated_bytes = Some(usage.allocated);
                entry.reclaimable_bytes = usage.reclaimable;
            }
            if entry.reclaimable_bytes.is_some_and(|bytes| bytes > 0) {
                entry.cache_protection = if candidate.removal_incomplete {
                    Some(WorktreeProtection::RemovalIncomplete)
                } else {
                    self.cache_checkout_protection(&path, &candidate).await?
                };
            }
            worktrees.push(entry);
        }
        Ok(WorktreeList {
            worktrees,
            last_run: self.store().last_worktree_cleanup()?,
            last_automatic_run: self.store().last_automatic_worktree_cleanup()?,
        })
    }

    pub(crate) async fn offer_worktree_after_delete(&self, path: &Path) -> Result<bool, RpcError> {
        if self.settings().worktree_cleanup.worktree_on_delete
            || is_symlink(path)
            || !self
                .managed_worktree_roots()
                .iter()
                .any(|root| managed_location(path, root).as_deref() == Some(path))
        {
            return Ok(false);
        }
        let candidate = self.owned_worktree(path)?;
        if !candidate.members.is_empty() || candidate.deleted.is_none() {
            return Ok(false);
        }
        let Some(project) = candidate.project else {
            return Ok(false);
        };
        let Some(owner) = self.store().worktree_provision(path)? else {
            return Ok(false);
        };
        let Ok(common) = worktree::common_dir(Path::new(&project.workspace_root)).await else {
            return Ok(false);
        };
        Ok(registration(path, &common, &owner.identity).is_some())
    }

    pub(crate) async fn remove_managed_worktree(
        &self,
        path: &Path,
    ) -> Result<WorktreeRemoval, RpcError> {
        let path = path_key(path);
        let owner = self.store().worktree_provision(&path)?;
        if owner.as_ref().is_some_and(|owner| owner.removal_incomplete) {
            if !path.join(".git").is_file() {
                return self.finish_missing_removal(&path).await;
            }
            if let Some(reason) = inspect_repositories(&path).await {
                return Ok(kept(&path, None, reason));
            }
            {
                let _checkout = self.checkout_lock(&path).lock_owned().await;
                let candidate = self.owned_worktree(&path)?;
                if !candidate.removal_incomplete {
                    return Ok(kept(
                        &path,
                        Some(&candidate),
                        WorktreeProtection::ChangedSinceCheck,
                    ));
                }
                if let Some(reason) = self.cache_checkout_protection(&path, &candidate).await? {
                    return Ok(kept(&path, Some(&candidate), reason));
                }
                repair_deleted_files(&path).await;
            }
        }
        self.try_worktree_removal(&path, RemovalIntent::Manual)
            .await
    }

    async fn finish_missing_removal(&self, path: &Path) -> Result<WorktreeRemoval, RpcError> {
        use WorktreeProtection::*;
        let _checkout = self.checkout_lock(path).lock_owned().await;
        let candidate = self.owned_worktree(path)?;
        let mut result = kept(path, Some(&candidate), RemovalIncomplete);
        let still_exists = exists_or_inaccessible(path);
        if is_symlink(path)
            || still_exists
                && !path
                    .read_dir()
                    .is_ok_and(|mut entries| entries.next().is_none())
            || !candidate.removal_incomplete
            || !self
                .managed_worktree_roots()
                .iter()
                .any(|root| managed_location(path, root).as_deref() == Some(path))
        {
            return Ok(kept(path, Some(&candidate), ChangedSinceCheck));
        }
        let Some(project) = &candidate.project else {
            return Ok(result);
        };
        let root = Path::new(&project.workspace_root);
        let Ok(common) = worktree::common_dir(root).await else {
            return Ok(result);
        };
        let _repo = self.checkout_lock(&common).lock_owned().await;
        let Ok(listing) = worktree::git(root, &["worktree", "list", "--porcelain", "-z"]).await
        else {
            return Ok(result);
        };
        let registered = listing
            .split('\0')
            .filter_map(|field| field.strip_prefix("worktree "))
            .any(|entry| real_location(Path::new(entry)).as_deref() == Some(path));
        if registered {
            let Some(admin) = worktree::stale_admin_directory(path, &common) else {
                return Ok(result);
            };
            if self
                .store()
                .worktree_provision(path)?
                .is_none_or(|owner| !worktree::has_provision(&admin, &owner.identity))
            {
                return Ok(result);
            }
        }
        if still_exists && std::fs::remove_dir(path).is_err() {
            return Ok(result);
        }
        if registered
            && let Err(error) = worktree::remove_registration(root, &path.to_string_lossy()).await
        {
            result.outcome = WorktreeRemovalOutcome::Failed;
            result.detail = Some(error.to_string());
            return Ok(result);
        }
        self.complete_worktree_removal(path, candidate)?;
        result.reason = None;
        result.outcome = WorktreeRemovalOutcome::Removed;
        result.cause = Some(WorktreeCleanupCause::Manual);
        Ok(result)
    }

    fn complete_worktree_removal(&self, path: &Path, candidate: Candidate) -> Result<(), RpcError> {
        let mut aliases = candidate
            .members
            .iter()
            .filter_map(|thread| thread.worktree_path.clone())
            .collect::<Vec<_>>();
        if let Some(deleted) = candidate.deleted {
            aliases.push(deleted.path);
        }
        aliases.push(path.to_string_lossy().into_owned());
        for thread in self.store().worktree_removed(&aliases)? {
            self.hub().publish_env(&EnvEvent::ThreadUpserted {
                thread: Box::new(thread),
            });
        }
        self.worktree_sizes.invalidate(path);
        Ok(())
    }

    async fn try_worktree_removal(
        &self,
        requested: &Path,
        intent: RemovalIntent<'_>,
    ) -> Result<WorktreeRemoval, RpcError> {
        use WorktreeProtection::*;
        let path = if matches!(intent, RemovalIntent::Sweep) {
            path_key(requested)
        } else if is_symlink(requested) {
            return Ok(kept(requested, None, Symlink));
        } else if let Some(path) = self
            .managed_worktree_roots()
            .iter()
            .find_map(|root| managed_location(requested, root))
        {
            path
        } else {
            return Ok(kept(requested, None, OutsideManaged));
        };
        let initial = self.owned_worktree(&path)?;
        if let RemovalIntent::Bulk(bulk) = intent
            && initial
                .project
                .as_ref()
                .is_none_or(|project| &project.project_id != bulk.project)
        {
            return Ok(kept(&path, Some(&initial), ChangedSinceCheck));
        }
        let checked = self.inspect_worktree(&path, &initial, intent).await?;
        if let Some(reason) = checked.worktree.protection {
            return Ok(inspected_removal(&path, &initial, &checked, reason));
        }
        if let RemovalIntent::Bulk(bulk) = intent
            && (bulk.ticket.is_none() || checked.ticket().as_deref() != bulk.ticket)
        {
            return Ok(inspected_removal(
                &path,
                &initial,
                &checked,
                ChangedSinceCheck,
            ));
        }
        let settings = self.settings();
        let before = intent.cause(&initial, &checked, &settings.worktree_cleanup);
        if before.is_none() {
            return Ok(inspected_removal(&path, &initial, &checked, NoRule));
        }

        self.worktree_sizes.invalidate(&path);
        let bytes = self
            .worktree_sizes
            .get(&path, false)
            .await
            .map_or(0, |usage| usage.allocated);
        let current = self.owned_worktree(&path)?;
        let rechecked = self.inspect_worktree(&path, &current, intent).await?;
        if let Some(reason) = rechecked.worktree.protection {
            let reason = if reason == Dirty {
                ChangedSinceCheck
            } else {
                reason
            };
            return Ok(inspected_removal(&path, &current, &rechecked, reason));
        }
        let after = self.settings();
        let cause = intent.cause(&current, &rechecked, &after.worktree_cleanup);
        if cause != before
            || settings.worktree_cleanup != after.worktree_cleanup
            || settings.worktrees_directory != after.worktrees_directory
            || settings.previous_worktrees_directories != after.previous_worktrees_directories
            || checked.identity != rechecked.identity
            || checked.worktree.checked_base_ref != rechecked.worktree.checked_base_ref
            || checked.worktree.branch != rechecked.worktree.branch
            || checked.worktree.project_id != rechecked.worktree.project_id
            || checked.worktree.threads != rechecked.worktree.threads
        {
            return Ok(inspected_removal(
                &path,
                &current,
                &rechecked,
                ChangedSinceCheck,
            ));
        }
        let Some(project) = &current.project else {
            return Ok(kept(&path, None, Orphan));
        };
        let Some(identity) = &rechecked.identity else {
            return Ok(kept(&path, Some(&current), InspectionFailed));
        };
        let _checkout = self.checkout_lock(&path).lock_owned().await;
        let _repo = self.checkout_lock(&identity.common).lock_owned().await;
        let latest = self.owned_worktree(&path)?;
        if latest.members != current.members
            || latest.project != current.project
            || latest.members.iter().any(|thread| thread.status.is_busy())
            || after.worktree_cleanup != self.settings().worktree_cleanup
        {
            return Ok(inspected_removal(
                &path,
                &latest,
                &rechecked,
                ChangedSinceCheck,
            ));
        }
        if let Some(reason) = self.cache_checkout_protection(&path, &latest).await? {
            return Ok(inspected_removal(&path, &latest, &rechecked, reason));
        }
        let branch = worktree::current_branch(&path).await;
        let head = worktree::head(&path).await.ok();
        let registration = self
            .store()
            .worktree_provision(&path)?
            .and_then(|owner| registration(&path, &identity.common, &owner.identity));
        if is_symlink(&path)
            || branch != rechecked.worktree.branch
            || head.as_ref() != Some(&identity.head)
            || registration.as_ref() != Some(&identity.registration)
            || exists_or_inaccessible(&identity.registration.admin.join("locked"))
        {
            return Ok(inspected_removal(
                &path,
                &current,
                &rechecked,
                ChangedSinceCheck,
            ));
        }
        let mut result = inspected_removal(&path, &current, &rechecked, RemovalIncomplete);
        let mut keep = after.worktree_cleanup;
        if intent.non_force() && keep.worktree_keep_when == WorktreeKeepWhen::TrackedChanges {
            keep.worktree_keep_when = WorktreeKeepWhen::UncommittedChanges;
        }
        if inspect_repositories(&path).await.is_some()
            || inspect_files(&path, &keep).await.is_some()
            || operation_in_progress(&identity.registration.admin)
        {
            return Ok(inspected_removal(
                &path,
                &current,
                &rechecked,
                ChangedSinceCheck,
            ));
        }
        self.store().begin_worktree_removal(&path)?;
        let directory = path.clone();
        let expected = identity.registration.checkout_id;
        let remove = async {
            tokio::task::spawn_blocking(move || erase_worktree(&directory, expected))
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())?;
            worktree::remove_registration(
                Path::new(&project.workspace_root),
                &path.to_string_lossy(),
            )
            .await
            .map_err(|error| error.to_string())
        }
        .await;
        if let Err(error) = remove {
            self.worktree_sizes.invalidate(&path);
            tracing::warn!(%error, path = %path.display(), "managed worktree removal incomplete");
            if path.join(".git").is_file() {
                repair_deleted_files(&path).await;
            }
            for member in &current.members {
                if let Some(alias) = &member.worktree_path {
                    self.publish_worktree_recovery(
                        alias,
                        Some(s1_protocol::worktree::WorktreeRecovery::Failed),
                    )?;
                }
            }
            result.outcome = WorktreeRemovalOutcome::Failed;
            result.detail = Some(error);
            return Ok(result);
        }
        self.complete_worktree_removal(&path, current)?;
        result.outcome = WorktreeRemovalOutcome::Removed;
        result.recovered_bytes = bytes;
        result.reason = None;
        result.cause = cause;
        Ok(result)
    }

    pub(crate) async fn preview_bulk_worktree_removal(
        &self,
        project: &ProjectId,
    ) -> Result<Vec<WorktreeBulkEntry>, RpcError> {
        let mut preview = Vec::new();
        for (path, candidate) in self.worktree_candidates().await? {
            if candidate
                .project
                .as_ref()
                .is_some_and(|candidate| &candidate.project_id == project)
            {
                let checked = self
                    .inspect_worktree(&path, &candidate, RemovalIntent::Manual)
                    .await?;
                let ticket = checked.ticket();
                preview.push(WorktreeBulkEntry {
                    path: checked.worktree.path,
                    branch: checked.worktree.branch,
                    reason: checked.worktree.protection,
                    ticket,
                });
            }
        }
        Ok(preview)
    }

    pub(crate) async fn remove_previewed_worktrees(
        &self,
        params: WorktreeBulkParams,
    ) -> Result<Vec<WorktreeRemoval>, RpcError> {
        let mut report = Vec::new();
        let mut paths_seen = BTreeSet::new();
        for entry in &params.entries {
            if !paths_seen.insert(&entry.path) {
                continue;
            }
            let selection = BulkSelection {
                project: &params.project_id,
                ticket: entry.ticket.as_deref(),
            };
            let removal = self
                .try_worktree_removal(Path::new(&entry.path), RemovalIntent::Bulk(selection))
                .await?;
            report.push(removal);
        }
        Ok(report)
    }

    async fn cache_checkout_protection(
        &self,
        path: &Path,
        candidate: &Candidate,
    ) -> Result<Option<WorktreeProtection>, RpcError> {
        use WorktreeProtection::*;
        if is_symlink(path) {
            return Ok(Some(Symlink));
        }
        if !self
            .managed_worktree_roots()
            .iter()
            .any(|root| managed_location(path, root).as_deref() == Some(path))
        {
            return Ok(Some(OutsideManaged));
        }
        if candidate.interrupted_branch.is_some() {
            return Ok(Some(CreationInterrupted));
        }
        let Some(project) = &candidate.project else {
            return Ok(Some(Orphan));
        };
        let Some(owner) = self.store().worktree_provision(path)? else {
            return Ok(Some(External));
        };
        let common = worktree::common_dir(Path::new(&project.workspace_root))
            .await
            .ok();
        let Some(registration) = common
            .as_deref()
            .and_then(|common| registration(path, common, &owner.identity))
        else {
            return Ok(Some(NotLinked));
        };
        if exists_or_inaccessible(&registration.admin.join("locked")) {
            return Ok(Some(Locked));
        }
        if self
            .store()
            .projects()?
            .iter()
            .any(|project| path_key(Path::new(&project.workspace_root)).starts_with(path))
        {
            return Ok(Some(ContainsProject));
        }
        for member in &candidate.members {
            if member.worktree_setup.is_some()
                || member.status.is_busy()
                || self.store().queue_len(&member.thread_id)? != 0
            {
                return Ok(Some(Running));
            }
        }
        let members = candidate
            .members
            .iter()
            .map(|thread| &thread.thread_id)
            .chain(candidate.deleted.iter().map(|thread| &thread.thread_id));
        for id in members {
            if self.mcp().rosters.get(id).is_some() {
                return Ok(Some(SessionOpen));
            }
            if self
                .terminals()
                .list(id)
                .iter()
                .any(|terminal| terminal.exited.is_none())
            {
                return Ok(Some(TerminalOpen));
            }
        }
        Ok(None)
    }

    async fn clear_cache_path(
        &self,
        requested: &Path,
        authorization: CacheAuthorization<'_>,
    ) -> Result<WorktreeCacheEntry, RpcError> {
        use WorktreeProtection::*;
        let path = path_key(requested);
        let candidate = self.owned_worktree(&path)?;
        let mut entry = WorktreeCacheEntry {
            path: path.display().to_string(),
            recovered_bytes: 0,
            reason: None,
            detail: None,
        };
        if candidate.removal_incomplete {
            entry.reason = Some(RemovalIncomplete);
            return Ok(entry);
        }
        if !authorization.matches(&candidate, &self.settings().worktree_cleanup) {
            entry.reason = Some(ChangedSinceCheck);
            return Ok(entry);
        }
        if let Some(reason) = self.cache_checkout_protection(&path, &candidate).await? {
            entry.reason = Some(reason);
            return Ok(entry);
        }
        let root = path.clone();
        let scan = tokio::task::spawn_blocking(move || scan_checkout(&root, true))
            .await
            .ok()
            .and_then(Result::ok);
        let folders = if let Some(scan) = scan {
            ignored_caches(&path, scan.caches).await
        } else {
            None
        };
        let Some(folders) = folders else {
            entry.reason = Some(InspectionFailed);
            return Ok(entry);
        };
        let _checkout = self.checkout_lock(&path).lock_owned().await;
        let candidate = self.owned_worktree(&path)?;
        if candidate.removal_incomplete {
            entry.reason = Some(RemovalIncomplete);
            return Ok(entry);
        }
        if let Some(reason) = self.cache_checkout_protection(&path, &candidate).await? {
            entry.reason = Some(reason);
            return Ok(entry);
        }
        if !authorization.matches(&candidate, &self.settings().worktree_cleanup) {
            entry.reason = Some(ChangedSinceCheck);
            return Ok(entry);
        }
        let Some(folders) = ignored_caches(&path, folders).await else {
            entry.reason = Some(InspectionFailed);
            return Ok(entry);
        };
        let root = path.clone();
        let removed = tokio::task::spawn_blocking(
            move || -> Result<(u64, Option<WorktreeProtection>), WorktreeProtection> {
                let fd = nix::fcntl::open(root.as_path(), DIRECTORY_FLAGS, Mode::empty())
                    .map_err(|_| InspectionFailed)?;
                let mut contents = 0u64;
                let mut failure = None;
                for folder in folders {
                    if let Err(reason) = remove_cache_directory(&fd, &folder, &mut contents) {
                        failure = Some(reason);
                    }
                }
                Ok((contents, failure))
            },
        )
        .await
        .ok()
        .and_then(Result::ok);
        if let Some((bytes, failure)) = removed {
            entry.recovered_bytes = bytes;
            entry.reason = failure;
        } else {
            entry.reason = Some(InspectionFailed);
        }
        self.worktree_sizes.invalidate(&path);
        Ok(entry)
    }

    pub(crate) async fn clear_worktree_caches(
        &self,
        target: WorktreeCacheTarget,
    ) -> Result<WorktreeCacheReport, RpcError> {
        let mut result = WorktreeCacheReport::default();
        match target {
            WorktreeCacheTarget::Path { path } => {
                push_cache_entry(
                    &mut result,
                    self.clear_cache_path(Path::new(&path), CacheAuthorization::Manual(None))
                        .await?,
                );
            }
            WorktreeCacheTarget::Project { project_id } => {
                for (path, candidate) in self.worktree_candidates().await? {
                    if candidate
                        .project
                        .as_ref()
                        .is_some_and(|project| project.project_id == project_id)
                    {
                        push_cache_entry(
                            &mut result,
                            self.clear_cache_path(
                                &path,
                                CacheAuthorization::Manual(Some(&project_id)),
                            )
                            .await?,
                        );
                    }
                }
            }
        }
        Ok(result)
    }

    async fn budget_inventory(&self) -> Result<Vec<BudgetCheckout>, RpcError> {
        let mut checkouts = Vec::new();
        for (path, candidate) in self.worktree_candidates().await? {
            let Some(project) = candidate.project.as_ref() else {
                continue;
            };
            let Some(provision) = self.store().worktree_provision(&path)? else {
                continue;
            };
            let Ok(common) = worktree::common_dir(Path::new(&project.workspace_root)).await else {
                continue;
            };
            if registration(&path, &common, &provision.identity).is_none() {
                continue;
            }
            let usage = self.worktree_sizes.get(&path, true).await;
            checkouts.push(BudgetCheckout {
                path,
                activity: candidate_activity(&candidate).unwrap_or(0),
                usage,
            });
        }
        checkouts.sort_by_key(|entry| entry.activity);
        Ok(checkouts)
    }

    async fn enforce_storage_budget(
        &self,
        limit_gb: u32,
        report: &mut WorktreeCleanupReport,
    ) -> Result<BTreeSet<PathBuf>, RpcError> {
        let limit = u64::from(limit_gb) * 1_000_000_000;
        let initial = self.budget_inventory().await?;
        let mut total = budget_bytes(&initial);
        let mut attempted = BTreeSet::new();
        let mut blocked = Vec::new();
        if total > limit {
            for entry in &initial {
                if total <= limit
                    || self.settings().worktree_cleanup.storage_budget_gb != Some(limit_gb)
                {
                    break;
                }
                if entry
                    .usage
                    .is_none_or(|usage| usage.reclaimable.unwrap_or(0) == 0)
                {
                    continue;
                }
                let cache = self
                    .clear_cache_path(&entry.path, CacheAuthorization::Budget(limit_gb))
                    .await?;
                total = total.saturating_sub(cache.recovered_bytes);
                if let Some(reason) = cache.reason
                    && !blocked.contains(&reason)
                {
                    blocked.push(reason);
                }
                push_cache_entry(&mut report.caches, cache);
            }
            let remaining = self.budget_inventory().await?;
            total = budget_bytes(&remaining);
            for entry in remaining {
                if total <= limit
                    || self.settings().worktree_cleanup.storage_budget_gb != Some(limit_gb)
                {
                    break;
                }
                let Some(usage) = entry.usage else {
                    continue;
                };
                if usage.allocated == 0 {
                    continue;
                }
                let outcome = self
                    .try_worktree_removal(&entry.path, RemovalIntent::Budget(limit_gb))
                    .await?;
                if outcome.outcome == WorktreeRemovalOutcome::Removed {
                    total = total.saturating_sub(usage.allocated);
                }
                if let Some(reason) = outcome.reason
                    && !blocked.contains(&reason)
                {
                    blocked.push(reason);
                }
                attempted.insert(entry.path);
                report.entries.push(outcome);
            }
        }
        report.budget = Some(WorktreeBudgetReport {
            limit_bytes: limit,
            remaining_bytes: total,
            unknown_entries: 0,
            met: false,
            blocked,
        });
        Ok(attempted)
    }

    pub(crate) async fn run_manual_worktree_cleanup(
        &self,
    ) -> Result<WorktreeCleanupReport, RpcError> {
        let sender = self
            .manual_worktree_cleanup
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if let Some(sender) = sender {
            let (reply, response) = tokio::sync::oneshot::channel();
            sender
                .send(reply)
                .await
                .map_err(|_| RpcError::new(ErrorCode::Internal))?;
            return response
                .await
                .map_err(|_| RpcError::new(ErrorCode::Internal))?;
        }
        self.run_worktree_cleanup(WorktreeCleanupTrigger::Manual)
            .await
    }

    async fn run_worktree_cleanup(
        &self,
        trigger: WorktreeCleanupTrigger,
    ) -> Result<WorktreeCleanupReport, RpcError> {
        let _sweep = self.worktree_sweep.lock().await;
        let started = Instant::now();
        let mut report = WorktreeCleanupReport {
            trigger,
            at: now_ms(),
            removed: 0,
            kept: 0,
            failed: 0,
            omitted_count: 0,
            recovered_bytes: 0,
            duration_ms: 0,
            caches: Default::default(),
            budget: None,
            entries: Vec::new(),
        };
        let limit = self.settings().worktree_cleanup.storage_budget_gb;
        let attempted = if let Some(limit) = limit {
            self.enforce_storage_budget(limit, &mut report).await?
        } else {
            BTreeSet::new()
        };
        let cache_after_days = self.settings().worktree_cleanup.cache_after_days;
        for (path, candidate) in self.worktree_candidates().await? {
            if attempted.contains(&path) {
                continue;
            }
            if let Some(days) = cache_after_days
                && let Some(activity) = candidate_activity(&candidate)
                && now_ms().saturating_sub(activity) >= i64::from(days) * DAY_MS
            {
                push_cache_entry(
                    &mut report.caches,
                    self.clear_cache_path(&path, CacheAuthorization::Idle(days))
                        .await?,
                );
            }
            let removal = self
                .try_worktree_removal(&path, RemovalIntent::Sweep)
                .await?;
            report.entries.push(removal);
        }
        if let Some(budget) = &mut report.budget {
            let remaining = self.budget_inventory().await?;
            budget.remaining_bytes = budget_bytes(&remaining);
            budget.unknown_entries = remaining
                .iter()
                .filter(|checkout| checkout.usage.is_none())
                .count() as u32;
            budget.met =
                budget.remaining_bytes <= budget.limit_bytes && budget.unknown_entries == 0;
        }
        for removal in &report.entries {
            match removal.outcome {
                WorktreeRemovalOutcome::Removed => report.removed += 1,
                WorktreeRemovalOutcome::Kept => report.kept += 1,
                WorktreeRemovalOutcome::Failed => report.failed += 1,
            }
            report.recovered_bytes = report
                .recovered_bytes
                .saturating_add(removal.recovered_bytes);
        }
        report.recovered_bytes = report
            .recovered_bytes
            .saturating_add(report.caches.recovered_bytes);
        report.entries.sort_by_key(|entry| match entry.outcome {
            WorktreeRemovalOutcome::Failed => 0,
            WorktreeRemovalOutcome::Removed => 1,
            WorktreeRemovalOutcome::Kept => 2,
        });
        report.omitted_count = report.entries.len().saturating_sub(REPORT_LIMIT) as u32;
        report.entries.truncate(REPORT_LIMIT);
        report.duration_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        self.store().save_worktree_cleanup(&report)?;
        if let Some(retained) = self.store().last_worktree_cleanup()? {
            self.hub()
                .publish_env(&EnvEvent::WorktreeCleanupUpdated { report: retained });
        }
        Ok(report)
    }

    pub(crate) fn request_worktree_cleanup(&self) {
        self.worktree_cleanup_requested.notify_one();
    }

    async fn refresh_external_worktrees(&self) -> Result<(), RpcError> {
        let mut visited = BTreeSet::new();
        for thread in self.store().threads()? {
            if thread.worktree_setup.is_some() {
                continue;
            }
            let Some(path) = thread.worktree_path.as_deref().map(Path::new) else {
                continue;
            };
            if self.store().project(&thread.project_id)?.is_scratch()
                || !visited.insert(path.to_owned())
            {
                continue;
            }
            let physical = worktree::linked_branch_hint(path);
            if thread.worktree_removed && physical.is_some()
                || !thread.worktree_removed && !path.is_dir()
            {
                if let Ok(_reservation) = self.checkout_lock(path).try_lock_owned()
                    && let Err(error) = self.reconcile_worktree(&thread.thread_id).await
                    && error.code != ErrorCode::WorktreeUnavailable
                {
                    return Err(error);
                }
            } else if let Some(branch) = physical
                && branch.as_ref()
                    != thread
                        .git_status
                        .as_ref()
                        .map_or(thread.branch.as_ref(), |status| status.branch.as_ref())
            {
                let _ =
                    crate::git::status::refresh_thread(self.runtime_shared(), &thread.thread_id)
                        .await;
            }
        }
        Ok(())
    }

    async fn refresh_worktree_disk_pressure(&self) {
        let roots = self.managed_worktree_roots();
        let previous = self
            .disk_pressure
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let prior = previous.clone();
        let next = tokio::task::spawn_blocking(move || sample_disk_pressure(roots, prior.as_ref()))
            .await
            .ok()
            .flatten();
        if previous != next {
            *self
                .disk_pressure
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = next.clone();
            self.hub()
                .publish_env(&EnvEvent::WorktreeDiskPressureChanged { pressure: next });
        }
    }

    pub fn start_worktree_cleanup(self: &Arc<Self>) {
        let mut worker = self
            .manual_worktree_cleanup
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if worker.is_some() {
            return;
        }
        let (request, mut manual) = tokio::sync::mpsc::channel::<CleanupRequest>(8);
        *worker = Some(request);
        drop(worker);
        let weak = Arc::downgrade(self);
        let requested = self.worktree_cleanup_requested.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(3600));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut pressure = tokio::time::interval(Duration::from_secs(5));
            pressure.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let reply = tokio::select! {
                    reply = manual.recv() => match reply {
                        Some(reply) => Some(reply),
                        None => break,
                    },
                    _ = interval.tick() => None,
                    _ = requested.notified() => None,
                    _ = pressure.tick() => {
                        let Some(engine) = weak.upgrade() else { break };
                        engine.refresh_worktree_disk_pressure().await;
                        if let Err(error) = engine.refresh_external_worktrees().await {
                            tracing::debug!(%error, "worktree status refresh failed");
                        }
                        continue;
                    }
                };
                let Some(engine) = weak.upgrade() else { break };
                if let Some(reply) = reply {
                    let result = engine
                        .run_worktree_cleanup(WorktreeCleanupTrigger::Manual)
                        .await;
                    let _ = reply.send(result);
                } else if engine.settings().worktree_cleanup.enabled()
                    && let Err(error) = engine
                        .run_worktree_cleanup(WorktreeCleanupTrigger::Automatic)
                        .await
                {
                    tracing::warn!(%error, "automatic worktree cleanup failed");
                }
            }
        });
    }
}

fn inspected_removal(
    path: &Path,
    candidate: &Candidate,
    inspection: &Inspection,
    reason: WorktreeProtection,
) -> WorktreeRemoval {
    let mut result = kept(path, Some(candidate), reason);
    result.checked_base_ref = inspection.worktree.checked_base_ref.clone();
    result
}

fn kept(path: &Path, candidate: Option<&Candidate>, reason: WorktreeProtection) -> WorktreeRemoval {
    WorktreeRemoval {
        path: path.display().to_string(),
        project_name: candidate
            .and_then(|entry| entry.project.as_ref())
            .map(|project| project.name.clone()),
        thread_titles: candidate.map_or_else(Vec::new, |entry| {
            if entry.members.is_empty() {
                entry
                    .deleted
                    .iter()
                    .map(|thread| thread.title.clone())
                    .collect()
            } else {
                entry
                    .members
                    .iter()
                    .map(|thread| thread.title.clone())
                    .collect()
            }
        }),
        outcome: WorktreeRemovalOutcome::Kept,
        recovered_bytes: 0,
        detail: None,
        checked_base_ref: None,
        reason: Some(reason),
        cause: None,
    }
}

fn candidate_activity(candidate: &Candidate) -> Option<i64> {
    candidate
        .members
        .iter()
        .map(|member| {
            member
                .updated_at
                .max(member.organization.last_visited_at.unwrap_or(0))
        })
        .max()
}

fn retention_cause(
    candidate: &Candidate,
    rules: &WorktreeCleanupRules,
) -> Option<WorktreeCleanupCause> {
    use WorktreeCleanupCause::*;
    let Some(thread) = lineage_owner(&candidate.members) else {
        return (candidate.deleted.is_some() && rules.worktree_on_delete).then_some(ThreadDeleted);
    };
    let now = now_ms();
    let activity = candidate_activity(candidate).unwrap_or(thread.updated_at);
    if rules
        .worktree_after_days
        .is_some_and(|days| now - activity >= i64::from(days) * DAY_MS)
    {
        return Some(Inactive);
    }
    if let Some(settled) = thread.organization.settled_at
        && rules
            .worktree_settled_after_days
            .is_some_and(|days| now - settled.max(activity) >= i64::from(days) * DAY_MS)
    {
        return Some(Settled);
    }
    None
}

fn rule_cause(
    candidate: &Candidate,
    same_head: bool,
    unmerged: Option<bool>,
    rules: &WorktreeCleanupRules,
) -> Option<WorktreeCleanupCause> {
    use WorktreeCleanupCause::*;
    if let Some(cause) = retention_cause(candidate, rules) {
        return Some(cause);
    }
    let thread = lineage_owner(&candidate.members)?;
    if rules.worktree_on_merge && !same_head && unmerged == Some(false) {
        return Some(Merged);
    }
    if rules.worktree_unchanged
        && unmerged == Some(false)
        && (thread.archived || thread.organization.settled())
    {
        return Some(Unchanged);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severe_disk_pressure_uses_the_smaller_limit_and_hysteresis() {
        const GIB: u64 = 1024 * 1024 * 1024;
        assert!(disk_severe(4 * GIB, 200 * GIB, false));
        assert!(!disk_severe(4 * GIB, 64 * GIB, false));
        assert!(!disk_severe(5 * GIB, 200 * GIB, false));
        assert!(disk_severe(6 * GIB, 200 * GIB, true));
        assert!(!disk_severe(7 * GIB, 200 * GIB, true));
    }
}
