use super::{Failure, Saved};

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use super::*;
    use std::io::{ErrorKind, Write};
    use std::path::{Path, PathBuf};
    fn folder() -> Result<PathBuf, Failure> {
        super::super::super::application_home()
            .map(|p| p.join("environments"))
            .ok_or(Failure::Storage)
    }
    pub async fn load_report() -> Result<super::Catalog, Failure> {
        read(&folder()?)
    }
    fn read(dir: &Path) -> Result<super::Catalog, Failure> {
        let files = match std::fs::read_dir(dir) {
            Ok(files) => files,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(super::Catalog::default()),
            Err(_error) => return Err(Failure::Storage),
        };
        let mut catalog = super::Catalog::default();
        for entry in files {
            let path = entry.map_err(|_| Failure::Storage)?.path();
            if path.extension() != Some(std::ffi::OsStr::new("json")) {
                continue;
            }
            let data = std::fs::read(&path).map_err(|_| Failure::Storage)?;
            match serde_json::from_slice::<Saved>(&data) {
                Ok(row) if path.file_stem() == Some(std::ffi::OsStr::new(&row.id)) => {
                    catalog.entries.push(row)
                }
                Ok(_) | Err(_) => catalog.invalid = true,
            }
        }
        catalog.entries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(catalog)
    }
    fn file(dir: &Path, id: &str) -> Result<PathBuf, Failure> {
        let id = uuid::Uuid::parse_str(id).map_err(|_| Failure::InvalidLink)?;
        Ok(dir.join(format!("{id}.json")))
    }
    fn lock(dir: &Path) -> Result<std::fs::File, Failure> {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::create_dir_all(dir).map_err(|_| Failure::Storage)?;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join(".lock"))
            .map_err(|_| Failure::Storage)?;
        lock.lock().map_err(|_| Failure::Storage)?;
        Ok(lock)
    }
    pub(super) async fn compare_write(
        previous: Option<&Saved>,
        row: &Saved,
    ) -> Result<bool, Failure> {
        let dir = folder()?;
        let _lock = lock(&dir)?;
        let current: Option<Saved> = match std::fs::read(file(&dir, &row.id)?) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes).map_err(|_| Failure::Storage)?),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(_e) => return Err(Failure::Storage),
        };
        if current.as_ref().map(|r| (&r.credential.token, r.revision))
            != previous.map(|r| (&r.credential.token, r.revision))
        {
            return Ok(false);
        }
        write(&dir, row)?;
        Ok(true)
    }
    fn write(dir: &Path, row: &Saved) -> Result<(), Failure> {
        std::fs::create_dir_all(dir).map_err(|_| Failure::Storage)?;
        let path = file(dir, &row.id)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| Failure::Storage)?;
        temp.write_all(&serde_json::to_vec(row).map_err(|_| Failure::Storage)?)
            .map_err(|_| Failure::Storage)?;
        temp.as_file().sync_all().map_err(|_| Failure::Storage)?;
        temp.persist(path).map_err(|_| Failure::Storage)?;
        Ok(())
    }
    pub async fn remove(id: &str) -> Result<(), Failure> {
        let dir = folder()?;
        let _lock = lock(&dir)?;
        let path = file(&dir, id)?;
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(_error) => Err(Failure::Storage),
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn reloads_and_repairs_one_private_file_per_identity() {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let mut row = Saved {
                revision: 0,
                preferences: Default::default(),
                server_version: None,
                ssh_targets: vec![],
                id: "00000000-0000-4000-a000-000000000001".into(),
                label: "First".into(),
                paired_origin: "https://one.invalid".into(),
                routes: vec![],
                credential: super::super::super::Credential {
                    connect: None,
                    proof_expires_at: None,
                    token: "private".into(),
                    issuing_network: None,
                },
                alternates: Default::default(),
            };
            write(dir.path(), &row).unwrap();
            row.label = "Renamed".into();
            row.paired_origin = "https://two.invalid".into();
            write(dir.path(), &row).unwrap();
            let rows = read(dir.path()).unwrap().entries;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].label, "Renamed");
            assert_eq!(
                file(dir.path(), &row.id)
                    .unwrap()
                    .metadata()
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert!(file(dir.path(), "../another").is_err());
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use super::*;
    pub async fn load_report() -> Result<super::Catalog, Failure> {
        super::super::web::host()?.load().await
    }
    pub(super) async fn compare_write(
        previous: Option<&Saved>,
        row: &Saved,
    ) -> Result<bool, Failure> {
        super::super::web::host()?
            .write(row, previous.map(|r| r.revision))
            .await
    }
    pub async fn remove(id: &str) -> Result<(), Failure> {
        super::super::web::host()?.remove(id).await
    }
}

#[derive(Default)]
pub struct Catalog {
    pub entries: Vec<Saved>,
    pub invalid: bool,
}
pub use platform::{load_report, remove};
pub async fn load() -> Result<Vec<Saved>, Failure> {
    let report = load_report().await?;
    if report.invalid {
        return Err(Failure::Storage);
    }
    Ok(report.entries)
}
pub(super) async fn persist(previous: Option<&Saved>, entry: &mut Saved) -> Result<bool, Failure> {
    entry.revision =
        previous.map_or(Ok(1), |r| r.revision.checked_add(1).ok_or(Failure::Storage))?;
    platform::compare_write(previous, entry).await
}
