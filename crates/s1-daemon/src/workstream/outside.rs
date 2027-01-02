mod github;
mod judge;
mod mentions;
mod rounds;
mod start;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::RpcError;
use s1_protocol::ids::{ThreadId, WatchId};
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::workstream::WorkstreamRefusal;
use s1_protocol::workstream::card::Topic;
use s1_protocol::workstream::feed::Basis;
use s1_protocol::workstream::folder::MEMORY_INDEX;
use s1_protocol::workstream::watch::{
    DAILY_LOOK, WATCHES, WatchBlock, WatchEdit, WatchEditParams, WatchKind, WatchOrigin,
    WorkstreamWatches, repository_name,
};

use super::folder::{Folder, publish, refused};
use super::model::{Silence, cut};
use super::{clock, memory};
use crate::engine::Engine;
use crate::forge::{Error, GitHubHost};
use crate::git::Git;
use crate::store::{NewWatch, StoreResult, StoredWatch};
use crate::sync::LockExt;
use github::GitHub;
use judge::Inside;

const CHECK: Duration = Duration::from_secs(15 * 60);
const HOUR: Timestamp = 60 * 60 * 1_000;
const DAY: Timestamp = 24 * HOUR;
const LOOK_BACK: Timestamp = 7 * DAY;
const TRY_AGAIN: Timestamp = HOUR;
const RESTING: Timestamp = 14 * DAY;
const BRIEF_SHOWN: usize = 2_000;
const README_SHOWN: usize = 2_500;
const GOALS: usize = 40;
const CHATS: usize = 12;
const REQUEST_SHOWN: usize = 200;

#[derive(Default)]
pub(crate) struct Looks {
    alarm: tokio::sync::Notify,
    asked: Mutex<HashSet<WatchId>>,
    not_before: Mutex<HashMap<ThreadId, Timestamp>>,
}

struct Place {
    root: PathBuf,
    git: Git,
    own: Option<(GitHubHost, String)>,
    brief: String,
    index: String,
}

impl Place {
    async fn of(engine: &Engine, project: &ThreadId) -> StoreResult<Self> {
        let root = engine.runtime_shared().checkout_path(project)?;
        let git = engine.git_at(&root);
        let folder = Folder::of(&engine.home(), project);
        Ok(Self {
            own: git
                .github_repository()
                .await
                .map(|repo| (repo.host, format!("{}/{}", repo.owner, repo.name))),
            root,
            git,
            brief: folder.brief().unwrap_or_default(),
            index: folder.memory_text(MEMORY_INDEX).unwrap_or_default(),
        })
    }

    fn own_name(&self) -> Option<&str> {
        self.own.as_ref().map(|(_, name)| name.as_str())
    }

    fn described(&self, title: &str) -> String {
        let readme = std::fs::read_to_string(self.root.join("README.md")).unwrap_or_default();
        [
            format!("Name: {title}"),
            format!("Instructions:\n{}", cut(self.brief.trim(), BRIEF_SHOWN)),
            format!("README:\n{}", cut(readme.trim(), README_SHOWN)),
        ]
        .join("\n\n")
    }

    fn inside(&self, engine: &Engine, project: &ThreadId) -> StoreResult<Vec<Inside>> {
        let goals = self
            .brief
            .lines()
            .map(|line| line.trim().trim_start_matches(['-', '*', '#', ' ']))
            .filter(|line| !line.is_empty())
            .take(GOALS)
            .map(|line| Inside {
                line: format!("Goal: {line}"),
                basis: Basis::Brief { text: line.into() },
            });
        let mut chats = Vec::new();
        for id in engine.store().project_chats(project)? {
            let chat = engine.store().thread(&id)?;
            if !chat.archived && !chat.organization.is_done() && !chat.title.is_empty() {
                chats.push(chat);
            }
        }
        chats.sort_by_key(|chat| std::cmp::Reverse(chat.updated_at));
        chats.truncate(CHATS);
        let mut inside: Vec<Inside> = goals.collect();
        for chat in chats {
            let asked = engine
                .store()
                .first_request(&chat.thread_id)?
                .unwrap_or_default();
            let asked = asked.split_whitespace().collect::<Vec<_>>().join(" ");
            inside.push(Inside {
                line: format!("Chat “{}”: {}", chat.title, cut(&asked, REQUEST_SHOWN)),
                basis: Basis::Chat {
                    thread_id: chat.thread_id,
                },
            });
        }
        inside.extend(
            memory::lines(&self.index)
                .filter(|line| !line.learned())
                .map(|line| Inside {
                    line: format!("Memory: {}", line.text),
                    basis: Basis::Memory {
                        text: line.text.to_owned(),
                    },
                }),
        );
        Ok(inside)
    }
}

