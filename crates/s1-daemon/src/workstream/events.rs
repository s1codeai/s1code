use s1_protocol::RpcError;
use s1_protocol::ids::{PostId, ThreadId};
use s1_protocol::model::{ThreadSummary, Timestamp};
use s1_protocol::pull_request::{ThreadPullRequestLink, visible_pull_requests};
use s1_protocol::workstream::event::{Event, PullPhase};
use s1_protocol::workstream::feed::{BODY_CHARS, Basis, PostContext, PostKind, TITLE_CHARS};
use s1_protocol::workstream::task::TaskStuck;

use super::feed::{self, Draft};
use super::folder::publish;
use super::{clock, learn, model::cut};
use crate::engine::Engine;
use crate::forge::pull_requests::parse_identity;
use crate::store::{PostChange, StoreResult, TaskRow};
use crate::sync::LockExt;

const RECENT: Timestamp = 24 * 60 * 60 * 1_000;

pub(crate) fn same_pull(one: &str, other: &str) -> bool {
    one == other
        || parse_identity(one)
            .zip(parse_identity(other))
            .is_some_and(|(one, other)| one.key.matches(&other.key))
}

pub(crate) struct Told {
    pub post: PostId,
    pub event: Option<Event>,
    pub joined: bool,
}

pub(crate) fn one_post_of_pull(
    engine: &Engine,
    project: &ThreadId,
    url: &str,
) -> Result<Option<Told>, RpcError> {
    let store = engine.store();
    let mut posts = store.pull_posts(project)?;
    posts.retain(|post| same_pull(&post.url, url));
    if posts.is_empty() {
        return Ok(None);
    }
    let first = posts.remove(0);
    let mut told = Told {
        post: first.post,
        event: first.event,
        joined: !posts.is_empty(),
    };
    if !told.joined {
        return Ok(Some(told));
    }
    posts.sort_by_key(|post| post.at);
    let mut at = first.at;
    for other in posts {
        join(engine, project, &other.post, &told.post)?;
        let (shown, hidden) = if other.at >= at {
            at = other.at;
            (other.event, told.event)
        } else {
            (told.event, other.event)
        };
        told.event = shown.or_else(|| named(hidden));
    }
    let change = PostChange {
        pull_request: Some(&first.url),
        event: told.event.as_ref(),
        ..Default::default()
    };
    store.change_post(project, &told.post, &change, None)?;
    Ok(Some(told))
}

pub(crate) fn join(
    engine: &Engine,
    project: &ThreadId,
    from: &PostId,
    into: &PostId,
) -> Result<(), RpcError> {
    let store = engine.store();
    let voted = store.post(project, into)?.post.vote.is_some();
    let lesson = store.post(project, from)?.post.lesson;
    store.join_posts(project, from, into)?;
    match lesson {
        Some(lesson) if voted => learn::drop_unsupported(engine, project, &lesson.text),
        Some(_) | None => Ok(()),
    }
}

pub(crate) fn named(before: Option<Event>) -> Option<Event> {
    match before? {
        Event::Pull { number, phase, .. } => Some(Event::Pull {
            number,
            phase,
            named: true,
        }),
        Event::Checks { .. }
        | Event::Stuck { .. }
        | Event::Fixed { .. }
        | Event::Packages { .. } => None,
    }
}

pub(crate) struct PullOfPost {
    pub url: String,
    pub event: Option<Event>,
}

pub(crate) fn pull_of_post(
    engine: &Engine,
    author: &ThreadId,
    given: Option<&str>,
    shown: Option<&str>,
) -> StoreResult<Option<PullOfPost>> {
    let known = |url: &str| parse_identity(url).map(|identity| identity.url);
    let Some(url) = given
        .map(|url| known(url).unwrap_or_else(|| url.to_owned()))
        .or_else(|| known(shown?))
    else {
        return Ok(None);
    };
    let links = visible_pull_requests(&engine.store().thread(author)?);
    let Some(link) = links
        .into_iter()
        .find(|link| same_pull(&link.identity.url, &url))
    else {
        return Ok(Some(PullOfPost { url, event: None }));
    };
    let event = link.snapshot.as_ref().map(|snapshot| Event::Pull {
        number: link.identity.key.number.get(),
        phase: PullPhase::of(snapshot),
        named: true,
    });
    Ok(Some(PullOfPost {
        url: link.identity.url,
        event,
    }))
}

pub(crate) fn is_told(engine: &Engine, project: &ThreadId, url: &str) -> StoreResult<bool> {
    let store = engine.store();
    Ok(store.is_told(project, url)?
        || (parse_identity(url).is_some()
            && store
                .pull_posts(project)?
                .iter()
                .any(|post| same_pull(&post.url, url))))
}

