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
    pub async fn load() -> Result<Vec<Saved>, Failure> {
        read(&folder()?)
    }
    fn read(dir: &Path) -> Result<Vec<Saved>, Failure> {
        let files = match std::fs::read_dir(dir) {
            Ok(files) => files,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_error) => return Err(Failure::Storage),
        };
        let mut rows = Vec::new();
        for entry in files {
            let path = entry.map_err(|_| Failure::Storage)?.path();
            if path.extension() != Some(std::ffi::OsStr::new("json")) {
                continue;
            }
            let row: Saved =
                serde_json::from_slice(&std::fs::read(&path).map_err(|_| Failure::Storage)?)
                    .map_err(|_| Failure::Storage)?;
            if path.file_stem() != Some(std::ffi::OsStr::new(&row.id)) {
                return Err(Failure::Storage);
            }
            rows.push(row);
        }
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(rows)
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
    pub async fn save(row: &Saved) -> Result<(), Failure> {
        let dir = folder()?;
        let _lock = lock(&dir)?;
        write(&dir, row)
    }
    pub async fn refresh(row: &Saved) -> Result<(), Failure> {
        let dir = folder()?;
        let _lock = lock(&dir)?;
        let bytes = match std::fs::read(file(&dir, &row.id)?) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_error) => return Err(Failure::Storage),
        };
        let current: Saved = serde_json::from_slice(&bytes).map_err(|_| Failure::Storage)?;
        if current.same_credential(row) {
            write(&dir, row)?
        }
        Ok(())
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
                id: "00000000-0000-4000-a000-000000000001".into(),
                label: "First".into(),
                paired_origin: "https://one.invalid".into(),
                routes: vec![],
                credential: super::super::super::Credential {
                    token: "private".into(),
                    issuing_network: None,
                },
                alternates: Default::default(),
            };
            write(dir.path(), &row).unwrap();
            row.label = "Renamed".into();
            row.paired_origin = "https://two.invalid".into();
            write(dir.path(), &row).unwrap();
            let rows = read(dir.path()).unwrap();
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
    pub async fn load() -> Result<Vec<Saved>, Failure> {
        super::super::web::host()?.load()
    }
    pub async fn save(row: &Saved) -> Result<(), Failure> {
        super::super::web::host()?.save(row)
    }
    pub async fn refresh(row: &Saved) -> Result<(), Failure> {
        let host = super::super::web::host()?;
        if host
            .load()?
            .iter()
            .any(|other| other.id == row.id && other.same_credential(row))
        {
            host.save(row)?
        }
        Ok(())
    }
    pub async fn remove(id: &str) -> Result<(), Failure> {
        super::super::web::host()?.remove(id)
    }
}
pub(super) use platform::refresh;
pub use platform::{load, remove, save};