fn public() -> Result<GitHubHost, Error> {
    GitHubHost::parse("github.com")
}

fn on_github(engine: &Engine) -> Result<GitHub<'_>, Error> {
    Ok(GitHub {
        forge: engine.forge(),
        host: public()?,
    })
}

fn silent(silence: Silence) -> WatchBlock {
    match silence {
        Silence::NoModel => WatchBlock::NoModel,
        Silence::Failed => WatchBlock::Unavailable,
    }
}

pub(crate) fn seed(engine: &Engine, project: &ThreadId) -> StoreResult<()> {
    let at = engine.clock().now_ms();
    for kind in [WatchKind::Findings, WatchKind::Daily] {
        engine
            .store()
            .add_watch(project, &watch(kind, WatchOrigin::Project, at), at)?;
    }
    engine.workstream_looks.alarm.notify_one();
    Ok(())
}

pub(crate) fn start(engine: &Arc<Engine>) -> StoreResult<()> {
    for project in engine.store().workstream_ids()? {
        seed(engine, &project)?;
    }
    let engine = Arc::downgrade(engine);
    tokio::spawn(async move {
        while let Some(engine) = engine.upgrade() {
            let now = engine.clock().now_ms();
            if let Err(error) = engine.look_outside(now).await {
                tracing::warn!(%error, "looking outside a project failed");
            }
            let wait = clock::at_most(CHECK, engine.clock().now_ms(), &[DAILY_LOOK]);
            let alarm = engine.workstream_looks.alarm.notified();
            let _ = tokio::time::timeout(wait, alarm).await;
        }
    });
    Ok(())
}

fn watch(kind: WatchKind, origin: WatchOrigin, since: Timestamp) -> NewWatch<'static> {
    NewWatch {
        kind,
        origin,
        enabled: origin != WatchOrigin::Found,
        repository: None,
        place: None,
        waits: &[],
        since,
    }
}

pub(crate) fn follow_all(engine: &Engine, project: &ThreadId) -> Result<(), RpcError> {
    let store = engine.store();
    let since = engine.clock().now_ms() - LOOK_BACK;
    for stored in store.watches(project)? {
        if stored.watch.origin == WatchOrigin::Found && !stored.watch.enabled {
            store.switch_watch(project, &stored.watch.watch_id, true, since)?;
        }
    }
    engine.workstream_looks.alarm.notify_one();
    Ok(publish(engine, project)?)
}

fn rests(project: &ThreadSummary, now: Timestamp) -> bool {
    project.archived || project.organization.is_done() || now - project.updated_at > RESTING
}

fn is_due(stored: &StoredWatch, muted: &[Topic], now: Timestamp) -> bool {
    let watch = &stored.watch;
    if watch
        .kind
        .topic()
        .is_some_and(|topic| muted.contains(&topic))
    {
        return false;
    }
    let every_hour = match watch.kind {
        WatchKind::Findings | WatchKind::Daily => return false,
        WatchKind::Repository => true,
        WatchKind::Upstream | WatchKind::Peer => watch.blocked.is_some(),
    };
    if !watch.enabled {
        return false;
    }
    match watch.looked_at {
        None => true,
        Some(at) if every_hour => now - at >= HOUR,
        Some(at) => clock::day_of(at) != clock::day_of(now) && !clock::before(now, DAILY_LOOK),
    }
}

