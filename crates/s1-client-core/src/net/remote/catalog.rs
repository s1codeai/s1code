use super::{Failure, Saved};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub enum CatalogRow {
    Environment(Box<Saved>),
    Removed { removed_id: String, revision: u64 },
    LocalPin { local_pinned: bool, revision: u64 },
}

#[cfg(not(target_arch = "wasm32"))]
impl CatalogRow {
    fn key(&self) -> &str {
        match self {
            Self::Environment(row) => &row.id,
            Self::Removed { removed_id, .. } => removed_id,
            Self::LocalPin { .. } => "local",
        }
    }
    fn revision(&self) -> u64 {
        match self {
            Self::Environment(row) => row.revision,
            Self::Removed { revision, .. } | Self::LocalPin { revision, .. } => *revision,
        }
    }
}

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
            let data = match std::fs::read(&path) {
                Ok(data) => data,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(_) => return Err(Failure::Storage),
            };
            match serde_json::from_slice::<CatalogRow>(&data) {
                Ok(row) if path.file_stem() == Some(std::ffi::OsStr::new(row.key())) => {
                    catalog.push(row)
                }
                Ok(_) | Err(_) => catalog.invalid = true,
            }
        }
        catalog.entries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(catalog)
    }
    fn file(dir: &Path, id: &str) -> Result<PathBuf, Failure> {
        if id == "local" {
            return Ok(dir.join("local.json"));
        }
        let id = uuid::Uuid::parse_str(id).map_err(|_| Failure::InvalidLink)?;
        Ok(dir.join(format!("{id}.json")))
    }
    fn lock(dir: &Path) -> Result<std::fs::File, Failure> {
        #[cfg(unix)]
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::create_dir_all(dir).map_err(|_| Failure::Storage)?;
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        options.mode(0o600);
        let lock = options
            .open(dir.join(".lock"))
            .map_err(|_| Failure::Storage)?;
        lock.lock().map_err(|_| Failure::Storage)?;
        Ok(lock)
    }
    pub(in crate::net::remote) async fn change(
        id: &str,
        expected: Option<u64>,
        next: Option<&CatalogRow>,
        generation: Option<&str>,
    ) -> Result<bool, Failure> {
        let dir = folder()?;
        let _lock = lock(&dir)?;
        if let Some(generation) = generation {
            super::super::account::Storage::local()?.require_generation(generation)?;
        }
        let path = file(&dir, id)?;
        let current = match std::fs::read(&path) {
            Ok(data) => Some(
                serde_json::from_slice::<CatalogRow>(&data)
                    .map_err(|_| Failure::Storage)?
                    .revision(),
            ),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(_) => return Err(Failure::Storage),
        };
        if current != expected {
            return Ok(false);
        }
        if let Some(row) = next {
            write(&dir, row)?;
        } else if current.is_some() {
            std::fs::remove_file(path).map_err(|_| Failure::Storage)?;
        }
        Ok(true)
    }
    pub(in crate::net::remote) fn prepare_account_change(
        home: &Path,
        forget_removed: bool,
    ) -> Result<std::fs::File, Failure> {
        let dir = home.join("environments");
        let guard = lock(&dir)?;
        let cleanup = read(&dir)?.account_change(forget_removed)?;
        for (id, row) in cleanup.changes {
            if let Some(row) = row {
                write(&dir, &row)?;
            } else {
                std::fs::remove_file(file(&dir, &id)?).map_err(|_| Failure::Storage)?;
            }
        }
        Ok(guard)
    }

    fn write(dir: &Path, row: &CatalogRow) -> Result<(), Failure> {
        let path = file(dir, row.key())?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| Failure::Storage)?;
        temp.write_all(&serde_json::to_vec(row).map_err(|_| Failure::Storage)?)
            .map_err(|_| Failure::Storage)?;
        temp.as_file().sync_all().map_err(|_| Failure::Storage)?;
        temp.persist(path).map_err(|_| Failure::Storage)?;
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn reloads_and_repairs_one_private_file_per_identity() {
            #[cfg(unix)]
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let mut row = Saved {
                connection_revision: None,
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
            write(dir.path(), &CatalogRow::Environment(Box::new(row.clone()))).unwrap();
            row.label = "Renamed".into();
            row.paired_origin = "https://two.invalid".into();
            write(dir.path(), &CatalogRow::Environment(Box::new(row.clone()))).unwrap();
            let rows = read(dir.path()).unwrap().entries;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].label, "Renamed");
            #[cfg(unix)]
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
    pub(in crate::net::remote) async fn change(
        id: &str,
        expected: Option<u64>,
        next: Option<&CatalogRow>,
        generation: Option<&str>,
    ) -> Result<bool, Failure> {
        super::super::web::host()?
            .change(id, expected, next, generation)
            .await
    }
}

