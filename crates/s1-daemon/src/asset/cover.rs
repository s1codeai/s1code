use std::collections::{HashMap, HashSet};
use std::fs::{DirBuilder, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use s1_protocol::asset::{AssetLocation, AssetPurpose, AssetUrlParams, PreviewKind};
use s1_protocol::platform::canonicalize;
use s1_protocol::remote::token_digest;
use s1_protocol::{ErrorCode, RpcError};

use super::{Grant, Granted, TTL_MS, open};
use crate::atomic_file::write_atomic;
use crate::browser::Scene;
use crate::engine::{Engine, blocking, configured_home};
use crate::sync::LockExt;

const LIMIT_BYTES: u64 = 64 * 1024 * 1024;
const REMEMBERED_REFUSALS: usize = 1000;

#[derive(Default)]
pub(super) struct Covers {
    making: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    refused: Mutex<HashSet<String>>,
}

impl Covers {
    fn refuse(&self, name: &str) {
        let mut refused = self.refused.locked();
        if refused.len() >= REMEMBERED_REFUSALS {
            refused.clear();
        }
        refused.insert(name.to_owned());
    }
}

fn scene(kind: PreviewKind, purpose: AssetPurpose) -> Result<Scene, RpcError> {
    let dark = match purpose {
        AssetPurpose::Cover => false,
        AssetPurpose::DarkCover => true,
        AssetPurpose::View | AssetPurpose::Download => return Err(ErrorCode::InvalidParams.into()),
    };
    match kind {
        PreviewKind::Html => Ok(Scene::Page { dark }),
        PreviewKind::Video => Ok(Scene::Video),
        PreviewKind::Image
        | PreviewKind::Audio
        | PreviewKind::Pdf
        | PreviewKind::Mermaid
        | PreviewKind::Model
        | PreviewKind::Text
        | PreviewKind::File => Err(ErrorCode::InvalidParams.into()),
    }
}

fn file_name(revision: &str, scene: Scene) -> String {
    let look = match scene {
        Scene::Page { dark: true } => "dark",
        Scene::Page { dark: false } => "light",
        Scene::Video => "video",
    };
    format!("{}.jpg", token_digest(format!("{revision}\n{look}")))
}

fn folder(home: &Path) -> io::Result<PathBuf> {
    let folder = home.join("covers");
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&folder)?;
    canonicalize(&folder)
}

fn used(path: &Path) -> bool {
    File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .is_ok()
}

fn prune(folder: &Path, limit: u64) -> io::Result<()> {
    let mut covers = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            covers.push((metadata.modified()?, metadata.len(), entry.path()));
        }
    }
    covers.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    for (_, size, path) in covers {
        total += size;
        if total > limit {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn keep(path: &Path, picture: &[u8]) -> io::Result<()> {
    write_atomic(path, |file| file.write_all(picture))?;
    if let Some(folder) = path.parent()
        && let Err(error) = prune(folder, LIMIT_BYTES)
    {
        tracing::warn!(%error, "could not clear old covers");
    }
    Ok(())
}

impl Engine {
    pub(crate) async fn asset_cover(
        self: &Arc<Self>,
        params: AssetUrlParams,
    ) -> Result<AssetLocation, RpcError> {
        let purpose = params.purpose;
        let source = self
            .granted(AssetUrlParams {
                purpose: AssetPurpose::View,
                ..params
            })
            .await?;
        let scene = scene(source.kind, purpose)?;
        let revision = source.revision.clone();
        let name = file_name(&revision, scene);
        let home = self.home();
        let home = configured_home(&home).ok_or(ErrorCode::NotFound)?;
        let path = folder(home).map_err(RpcError::internal)?.join(&name);
        if !used(&path) {
            self.make_cover(source, scene, &name, &path).await?;
        }
        let cover = open(&path).map_err(RpcError::internal)?;
        self.asset_location(Granted {
            size_bytes: cover.metadata.len(),
            grant: Grant {
                path,
                identity: cover.identity,
                expires_at: self.clock().now_ms() + TTL_MS,
                name,
                mime: "image/jpeg".into(),
                download: false,
                dependencies: false,
            },
            kind: PreviewKind::Image,
            revision,
        })
        .await
    }

    async fn make_cover(
        self: &Arc<Self>,
        source: Granted,
        scene: Scene,
        name: &str,
        path: &Path,
    ) -> Result<(), RpcError> {
        let making = &self.assets.covers.making;
        let turn = making.locked().entry(name.to_owned()).or_default().clone();
        let _turn = turn.lock().await;
        let made = self.make_cover_in_turn(source, scene, name, path).await;
        making.locked().remove(name);
        made
    }

    async fn make_cover_in_turn(
        self: &Arc<Self>,
        source: Granted,
        scene: Scene,
        name: &str,
        path: &Path,
    ) -> Result<(), RpcError> {
        let covers = &self.assets.covers;
        if used(path) {
            return Ok(());
        }
        if covers.refused.locked().contains(name) {
            return Err(ErrorCode::BrowserFailed.into());
        }
        let page = self.asset_location(source).await?;
        let browser = self.settings().browser;
        let taken = self
            .browsers
            .picture(&browser, &self.home(), &page.url, scene)
            .await;
        let picture = taken.inspect_err(|error| {
            tracing::info!(%error, ?scene, "no cover for this file");
            if matches!(
                error.code,
                ErrorCode::BrowserFailed | ErrorCode::BrowserTimeout
            ) {
                covers.refuse(name);
            }
        })?;
        let path = path.to_owned();
        blocking(move || keep(&path, &picture))
            .await?
            .map_err(RpcError::internal)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_full_folder_drops_the_covers_that_were_not_used_for_longest() {
        let home = tempfile::tempdir().unwrap();
        let folder = folder(home.path()).unwrap();
        let now = SystemTime::now();
        for (name, age) in [("old", 30), ("older", 40), ("new", 10)] {
            let path = folder.join(name);
            std::fs::write(&path, [0; 10]).unwrap();
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(now - Duration::from_secs(age))
                .unwrap();
        }
        assert!(used(&folder.join("older")));
        prune(&folder, 20).unwrap();
        assert!(folder.join("older").exists());
        assert!(folder.join("new").exists());
        assert!(!folder.join("old").exists());
        assert!(!used(&folder.join("old")));
    }

    #[test]
    fn a_cover_belongs_to_one_version_of_a_file_and_one_look() {
        let light = Scene::Page { dark: false };
        let names = [
            file_name("1", light),
            file_name("2", light),
            file_name("1", Scene::Page { dark: true }),
            file_name("1", Scene::Video),
        ];
        assert_eq!(HashSet::from(names.clone()).len(), names.len());
        assert_eq!(names[0], file_name("1", light));
        assert!(scene(PreviewKind::Image, AssetPurpose::Cover).is_err());
        assert!(scene(PreviewKind::Html, AssetPurpose::View).is_err());
    }
}
