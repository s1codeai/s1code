use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use tar::{EntryType, Header};

use super::MAX_BYTES;

const MAX_ENTRIES: usize = 10_000;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn valid_segment(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains([':', '\\', '/'])
        && !name.chars().any(char::is_control)
        && !name.eq_ignore_ascii_case(".git")
}

fn protected(name: &str) -> bool {
    name == "node_modules" || name == ".env" || name.starts_with(".env.")
}

fn checked_path(name: &str) -> io::Result<&Path> {
    if name.split('/').all(|s| valid_segment(s) && !protected(s)) {
        Ok(Path::new(name))
    } else {
        Err(invalid())
    }
}

fn check_size(bytes: u64, count: usize) -> io::Result<()> {
    if bytes > MAX_BYTES as u64 || count > MAX_ENTRIES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(())
}

fn file_to_pack(path: &Path, expected: &fs::Metadata) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() != expected.len() {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 || meta.ino() != expected.ino() || meta.dev() != expected.dev() {
            return Err(invalid());
        }
    }
    Ok(file)
}

pub(super) fn pack(root: &Path, folder: &Path) -> io::Result<Vec<u8>> {
    if folder.parent() != Some(root) || !folder.symlink_metadata()?.is_dir() {
        return Err(invalid());
    }
    let mut archive = tar::Builder::new(Vec::new());
    archive.follow_symlinks(false);
    archive.mode(tar::HeaderMode::Deterministic);
    let mut header = Header::new_gnu();
    header.set_entry_type(EntryType::Directory);
    header.set_mode(0o700);
    header.set_size(0);
    archive.append_data(&mut header, "./", io::empty())?;
    let mut bytes = 0u64;
    let walk = ignore::WalkBuilder::new(folder)
        .standard_filters(false)
        .git_ignore(true)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_str().is_some_and(protected))
        .build();
    for (count, entry) in walk.enumerate() {
        let entry = entry.map_err(|_| invalid())?;
        if entry.error().is_some() {
            return Err(invalid());
        }
        if count == 0 {
            continue;
        }
        let path = entry.path();
        let local = path.strip_prefix(folder).map_err(|_| invalid())?;
        let name = local
            .iter()
            .map(|s| s.to_str().ok_or_else(invalid))
            .collect::<io::Result<Vec<_>>>()?
            .join("/");
        let relative = checked_path(&name)?;
        let meta = path.symlink_metadata()?;
        bytes = bytes.saturating_add(if meta.is_file() { meta.len() } else { 0 });
        check_size(bytes, count)?;
        if meta.is_dir() {
            archive.append_dir(relative, path)?;
        } else if meta.is_file() {
            let mut file = file_to_pack(path, &meta)?;
            let mut header = Header::new_gnu();
            header.set_metadata_in_mode(&meta, tar::HeaderMode::Deterministic);
            header.set_mode(header.mode()? & 0o777);
            archive.append_data(
                &mut header,
                relative,
                Read::by_ref(&mut file).take(meta.len()),
            )?;
            if file.metadata()?.len() != meta.len() {
                return Err(invalid());
            }
        } else {
            return Err(invalid());
        }
        check_size(archive.get_ref().len() as u64, count)?;
    }
    let data = archive.into_inner()?;
    check_size(data.len() as u64, 0)?;
    Ok(data)
}

