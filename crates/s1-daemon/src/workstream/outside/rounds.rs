use std::collections::{HashMap, HashSet};

use s1_protocol::ids::{ThreadId, WatchId};
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::remote::token_digest;
use s1_protocol::workstream::card::{Happened, PostCard, Subject, Topic, publisher};
use s1_protocol::workstream::event::Event;
use s1_protocol::workstream::feed::{
    BODY_CHARS, Basis, PostContext, PostKind, PostLink, PostSource, PostStep,
};
use s1_protocol::workstream::watch::{
    OUTSIDE_POSTS_A_LOOK, UpstreamWait, WatchBlock, WatchKind, WorkstreamWatch,
};

use super::github::{About, GitHub, News, block};
use super::judge::{self, Inside, Learned, Seen, Told};
use super::start::{referred, waits};
use super::taste::Taste;
use super::{
    Asking, DAY, LOOK_BACK, Place, clock, discussions, feeds, fills_the_day, on_github, online,
    packages, silent,
};
use crate::engine::Engine;
use crate::forge::Error;
use crate::internet::{Missing, PAGE_HEAD};
use crate::store::{Looked, StoreResult, StoredWatch};
use crate::sync::LockExt;
use crate::workstream::events;
use crate::workstream::feed::{self, Draft};
use crate::workstream::memory;
use crate::workstream::model::{Silence, cut};

const SCREENED: usize = 120;
const OF_ONE_SOURCE: usize = 20;
const WAITS: usize = 30;
const YOUNG: Timestamp = 21 * DAY;
const PACKAGES_SHOWN: usize = 5;
const ENOUGH_TEXT: usize = 400;

#[derive(Clone)]
pub(super) struct Item {
    watch: WatchId,
    topic: Option<Topic>,
    source: String,
    from: String,
    certain: Option<Certain>,
    card: Option<PostCard>,
    once: Vec<String>,
    original: Option<String>,
    found_online: bool,
    news: News,
}

#[derive(Clone)]
struct Certain {
    event: Event,
    subject: String,
    body: Option<String>,
    basis: Basis,
    wait: Option<(String, u64)>,
}

struct Post {
    items: Vec<usize>,
    joins: String,
    basis: Basis,
    step: Option<PostStep>,
    asked: bool,
}

struct Round<'a> {
    engine: &'a Engine,
    project: &'a ThreadSummary,
    followed: Vec<Subject>,
    place: Place,
    now: Timestamp,
}

pub(super) async fn look(
    engine: &Engine,
    project: &ThreadSummary,
    followed: Vec<Subject>,
    due: Vec<StoredWatch>,
    now: Timestamp,
) -> StoreResult<()> {
    let store = engine.store();
    let id = &project.thread_id;
    let round = Round {
        engine,
        project,
        followed,
        place: Place::of(engine, id).await?,
        now,
    };
    let mut items = Vec::new();
    let mut looks: Vec<(StoredWatch, Looked)> = Vec::new();
    for stored in due {
        let looked = match round.gather(&stored).await {
            Ok((found, looked)) => {
                items.extend(round.fresh(found)?);
                looked
            }
            Err(blocked) => Looked {
                blocked,
                ..Default::default()
            },
        };
        looks.push((stored, looked));
    }
    items.extend(round.waiting());
    let told = round.tell(&items).await?;
    match &told {
        Ok(told) => round.put_by(items.iter().enumerate(), &told.waiting)?,
        Err(Silence::NoModel | Silence::Failed | Silence::Spent) => round.keep(items.clone()),
    }
    for (stored, mut looked) in looks {
        let watch = &stored.watch.watch_id;
        match &told {
            Ok(told) => {
                looked.held_back = told.held_back.get(watch).copied().unwrap_or_default();
                if let Some(waits) = &mut looked.waits {
                    waits.retain(|wait| {
                        !told
                            .shipped
                            .contains(&(wait.repository.clone(), wait.number))
                    });
                }
            }
            Err(silence) if items.iter().any(|item| item.watch == *watch) => {
                looked = Looked {
                    blocked: silent(*silence),
                    ..Default::default()
                };
            }
            Err(Silence::NoModel | Silence::Failed | Silence::Spent) => (),
        }
        let same_day = |at| clock::day_of(at) == clock::day_of(now);
        if stored.watch.looked_at.is_some_and(same_day) {
            looked.held_back += stored.watch.held_back;
        }
        store.looked(id, watch, &looked, now)?;
    }
    Ok(())
}

