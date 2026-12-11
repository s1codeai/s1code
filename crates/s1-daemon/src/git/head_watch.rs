use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use notify::{Event, RecursiveMode, Watcher};
use s1_protocol::event::EnvEvent;
use s1_protocol::ids::{ProjectId, ThreadId};
use tokio::sync::{Notify, broadcast, watch};
use tokio::task::JoinHandle;

use crate::runtime::Shared;
use crate::store::{StoreError, StoreResult};
use crate::sync::LockExt;

use super::Git;
use super::thread_status::{self, CheckoutHead};

const INIT_PROBE_INTERVAL: Duration = Duration::from_millis(100);
const INIT_PROBES: u8 = 4;

#[derive(Default)]
pub(crate) struct HeadWatches(Mutex<HashMap<PathBuf, Weak<HeadWatch>>>);

type CheckoutObservation = Option<(CheckoutHead, Option<u64>)>;

struct HeadWatch {
    changed: Arc<Notify>,
    task: JoinHandle<()>,
}

impl Drop for HeadWatch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl HeadWatches {
    fn retain(&self, shared: &Shared, root: PathBuf) -> Arc<HeadWatch> {
        let mut watches = self.0.locked();
        if let Some(watch) = watches.get(&root).and_then(Weak::upgrade)
            && !watch.task.is_finished()
        {
            watch.changed.notify_one();
            return watch;
        }
        watches.retain(|_, watch| watch.strong_count() != 0);
        let changed = Arc::new(Notify::new());
        let task = tokio::spawn(watch_checkout(
            shared.clone(),
            root.clone(),
            changed.clone(),
        ));
        let watch = Arc::new(HeadWatch { changed, task });
        watches.insert(root, Arc::downgrade(&watch));
        watch
    }
}

pub(crate) async fn watch_thread(shared: &Shared, thread: &ThreadId) {
    let mut events = shared.hub.subscribe_env();
    let mut retained = None::<(PathBuf, Arc<HeadWatch>)>;
    loop {
        let project = match watch_target(shared, thread) {
            Ok((project, root)) => {
                if retained.as_ref().map(|(root, _)| root) != root.as_ref()
                    || retained
                        .as_ref()
                        .is_some_and(|(_, watch)| watch.task.is_finished())
                {
                    retained = root.map(|root| {
                        let watch = shared.head_watches.retain(shared, root.clone());
                        (root, watch)
                    });
                }
                project
            }
            Err(StoreError::NotFound(_)) => return,
            Err(error) => {
                tracing::warn!(%thread, %error, "could not resolve HEAD watch target");
                return;
            }
        };
        if !binding_changed(&mut events, thread, &project).await {
            return;
        }
    }
}

fn watch_target(shared: &Shared, thread: &ThreadId) -> StoreResult<(ProjectId, Option<PathBuf>)> {
    let thread = shared.store.thread(thread)?;
    let project = shared.store.project(&thread.project_id)?;
    Ok((
        project.project_id.clone(),
        thread_status::watch_root(&thread, &project),
    ))
}

async fn binding_changed(
    events: &mut broadcast::Receiver<s1_protocol::EventFrame>,
    id: &ThreadId,
    project_id: &ProjectId,
) -> bool {
    loop {
        match events.recv().await {
            Ok(frame) => {
                if let Some(event) = frame.env_event()
                    && affects_binding(event, id, project_id)
                {
                    return true;
                }
            }
            Err(broadcast::error::RecvError::Lagged(_)) => return true,
            Err(broadcast::error::RecvError::Closed) => return false,
        }
    }
}

fn affects_binding(event: EnvEvent, id: &ThreadId, project_id: &ProjectId) -> bool {
    use EnvEvent::ThreadUpserted;

    match event {
        ThreadUpserted { thread } => thread.thread_id == *id,
        EnvEvent::ThreadRemoved { thread_id } => thread_id == *id,
        EnvEvent::ProjectUpserted { project } => project.project_id == *project_id,
        EnvEvent::ProjectRemoved {
            project_id: removed,
        } => removed == *project_id,
        EnvEvent::PermissionPending { .. }
        | EnvEvent::PermissionResolved { .. }
        | EnvEvent::ProjectClonesChanged { .. }
        | EnvEvent::AgentsChanged { .. }
        | EnvEvent::SettingsChanged { .. }
        | EnvEvent::GitAutoPulled { .. }
        | EnvEvent::WorktreeCleanupUpdated { .. }
        | EnvEvent::WorktreeDiskPressureChanged { .. }
        | EnvEvent::DaemonUpdateChanged { .. }
        | EnvEvent::StewardUpdated { .. }
        | EnvEvent::StewardProposalUpdated { .. }
        | EnvEvent::StewardDigestReady { .. }
        | EnvEvent::ScheduledTaskUpserted { .. }
        | EnvEvent::ScheduledTaskDeleted { .. } => false,
    }
}