pub(crate) fn pull_requests_changed(engine: &Engine, chat: &ThreadSummary) {
    let told = || -> Result<(), RpcError> {
        let store = engine.store();
        let Some(project) = store.workstream_root(&chat.thread_id)? else {
            return Ok(());
        };
        if store
            .run_of_chat(&chat.thread_id)?
            .is_some_and(|run| run.review)
        {
            return Ok(());
        }
        let mut moved = false;
        for link in visible_pull_requests(chat) {
            moved |= tell_pull(engine, &project, &chat.thread_id, &link)?;
        }
        if moved {
            publish(engine, &project)?;
        }
        Ok(())
    };
    if let Err(error) = told() {
        tracing::warn!(thread = %chat.thread_id, ?error, "a pull request was not told");
    }
}

fn ended_long_ago(engine: &Engine, link: &ThreadPullRequestLink) -> bool {
    let ended = link.snapshot.as_ref().and_then(|snapshot| {
        let at = snapshot
            .merged_at
            .as_ref()
            .or(snapshot.closed_at.as_ref())?;
        Some(at.parse::<jiff::Timestamp>().ok()?.as_millisecond())
    });
    ended.is_some_and(|ended| engine.clock().now_ms() - ended > RECENT)
}

fn tell_pull(
    engine: &Engine,
    project: &ThreadId,
    chat: &ThreadId,
    link: &ThreadPullRequestLink,
) -> Result<bool, RpcError> {
    let Some(snapshot) = &link.snapshot else {
        return Ok(false);
    };
    let phase = PullPhase::of(snapshot);
    let number = link.identity.key.number.get();
    let _one = engine.workstream_posting.locked();
    let Some(told) = one_post_of_pull(engine, project, &link.identity.url)? else {
        if ended_long_ago(engine, link) {
            return Ok(false);
        }
        let event = Event::Pull {
            number,
            phase,
            named: false,
        };
        let draft = Draft {
            pull_request: Some(link.identity.url.clone()),
            ..drafted(event, &snapshot.title, None)
        };
        feed::write(engine, project, chat, &draft, engine.clock().now_ms())?;
        return Ok(true);
    };
    let (known, named) = match told.event {
        Some(Event::Pull { phase, named, .. }) => (Some(phase), named),
        Some(
            Event::Checks { .. }
            | Event::Stuck { .. }
            | Event::Fixed { .. }
            | Event::Packages { .. },
        )
        | None => (None, true),
    };
    if known == Some(phase) {
        return Ok(told.joined);
    }
    let event = Event::Pull {
        number,
        phase,
        named,
    };
    let title = event.told(&snapshot.title);
    let at = engine.clock().now_ms();
    let day = clock::day_of(at);
    let news = known.is_some() || phase == PullPhase::Failing || phase.has_ended();
    let change = PostChange {
        title: (!named).then(|| cut(&title, TITLE_CHARS)),
        pull_request: Some(&link.identity.url),
        event: Some(&event),
        ..Default::default()
    };
    engine
        .store()
        .change_post(project, &told.post, &change, news.then_some((&day, at)))?;
    Ok(true)
}

pub(crate) fn drafted(event: Event, subject: &str, basis: Option<Basis>) -> Draft {
    Draft {
        kind: PostKind::Update,
        title: cut(&event.told(subject), TITLE_CHARS).to_owned(),
        body: None,
        files: Vec::new(),
        pull_request: None,
        options: Vec::new(),
        context: PostContext {
            basis,
            event: Some(event),
            ..Default::default()
        },
    }
}

pub(crate) fn stuck(engine: &Engine, project: &ThreadId, chat: &ThreadId, row: &TaskRow) {
    let Some(TaskStuck { trouble, text }) = &row.stuck else {
        return;
    };
    let event = Event::Stuck {
        task_id: row.id.clone(),
        title: row.title.clone(),
        trouble: *trouble,
    };
    let basis = Basis::Chat {
        thread_id: chat.clone(),
    };
    let draft = Draft {
        body: text
            .as_ref()
            .map(|text| cut(text.trim(), BODY_CHARS).to_owned()),
        ..drafted(event.clone(), "", Some(basis))
    };
    let told = || -> StoreResult<()> {
        let _one = engine.workstream_posting.locked();
        let Some(post) = engine.store().stuck_post(project, &row.id)? else {
            feed::write(engine, project, project, &draft, engine.clock().now_ms())?;
            return publish(engine, project);
        };
        let at = engine.clock().now_ms();
        let change = PostChange {
            title: Some(&draft.title),
            body: Some(draft.body.as_deref().unwrap_or_default()),
            event: Some(&event),
            ..Default::default()
        };
        engine
            .store()
            .change_post(project, &post, &change, Some((&clock::day_of(at), at)))?;
        publish(engine, project)
    };
    if let Err(error) = told() {
        tracing::warn!(task = %row.id, %error, "a stuck task was not told");
    }
}