#[derive(Default)]
struct Outcome {
    held_back: HashMap<WatchId, u32>,
    waiting: HashSet<usize>,
    shipped: Vec<(String, u64)>,
}

fn source(watch: &WorkstreamWatch) -> String {
    watch.repository.clone().unwrap_or_default()
}

fn item(watch: &WorkstreamWatch, from: String, news: News) -> Item {
    Item {
        watch: watch.watch_id.clone(),
        topic: watch.subject(),
        source: source(watch),
        from,
        certain: None,
        card: None,
        once: Vec::new(),
        original: None,
        found_online: false,
        news,
    }
}

fn site(news: &News) -> String {
    publisher(&news.url).map_or_else(|| news.url.clone(), |found| found.url)
}

fn read_once(watch: &WorkstreamWatch, news: News, card: Option<PostCard>) -> Item {
    let named = publisher(&news.url).map_or_else(String::new, |found| found.name);
    Item {
        source: named.clone(),
        original: Some(news.url.clone()),
        once: vec![token_digest(&news.url)],
        card: card.and_then(PostCard::checked),
        ..item(watch, named, news)
    }
}

fn unreachable(missing: Missing) -> Option<WatchBlock> {
    match missing {
        Missing::Gone | Missing::Refused | Missing::Unreachable => Some(WatchBlock::Unavailable),
    }
}

