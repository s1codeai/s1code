use s1_protocol::ids::ThreadId;
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::workstream::card::{Subject, Topic};
use s1_protocol::workstream::feed::{
    Basis, LESSON_CHARS, PostContext, PostKind, PostStep, Surroundings,
};
use s1_protocol::workstream::watch::{UpstreamWait, WatchBlock, WatchKind, WatchOrigin};

use super::github::{About, GitHub, block};
use super::judge::{self, Choice, Reference};
use super::mentions::{self, Mention, Mentions};
use super::{Asking, LOOK_BACK, Place, TRY_AGAIN, on_github, silent, subjects, watch};
use crate::engine::Engine;
use crate::forge::Error;
use crate::store::{Looked, NewWatch, StoreResult};
use crate::sync::LockExt;
use crate::workstream::feed::{self, Draft};
use crate::workstream::folder::publish;
use crate::workstream::model::cut;

const REPOSITORIES: usize = 20;
const REFERENCES: usize = 20;
const SEARCHED: usize = 30;

pub(super) async fn look_around(
    engine: &Engine,
    project: &ThreadSummary,
    muted: &[Topic],
    now: Timestamp,
) -> StoreResult<()> {
    let id = &project.thread_id;
    let store = engine.store();
    let waits = |until: &Timestamp| now < *until;
    let undecided = store.subjects(id)?.is_none();
    let unknown = store.looked_around_at(id)?.is_none();
    if !(undecided || unknown)
        || Subject::always()
            .iter()
            .all(|subject| muted.contains(&subject.topic))
        || engine
            .workstream_looks
            .not_before
            .locked()
            .get(id)
            .is_some_and(waits)
    {
        return Ok(());
    }
    let place = Place::of(engine, id).await?;
    let later = || {
        engine
            .workstream_looks
            .not_before
            .locked()
            .insert(id.clone(), now + TRY_AGAIN);
    };
    if undecided && let Err(silence) = subjects::decide(engine, project, &place, now).await {
        tracing::info!(project = %id, ?silence, "what a project follows is not decided yet");
        later();
    }
    if !unknown {
        return publish(engine, id);
    }
    if let Some(own) = place.own_name() {
        let own = NewWatch {
            repository: Some(own),
            ..watch(WatchKind::Repository, WatchOrigin::Project, now)
        };
        store.add_watch(id, &own, now)?;
    }
    store.add_watch(
        id,
        &watch(WatchKind::Upstream, WatchOrigin::Project, now),
        now,
    )?;
    match around(engine, project, &place, now).await {
        Ok(seen) => {
            keep(engine, id, &seen, now)?;
            store.mark_looked_around(id, now)?;
        }
        Err(blocked) => {
            later();
            mark_blocked(engine, id, blocked, now)?;
        }
    }
    publish(engine, id)
}

fn mark_blocked(
    engine: &Engine,
    project: &ThreadId,
    blocked: Option<WatchBlock>,
    now: Timestamp,
) -> StoreResult<()> {
    for stored in engine.store().watches(project)? {
        if matches!(
            stored.watch.kind,
            WatchKind::Repository | WatchKind::Upstream
        ) {
            let looked = Looked {
                blocked,
                held_back: stored.watch.held_back,
                ..Default::default()
            };
            engine
                .store()
                .looked(project, &stored.watch.watch_id, &looked, now)?;
        }
    }
    Ok(())
}

struct Around {
    named: Vec<(About, String)>,
    found: Vec<About>,
    waits: Vec<UpstreamWait>,
}

async fn known(
    github: &GitHub<'_>,
    repositories: Vec<(String, Vec<Mention>)>,
) -> Result<Vec<(About, Vec<Mention>)>, Error> {
    let reads = repositories
        .into_iter()
        .take(REPOSITORIES)
        .map(async |(name, lines)| match github.about(&name).await {
            Ok(about) => Ok(Some((about, lines))),
            Err(Error::NotFound | Error::Forbidden) => Ok(None),
            Err(error) => Err(error),
        });
    let read = futures::future::join_all(reads).await;
    read.into_iter()
        .filter_map(Result::transpose)
        .collect::<Result<_, _>>()
}

pub(super) struct Referred {
    pub repository: String,
    pub number: u64,
    pub reference: Reference,
}

pub(super) async fn referred(
    github: &GitHub<'_>,
    references: Vec<(mentions::Reference, Vec<Mention>)>,
) -> Result<Vec<Referred>, Error> {
    let reads =
        references
            .into_iter()
            .take(REFERENCES)
            .map(async |((repository, number), lines)| {
                match github.issue(&repository, number).await {
                    Ok(issue) => Ok(Some(Referred {
                        reference: Reference {
                            title: format!("{repository}#{number} {}", issue.title),
                            closed: issue.closed_at.is_some(),
                            lines,
                        },
                        repository,
                        number,
                    })),
                    Err(Error::NotFound | Error::Forbidden) => Ok(None),
                    Err(error) => Err(error),
                }
            });
    let read = futures::future::join_all(reads).await;
    read.into_iter()
        .filter_map(Result::transpose)
        .collect::<Result<_, _>>()
}

