use super::*;
#[cfg(unix)]
use nix::sys::stat::FileStat;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

#[derive(Default)]
pub(crate) struct WorktreeSizes(Mutex<SizeCache>);

#[derive(Default)]
struct SizeCache {
    pub(super) generation: u64,
    pub(super) entries: BTreeMap<PathBuf, SizeEntry>,
}

struct SizeEntry {
    pub(super) at: Instant,
    with_caches: bool,
    pub(super) usage: Option<DiskUsage>,
}

#[derive(Clone, Copy)]
pub(super) struct DiskUsage {
    pub(super) allocated: u64,
    pub(super) reclaimable: Option<u64>,
}

impl WorktreeSizes {
    pub(crate) fn clear(&self) {
        let mut cache = self.0.locked();
        cache.entries.clear();
        cache.generation = cache.generation.wrapping_add(1);
    }

    pub(crate) fn invalidate(&self, path: &Path) {
        let mut cache = self.0.locked();
        cache.entries.remove(path);
        cache.generation = cache.generation.wrapping_add(1);
    }

    pub(super) async fn get(&self, path: &Path, with_caches: bool) -> Option<DiskUsage> {
        let generation = {
            let cache = self.0.locked();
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
        let scan = tokio::task::spawn_blocking(move || scan_checkout(&root, ScanMode::Measure))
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
        let mut cache = self.0.locked();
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
pub(super) struct CheckoutScan {
    pub(super) bytes: u64,
    pub(super) nested: bool,
    pub(super) caches: Vec<CacheDirectory>,
}

pub(super) struct CacheDirectory {
    relative: PathBuf,
    pub(super) bytes: u64,
    #[cfg(unix)]
    pub(super) identity: (nix::libc::dev_t, nix::libc::ino_t),
}

#[cfg(unix)]
fn allocated(stat: &FileStat) -> u64 {
    (stat.st_blocks.max(0) as u64).saturating_mul(512)
}

#[cfg(unix)]
fn is_directory(stat: &FileStat) -> bool {
    stat.st_mode & SFlag::S_IFMT.bits() == SFlag::S_IFDIR.bits()
}

#[derive(Default)]
struct BareMarkers(u8);

impl BareMarkers {
    fn note(&mut self, name: &[u8]) {
        if name.eq_ignore_ascii_case(b"HEAD") {
            self.0 |= 1;
        } else if name.eq_ignore_ascii_case(b"objects") {
            self.0 |= 2;
        } else if name.eq_ignore_ascii_case(b"refs") {
            self.0 |= 4;
        }
    }

    fn complete(&self) -> bool {
        self.0 == 7
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ScanMode {
    DetectNested,
    Measure,
}

#[cfg(unix)]
fn scan_directory(
    fd: &std::os::fd::OwnedFd,
    relative: &Path,
    root_device: nix::libc::dev_t,
    depth: usize,
    remaining: &mut usize,
    mode: ScanMode,
) -> Result<CheckoutScan, WorktreeProtection> {
    use WorktreeProtection::InspectionFailed;
    let measure = mode == ScanMode::Measure;
    if depth > 256 {
        return Err(InspectionFailed);
    }
    let metadata = fstat(fd).map_err(|_| InspectionFailed)?;
    if metadata.st_dev != root_device {
        return Err(InspectionFailed);
    }
    let mut result = CheckoutScan::default();
    if measure {
        result.bytes = allocated(&metadata);
    }
    let mut bare_markers = BareMarkers::default();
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
        }
        bare_markers.note(bytes);
        local_nested |= bare_markers.complete();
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
        let directory = metadata
            .as_ref()
            .map_or_else(|| entry.file_type() == Some(Type::Directory), is_directory);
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
                mode,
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
            result.bytes = result.bytes.saturating_add(allocated(&metadata));
        }
    }
    if local_nested {
        result.nested = true;
        result.caches.clear();
    }
    Ok(result)
}

#[cfg(unix)]
pub(super) fn scan_checkout(
    path: &Path,
    mode: ScanMode,
) -> Result<CheckoutScan, WorktreeProtection> {
    use WorktreeProtection::InspectionFailed;
    let fd =
        nix::fcntl::open(path, DIRECTORY_FLAGS, Mode::empty()).map_err(|_| InspectionFailed)?;
    let device = fstat(&fd).map_err(|_| InspectionFailed)?.st_dev;
    scan_directory(&fd, Path::new(""), device, 0, &mut 1_000_000, mode)
}

#[cfg(not(unix))]
pub(super) fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x0400 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(not(unix))]
fn scan_directory_portable(
    dir: &Path,
    relative: &Path,
    depth: usize,
    remaining: &mut usize,
    mode: ScanMode,
) -> Result<CheckoutScan, WorktreeProtection> {
    use WorktreeProtection::InspectionFailed;
    let measure = mode == ScanMode::Measure;
    if depth > 256 {
        return Err(InspectionFailed);
    }
    let meta = std::fs::symlink_metadata(dir).map_err(|_| InspectionFailed)?;
    if !meta.is_dir() || is_reparse_or_symlink(&meta) {
        return Err(InspectionFailed);
    }
    let mut result = CheckoutScan::default();
    let mut bare_markers = BareMarkers::default();
    let mut local_nested = false;
    let entries = std::fs::read_dir(dir).map_err(|_| InspectionFailed)?;
    for entry in entries {
        let entry = entry.map_err(|_| InspectionFailed)?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let bytes = name_str.as_bytes();
        *remaining = remaining.checked_sub(1).ok_or(InspectionFailed)?;
        if bytes.eq_ignore_ascii_case(b".git") {
            local_nested |= depth != 0;
        }
        bare_markers.note(bytes);
        local_nested |= bare_markers.complete();
        if !measure && local_nested {
            result.nested = true;
            return Ok(result);
        }
        if !measure && depth == 0 && bytes.eq_ignore_ascii_case(b".git") {
            continue;
        }
        let child_path = entry.path();
        let child_meta = std::fs::symlink_metadata(&child_path).map_err(|_| InspectionFailed)?;
        if child_meta.is_dir() && !is_reparse_or_symlink(&child_meta) {
            let child_relative = relative.join(&name);
            let mut child_scan =
                scan_directory_portable(&child_path, &child_relative, depth + 1, remaining, mode)?;
            result.nested |= child_scan.nested;
            if !measure && result.nested {
                return Ok(result);
            }
            result.bytes = result.bytes.saturating_add(child_scan.bytes);
            if measure
                && !child_scan.nested
                && !local_nested
                && BUILD_CACHE_DIRECTORIES.contains(&name_str.as_ref())
            {
                result.caches.push(CacheDirectory {
                    relative: child_relative,
                    bytes: child_scan.bytes,
                });
            }
            result.caches.append(&mut child_scan.caches);
        } else if measure {
            result.bytes = result.bytes.saturating_add(child_meta.len());
        }
    }
    if local_nested {
        result.nested = true;
        result.caches.clear();
    }
    Ok(result)
}

#[cfg(not(unix))]
pub(super) fn scan_checkout(
    path: &Path,
    mode: ScanMode,
) -> Result<CheckoutScan, WorktreeProtection> {
    scan_directory_portable(path, Path::new(""), 0, &mut 1_000_000, mode)
}

fn relative_git_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().replace('\\', "/").into_bytes()
    }
}