impl Engine {
    pub async fn look_outside(self: &Arc<Self>, now: Timestamp) -> StoreResult<()> {
        for project in self.store().workstream_ids()? {
            let thread = self.store().thread(&project)?;
            let rests = rests(&thread, now);
            if !rests {
                start::look_around(self, &thread, now).await?;
            }
            let asked = self.workstream_looks.asked.locked().clone();
            let around = self.store().looked_around_at(&project)?.is_some();
            let muted = self.store().muted_topics(&project)?;
            let due: Vec<StoredWatch> = self
                .store()
                .watches(&project)?
                .into_iter()
                .filter(|stored| {
                    let ready = around || stored.watch.kind != WatchKind::Upstream;
                    asked.contains(&stored.watch.watch_id)
                        || (!rests && ready && is_due(stored, &muted, now))
                })
                .collect();
            if due.is_empty() {
                continue;
            }
            let looked: Vec<WatchId> = due.iter().map(|due| due.watch.watch_id.clone()).collect();
            let done = rounds::look(self, &thread, due, now).await;
            self.workstream_looks
                .asked
                .locked()
                .retain(|id| !looked.contains(id));
            done?;
            publish(self, &project)?;
        }
        Ok(())
    }

    pub(crate) fn workstream_watches(
        &self,
        project: &ThreadId,
    ) -> Result<WorkstreamWatches, RpcError> {
        let mut shown = self.store().shown_watches(project)?;
        let asked = self.workstream_looks.asked.locked();
        for watch in &mut shown.watches {
            watch.looking = asked.contains(&watch.watch_id);
        }
        Ok(shown)
    }

    pub(crate) async fn edit_workstream_watch(
        self: &Arc<Self>,
        params: WatchEditParams,
    ) -> Result<WorkstreamWatches, RpcError> {
        let project = &params.thread_id;
        let now = self.clock().now_ms();
        match params.edit {
            WatchEdit::Switch { watch_id, enabled } => {
                self.store()
                    .switch_watch(project, &watch_id, enabled, now - LOOK_BACK)?;
            }
            WatchEdit::Add { repository } => {
                self.add_repository(project, &repository, now).await?;
            }
            WatchEdit::Look { watch_id } => {
                self.workstream_looks.asked.locked().insert(watch_id);
            }
            WatchEdit::Remove { watch_id } => self.store().remove_watch(project, &watch_id)?,
            WatchEdit::Topic { topic, enabled } => {
                self.store().switch_topic(project, topic, enabled)?;
            }
        }
        self.workstream_looks.alarm.notify_one();
        publish(self, project)?;
        self.workstream_watches(project)
    }

    async fn add_repository(
        &self,
        project: &ThreadId,
        repository: &str,
        now: Timestamp,
    ) -> Result<(), RpcError> {
        let name =
            repository_name(repository).ok_or_else(|| refused(WorkstreamRefusal::WatchName))?;
        let known = self.store().watches(project)?;
        if known.len() >= WATCHES {
            return Err(refused(WorkstreamRefusal::WatchesFull));
        }
        let failed = |error: Error| match error {
            Error::NotFound => refused(WorkstreamRefusal::WatchMissing),
            error => error.rpc("watch"),
        };
        let about = on_github(self)
            .map_err(failed)?
            .about(&name)
            .await
            .map_err(failed)?;
        let added = self.store().add_watch(
            project,
            &NewWatch {
                repository: Some(&about.full_name),
                place: about.description.as_deref(),
                ..watch(WatchKind::Peer, WatchOrigin::Added, now - LOOK_BACK)
            },
            now,
        )?;
        if added.is_none() {
            return Err(refused(WorkstreamRefusal::WatchKnown));
        }
        Ok(())
    }
}