pub(super) fn unpack(data: &[u8], root: &Path) -> io::Result<()> {
    check_size(data.len() as u64, 0)?;
    if data.len() < 1536
        || !data.len().is_multiple_of(512)
        || !data[data.len() - 1024..].iter().all(|b| *b == 0)
        || !root.symlink_metadata()?.is_dir()
        || root.read_dir()?.next().is_some()
    {
        return Err(invalid());
    }
    let mut archive = tar::Archive::new(data);
    let mut records = archive.entries()?;
    let root_record = records.next().ok_or_else(invalid)??;
    if !root_record.header().entry_type().is_dir()
        || root_record.path_bytes().as_ref() != b"./"
        || root_record.size() != 0
    {
        return Err(invalid());
    }
    let mut bytes = 0;
    for (index, record) in records.enumerate() {
        let mut entry = record?;
        bytes = u64::saturating_add(bytes, entry.size());
        check_size(bytes, index + 1)?;
        let raw = entry.path_bytes();
        let name = std::str::from_utf8(&raw).map_err(|_| invalid())?;
        let dest = root.join(checked_path(name.strip_suffix('/').unwrap_or(name))?);
        let mode = entry.header().mode()?;
        let kind = entry.header().entry_type();
        if mode & 0o7000 != 0 || entry.link_name()?.is_some() {
            return Err(invalid());
        }
        if kind.is_dir() && entry.size() == 0 {
            fs::create_dir(dest)?;
        } else if kind == EntryType::Regular {
            let mut file = File::create_new(dest)?;
            if io::copy(&mut entry, &mut file)? != entry.size() {
                return Err(invalid());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600 | (mode & 0o100)))?;
            }
        } else {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn moves_only_this_folder_with_nested_ignores_hidden_files_and_empty_directories() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("current");
        fs::create_dir_all(dir.join("folder/empty")).unwrap();
        fs::write(home.path().join("not-yours"), "sibling").unwrap();
        fs::write(dir.join(".hidden"), "ok").unwrap();
        fs::write(dir.join("folder/.gitignore"), "*.secret\n!shown.secret\n").unwrap();
        fs::write(dir.join("folder/hidden.secret"), "no").unwrap();
        fs::write(dir.join("folder/shown.secret"), "yes").unwrap();
        fs::write(dir.join("folder/.env.local"), "no").unwrap();
        fs::write(dir.join(".env"), "no").unwrap();
        fs::create_dir(dir.join("node_modules")).unwrap();
        fs::write(dir.join("node_modules/file"), "no").unwrap();
        assert!(pack(home.path(), home.path()).is_err());
        let bundle = pack(home.path(), &dir).unwrap();
        let target = tempfile::tempdir().unwrap();
        let root = target.path();
        unpack(&bundle, root).unwrap();
        for name in [
            "folder/.env.local",
            ".env",
            "node_modules",
            "not-yours",
            "folder/hidden.secret",
        ] {
            assert!(!root.join(name).exists(), "{name}");
        }
        assert!(root.join("folder/empty").is_dir());
        assert_eq!(fs::read_to_string(root.join(".hidden")).unwrap(), "ok");
        assert_eq!(
            fs::read_to_string(root.join("folder/shown.secret")).unwrap(),
            "yes"
        );
        assert!(unpack(&bundle, root).is_err());
        fs::create_dir(dir.join("folder/.git")).unwrap();
        assert!(pack(home.path(), &dir).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn neither_a_substitute_folder_nor_a_link_can_escape_the_move() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("one");
        fs::create_dir(&dir).unwrap();
        let substituted = root.path().join("other");
        symlink(&dir, &substituted).unwrap();
        assert!(pack(root.path(), &substituted).is_err());
        let secret = root.path().join("outside");
        fs::write(&secret, "keep").unwrap();
        symlink(&secret, dir.join("file")).unwrap();
        assert!(pack(root.path(), &dir).is_err());
        fs::remove_file(dir.join("file")).unwrap();
        fs::hard_link(&secret, dir.join("file")).unwrap();
        assert!(pack(root.path(), &dir).is_err());
    }

    #[test]
    fn refuses_malformed_bundles_and_ambiguous_paths_before_writing() {
        let temp = tempfile::tempdir().unwrap();
        assert!(unpack(b"", temp.path()).is_err());
        for name in [
            "", "..", ".", "C:", "a:b", "one\\two", ".git", ".GiT", ".git.", "two/one",
        ] {
            assert!(!valid_segment(name), "{name}");
        }
        for kind in [
            tar::EntryType::Symlink,
            tar::EntryType::Link,
            tar::EntryType::Fifo,
            tar::EntryType::Regular,
        ] {
            let mut tar = tar::Builder::new(Vec::new());
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(kind);
            header.set_size(0);
            header.set_mode(0o4755);
            tar.append_data(&mut header, "owned", std::io::empty())
                .unwrap();
            assert!(unpack(&tar.into_inner().unwrap(), temp.path()).is_err());
            assert!(!temp.path().join("owned").exists());
        }
    }
}