impl Round<'_> {
    fn id(&self) -> &ThreadId {
        &self.project.thread_id
    }

    fn asking(&self) -> Asking<'_> {
        Asking {
            engine: self.engine,
            project: self.id(),
            now: self.now,
        }
    }

    fn words(&self, topic: &Topic) -> Vec<String> {
        self.followed
            .iter()
            .filter(|subject| subject.topic == *topic)
            .flat_map(|subject| subject.words.clone())
            .collect()
    }

    fn fresh(&self, found: Vec<Item>) -> StoreResult<Vec<Item>> {
        let store = self.engine.store();
        let keys: Vec<String> = found.iter().flat_map(|item| item.once.clone()).collect();
        let unread = store.unread(self.id(), &keys)?;
        let pulls = store.pull_posts(self.id())?;
        let mut kept = Vec::new();
        for item in found {
            let known = item.once.iter().any(|key| !unread.contains(key));
            if item.certain.is_some()
                || !(known
                    || events::has_post(&pulls, &item.news.url)
                    || store.is_told(self.id(), &item.news.url)?)
            {
                kept.push(item);
            }
        }
        Ok(kept)
    }

    async fn gather(
        &self,
        stored: &StoredWatch,
    ) -> Result<(Vec<Item>, Looked), Option<WatchBlock>> {
        let watch = &stored.watch;
        let web = &self.engine.internet;
        let fresh = Looked {
            since: (!fills_the_day(watch.kind)).then_some(self.now),
            ..Default::default()
        };
        let since = stored.since.max(self.now - LOOK_BACK);
        let blocked = |error| Some(block(error));
        let found = match watch.kind {
            WatchKind::Findings | WatchKind::Daily => Vec::new(),
            WatchKind::Peer => {
                let github = on_github(self.engine).map_err(blocked)?;
                peer(&github, watch, since).await.map_err(blocked)?
            }
            WatchKind::Repository => {
                let (host, name) = self
                    .place
                    .own
                    .clone()
                    .ok_or(Some(WatchBlock::Unavailable))?;
                let github = GitHub {
                    forge: self.engine.forge(),
                    host,
                };
                return own(&github, &name, stored, fresh).await.map_err(blocked);
            }
            WatchKind::Upstream => return self.upstream(stored, fresh).await,
            WatchKind::Packages => self.packages(watch).await,
            WatchKind::Newcomers => {
                let github = on_github(self.engine).map_err(blocked)?;
                self.newcomers(&github, watch).await.map_err(blocked)?
            }
            WatchKind::Discussions => {
                let words: Vec<String> = self
                    .followed
                    .iter()
                    .filter(|subject| subject.topic != Topic::peers())
                    .flat_map(|subject| subject.words.clone())
                    .collect();
                let stories = discussions::search(web, &words, since).await;
                let stories = stories.map_err(unreachable)?;
                stories
                    .into_iter()
                    .map(|story| Item {
                        original: story.original,
                        ..read_once(watch, story.news, Some(story.card))
                    })
                    .collect()
            }
            WatchKind::Feed => {
                let address = watch.address.as_deref().unwrap_or_default();
                let entries = feeds::read(web, address).await.map_err(unreachable)?;
                entries
                    .into_iter()
                    .filter(|news| news.at > since)
                    .map(|news| read_once(watch, news, None))
                    .collect()
            }
            WatchKind::Online => self.online(watch).await?,
        };
        Ok((found, fresh))
    }

    fn waiting(&self) -> Vec<Item> {
        let held = self.engine.workstream_looks.held.locked().remove(self.id());
        let mut held = held.unwrap_or_default();
        held.retain(|item| item.topic.as_ref().is_some_and(|topic| self.follows(topic)));
        held
    }

    fn follows(&self, topic: &Topic) -> bool {
        self.followed.iter().any(|subject| subject.topic == *topic)
    }

    fn keep(&self, mut items: Vec<Item>) {
        items.retain(|item| item.found_online);
        self.engine
            .workstream_looks
            .held
            .locked()
            .insert(self.id().clone(), items);
    }

    fn put_by<'i>(
        &self,
        items: impl Iterator<Item = (usize, &'i Item)>,
        waiting: &HashSet<usize>,
    ) -> StoreResult<()> {
        let (wait, done): (Vec<_>, Vec<_>) = items.partition(|(at, _)| waiting.contains(at));
        self.keep(wait.into_iter().map(|(_, item)| item.clone()).collect());
        let read: Vec<String> = done
            .into_iter()
            .filter(|(_, item)| item.certain.is_none())
            .flat_map(|(_, item)| item.once.clone())
            .collect();
        self.engine.store().mark_read(self.id(), &read, self.now)
    }

    async fn newcomers(
        &self,
        github: &GitHub<'_>,
        watch: &WorkstreamWatch,
    ) -> Result<Vec<Item>, Error> {
        let since = clock::day_of(self.now - YOUNG);
        let mut found: Vec<About> = Vec::new();
        for topic in self.words(&Topic::peers()) {
            found.extend(github.newcomers(&topic, &since).await?);
        }
        let own = self.place.own_name();
        Ok(found
            .into_iter()
            .filter(|about| !about.private && own != Some(about.full_name.as_str()))
            .filter_map(|about| {
                let news = about.news()?;
                let card = PostCard::Repository {
                    url: news.url.clone(),
                    name: about.full_name.clone(),
                    text: cut(about.description.as_deref().unwrap_or("–"), 240).to_owned(),
                    language: about.language.clone(),
                    stars: u32::try_from(about.stargazers_count).ok(),
                    license: about.license(),
                };
                Some(Item {
                    from: "a new repository of the same kind".into(),
                    ..read_once(watch, news, Some(card))
                })
            })
            .collect())
    }

    async fn packages(&self, watch: &WorkstreamWatch) -> Vec<Item> {
        let used = packages::used(&self.place.git, &self.place.root).await;
        let mut newer = packages::outdated(&self.engine.internet, used).await;
        let store = self.engine.store();
        let keys: Vec<String> = newer.iter().map(packages::Package::key).collect();
        let unread = store.unread(self.id(), &keys).unwrap_or_else(|error| {
            tracing::warn!(project = %self.id(), %error, "known versions could not be read");
            Default::default()
        });
        if watch.looked_at.is_none() {
            if let Err(error) = store.mark_read(self.id(), &keys, self.now) {
                tracing::warn!(project = %self.id(), %error, "known versions were not noted");
            }
            return Vec::new();
        }
        newer.retain(|package| unread.contains(&package.key()));
        newer.sort_by_key(|package| {
            !(self.place.index.contains(&package.name) || self.place.brief.contains(&package.name))
        });
        newer.truncate(PACKAGES_SHOWN + 1);
        package_news(watch, &newer).into_iter().collect()
    }

    async fn online(&self, watch: &WorkstreamWatch) -> Result<Vec<Item>, Option<WatchBlock>> {
        let store = self.engine.store();
        let ready = || -> StoreResult<Vec<String>> {
            let began = Looked {
                held_back: watch.held_back,
                ..Default::default()
            };
            store.looked(self.id(), &watch.watch_id, &began, self.now)?;
            let mut read: Vec<String> = store
                .watches(self.id())?
                .into_iter()
                .filter_map(|stored| publisher(&stored.watch.address?))
                .map(|site| site.url)
                .collect();
            let taste = Taste::new(store.outside_posts(self.id())?, self.now);
            read.extend(taste.recent_sites().into_iter().map(str::to_owned));
            Ok(read)
        };
        let read = ready().map_err(|error| {
            tracing::warn!(project = %self.id(), %error, "an online look was not noted");
            Some(WatchBlock::Unavailable)
        })?;
        let read: Vec<&str> = read.iter().map(String::as_str).collect();
        let searched = online::look(self.engine, self.id(), &self.followed, &read, self.now)
            .await
            .map_err(silent)?;
        Ok(searched
            .found
            .into_iter()
            .map(|found| Item {
                topic: Some(found.topic),
                found_online: true,
                ..read_once(watch, found.news, found.card)
            })
            .collect())
    }

    async fn upstream(
        &self,
        stored: &StoredWatch,
        fresh: Looked,
    ) -> Result<(Vec<Item>, Looked), Option<WatchBlock>> {
        let blocked = |error| Some(block(error));
        let github = on_github(self.engine).map_err(blocked)?;
        let mut waiting = stored.watch.waits.clone();
        if let Some(last) = stored.watch.looked_at {
            let new = self
                .new_waits(&github, &waiting, &clock::day_of(last))
                .await?;
            waiting.extend(new);
            waiting.truncate(WAITS);
        }
        let mut items = Vec::new();
        for wait in &mut waiting {
            let Some((news, version)) = shipped(&github, wait).await.map_err(blocked)? else {
                continue;
            };
            items.push(Item {
                source: wait.repository.clone(),
                certain: Some(Certain {
                    event: Event::Fixed {
                        repository: wait.repository.clone(),
                        number: wait.number,
                        version,
                    },
                    subject: news.title.clone(),
                    body: Some(format!("{}: {}", wait.place, wait.text)),
                    basis: Basis::Place {
                        text: wait.text.clone(),
                    },
                    wait: Some((wait.repository.clone(), wait.number)),
                }),
                ..item(&stored.watch, wait.repository.clone(), news)
            });
        }
        let looked = Looked {
            waits: Some(waiting),
            ..fresh
        };
        Ok((items, looked))
    }

    async fn new_waits(
        &self,
        github: &GitHub<'_>,
        waiting: &[UpstreamWait],
        since: &str,
    ) -> Result<Vec<UpstreamWait>, Option<WatchBlock>> {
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
        let referred = referred(github, found)
            .await
            .map_err(|error| Some(block(error)))?;
        let choice = judge::choose(
            &self.asking(),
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

    fn learned(&self) -> StoreResult<Learned> {
        let evidence = self.engine.store().evidence(self.id())?;
        let (said, votes) = memory::learned(&self.place.index)
            .into_iter()
            .partition(|line| evidence.get(line).is_some_and(|found| found.told));
        Ok(Learned { said, votes })
    }

    async fn tell(&self, items: &[Item]) -> StoreResult<Result<Outcome, Silence>> {
        if items.is_empty() {
            return Ok(Ok(Outcome::default()));
        }
        let store = self.engine.store();
        let mut taste = Taste::new(store.outside_posts(self.id())?, self.now);
        let mut outcome = Outcome::default();
        for item in items {
            let Some(certain) = &item.certain else {
                continue;
            };
            let site = site(&item.news);
            if item.topic.is_some() && taste.told_today(&site) {
                *outcome.held_back.entry(item.watch.clone()).or_default() += 1;
                continue;
            }
            if self.announce(item, certain)? {
                if let Some(topic) = &item.topic {
                    taste.add(topic, &site);
                }
                outcome.shipped.extend(certain.wait.clone());
            }
        }
        let learned = self.learned()?;
        let open = open(items, &taste, &learned);
        if open.is_empty() {
            return Ok(Ok(outcome));
        }
        let inside = self.place.inside(self.engine, self.id())?;
        let posts = match self.screened(items, &open, &inside, &learned, &taste).await {
            Ok(posts) => posts,
            Err(silence) => return Ok(Err(silence)),
        };
        let mut room = OUTSIDE_POSTS_A_LOOK;
        for post in ranked(posts, items, &taste) {
            let first = &items[post.items[0]];
            let site = site(&first.news);
            if let Some(topic) = &first.topic {
                let wanted = post.asked || taste.wants(topic, &site);
                let later = room == 0 || taste.told_today(&site) || !taste.has_room(&site);
                if later || !wanted {
                    *outcome.held_back.entry(first.watch.clone()).or_default() += 1;
                    if wanted {
                        outcome.waiting.extend(&post.items);
                    }
                    continue;
                }
            }
            match self.post(items, &post, &learned).await {
                Ok(true) => {
                    if let Some(topic) = &first.topic {
                        taste.add(topic, &site);
                        room -= 1;
                    }
                }
                Ok(false) => (),
                Err(silence) => return Ok(Err(silence)),
            }
        }
        Ok(Ok(outcome))
    }

    async fn screened(
        &self,
        items: &[Item],
        open: &[usize],
        inside: &[Inside],
        learned: &Learned,
        taste: &Taste,
    ) -> Result<Vec<Post>, Silence> {
        let seen: Vec<Seen<'_>> = open.iter().map(|at| shown(&items[*at])).collect();
        let told = taste.recent_titles();
        let kept = judge::screen(&self.asking(), inside, learned, &told, &seen).await?;
        Ok(kept
            .into_iter()
            .map(|kept| {
                let chosen: Vec<usize> = kept.events.iter().map(|at| open[*at]).collect();
                let touched = kept.joins.checked_sub(1).and_then(|at| inside.get(at));
                let (joins, basis) = match (touched, &items[chosen[0]].topic) {
                    (Some(inside), _) => (inside.line.clone(), inside.basis.clone()),
                    (None, Some(topic)) => (
                        "None. It is news its people follow.".to_owned(),
                        Basis::Topic {
                            topic: topic.clone(),
                        },
                    ),
                    (None, None) => ("The project itself".to_owned(), Basis::Repository),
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
                    | Basis::Day
                    | Basis::Topic { .. } => PostStep::Open,
                });
                Post {
                    items: chosen,
                    joins,
                    basis,
                    step,
                    asked: kept.asked,
                }
            })
            .collect())
    }

    fn announce(&self, item: &Item, certain: &Certain) -> StoreResult<bool> {
        let drafted = events::drafted(
            certain.event.clone(),
            &certain.subject,
            Some(certain.basis.clone()),
        );
        let draft = Draft {
            body: certain
                .body
                .as_ref()
                .map(|body| cut(body, BODY_CHARS).to_owned()),
            context: PostContext {
                card: item.card.clone(),
                step: Some(PostStep::Open),
                ..about(item, drafted.context)
            },
            ..drafted
        };
        if let Err(error) = feed::add_at(self.engine, self.id(), self.id(), &draft, self.now) {
            tracing::warn!(project = %self.id(), ?error, "an event was not posted");
            return Ok(false);
        }
        self.engine
            .store()
            .mark_read(self.id(), &item.once, self.now)?;
        Ok(true)
    }

    async fn more(&self, item: &Item) -> Option<String> {
        if item.news.text.chars().count() >= ENOUGH_TEXT {
            return None;
        }
        let address = item.original.as_ref()?;
        let page = self.engine.internet.read(address, PAGE_HEAD).await.ok()?;
        Some(format!("{}\n{}", item.news.text, page.words()))
    }

    async fn post(&self, items: &[Item], post: &Post, learned: &Learned) -> Result<bool, Silence> {
        let mut seen: Vec<Seen<'_>> = post.items.iter().map(|at| shown(&items[*at])).collect();
        for (seen, at) in seen.iter_mut().zip(&post.items) {
            if let Some(more) = self.more(&items[*at]).await {
                seen.text = more.into();
            }
        }
        let told = Told {
            project: &self.place.described(&self.project.title),
            joins: &post.joins,
            learned,
        };
        let Some(written) = judge::write(&self.asking(), &told, &seen).await? else {
            return Ok(false);
        };
        let first = &items[post.items[0]];
        let draft = Draft {
            kind: PostKind::Update,
            title: written.headline,
            body: Some(written.detail),
            files: Vec::new(),
            pull_request: None,
            options: Vec::new(),
            context: PostContext {
                basis: Some(post.basis.clone()),
                step: post.step.clone(),
                card: card(first, written.points),
                ..about(first, PostContext::default())
            },
        };
        if let Err(error) = feed::add_at(self.engine, self.id(), self.id(), &draft, self.now) {
            tracing::warn!(project = %self.id(), ?error, "news from outside was not posted");
            return Ok(false);
        }
        Ok(true)
    }
}

