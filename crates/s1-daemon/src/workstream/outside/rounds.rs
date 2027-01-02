use std::collections::HashMap;

use s1_protocol::ids::{ThreadId, WatchId};
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::workstream::card::{Happened, PostCard, Topic};
use s1_protocol::workstream::feed::{Basis, PostContext, PostKind, PostLink, PostSource, PostStep};
use s1_protocol::workstream::watch::{
    OUTSIDE_POSTS_A_DAY, UpstreamWait, WatchBlock, WatchKind, WorkstreamWatch,
};

use super::github::{GitHub, News, block};
use super::judge::{self, Inside, Seen, Told};
use super::start::{referred, waits};
use super::{Place, clock, on_github, silent};
use crate::engine::Engine;
use crate::forge::Error;
use crate::store::{Looked, StoreResult, StoredWatch};
use crate::workstream::feed::{self, Draft};
use crate::workstream::memory;
use crate::workstream::model::Silence;

const SCREENED: usize = 150;
const WAITS: usize = 30;

struct Event {
    watch: WatchId,
    topic: Option<Topic>,
    source: String,
    from: String,
    certain: Option<Certain>,
    news: News,
}

struct Certain {
    joins: String,
    basis: Basis,
    wait: Option<(String, u64)>,
}

struct Post {
    events: Vec<usize>,
    joins: String,
    basis: Basis,
    step: Option<PostStep>,
}

struct Round<'a> {
    engine: &'a Engine,
    project: &'a ThreadSummary,
    place: Place,
    now: Timestamp,
}

pub(super) async fn look(
    engine: &Engine,
    project: &ThreadSummary,
    due: Vec<StoredWatch>,
    now: Timestamp,
) -> StoreResult<()> {
    let store = engine.store();
    let round = Round {
        engine,
        project,
        place: Place::of(engine, &project.thread_id).await?,
        now,
    };
    let mut events = Vec::new();
    let mut looks: Vec<(StoredWatch, Looked)> = Vec::new();
    for stored in due {
        let looked = match round.gather(&stored).await {
            Ok((found, looked)) => {
                for event in found {
                    if event.certain.is_some()
                        || !store.is_told(&project.thread_id, &event.news.url)?
                    {
                        events.push(event);
                    }
                }
                looked
            }
            Err(blocked) => Looked {
                blocked: Some(blocked),
                ..Default::default()
            },
        };
        looks.push((stored, looked));
    }
    let told = round.tell(&events).await?;
    for (stored, mut looked) in looks {
        let id = &stored.watch.watch_id;
        match &told {
            Ok(told) => {
                looked.held_back = told.held_back.get(id).copied().unwrap_or_default();
                if let Some(waits) = &mut looked.waits {
                    waits.retain(|wait| {
                        !told
                            .shipped
                            .contains(&(wait.repository.clone(), wait.number))
                    });
                }
            }
            Err(silence) if events.iter().any(|event| event.watch == *id) => {
                looked = Looked {
                    blocked: Some(silent(*silence)),
                    ..Default::default()
                };
            }
            Err(Silence::NoModel | Silence::Failed) => (),
        }
        let same_day = |at| clock::day_of(at) == clock::day_of(now);
        if stored.watch.looked_at.is_some_and(same_day) {
            looked.held_back += stored.watch.held_back;
        }
        store.looked(&project.thread_id, id, &looked, now)?;
    }
    Ok(())
}

#[derive(Default)]
struct Outcome {
    held_back: HashMap<WatchId, u32>,
    shipped: Vec<(String, u64)>,
}

fn source(watch: &WorkstreamWatch) -> String {
    watch.repository.clone().unwrap_or_default()
}

fn event(watch: &WorkstreamWatch, from: String, news: News) -> Event {
    Event {
        watch: watch.watch_id.clone(),
        topic: watch.kind.topic(),
        source: source(watch),
        from,
        certain: None,
        news,
    }
}