async fn watch_checkout(shared: Shared, root: PathBuf, changed: Arc<Notify>) {
    let env_path = shared.launcher.env().get("PATH").map(String::as_str);
    let git = Git::new(&root, env_path);
    let (send, observations) = watch::channel(None);
    tokio::select! {
        result = observe_head(&shared, &root, &git, changed, send) => {
            if let Err(error) = result {
                tracing::warn!(path = %root.display(), %error, "could not watch Git HEAD");
            }
        }
        () = refresh_status(&shared, &root, &git, observations) => {}
        () = super::background_fetch::run(&shared, &root, &git) => {}
    }
}

async fn refresh_status(
    shared: &Shared,
    root: &Path,
    git: &Git,
    mut observations: watch::Receiver<CheckoutObservation>,
) {
    while observations.changed().await.is_ok() {
        let head = observations.borrow_and_update().clone();
        if let Some((head, revision)) = head
            && let Err(error) =
                thread_status::refresh_checkout(shared, root, git, &head, revision).await
        {
            tracing::warn!(path = %root.display(), %error, "could not refresh watched Git status");
        }
    }
}

async fn observe_head(
    shared: &Shared,
    root: &Path,
    git: &Git,
    changed: Arc<Notify>,
    observations: watch::Sender<CheckoutObservation>,
) -> notify::Result<()> {
    if !root.is_dir() {
        return Ok(());
    }
    let layout = Arc::new(Notify::new());
    let refs_changed = Arc::new(AtomicBool::new(false));
    let handle = {
        let root = root.to_owned();
        let layout = layout.clone();
        let changed = changed.clone();
        let refs_changed = refs_changed.clone();
        move |event| signal_event(&root, event, &layout, &changed, &refs_changed)
    };
    let mut watcher = notify::recommended_watcher(handle)?;
    watcher.watch(root, RecursiveMode::NonRecursive)?;
    let mut directories = BTreeMap::new();
    let mut rediscover = true;
    let mut is_repo = false;
    let mut init_probes = 0;
    let mut revision = None;
    loop {
        if !root.is_dir() {
            return Ok(());
        }
        if rediscover || !is_repo {
            let (found_repo, wanted) = git_directories(root, git).await;
            update_watches(&mut watcher, &mut directories, wanted);
            is_repo = found_repo;
        }
        if refs_changed.swap(false, Ordering::Relaxed) {
            revision = Some(shared.fetches.next_revision());
        }
        let head = if is_repo {
            let _reservation = shared.checkout_lock(root).lock_owned().await;
            match thread_status::publish_checkout_branch(shared, root, git).await {
                Ok(head) => Some(head),
                Err(error) => {
                    tracing::warn!(path = %root.display(), %error, "could not publish watched Git branch");
                    None
                }
            }
        } else {
            Some(CheckoutHead::NoRepository)
        };
        observations.send_replace(head.map(|head| (head, revision)));
        let awaiting_init = !is_repo && init_probes < INIT_PROBES && root.join(".git").exists();
        rediscover = tokio::select! {
            biased;
            () = layout.notified() => {
                init_probes = 0;
                true
            }
            () = changed.notified() => false,
            () = tokio::time::sleep(INIT_PROBE_INTERVAL), if awaiting_init => {
                init_probes += 1;
                true
            }
        };
    }
}

fn signal_event(
    root: &Path,
    event: notify::Result<Event>,
    layout: &Notify,
    changed: &Notify,
    refs_changed: &AtomicBool,
) {
    let event = match event {
        Ok(event) => event,
        Err(error) => {
            tracing::warn!(path = %root.display(), %error, "Git HEAD watch read failed");
            layout.notify_one();
            return;
        }
    };
    if event.kind.is_access() {
        return;
    }
    let rescan = event.need_rescan();
    if rescan || event.paths.iter().any(|path| is_ref_path(path)) {
        refs_changed.store(true, Ordering::Relaxed);
        changed.notify_one();
    }
    if rescan
        || event.paths.iter().any(|path| {
            path == root || matches!(name(path), Some(".git" | "commondir" | "reftable"))
        })
    {
        layout.notify_one();
    } else if event.paths.iter().any(|path| {
        matches!(name(path), Some("HEAD" | "index" | "tables.list"))
            || event.kind.is_remove() && matches!(name(path), Some("HEAD.lock" | "index.lock"))
    }) {
        changed.notify_one();
    }
}