fn about(item: &Item, context: PostContext) -> PostContext {
    PostContext {
        source: Some(PostSource {
            watch_id: item.watch.clone(),
            name: item.source.clone(),
        }),
        link: Some(PostLink {
            url: item.news.url.clone(),
            title: item.news.title.clone(),
        }),
        topic: item.topic.clone(),
        ..context
    }
}

fn open(items: &[Item], taste: &Taste, learned: &Learned) -> Vec<usize> {
    let mut open: Vec<usize> = (0..items.len())
        .filter(|at| {
            let item = &items[*at];
            let site = site(&item.news);
            item.certain.is_none()
                && item.topic.as_ref().is_none_or(|topic| {
                    !taste.told_today(&site)
                        && taste.has_room(&site)
                        && (taste.wants(topic, &site) || !learned.said.is_empty())
                })
        })
        .collect();
    open.sort_by_key(|at| std::cmp::Reverse(items[*at].news.at));
    let mut of_site: HashMap<String, usize> = HashMap::new();
    open.retain(|at| {
        let count = of_site.entry(site(&items[*at].news)).or_default();
        *count += 1;
        *count <= OF_ONE_SOURCE
    });
    open.truncate(SCREENED);
    open
}

fn ranked(posts: Vec<Post>, items: &[Item], taste: &Taste) -> Vec<Post> {
    let liked = |post: &Post| {
        let first = &items[post.items[0]];
        let topic = first.topic.as_ref();
        topic.map_or(0.0, |topic| taste.of(topic, &site(&first.news)))
    };
    let mut placed: Vec<(bool, f64, Post)> = posts
        .into_iter()
        .zip(0_u32..)
        .map(|(post, place)| (!post.asked, f64::from(place) - liked(&post), post))
        .collect();
    placed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    placed.into_iter().map(|(.., post)| post).collect()
}