impl Round<'_> {
    async fn gather(&self, stored: &StoredWatch) -> Result<(Vec<Event>, Looked), WatchBlock> {
        let watch = &stored.watch;
        let fresh = Looked {
            since: Some(self.now),
            ..Default::default()
        };
        match watch.kind {
            WatchKind::Findings | WatchKind::Daily => Ok((Vec::new(), fresh)),
            WatchKind::Peer => {
                let github = on_github(self.engine).map_err(block)?;
                let found = peer(&github, watch, stored.since).await.map_err(block)?;
                Ok((found, fresh))
            }
            WatchKind::Repository => {
                let (host, name) = self.place.own.clone().ok_or(WatchBlock::Unavailable)?;
                let github = GitHub {
                    forge: self.engine.forge(),
                    host,
                };
                own(&github, &name, stored, fresh).await.map_err(block)
            }
            WatchKind::Upstream => self.upstream(stored, fresh).await,
        }
    }

    async fn upstream(
        &self,
        stored: &StoredWatch,
        fresh: Looked,
    ) -> Result<(Vec<Event>, Looked), WatchBlock> {
        let github = on_github(self.engine).map_err(block)?;
        let mut waiting = stored.watch.waits.clone();
        if let Some(last) = stored.watch.looked_at {
            let new = self
                .new_waits(&github, &waiting, &clock::day_of(last))
                .await?;
            waiting.extend(new);
            waiting.truncate(WAITS);
        }
        let mut events = Vec::new();
        for wait in &mut waiting {
            let Some(news) = shipped(&github, wait).await.map_err(block)? else {
                continue;
            };
            events.push(Event {
                source: wait.repository.clone(),
                certain: Some(Certain {
                    joins: format!("Waiting ({}): {}", wait.place, wait.text),
                    basis: Basis::Place {
                        text: wait.text.clone(),
                    },
                    wait: Some((wait.repository.clone(), wait.number)),
                }),
                ..event(
                    &stored.watch,
                    format!("{}, an issue this project waited for", wait.repository),
                    news,
                )
            });
        }
        let looked = Looked {
            waits: Some(waiting),
            ..fresh
        };
        Ok((events, looked))
    }

    async fn new_waits(
        &self,
        github: &GitHub<'_>,
        waiting: &[UpstreamWait],
        since: &str,
    ) -> Result<Vec<UpstreamWait>, WatchBlock> {
        let place = &self.place;
        let mut found = super::mentions::lately(
            &place.git,
            &place.root,
            place.own_name(),
            &place.index,
            since,
        )
        .await
        .references;
        found.retain(|((repository, number), _)| {
            !waiting
                .iter()
                .any(|wait| wait.number == *number && wait.repository == *repository)
        });
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let referred = referred(github, found).await.map_err(block)?;
        let choice = judge::choose(
            self.engine,
            &place.described(&self.project.title),
            &[],
            &referred
                .iter()
                .map(|found| &found.reference)
                .collect::<Vec<_>>(),
        )
        .await
        .map_err(silent)?;
        Ok(waits(&choice, &referred))
    }

    async fn tell(&self, events: &[Event]) -> StoreResult<Result<Outcome, Silence>> {
        if events.is_empty() {
            return Ok(Ok(Outcome::default()));
        }
        let store = self.engine.store();
        let id = &self.project.thread_id;
        let inside = self.place.inside(self.engine, id)?;
        let learned = memory::learned(&self.place.index);
        let mut posts: Vec<Post> = events
            .iter()
            .enumerate()
            .filter_map(|(at, event)| {
                let certain = event.certain.as_ref()?;
                Some(Post {
                    events: vec![at],
                    joins: certain.joins.clone(),
                    basis: certain.basis.clone(),
                    step: Some(PostStep::Open),
                })
            })
            .collect();
        match self.screened(events, &inside, &learned).await {
            Ok(screened) => posts.extend(screened),
            Err(silence) => return Ok(Err(silence)),
        }
        let mut room = OUTSIDE_POSTS_A_DAY
            .saturating_sub(store.outside_posts_on(id, &clock::day_of(self.now))?);
        let mut outcome = Outcome::default();
        for post in posts {
            let watch = &events[post.events[0]].watch;
            if room == 0 {
                *outcome.held_back.entry(watch.clone()).or_default() += 1;
                continue;
            }
            match self.post(events, &post, &learned).await {
                Ok(posted) => {
                    room -= u32::from(posted);
                    let waits = post.events.iter().filter_map(|at| {
                        events[*at]
                            .certain
                            .as_ref()
                            .and_then(|certain| certain.wait.clone())
                    });
                    outcome.shipped.extend(waits);
                }
                Err(silence) => return Ok(Err(silence)),
            }
        }
        Ok(Ok(outcome))
    }

    async fn screened(
        &self,
        events: &[Event],
        inside: &[Inside],
        learned: &[String],
    ) -> Result<Vec<Post>, Silence> {
        let mut open: Vec<usize> = (0..events.len())
            .filter(|at| events[*at].certain.is_none())
            .collect();
        open.sort_by_key(|at| std::cmp::Reverse(events[*at].news.at));
        open.truncate(SCREENED);
        let seen: Vec<Seen<'_>> = open.iter().map(|at| shown(&events[*at])).collect();
        let kept = judge::screen(self.engine, inside, learned, &seen).await?;
        Ok(kept
            .into_iter()
            .map(|kept| {
                let events: Vec<usize> = kept.events.iter().map(|at| open[*at]).collect();
                let touched = kept.joins.checked_sub(1).and_then(|at| inside.get(at));
                let (joins, basis) = match touched {
                    Some(inside) => (inside.line.clone(), inside.basis.clone()),
                    None => ("The project itself".to_owned(), Basis::Repository),
                };
                let step = kept.act.then(|| match &basis {
                    Basis::Chat { thread_id } => PostStep::Tell {
                        thread_id: thread_id.clone(),
                    },
                    Basis::Memory { .. }
                    | Basis::Brief { .. }
                    | Basis::Place { .. }
                    | Basis::Repository
                    | Basis::LookAround
                    | Basis::Day => PostStep::Open,
                });
                Post {
                    events,
                    joins,
                    basis,
                    step,
                }
            })
            .collect())
    }

    async fn post(
        &self,
        events: &[Event],
        post: &Post,
        learned: &[String],
    ) -> Result<bool, Silence> {
        let project: &ThreadId = &self.project.thread_id;
        let seen: Vec<Seen<'_>> = post.events.iter().map(|at| shown(&events[*at])).collect();
        let told = Told {
            project: &self.place.described(&self.project.title),
            joins: &post.joins,
            learned,
        };
        let Some(written) = judge::write(self.engine, &told, &seen).await? else {
            return Ok(false);
        };
        let first = &events[post.events[0]];
        let card = card(first, written.points);
        let draft = Draft {
            kind: PostKind::Update,
            title: written.headline,
            body: Some(written.detail),
            files: Vec::new(),
            pull_request: None,
            options: Vec::new(),
            context: PostContext {
                basis: Some(post.basis.clone()),
                source: Some(PostSource {
                    watch_id: first.watch.clone(),
                    name: first.source.clone(),
                }),
                link: Some(PostLink {
                    url: first.news.url.clone(),
                    title: first.news.title.clone(),
                }),
                step: post.step.clone(),
                around: None,
                topic: first.topic,
                card,
                event: None,
            },
        };
        if let Err(error) = feed::add(self.engine, project, project, &draft) {
            tracing::warn!(%project, ?error, "news from outside was not posted");
            return Ok(false);
        }
        Ok(true)
    }
}

