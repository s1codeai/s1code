use s1_protocol::platform::canonicalize;

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use bzip2::read::BzDecoder;
use flate2::read::GzDecoder;
use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use super::RegistryError;
use super::index::{Binary, https};

const MAX_DOWNLOAD: u64 = 1024 * 1024 * 1024;
const MAX_UNPACKED: u64 = 4 * MAX_DOWNLOAD;
const MAX_FILES: usize = 100_000;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(20 * 60);

#[derive(Clone, Copy)]
enum Format {
    Raw,
    TarGz,
    TarBz2,
    Zip,
}

impl Format {
    fn from_path(path: &str) -> Self {
        let path = path.to_ascii_lowercase();
        if path.ends_with(".tar.gz") || path.ends_with(".tgz") {
            Self::TarGz
        } else if path.ends_with(".tar.bz2") || path.ends_with(".tbz2") {
            Self::TarBz2
        } else if path.ends_with(".zip") {
            Self::Zip
        } else {
            Self::Raw
        }
    }
}

pub(super) async fn binary(
    client: &Client,
    binary: &Binary,
    root: &Path,
) -> Result<PathBuf, RegistryError> {
    let url = https(&binary.archive).ok_or(RegistryError::Download)?;
    let format = Format::from_path(url.path());
    let archive = root.join(".download");
    let mut response = crate::http::send(client.get(url).timeout(DOWNLOAD_TIMEOUT))
        .await?
        .error_for_status()?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_DOWNLOAD)
    {
        return Err(RegistryError::Download);
    }
    let mut output = tokio::fs::File::create(&archive).await?;
    let mut hash = Sha256::new();
    let mut length = 0;
    while let Some(chunk) = response.chunk().await? {
        length += chunk.len() as u64;
        if length > MAX_DOWNLOAD {
            return Err(RegistryError::Download);
        }
        hash.update(&chunk);
        output.write_all(&chunk).await?;
    }
    output.flush().await?;
    drop(output);
    if binary
        .sha256
        .as_ref()
        .is_some_and(|expected| !expected.eq_ignore_ascii_case(&format!("{:x}", hash.finalize())))
    {
        return Err(RegistryError::Checksum);
    }

    let destination = root.join("files");
    let command = destination.join(&binary.cmd);
    let executable = command.clone();
    tokio::task::spawn_blocking(move || {
        fs::create_dir_all(&destination)?;
        match format {
            Format::Raw => {
                fs::create_dir_all(executable.parent().ok_or_else(invalid)?)?;
                fs::rename(&archive, &executable)?;
            }
            Format::TarGz => tar(GzDecoder::new(File::open(&archive)?), &destination)?,
            Format::TarBz2 => tar(BzDecoder::new(File::open(&archive)?), &destination)?,
            Format::Zip => unzip(File::open(&archive)?, &destination)?,
        }
        if !matches!(format, Format::Raw) {
            fs::remove_file(&archive)?;
        }
        let canonical = canonicalize(executable)?;
        if !canonical.starts_with(canonicalize(destination)?) || !canonical.is_file() {
            return Err(invalid());
        }
        set_mode(&canonical, 0o755)
    })
    .await?
    .map_err(RegistryError::Archive)?;
    Ok(command)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid ACP archive entry")
}

fn safe_path(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|value| !value.contains(['\\', ':']))
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

fn bounded(total: &mut u64, size: u64, index: usize) -> io::Result<()> {
    *total = total.saturating_add(size);
    if *total > MAX_UNPACKED || index >= MAX_FILES {
        return Err(invalid());
    }
    Ok(())
}

fn write_file(mut reader: impl Read, path: &Path, size: u64, mode: u32) -> io::Result<()> {
    fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
    let mut file = File::options().write(true).create_new(true).open(path)?;
    if io::copy(&mut reader.by_ref().take(size + 1), &mut file)? != size {
        return Err(invalid());
    }
    file.flush()?;
    set_mode(path, (mode & 0o111) | 0o644)
}

fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

fn tar(reader: impl Read, dest: &Path) -> io::Result<()> {
    let mut archive = tar::Archive::new(reader);
    let mut total = 0;
    let mut links = Vec::new();
    for (index, entry) in archive.entries()?.enumerate() {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let size = entry.size();
        let mode = entry.header().mode()?;
        let kind = entry.header().entry_type();
        bounded(&mut total, size, index)?;
        if !safe_path(&path) {
            return Err(invalid());
        }
        let output = dest.join(&path);
        if kind.is_dir() {
            fs::create_dir_all(output)?;
        } else if kind.is_file() {
            write_file(&mut entry, &output, size, mode)?;
        } else if kind.is_symlink() || kind.is_hard_link() {
            let target = entry.link_name()?.ok_or_else(invalid)?.into_owned();
            fs::create_dir_all(output.parent().ok_or_else(invalid)?)?;
            links.push((path, target, kind.is_symlink()));
        } else {
            return Err(invalid());
        }
    }
    for (path, target, symbolic) in &links {
        link(dest, path, target, *symbolic)?;
    }
    verify_links(dest, links.iter().map(|(path, _, _)| path.as_path()))?;
    Ok(())
}

fn link(dest: &Path, path: &Path, target: &Path, symbolic: bool) -> io::Result<()> {
    let parent = path.parent().ok_or_else(invalid)?;
    let base = if symbolic { parent } else { Path::new("") };
    let mut relative = base.to_owned();
    if target
        .to_str()
        .is_none_or(|value| value.contains(['\\', ':']))
    {
        return Err(invalid());
    }
    for part in target.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(value) => relative.push(value),
            Component::ParentDir if relative.pop() => {}
            _ => return Err(invalid()),
        }
    }
    let parent = dest.join(parent);
    if !canonicalize(parent)?.starts_with(canonicalize(dest)?) {
        return Err(invalid());
    }
    if symbolic {
        #[cfg(unix)]
        return std::os::unix::fs::symlink(target, dest.join(path));
        #[cfg(not(unix))]
        return Err(invalid());
    }
    let source = canonicalize(dest.join(relative))?;
    if !source.starts_with(canonicalize(dest)?) || !source.is_file() {
        return Err(invalid());
    }
    fs::hard_link(source, dest.join(path))
}

fn unzip(file: File, dest: &Path) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(file).map_err(io::Error::other)?;
    let mut total = 0;
    let mut links = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(io::Error::other)?;
        let path = PathBuf::from(entry.name());
        let size = entry.size();
        let mode = entry.unix_mode().unwrap_or(0o644);
        bounded(&mut total, size, index)?;
        if !safe_path(&path) {
            return Err(invalid());
        }
        let output = dest.join(&path);
        if entry.is_dir() {
            fs::create_dir_all(output)?;
        } else if entry.is_symlink() {
            if size > 4096 {
                return Err(invalid());
            }
            fs::create_dir_all(output.parent().ok_or_else(invalid)?)?;
            let mut target = String::new();
            entry.read_to_string(&mut target)?;
            links.push((path, target));
        } else {
            write_file(&mut entry, &output, size, mode)?;
        }
    }
    for (path, target) in &links {
        link(dest, path, Path::new(target), true)?;
    }
    verify_links(dest, links.iter().map(|(path, _)| path.as_path()))?;
    Ok(())
}

fn verify_links<'a>(dest: &Path, paths: impl Iterator<Item = &'a Path>) -> io::Result<()> {
    let root = canonicalize(dest)?;
    for path in paths {
        if !canonicalize(dest.join(path))?.starts_with(&root) {
            return Err(invalid());
        }
    }
    Ok(())
}