fn package_news(watch: &WorkstreamWatch, newer: &[packages::Package]) -> Option<Item> {
    let (first, others) = newer.split_first()?;
    let url = first.page();
    let named = |package: &packages::Package| s1_protocol::workstream::card::Package {
        name: package.name.clone(),
        version: package.version.to_string(),
    };
    let card = PostCard::Release {
        url: url.clone(),
        name: first.name.clone(),
        version: first.version.to_string(),
        at: None,
        packages: others.iter().map(named).collect(),
        points: Vec::new(),
    };
    let news = News {
        title: format!("{} {}", first.name, first.version),
        url,
        text: String::new(),
        version: Some(first.version.to_string()),
        at: 0,
    };
    Some(Item {
        source: first.name.clone(),
        card: card.checked(),
        once: newer.iter().map(packages::Package::key).collect(),
        certain: Some(Certain {
            event: Event::Packages {
                name: first.name.clone(),
                version: first.version.to_string(),
                more: u32::try_from(others.len()).unwrap_or(u32::MAX),
            },
            subject: String::new(),
            body: None,
            basis: Basis::Topic {
                topic: Topic::tools(),
            },
            wait: None,
        }),
        ..item(watch, first.name.clone(), news)
    })
}

fn card(item: &Item, told: Vec<String>) -> Option<PostCard> {
    let news = &item.news;
    let card = match (&item.card, &news.version) {
        (Some(card), _) => card.clone(),
        (None, Some(version)) => PostCard::Release {
            url: news.url.clone(),
            name: item.source.clone(),
            version: version.clone(),
            at: Some(news.at),
            packages: Vec::new(),
            points: Vec::new(),
        },
        (None, None) => PostCard::of_link(&news.url, cut(&news.title, 120)),
    };
    let card = match card {
        PostCard::Release {
            url,
            name,
            version,
            at,
            packages,
            points: _,
        } => PostCard::Release {
            url,
            name,
            version,
            at,
            packages,
            points: told,
        },
        other @ (PostCard::Page { .. }
        | PostCard::Repository { .. }
        | PostCard::Discussion { .. }
        | PostCard::Failure { .. }
        | PostCard::Number { .. }
        | PostCard::Idea { .. }
        | PostCard::Day { .. }) => other,
    };
    card.checked()
}