fn card(event: &Event, points: Vec<String>) -> Option<PostCard> {
    let news = &event.news;
    let card = match (&news.version, &event.certain) {
        (Some(version), _) => PostCard::Release {
            url: news.url.clone(),
            name: event.source.clone(),
            version: version.clone(),
            at: Some(news.at),
            packages: Vec::new(),
            points,
        },
        (
            None,
            Some(Certain {
                basis: Basis::Repository,
                ..
            }),
        ) => PostCard::Failure {
            title: news.title.clone(),
            steps: points
                .into_iter()
                .map(|text| Happened {
                    at: None,
                    text,
                    fixed: false,
                })
                .collect(),
        },
        (None, _) => return None,
    };
    card.checked()
}

fn shown(event: &Event) -> Seen<'_> {
    Seen {
        from: event.from.clone(),
        news: &event.news,
    }
}

async fn peer(
    github: &GitHub<'_>,
    watch: &WorkstreamWatch,
    since: Timestamp,
) -> Result<Vec<Event>, Error> {
    let name = source(watch);
    let (merged, releases) = tokio::try_join!(github.merged(&name, since), github.releases(&name))?;
    let merged = merged
        .into_iter()
        .map(|news| event(watch, format!("{name} merged"), news));
    let released = releases
        .into_iter()
        .filter(|news| news.at > since)
        .map(|news| event(watch, format!("{name} released"), news));
    Ok(merged.chain(released).collect())
}

async fn own(
    github: &GitHub<'_>,
    name: &str,
    stored: &StoredWatch,
    fresh: Looked,
) -> Result<(Vec<Event>, Looked), Error> {
    let watch = &stored.watch;
    let viewer = github.viewer().await?;
    let branch = github.about(name).await?.default_branch;
    let (opened, failing) = tokio::try_join!(
        github.opened_by_others(name, &viewer, stored.since),
        github.failing_checks(name, &branch)
    )?;
    let looked = Looked {
        failing: Some(failing.is_some()),
        ..fresh
    };
    let mut events: Vec<Event> = opened
        .into_iter()
        .map(|news| event(watch, "our own repository".into(), news))
        .collect();
    if let Some(news) = failing
        && !stored.failing
        && watch.looked_at.is_some()
    {
        events.push(Event {
            certain: Some(Certain {
                joins: format!("The checks of {name} on {branch}, which passed until now"),
                basis: Basis::Repository,
                wait: None,
            }),
            ..event(
                watch,
                format!("our own repository, failing on {branch}"),
                news,
            )
        });
    }
    Ok((events, looked))
}

async fn shipped(github: &GitHub<'_>, wait: &mut UpstreamWait) -> Result<Option<News>, Error> {
    let issue = match github.issue(&wait.repository, wait.number).await {
        Ok(issue) => issue,
        Err(Error::NotFound | Error::Forbidden) => return Ok(None),
        Err(error) => return Err(error),
    };
    wait.fixed = issue.closed_at.is_some();
    let Some(closed_at) = issue.closed_at else {
        return Ok(None);
    };
    let releases = github.releases(&wait.repository).await?;
    let first = releases
        .iter()
        .filter(|release| release.at >= closed_at)
        .min_by_key(|release| release.at);
    let (at, how) = match first {
        Some(release) => (
            release.at,
            format!("Closed, and {} came out after that.", release.title),
        ),
        None if releases.is_empty() => (
            closed_at,
            "Closed. The repository publishes no releases.".to_owned(),
        ),
        None => return Ok(None),
    };
    Ok(Some(News {
        title: format!("{}#{} {}", wait.repository, wait.number, issue.title),
        url: issue.url,
        text: format!("{how}\n\n{}", issue.text),
        version: None,
        at,
    }))
}