#[derive(Default)]
pub struct Catalog {
    pub entries: Vec<Saved>,
    pub invalid: bool,
    pub removed: BTreeMap<String, u64>,
    pub local_pin: Option<(bool, u64)>,
}

impl Catalog {
    pub(super) fn account_change(self, forget_removed: bool) -> Result<CatalogCleanup, Failure> {
        if self.invalid {
            return Err(Failure::Storage);
        }
        let mut expected = self.removed.clone();
        let mut changes: BTreeMap<_, _> = if forget_removed {
            self.removed.into_keys().map(|id| (id, None)).collect()
        } else {
            BTreeMap::new()
        };
        if let Some((_, rev)) = self.local_pin {
            expected.insert("local".into(), rev);
        }
        for mut row in self.entries {
            expected.insert(row.id.clone(), row.revision);
            if !row.routes.iter().any(|r| r.connect) {
                continue;
            }
            let id = row.id.clone();
            let next = if row.remove_relay_routes()? {
                row.revision = next_revision(Some(row.revision))?;
                row.connection_revision = None;
                Some(CatalogRow::Environment(Box::new(row)))
            } else {
                None
            };
            changes.insert(id, next);
        }
        Ok(CatalogCleanup { expected, changes })
    }

    pub fn push(&mut self, row: CatalogRow) {
        match row {
            CatalogRow::Environment(env) => self.entries.push(*env),
            CatalogRow::Removed {
                removed_id,
                revision,
            } => {
                self.removed.insert(removed_id, revision);
            }
            CatalogRow::LocalPin {
                local_pinned,
                revision,
            } => self.local_pin = Some((local_pinned, revision)),
        }
    }
}
#[derive(Serialize)]
pub struct CatalogCleanup {
    expected: BTreeMap<String, u64>,
    changes: BTreeMap<String, Option<CatalogRow>>,
}

pub(super) use platform::change;
pub use platform::load_report;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use platform::prepare_account_change;

pub async fn load() -> Result<Vec<Saved>, Failure> {
    let report = load_report().await?;
    if report.invalid {
        return Err(Failure::Storage);
    }
    Ok(report.entries)
}

fn next_revision(previous: Option<u64>) -> Result<u64, Failure> {
    previous.unwrap_or(0).checked_add(1).ok_or(Failure::Storage)
}

pub(super) async fn save(
    expected: Option<u64>,
    entry: &mut Saved,
    connection_revision: Option<u64>,
) -> Result<bool, Failure> {
    entry.revision = next_revision(expected)?;
    entry.connection_revision = connection_revision;
    let owner = std::iter::once(&entry.credential)
        .chain(entry.alternates.values())
        .find_map(|c| c.connect.as_ref())
        .map(|t| t.account_generation.as_str());
    change(
        &entry.id,
        expected,
        Some(&CatalogRow::Environment(Box::new(entry.clone()))),
        owner,
    )
    .await
}
pub(super) async fn persist(previous: Option<&Saved>, entry: &mut Saved) -> Result<bool, Failure> {
    save(previous.map(Saved::revision), entry, None).await
}

pub async fn remove(id: &str) -> Result<(), Failure> {
    loop {
        let report = load_report().await?;
        let Some(entry) = report.entries.iter().find(|r| r.id == id) else {
            return Ok(());
        };
        let row = CatalogRow::Removed {
            removed_id: id.into(),
            revision: next_revision(Some(entry.revision))?,
        };
        if change(id, Some(entry.revision), Some(&row), None).await? {
            return Ok(());
        }
    }
}
pub async fn pin_local(pinned: bool) -> Result<(), Failure> {
    loop {
        let previous = load_report().await?.local_pin.map(|(_, rev)| rev);
        let next = CatalogRow::LocalPin {
            local_pinned: pinned,
            revision: next_revision(previous)?,
        };
        if change("local", previous, Some(&next), None).await? {
            return Ok(());
        }
    }
}