pub(super) fn waits(choice: &Choice, referred: &[Referred]) -> Vec<UpstreamWait> {
    choice
        .waits
        .iter()
        .filter_map(|wait| {
            let found = referred.get(wait.item)?;
            Some(UpstreamWait {
                repository: found.repository.clone(),
                number: found.number,
                place: found.reference.lines.first()?.place.clone(),
                text: cut(wait.text.trim(), LESSON_CHARS).to_owned(),
                fixed: false,
            })
        })
        .collect()
}

async fn around(
    engine: &Engine,
    project: &ThreadSummary,
    place: &Place,
    now: Timestamp,
) -> Result<Around, Option<WatchBlock>> {
    if engine.background_generator().is_none() {
        return Err(Some(WatchBlock::NoModel));
    }
    let asking = Asking {
        engine,
        project: &project.thread_id,
        now,
    };
    let block = |error| Some(block(error));
    let github = on_github(engine).map_err(block)?;
    github.viewer().await.map_err(block)?;
    let Mentions {
        repositories,
        references,
    } = mentions::everywhere(
        &place.git,
        &place.root,
        place.own_name(),
        &place.brief,
        &place.index,
    )
    .await;
    let (peers, referred) =
        tokio::try_join!(known(&github, repositories), referred(&github, references))
            .map_err(block)?;
    let described = place.described(&project.title);
    let choice = judge::choose(
        &asking,
        &described,
        &peers,
        &referred
            .iter()
            .map(|found| &found.reference)
            .collect::<Vec<_>>(),
    )
    .await
    .map_err(silent)?;
    let named: Vec<(About, String)> = choice
        .peers
        .iter()
        .filter_map(|at| peers.get(*at))
        .map(|(about, lines)| {
            let place = lines.first().map(|line| line.place.clone());
            (about.clone(), place.unwrap_or_default())
        })
        .collect();
    let mut searched: Vec<About> = Vec::new();
    let subjects = engine.store().subjects(&project.thread_id);
    let topics = subjects
        .ok()
        .flatten()
        .into_iter()
        .flatten()
        .find(|subject| subject.topic == Topic::peers())
        .map(|subject| subject.words)
        .unwrap_or_default();
    for topic in &topics {
        searched.extend(github.search(topic).await.map_err(block)?);
    }
    let known = |name: &str| {
        place
            .own_name()
            .into_iter()
            .chain(peers.iter().map(|(about, _)| about.full_name.as_str()))
            .any(|known| known.eq_ignore_ascii_case(name))
    };
    searched.retain(|about| !about.archived && !about.fork && !known(&about.full_name));
    searched.sort_by(|a, b| {
        b.stargazers_count
            .cmp(&a.stargazers_count)
            .then_with(|| a.full_name.cmp(&b.full_name))
    });
    searched.dedup_by(|a, b| a.full_name == b.full_name);
    searched.truncate(SEARCHED);
    let alike = judge::alike(&asking, &described, &searched)
        .await
        .map_err(silent)?;
    Ok(Around {
        waits: waits(&choice, &referred),
        named,
        found: alike
            .into_iter()
            .filter_map(|at| searched.get(at).cloned())
            .collect(),
    })
}

fn keep(engine: &Engine, project: &ThreadId, seen: &Around, now: Timestamp) -> StoreResult<()> {
    let store = engine.store();
    let since = now - LOOK_BACK;
    for (about, place) in &seen.named {
        let peer = NewWatch {
            repository: Some(&about.full_name),
            place: Some(place),
            ..watch(WatchKind::Peer, WatchOrigin::Named, since)
        };
        store.add_watch(project, &peer, now)?;
    }
    for about in &seen.found {
        let peer = NewWatch {
            repository: Some(&about.full_name),
            place: about.description.as_deref(),
            ..watch(WatchKind::Peer, WatchOrigin::Found, since)
        };
        store.add_watch(project, &peer, now)?;
    }
    store.set_waits(project, &seen.waits)?;
    if seen.named.is_empty() && seen.found.is_empty() && seen.waits.is_empty() {
        return Ok(());
    }
    let names = |about: &About| about.full_name.clone();
    let around = Surroundings {
        named: seen.named.iter().map(|(about, _)| names(about)).collect(),
        found: seen.found.iter().map(names).collect(),
        waits: u32::try_from(seen.waits.len()).unwrap_or(u32::MAX),
    };
    let draft = Draft {
        kind: PostKind::Update,
        title: format!(
            "Looked around: {} named, {} found, {} upstream waits",
            around.named.len(),
            around.found.len(),
            around.waits
        ),
        body: None,
        files: Vec::new(),
        pull_request: None,
        options: Vec::new(),
        context: PostContext {
            basis: Some(Basis::LookAround),
            step: (!seen.found.is_empty()).then_some(PostStep::Follow),
            around: Some(around),
            ..Default::default()
        },
    };
    if let Err(error) = feed::add(engine, project, project, &draft) {
        tracing::warn!(%project, ?error, "the first look around was not posted");
    }
    Ok(())
}
