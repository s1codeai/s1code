use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::{RecursiveMode, Watcher as _};
use s1_protocol::conditional::digest;
use s1_protocol::ids::ThreadId;
use s1_protocol::workstream::folder::FolderEntry;
use s1_protocol::{ErrorCode, RpcError};
use tokio::sync::Notify;

use super::folder::{Folder, publish};
use crate::engine::{Engine, blocking};
use crate::sync::LockExt;

const QUIET: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(5);

struct Told {
    revision: u64,
    listing: String,
}

#[derive(Default)]
pub(crate) struct Listings(Mutex<HashMap<ThreadId, Told>>);

impl Listings {
    pub(super) fn read(
        &self,
        engine: &Engine,
        project: &ThreadId,
    ) -> Result<(u64, Vec<FolderEntry>), RpcError> {
        let mut told = self.0.locked();
        let revision = engine.store().workstream_revision(project)?;
        let files = listing(engine, project)?;
        if told
            .get(project)
            .is_none_or(|told| told.revision != revision)
        {
            let listing = digest(&files)?;
            told.insert(project.clone(), Told { revision, listing });
        }
        Ok((revision, files))
    }

    fn moved_on(&self, engine: &Engine, project: &ThreadId) -> Result<bool, RpcError> {
        let told = self.0.locked();
        let listing = digest(&listing(engine, project)?)?;
        let told = told.get(project);
        if told.is_some_and(|told| told.listing == listing) {
            return Ok(false);
        }
        let revision = engine.store().workstream_revision(project)?;
        if told.is_none_or(|told| told.revision == revision) {
            engine.store().advance_workstream(project)?;
        }
        Ok(true)
    }
}

fn listing(engine: &Engine, project: &ThreadId) -> Result<Vec<FolderEntry>, RpcError> {
    Folder::of(&engine.home(), project)
        .listing()
        .map_err(RpcError::internal)
}

fn announce(engine: &Engine, project: &ThreadId) -> Result<(), RpcError> {
    if engine.workstream_listings.moved_on(engine, project)? {
        publish(engine, project)?;
    }
    Ok(())
}

pub(crate) async fn watch(engine: &Arc<Engine>, project: &ThreadId) {
    if engine.store().workstream_revision(project).is_err() {
        return;
    }
    let changed = Arc::new(Notify::new());
    let heard = changed.clone();
    let folder = Folder::of(&engine.home(), project);
    let watcher = folder
        .prepare()
        .map_err(notify::Error::io)
        .and_then(|()| {
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|event| event.kind.is_access()) {
                    return;
                }
                heard.notify_one();
            })
        })
        .and_then(|mut watcher| {
            watcher.watch(&folder.files(), RecursiveMode::Recursive)?;
            Ok(watcher)
        });
    let _watcher = match watcher {
        Ok(watcher) => watcher,
        Err(error) => {
            tracing::warn!(%project, %error, "could not watch the files of a project");
            return;
        }
    };
    loop {
        settled(&changed).await;
        let (engine, id) = (engine.clone(), project.clone());
        match blocking(move || announce(&engine, &id))
            .await
            .and_then(|result| result)
        {
            Ok(()) => (),
            Err(error) if error.code == ErrorCode::NotFound => return,
            Err(error) => {
                tracing::warn!(%project, %error, "could not read the changed files of a project");
            }
        }
        changed.notified().await;
    }
}

async fn settled(changed: &Notify) {
    let quiet = async {
        while tokio::time::timeout(QUIET, changed.notified())
            .await
            .is_ok()
        {}
    };
    let _ = tokio::time::timeout(LONGEST_WAIT, quiet).await;
}

#[cfg(test)]
mod tests {
    use s1_protocol::event::EnvEvent;
    use s1_provider::{AgentRegistry, Env};

    use super::super::folder::contents;
    use super::*;
    use crate::agent::launcher::Launcher;
    use crate::store::Store;
    use crate::store::fixtures::{make_project, new_thread};

    #[test]
    fn a_change_is_told_even_while_a_later_revision_is_not_announced_yet() {
        let home = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let launcher = Arc::new(Launcher::new(AgentRegistry::empty(), Env::new()));
        let engine = Engine::new(store.clone(), launcher, "files");
        engine.set_paths(crate::engine::DaemonPaths {
            home: home.path().into(),
            ..Default::default()
        });
        let place = store
            .create_project(home.path().to_str().unwrap(), "Demo", None, 1)
            .unwrap();
        let project = store
            .create_thread(new_thread(place.project_id), 1)
            .unwrap()
            .thread_id;
        make_project(&store, &project);
        let folder = Folder::of(&engine.home(), &project);
        folder.prepare().unwrap();
        let file = folder.files().join("page.html");
        let mut events = engine.hub().subscribe_env();
        let mut told = || {
            announce(&engine, &project).unwrap();
            let mut revisions = Vec::new();
            while let Ok(frame) = events.try_recv() {
                if let Some(EnvEvent::ThreadUpserted { thread }) = frame.env_event() {
                    revisions.push(thread.workstream.unwrap().revision);
                }
            }
            revisions
        };

        std::fs::write(&file, "one").unwrap();
        let read = contents(&engine, &project).unwrap().revision;
        assert!(told().is_empty());
        std::fs::write(&file, "second").unwrap();
        assert_eq!(told(), [read + 1]);

        contents(&engine, &project).unwrap();
        store.advance_workstream(&project).unwrap();
        assert!(told().is_empty());
        std::fs::write(&file, "the third").unwrap();
        assert_eq!(told(), [read + 2]);
        let last = contents(&engine, &project).unwrap();
        assert_eq!(last.files[0].size_bytes, 9);
        assert!(told().is_empty());
    }
}