pub(super) async fn ignored_caches(
    path: &Path,
    mut candidates: Vec<CacheDirectory>,
) -> Option<Vec<CacheDirectory>> {
    if candidates.is_empty() {
        return Some(candidates);
    }
    const MAX_LIST: usize = 16 * 1024 * 1024;
    let mut input = Vec::new();
    for directory in &candidates {
        let bytes = relative_git_bytes(&directory.relative);
        if input.len().saturating_add(bytes.len() + 3) >= MAX_LIST {
            return None;
        }
        input.extend_from_slice(b"./");
        input.extend_from_slice(&bytes);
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
        let raw_buf = relative_git_bytes(&folder.relative);
        let raw = raw_buf.as_slice();
        if !ignored.contains(raw) || tracked.contains(raw) {
            continue;
        }
        let mut prefix = raw_buf;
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

#[cfg(unix)]
pub(super) fn remove_cache_directories(
    root: &Path,
    folders: Vec<CacheDirectory>,
) -> Result<(u64, Option<WorktreeProtection>), WorktreeProtection> {
    use WorktreeProtection::InspectionFailed;
    let fd =
        nix::fcntl::open(root, DIRECTORY_FLAGS, Mode::empty()).map_err(|_| InspectionFailed)?;
    let mut contents = 0u64;
    let mut failure = None;
    for folder in folders {
        if let Err(reason) = remove_cache_directory(&fd, &folder, &mut contents) {
            failure = Some(reason);
        }
    }
    Ok((contents, failure))
}

#[cfg(unix)]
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
        let mut bare_markers = BareMarkers::default();
        for (index, entry) in contents.iter().enumerate() {
            if index > 1_000_000 {
                return Err(InspectionFailed);
            }
            let entry = entry.map_err(|_| InspectionFailed)?;
            let name = entry.file_name().to_bytes();
            if name.eq_ignore_ascii_case(b".git") {
                return Err(NestedRepository);
            }
            bare_markers.note(name);
        }
        if bare_markers.complete() {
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
        ScanMode::DetectNested,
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
    *recovered = recovered.saturating_add(allocated(&metadata));
    Ok(())
}

#[cfg(unix)]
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
    if depth != 0
        && !matches!(
            fstatat(directory, ".git", AtFlags::AT_SYMLINK_NOFOLLOW),
            Err(Errno::ENOENT)
        )
    {
        return Err(Errno::EXDEV);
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
        if is_directory(&metadata) {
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
        if metadata.st_nlink == 1 || is_directory(&metadata) {
            *recovered = recovered.saturating_add(allocated(&metadata));
        }
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn erase_worktree(path: &Path, expected: DirectoryIdentity) -> std::io::Result<()> {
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

#[cfg(not(unix))]
fn unlink_contents_portable(
    dir: &Path,
    depth: usize,
    limit: &mut usize,
    recovered: &mut u64,
) -> std::io::Result<()> {
    if depth > 256 {
        return Err(std::io::Error::other("directory depth exceeded"));
    }
    if depth != 0 && dir.join(".git").symlink_metadata().is_ok() {
        return Err(ErrorKind::InvalidData.into());
    }
    if ["HEAD", "objects", "refs"]
        .iter()
        .all(|name| dir.join(name).symlink_metadata().is_ok())
    {
        return Err(ErrorKind::InvalidData.into());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if depth == 0 && name_str.eq_ignore_ascii_case(".git") {
            continue;
        }
        if name_str.eq_ignore_ascii_case(".git") {
            return Err(ErrorKind::InvalidData.into());
        }
        *limit = limit
            .checked_sub(1)
            .ok_or_else(|| std::io::Error::other("entry limit exceeded"))?;
        let child = entry.path();
        let meta = std::fs::symlink_metadata(&child)?;
        if meta.is_dir() && !is_reparse_or_symlink(&meta) {
            unlink_contents_portable(&child, depth + 1, limit, recovered)?;
            std::fs::remove_dir(&child)?;
        } else if meta.is_dir() {
            std::fs::remove_dir(&child)?;
        } else {
            *recovered = recovered.saturating_add(meta.len());
            std::fs::remove_file(&child)?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
pub(super) fn remove_cache_directories(
    root: &Path,
    folders: Vec<CacheDirectory>,
) -> Result<(u64, Option<WorktreeProtection>), WorktreeProtection> {
    use WorktreeProtection::*;
    let root_meta = std::fs::symlink_metadata(root).map_err(|_| InspectionFailed)?;
    if !root_meta.is_dir() || is_reparse_or_symlink(&root_meta) {
        return Err(InspectionFailed);
    }
    let mut contents = 0u64;
    let mut failure = None;
    for folder in folders {
        let target = root.join(&folder.relative);
        let Ok(meta) = std::fs::symlink_metadata(&target) else {
            failure = Some(ChangedSinceCheck);
            continue;
        };
        if !meta.is_dir() || is_reparse_or_symlink(&meta) {
            failure = Some(ChangedSinceCheck);
            continue;
        }
        let mut limit = 1_000_000;
        if unlink_contents_portable(&target, 1, &mut limit, &mut contents).is_err()
            || std::fs::remove_dir(&target).is_err()
        {
            failure = Some(InspectionFailed);
        }
    }
    Ok((contents, failure))
}

#[cfg(windows)]
pub(super) fn erase_worktree(path: &Path, expected: DirectoryIdentity) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let checkout = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let metadata = checkout.metadata()?;
    if !metadata.is_dir() || is_reparse_or_symlink(&metadata) || path_identity(path)? != expected {
        return Err(ErrorKind::InvalidData.into());
    }
    let gitfile_path = path.join(".git");
    let gitfile_meta = std::fs::symlink_metadata(&gitfile_path)?;
    if !gitfile_meta.is_file() || is_reparse_or_symlink(&gitfile_meta) {
        return Err(ErrorKind::InvalidData.into());
    }
    let gitfile = std::fs::read(&gitfile_path)?;
    if gitfile.len() > 8192 || !gitfile.starts_with(b"gitdir: ") {
        return Err(ErrorKind::InvalidData.into());
    }
    unlink_contents_portable(path, 0, &mut 1_000_000, &mut 0)?;
    std::fs::remove_file(&gitfile_path)?;
    drop(checkout);
    if path_identity(path)? != expected {
        return Err(ErrorKind::InvalidData.into());
    }
    if let Err(error) = std::fs::remove_dir(path) {
        if path_identity(path).is_ok_and(|current| current == expected)
            && let Err(restore_error) = std::fs::File::create_new(&gitfile_path)
                .and_then(|mut file| file.write_all(&gitfile))
        {
            tracing::warn!(%restore_error, path = %gitfile_path.display(), "could not restore worktree registration");
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn allocated_blocks(blocks: impl Into<u64>, size: impl Into<u64>) -> u64 {
    blocks.into().saturating_mul(size.into())
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn erase_preserves_a_replacement_checkout() {
        let home = tempfile::tempdir().unwrap();
        let checkout = home.path().join("checkout");
        std::fs::create_dir(&checkout).unwrap();
        let expected = path_identity(&checkout).unwrap();
        std::fs::rename(&checkout, home.path().join("original")).unwrap();
        std::fs::create_dir(&checkout).unwrap();
        std::fs::write(checkout.join(".git"), "gitdir: ../admin").unwrap();
        std::fs::write(checkout.join("keep"), "replacement data").unwrap();

        let error = erase_worktree(&checkout, expected).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(
            std::fs::read_to_string(checkout.join("keep")).unwrap(),
            "replacement data"
        );
        erase_worktree(&checkout, path_identity(&checkout).unwrap()).unwrap();
        assert!(!checkout.exists());
    }

    #[test]
    fn samples_disk_space_for_a_checkout() {
        let home = tempfile::tempdir().unwrap();
        let (available, total) = filesystem_usage(home.path()).unwrap();
        assert!(total > 0);
        assert!(available <= total);
    }
}