fn shown(item: &Item) -> Seen<'_> {
    let field = item.topic.as_ref().map_or("none", Topic::as_str);
    Seen {
        from: format!("{} · field {field}", item.from),
        title: &item.news.title,
        text: item.news.text.as_str().into(),
    }
}

fn from_peer(watch: &WorkstreamWatch, from: String, news: News) -> Item {
    Item {
        once: vec![token_digest(&news.url)],
        ..item(watch, from, news)
    }
}

async fn peer(
    github: &GitHub<'_>,
    watch: &WorkstreamWatch,
    since: Timestamp,
) -> Result<Vec<Item>, Error> {
    let name = source(watch);
    let (merged, releases) = tokio::try_join!(github.merged(&name, since), github.releases(&name))?;
    let merged = merged
        .into_iter()
        .map(|news| from_peer(watch, format!("{name} merged"), news));
    let released = releases
        .into_iter()
        .filter(|news| news.at > since)
        .map(|news| from_peer(watch, format!("{name} released"), news));
    Ok(merged.chain(released).collect())
}

async fn own(
    github: &GitHub<'_>,
    name: &str,
    stored: &StoredWatch,
    fresh: Looked,
) -> Result<(Vec<Item>, Looked), Error> {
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
    let mut items: Vec<Item> = opened
        .into_iter()
        .map(|news| item(watch, "our own repository".into(), news))
        .collect();
    if let Some(news) = failing
        && !stored.failing
        && watch.looked_at.is_some()
    {
        let steps = vec![Happened {
            at: None,
            text: cut(&news.text, 120).to_owned(),
            fixed: false,
        }];
        items.push(Item {
            card: PostCard::Failure {
                title: news.title.clone(),
                steps,
            }
            .checked(),
            certain: Some(Certain {
                event: Event::Checks {
                    workflow: news.title.clone(),
                    branch,
                },
                subject: String::new(),
                body: None,
                basis: Basis::Repository,
                wait: None,
            }),
            ..item(watch, "our own repository".into(), news)
        });
    }
    Ok((items, looked))
}

async fn shipped(
    github: &GitHub<'_>,
    wait: &mut UpstreamWait,
) -> Result<Option<(News, Option<String>)>, Error> {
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
    let (at, version) = match first {
        Some(release) => (release.at, release.version.clone()),
        None if releases.is_empty() => (closed_at, None),
        None => return Ok(None),
    };
    let news = News {
        title: issue.title,
        url: issue.url,
        text: issue.text,
        version: None,
        at,
    };
    Ok(Some((news, version)))
}
