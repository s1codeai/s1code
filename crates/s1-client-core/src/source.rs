use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use s1_protocol::attachment::AttachmentRejection;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Memory(Arc<Vec<u8>>),
    Disk(Arc<DiskFile>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct DiskFile {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

impl From<Vec<u8>> for Source {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Memory(Arc::new(bytes))
    }
}

impl Source {
    pub fn open(path: PathBuf) -> Result<Self, AttachmentRejection> {
        let meta = std::fs::metadata(&path).map_err(|_| AttachmentRejection::Unreadable)?;
        if !meta.is_file() {
            return Err(AttachmentRejection::Folder);
        }
        Ok(Self::Disk(Arc::new(DiskFile {
            path,
            size: meta.len(),
            modified: meta.modified().ok(),
        })))
    }

    pub fn size(&self) -> u64 {
        match self {
            Self::Memory(bytes) => bytes.len() as u64,
            Self::Disk(file) => file.size,
        }
    }

    pub fn in_memory(&self) -> u64 {
        match self {
            Self::Memory(bytes) => bytes.len() as u64,
            Self::Disk(_) => 0,
        }
    }

    pub fn read(&self, range: Range<u64>) -> Result<Vec<u8>, AttachmentRejection> {
        match self {
            Self::Memory(bytes) => bytes
                .get(range.start as usize..range.end as usize)
                .map(<[u8]>::to_vec)
                .ok_or(AttachmentRejection::Unreadable),
            Self::Disk(file) => file
                .read(range)
                .map_err(|_| AttachmentRejection::Unreadable),
        }
    }

    pub fn read_all(&self) -> Result<Vec<u8>, AttachmentRejection> {
        self.read(0..self.size())
    }

    pub(crate) fn clone_to(&self, target: &Path) -> bool {
        match self {
            Self::Memory(_) => false,
            Self::Disk(file) => {
                let cloned = file.is_unchanged() && clone_file(&file.path, target);
                cloned && file.is_unchanged()
            }
        }
    }
}

impl DiskFile {
    fn is_unchanged(&self) -> bool {
        std::fs::metadata(&self.path)
            .is_ok_and(|meta| meta.len() == self.size && meta.modified().ok() == self.modified)
    }

    fn read(&self, range: Range<u64>) -> std::io::Result<Vec<u8>> {
        if !self.is_unchanged() {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut file = std::fs::File::open(&self.path)?;
        file.seek(SeekFrom::Start(range.start))?;
        let mut bytes = vec![0; (range.end - range.start) as usize];
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

#[cfg(target_os = "macos")]
fn clone_file(from: &Path, to: &Path) -> bool {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    let volume = |path: &Path| std::fs::metadata(path).map(|meta| meta.dev()).ok();
    let shared = to
        .parent()
        .is_some_and(|folder| volume(from).is_some() && volume(from) == volume(folder));
    if !shared {
        return false;
    }
    let cloned = std::fs::copy(from, to)
        .and_then(|_| std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o600)))
        .and_then(|()| std::fs::File::options().append(true).open(to))
        .and_then(|file| file.set_modified(SystemTime::now()));
    cloned.is_ok()
}

#[cfg(not(target_os = "macos"))]
fn clone_file(_from: &Path, _to: &Path) -> bool {
    false
}

pub(crate) fn write_piece(
    target: &Path,
    start: u64,
    bytes: &[u8],
) -> Result<(), AttachmentRejection> {
    let written = if start == 0 {
        std::fs::File::create(target)
    } else {
        std::fs::File::options().append(true).open(target)
    }
    .and_then(|mut file| file.write_all(bytes));
    written.map_err(|error| match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => AttachmentRejection::DiskFull,
        _other => AttachmentRejection::PersistFailed,
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_in_pieces_until_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, b"0123456789").unwrap();
        let source = Source::open(path.clone()).unwrap();
        assert_eq!((source.size(), source.in_memory()), (10, 0));
        assert_eq!(source.read(3..6).unwrap(), b"345");
        let copy = dir.path().join("copy.bin");
        if source.clone_to(&copy) {
            assert_eq!(std::fs::read(&copy).unwrap(), b"0123456789");
        }
        std::fs::write(&path, b"changed").unwrap();
        assert_eq!(source.read(3..6), Err(AttachmentRejection::Unreadable));
        assert!(!source.clone_to(&copy));
        assert_eq!(
            Source::open(dir.path().to_owned()),
            Err(AttachmentRejection::Folder)
        );
        assert_eq!(
            Source::open(dir.path().join("missing")),
            Err(AttachmentRejection::Unreadable)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_clone_is_writable_and_fresh_whatever_the_original_allows() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("locked.bin");
        std::fs::write(&path, b"abc").unwrap();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1);
        std::fs::File::options()
            .append(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        let target = dir.path().join("copy.bin");
        assert!(Source::open(path).unwrap().clone_to(&target));
        let meta = std::fs::metadata(&target).unwrap();
        assert!(meta.modified().unwrap() > old);
        assert!(!meta.permissions().readonly());
    }
}
