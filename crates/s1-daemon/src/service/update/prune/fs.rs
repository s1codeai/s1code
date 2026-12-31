use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use nix::dir::Dir;
use nix::fcntl::{AtFlags, OFlag, open, openat, renameat};
use nix::sys::stat::{FileStat, Mode, SFlag, fstatat};
use nix::unistd::{UnlinkatFlags, unlinkat};

const DIRECTORY: OFlag = OFlag::O_DIRECTORY
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_CLOEXEC);

pub(super) fn open_root(root: &Path) -> io::Result<File> {
    Ok(open(root, DIRECTORY, Mode::empty())?.into())
}

pub(super) fn open_dir(parent: &File, name: &OsStr) -> io::Result<File> {
    Ok(openat(parent, name, DIRECTORY, Mode::empty())?.into())
}

pub(super) fn open_file(parent: &File, name: &str) -> io::Result<File> {
    open_regular(parent, name, OFlag::O_RDONLY)
}

fn open_regular(parent: &File, name: &str, access: OFlag) -> io::Result<File> {
    let flags = access | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC;
    let file = File::from(openat(parent, name, flags, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

#[cfg(target_os = "linux")]
pub(super) fn guard_executable(parent: &File, name: &OsStr) -> io::Result<Option<File>> {
    let dir = open_dir(parent, name)?;
    present(open_regular(&dir, "s1-daemon", OFlag::O_WRONLY))
}

pub(super) fn entries(dir: &File) -> io::Result<Vec<OsString>> {
    let mut reader = Dir::openat(dir, ".", DIRECTORY, Mode::empty())?;
    let mut names = Vec::new();
    for entry in reader.iter() {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            names.push(OsStr::from_bytes(name).to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

pub(super) fn stat(dir: &File, name: &OsStr) -> io::Result<Option<FileStat>> {
    present(fstatat(dir, name, AtFlags::AT_SYMLINK_NOFOLLOW).map_err(io::Error::from))
}

pub(super) fn kind(info: &FileStat) -> SFlag {
    SFlag::from_bits_truncate(info.st_mode) & SFlag::S_IFMT
}

pub(super) fn present<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn move_aside(dir: &File, name: &OsStr, target: &OsStr) -> io::Result<()> {
    if stat(dir, target)?.is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    renameat(dir, name, dir, target)?;
    dir.sync_all()
}

pub(super) fn remove_tree(parent: &File, name: &OsStr) -> io::Result<()> {
    let Some(dir) = present(open_dir(parent, name))? else {
        return Ok(());
    };
    for entry in entries(&dir)? {
        let Some(info) = stat(&dir, &entry)? else {
            continue;
        };
        if kind(&info) == SFlag::S_IFDIR {
            remove_tree(&dir, &entry)?;
        } else {
            present(
                unlinkat(&dir, entry.as_os_str(), UnlinkatFlags::NoRemoveDir)
                    .map_err(io::Error::from),
            )?;
        }
    }
    present(unlinkat(parent, name, UnlinkatFlags::RemoveDir).map_err(io::Error::from))?;
    Ok(())
}