fn is_ref_path(path: &Path) -> bool {
    if matches!(name(path), Some("packed-refs" | "tables.list")) {
        return true;
    }
    path.extension().is_none_or(|suffix| suffix != "lock")
        && path.ancestors().any(|entry| {
            ["refs/heads", "refs/remotes", "refs/tags"]
                .into_iter()
                .any(|prefix| entry.ends_with(prefix))
        })
}

fn name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

async fn git_directories(root: &Path, git: &Git) -> (bool, BTreeMap<PathBuf, RecursiveMode>) {
    let mut dirs = BTreeMap::new();
    let args = ["rev-parse", "--path-format=absolute", "--git-path", "HEAD"];
    if let Some(head) = git.line(&args).await
        && let Some(admin) = Path::new(&head).parent()
        && admin != root
    {
        dirs.insert(admin.to_owned(), RecursiveMode::NonRecursive);
        dirs.insert(admin.join("reftable"), RecursiveMode::NonRecursive);
        if let Some(common) = git
            .line(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .await
        {
            let common = PathBuf::from(common);
            dirs.insert(common.join("reftable"), RecursiveMode::NonRecursive);
            dirs.insert(common.join("refs"), RecursiveMode::Recursive);
            dirs.insert(common, RecursiveMode::NonRecursive);
        }
        dirs.retain(|dir, _| dir.is_dir());
        return (true, dirs);
    }
    let marker = root.join(".git");
    if marker.is_dir() {
        dirs.insert(marker, RecursiveMode::NonRecursive);
    }
    (false, dirs)
}

fn update_watches(
    watcher: &mut impl Watcher,
    installed: &mut BTreeMap<PathBuf, RecursiveMode>,
    wanted: BTreeMap<PathBuf, RecursiveMode>,
) {
    for (path, _) in std::mem::take(installed) {
        if let Err(error) = watcher.unwatch(&path)
            && !matches!(error.kind, notify::ErrorKind::WatchNotFound)
        {
            tracing::warn!(path = %path.display(), %error, "could not release Git metadata watch");
        }
    }
    for (path, mode) in wanted {
        match watcher.watch(&path, mode) {
            Ok(()) => {
                installed.insert(path, mode);
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "could not watch Git metadata")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::launcher::Launcher;
    use crate::engine::Engine;
    use crate::git::{repo, repo::GitError};
    use crate::store::Store;
    use s1_provider::{AgentRegistry, Env};

    async fn next_head(observations: &mut watch::Receiver<CheckoutObservation>) -> CheckoutHead {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                observations.changed().await.unwrap();
                if let Some((head, _)) = observations.borrow_and_update().clone() {
                    return head;
                }
            }
        })
        .await
        .expect("HEAD observation")
    }

    async fn observes_init_and_external_head_replacement(reftable: bool) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let engine = Engine::new(
            Arc::new(Store::open_in_memory().unwrap()),
            Arc::new(Launcher::new(AgentRegistry::empty(), Env::new())),
            "head-watch",
        );
        let git = Git::new(&root, None);
        let (send, mut heads) = watch::channel(None);
        let observing = observe_head(
            engine.runtime_shared(),
            &root,
            &git,
            Arc::new(Notify::new()),
            send,
        );
        let exercise = async {
            assert!(matches!(
                next_head(&mut heads).await,
                CheckoutHead::NoRepository
            ));
            let mut args = vec!["init", "-q", "-b", "initial"];
            if reftable {
                args.push("--ref-format=reftable");
            }
            match repo::git(&root, &args).await {
                Ok(_) => {}
                Err(GitError::Failed(detail)) if reftable && detail.contains("unknown option") => {
                    return;
                }
                Err(error) => panic!("Git init failed: {error}"),
            }
            for branch in ["initial", "alternate", "back"] {
                if branch != "initial" {
                    let reference = format!("refs/heads/{branch}");
                    repo::git(&root, &["symbolic-ref", "HEAD", &reference])
                        .await
                        .unwrap();
                }
                loop {
                    let head = next_head(&mut heads).await;
                    if matches!(head, CheckoutHead::Repository(Some(seen)) if seen == branch) {
                        break;
                    }
                }
            }
        };
        tokio::select! {
            result = observing => panic!("watch ended: {result:?}"),
            () = exercise => {}
        }
    }

    #[tokio::test]
    async fn head_watch_awaits_git_init_and_observes_atomic_head_replacement() {
        observes_init_and_external_head_replacement(false).await;
    }

    #[tokio::test]
    async fn head_watch_observes_reftable_updates() {
        observes_init_and_external_head_replacement(true).await;
    }
}
