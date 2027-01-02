use std::sync::Arc;

use s1_protocol::context::{ContextRecord, named_references, truncate_utf16};
use s1_protocol::ids::{ClientMsgId, PostId, ThreadId};
use s1_protocol::item::{ItemBody, SystemCode};
use s1_protocol::model::{
    Actor, PendingRequestKind, ThreadStatus, ThreadSummary, Timestamp, now_ms,
};
use s1_protocol::ops::MessageSendParams;
use s1_protocol::workstream::WorkstreamRefusal;
use s1_protocol::workstream::card::PostCard;
use s1_protocol::workstream::event::Event;
use s1_protocol::workstream::feed::{
    BODY_CHARS, DETAIL_CHARS, FEED_MOST, FeedNeed, FeedParams, NeedKind, OPTION_CHARS, POST_FILES,
    POST_OPTIONS, PostContext, PostEdit, PostEditParams, PostFile, PostKind, PostOption, PostStep,
    REPLY_CHARS, WorkstreamFeed, WorkstreamPost, bounded, headline,
};
use s1_protocol::workstream::folder::MEMORY_INDEX;
use s1_protocol::{ErrorCode, RpcError};

use super::events::PullOfPost;
use super::folder::{Folder, publish, refused};
use super::{asks, clock, events, learn, memory, outside};
use crate::engine::Engine;
use crate::store::{NewPost, PostChange, QueuedMessage, StoreResult, StoredPost};
use crate::sync::LockExt;

const SAME_WINDOW_MS: i64 = 3 * 60 * 60 * 1_000;

pub(crate) struct Draft {
    pub kind: PostKind,
    pub title: String,
    pub body: Option<String>,
    pub files: Vec<String>,
    pub pull_request: Option<String>,
    pub options: Vec<PostOption>,
    pub context: PostContext,
}

fn body(text: Option<&str>) -> Result<Option<String>, RpcError> {
    match text.map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => bounded(text, BODY_CHARS)
            .map(Some)
            .ok_or_else(|| refused(WorkstreamRefusal::PostBody)),
    }
}

pub(crate) fn checked_options(options: &[PostOption]) -> Result<Vec<PostOption>, RpcError> {
    if options.len() > POST_OPTIONS {
        return Err(refused(WorkstreamRefusal::PostOptions));
    }
    options
        .iter()
        .map(|option| {
            let label = bounded(&option.label, OPTION_CHARS)?;
            let detail = option.detail.as_deref().map(str::trim).unwrap_or_default();
            if detail.is_empty() {
                return Some(PostOption {
                    label,
                    detail: None,
                });
            }
            bounded(detail, DETAIL_CHARS).map(|detail| PostOption {
                label,
                detail: Some(detail),
            })
        })
        .collect::<Option<_>>()
        .ok_or_else(|| refused(WorkstreamRefusal::PostOptions))
}

pub(crate) fn add(
    engine: &Engine,
    project: &ThreadId,
    author: &ThreadId,
    draft: &Draft,
) -> Result<PostId, RpcError> {
    add_at(engine, project, author, draft, engine.clock().now_ms())
}

pub(crate) fn add_at(
    engine: &Engine,
    project: &ThreadId,
    author: &ThreadId,
    draft: &Draft,
    at: Timestamp,
) -> Result<PostId, RpcError> {
    let title = headline(&draft.title).ok_or_else(|| refused(WorkstreamRefusal::PostTitle))?;
    let body = body(draft.body.as_deref())?;
    let options = checked_options(&draft.options)?;
    if draft.files.len() > POST_FILES {
        return Err(refused(WorkstreamRefusal::PostFiles));
    }
    let mut draft = Draft {
        kind: draft.kind,
        title,
        body,
        files: draft.files.clone(),
        pull_request: draft.pull_request.clone(),
        options,
        context: draft.context.clone(),
    };
    let posting = engine.workstream_posting.locked();
    if draft.kind == PostKind::Update && draft.context.event.is_none() {
        let (given, shown) = (draft.pull_request.as_deref(), draft.context.address());
        if let Some(pull) = events::pull_of_post(engine, author, given, shown)? {
            draft.pull_request = Some(pull.url);
            draft.context.event = pull.event;
        }
    }
    let post = match continued(engine, project, author, &draft, at)? {
        Some(post) => post,
        None => write(engine, project, author, &draft, at)?,
    };
    drop(posting);
    changed(engine, project)?;
    Ok(post)
}

pub(crate) fn write(
    engine: &Engine,
    project: &ThreadId,
    author: &ThreadId,
    draft: &Draft,
    at: Timestamp,
) -> StoreResult<PostId> {
    let new = NewPost {
        thread: author,
        kind: draft.kind,
        title: &draft.title,
        body: draft.body.as_deref(),
        files: &draft.files,
        pull_request: draft.pull_request.as_deref(),
        options: &draft.options,
        context: &draft.context,
        day: &clock::day_of(at),
    };
    engine.store().add_post(project, &new, at)
}

fn continued(
    engine: &Engine,
    project: &ThreadId,
    author: &ThreadId,
    draft: &Draft,
    at: Timestamp,
) -> Result<Option<PostId>, RpcError> {
    if draft.kind != PostKind::Update {
        return Ok(None);
    }
    let same = match &draft.pull_request {
        Some(url) => events::one_post_of_pull(engine, project, url)?,
        None => None,
    }
    .map(|told| (told.post, told.event));
    let last = || -> StoreResult<Option<(PostId, Option<Event>)>> {
        if author == project {
            return Ok(None);
        }
        let last = engine.store().latest_post_of(author)?.filter(|last| {
            last.post.kind == PostKind::Update
                && last.said.is_empty()
                && at - last.post.at < SAME_WINDOW_MS
                && (draft.pull_request.is_none() || last.post.pull_request.is_none())
        });
        Ok(last.map(|last| (last.post.post_id, last.post.context.event)))
    };
    let url = draft.pull_request.as_deref().filter(|_| same.is_none());
    let Some((post, before)) = same.map_or_else(last, |same| Ok(Some(same)))? else {
        return Ok(None);
    };
    let event = events::named(before).or_else(|| draft.context.event.clone());
    engine.store().change_post(
        project,
        &post,
        &PostChange {
            title: Some(&draft.title),
            body: Some(draft.body.as_deref().unwrap_or_default()),
            files: (!draft.files.is_empty()).then_some(&draft.files),
            pull_request: url,
            card: draft.context.card.as_ref(),
            event: event.as_ref(),
        },
        Some((&clock::day_of(at), at)),
    )?;
    Ok(Some(post))
}

fn changed(engine: &Engine, project: &ThreadId) -> StoreResult<()> {
    let cards = engine.store().refresh_asks(project, &[], now_ms())?;
    asks::publish(engine.hub(), project, cards);
    publish(engine, project)
}

pub(crate) fn answered(
    engine: &Engine,
    project: &ThreadId,
    post: &PostId,
    text: &str,
) -> StoreResult<()> {
    let at = now_ms();
    engine
        .store()
        .add_reply(project, post, text, &clock::day_of(at), at)?;
    changed(engine, project)
}

pub(crate) fn remove(
    engine: &Engine,
    project: &ThreadId,
    post: &PostId,
    by: Actor,
) -> StoreResult<()> {
    let card = engine.store().remove_post(project, post, by, now_ms())?;
    asks::publish(engine.hub(), project, card);
    publish(engine, project)
}

pub(crate) struct Revision {
    pub title: Option<String>,
    pub body: Option<String>,
    pub files: Option<Vec<String>>,
    pub pull_request: Option<String>,
    pub card: Option<PostCard>,
}

pub(crate) fn revise(
    engine: &Arc<Engine>,
    project: &ThreadId,
    author: &ThreadId,
    post: &PostId,
    change: &Revision,
) -> Result<PostId, RpcError> {
    let title = match &change.title {
        Some(title) => Some(headline(title).ok_or_else(|| refused(WorkstreamRefusal::PostTitle))?),
        None => None,
    };
    let text = body(change.body.as_deref())?;
    if change
        .files
        .as_ref()
        .is_some_and(|files| files.len() > POST_FILES)
    {
        return Err(refused(WorkstreamRefusal::PostFiles));
    }
    let posting = engine.workstream_posting.locked();
    let StoredPost {
        post: before,
        files,
        ..
    } = own(engine, project, author, post)?;
    let given = change
        .pull_request
        .as_deref()
        .or(before.pull_request.as_deref());
    let (known, pull) = match before.kind {
        PostKind::Update => {
            let known = events::pull_shown(before.pull_request.as_deref(), &before.context);
            let card = change.card.as_ref().and_then(PostCard::url);
            let shown = card.or(known.as_deref());
            let pull = events::pull_of_post(engine, author, given, shown)?;
            (known, pull)
        }
        PostKind::Ask | PostKind::Idea => (None, None),
    };
    let known = known.as_deref();
    let told = match &pull {
        Some(pull) => events::one_post_of_pull(engine, project, &pull.url)?,
        None => None,
    };
    let moves = |pull: &PullOfPost| known.is_none_or(|known| !events::same_pull(known, &pull.url));
    let (kept, joined) = match (&told, pull.as_ref().filter(|pull| moves(pull))) {
        (Some(told), Some(_)) => {
            events::join(engine, project, post, &told.post)?;
            (told.post.clone(), true)
        }
        (Some(told), None) => (told.post.clone(), told.joined),
        (None, Some(pull)) => {
            let linked = PostChange {
                pull_request: Some(&pull.url),
                event: pull.event.as_ref(),
                ..Default::default()
            };
            engine.store().change_post(project, post, &linked, None)?;
            (post.clone(), false)
        }
        (None, None) => (post.clone(), false),
    };
    let own_words = || joined.then_some(&before);
    let said_by_app = matches!(before.context.event, Some(Event::Pull { named: false, .. }));
    let event = (title.is_some() || (joined && !said_by_app))
        .then(|| events::named(told?.event).or(pull?.event))
        .flatten();
    let body = match &change.body {
        Some(_) => Some(text.as_deref().unwrap_or_default()),
        None => own_words().map(|post| post.body.as_deref().unwrap_or_default()),
    };
    let files = (joined && !files.is_empty()).then_some(files);
    engine.store().change_post(
        project,
        &kept,
        &PostChange {
            title: title
                .as_deref()
                .or_else(|| own_words().map(|post| post.title.as_str())),
            body,
            files: change.files.as_deref().or(files.as_deref()),
            pull_request: None,
            card: change
                .card
                .as_ref()
                .or_else(|| own_words()?.context.card.as_ref()),
            event: event.as_ref(),
        },
        None,
    )?;
    if joined && before.learning && engine.store().post(project, &kept)?.post.lesson.is_none() {
        learn::reconsider(engine, project, &kept)?;
    }
    drop(posting);
    changed(engine, project)?;
    Ok(kept)
}

pub(crate) fn own(
    engine: &Engine,
    project: &ThreadId,
    author: &ThreadId,
    post: &PostId,
) -> Result<StoredPost, RpcError> {
    let found = engine.store().post(project, post)?;
    if found.post.thread_id == *author || author == project {
        Ok(found)
    } else {
        Err(refused(WorkstreamRefusal::PostOwner))
    }
}

fn shown(folder: &Folder, learned: &[String], stored: StoredPost) -> WorkstreamPost {
    let files = folder.files();
    let mut post = stored.post;
    post.pull_request.take_if(|_| post.kind != PostKind::Update);
    post.lesson
        .take_if(|lesson| !learned.contains(&lesson.text));
    post.files = stored
        .files
        .into_iter()
        .map(|path| {
            let file = files.join(&path);
            PostFile {
                mime_type: s1_protocol::asset::workspace_preview(&path).1,
                missing: !file.is_file(),
                file: file.to_string_lossy().into_owned(),
                path,
            }
        })
        .collect();
    post
}

fn stopped(engine: &Engine, thread: &ThreadSummary) -> StoreResult<Option<FeedNeed>> {
    let Some(run) = engine.store().latest_run(&thread.thread_id, true)? else {
        return Ok(None);
    };
    let last = engine
        .store()
        .latest_system_item(&thread.thread_id, &run.turn_id)?;
    let (at, code, text) = match last {
        Some(item) => match item.body {
            ItemBody::System { code, params } => (
                item.created_at,
                code,
                params
                    .get("detail")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
            ),
            _ => (item.created_at, SystemCode::AgentError, None),
        },
        None => (thread.updated_at, SystemCode::AgentError, None),
    };
    Ok(Some(FeedNeed {
        thread_id: thread.thread_id.clone(),
        at,
        need: NeedKind::Stopped { code, text },
    }))
}

fn need_of(engine: &Engine, thread: &ThreadSummary) -> StoreResult<Option<FeedNeed>> {
    let Some(request) = &thread.pending_request else {
        return if thread.status == ThreadStatus::Failed {
            stopped(engine, thread)
        } else {
            Ok(None)
        };
    };
    let need = match request.kind {
        PendingRequestKind::Approval => None,
        PendingRequestKind::Question => engine
            .store()
            .question_item(&thread.thread_id, &request.request_id)?
            .map(|item| NeedKind::Question {
                item: Box::new(item),
            }),
    };
    Ok(need.map(|need| FeedNeed {
        thread_id: thread.thread_id.clone(),
        at: request.created_at,
        need,
    }))
}

fn needs(engine: &Engine, project: &ThreadId) -> StoreResult<Vec<FeedNeed>> {
    let mut needs = Vec::new();
    for id in engine.store().project_chats(project)? {
        let thread = engine.store().thread(&id)?;
        if !thread.archived
            && let Some(need) = need_of(engine, &thread)?
        {
            needs.push(need);
        }
    }
    needs.sort_by_key(|need| need.at);
    Ok(needs)
}

fn quoted(post: &WorkstreamPost) -> String {
    let mut lines = vec![format!("> {}", post.title)];
    if let Some(body) = &post.body {
        lines.extend(body.lines().map(|line| format!("> {line}")));
    }
    lines.extend(post.context.address().map(|url| format!(">\n> {url}")));
    lines.join("\n")
}

impl Engine {
    pub(crate) fn workstream_feed(&self, params: &FeedParams) -> Result<WorkstreamFeed, RpcError> {
        let project = &params.thread_id;
        let folder = Folder::of(&self.home(), project);
        let learned = memory::learned(&folder.memory_text(MEMORY_INDEX).unwrap_or_default());
        let show = |posts: Vec<StoredPost>| -> Vec<WorkstreamPost> {
            posts
                .into_iter()
                .map(|stored| shown(&folder, &learned, stored))
                .collect()
        };
        let limit = params.limit.clamp(1, FEED_MOST);
        let mut feed = self.store().feed_head(project)?;
        let mut posts = self.store().newest_posts(project, limit + 1)?;
        feed.more = posts.len() > limit as usize;
        posts.truncate(limit as usize);
        feed.posts = show(posts);
        feed.asks = show(self.store().open_asks(project)?);
        feed.needs = needs(self, project)?;
        Ok(feed)
    }

    pub(crate) fn see_workstream_feed(
        &self,
        project: &ThreadId,
        at: Timestamp,
    ) -> Result<(), RpcError> {
        if self.store().see_feed(project, at.min(now_ms()))? {
            publish(self, project)?;
        }
        Ok(())
    }

    pub(crate) async fn edit_workstream_post(
        self: &std::sync::Arc<Self>,
        params: PostEditParams,
    ) -> Result<WorkstreamFeed, RpcError> {
        let (project, id) = (&params.thread_id, &params.post_id);
        let _guard = self.reserve_request(id.as_str()).await;
        match params.edit {
            PostEdit::Remove => remove(self, project, id, Actor::User)?,
            PostEdit::Vote { vote } => learn::vote(self, project, id, vote)?,
            PostEdit::Opened => {
                if self.store().open_post(project, id)? {
                    publish(self, project)?;
                }
            }
            PostEdit::Step { text } => {
                let post = self.store().post(project, id)?.post;
                self.take_step(project, &post, &text).await?;
            }
            PostEdit::Pick { option } => {
                let post = self.store().post(project, id)?.post;
                if !post.answered {
                    let choice = usize::try_from(option)
                        .ok()
                        .and_then(|option| post.options.get(option))
                        .ok_or_else(|| {
                            RpcError::new(ErrorCode::InvalidParams).with("reason", "option")
                        })?;
                    let text = choice.label.clone();
                    self.reply_to_post(project, &post, &text).await?;
                }
            }
            PostEdit::Reply { text } => {
                let text = bounded(&text, REPLY_CHARS).ok_or_else(|| {
                    RpcError::new(ErrorCode::InvalidParams).with("reason", "text")
                })?;
                let post = self.store().post(project, id)?.post;
                if post.kind == PostKind::Ask && post.answered {
                    return Err(ErrorCode::AlreadyResolved.into());
                }
                self.reply_to_post(project, &post, &text).await?;
                learn::reconsider(self, project, id)?;
            }
        }
        self.workstream_feed(&FeedParams {
            thread_id: params.thread_id,
            limit: params.limit,
        })
    }

    async fn take_step(
        self: &std::sync::Arc<Self>,
        project: &ThreadId,
        post: &WorkstreamPost,
        text: &str,
    ) -> Result<(), RpcError> {
        if post.stepped {
            return Ok(());
        }
        let step = post
            .context
            .step
            .as_ref()
            .ok_or_else(|| RpcError::new(ErrorCode::InvalidParams).with("reason", "step"))?;
        let text = format!("{}\n\n{}", quoted(post), text.trim());
        let chat = match step {
            PostStep::Follow => {
                outside::follow_all(self, project)?;
                None
            }
            PostStep::Open => {
                super::tasks::order(self, project, &text).await?;
                None
            }
            PostStep::Tell { thread_id } => {
                self.accept_message(MessageSendParams {
                    follow_up: None,
                    thread_id: thread_id.clone(),
                    client_msg_id: ClientMsgId::new(),
                    text,
                    title_seed: None,
                    fresh_context: false,
                    context: None,
                    attachments: Vec::new(),
                })
                .await?;
                Some(thread_id.clone())
            }
        };
        self.store()
            .take_step(project, &post.post_id, chat.as_ref())?;
        Ok(publish(self, project)?)
    }

    async fn reply_to_post(
        self: &std::sync::Arc<Self>,
        project: &ThreadId,
        post: &WorkstreamPost,
        text: &str,
    ) -> Result<(), RpcError> {
        if super::tasks::answer_from_post(self, project, &post.post_id, text)? {
            return Ok(());
        }
        let message = MessageSendParams {
            follow_up: None,
            thread_id: post.thread_id.clone(),
            client_msg_id: if post.kind == PostKind::Ask {
                ClientMsgId::answer_to(&post.post_id)
            } else {
                ClientMsgId::new()
            },
            text: format!("> {}\n\n{text}", post.title),
            title_seed: None,
            fresh_context: false,
            context: None,
            attachments: Vec::new(),
        };
        self.accept_message(message).await?;
        let at = now_ms();
        self.store()
            .add_reply(project, &post.post_id, text, &clock::day_of(at), at)?;
        Ok(changed(self, project)?)
    }
}

pub(crate) fn note_said(
    engine: &std::sync::Arc<Engine>,
    thread: &ThreadSummary,
    message: &QueuedMessage,
) {
    if thread.workstream.is_some()
        && let Err(error) = heard(engine, &thread.thread_id, message)
    {
        tracing::warn!(thread = %thread.thread_id, ?error, "what was said about a post was not kept");
    }
}

fn heard(
    engine: &std::sync::Arc<Engine>,
    project: &ThreadId,
    message: &QueuedMessage,
) -> Result<(), RpcError> {
    let records = message.context.iter().flat_map(|context| &context.records);
    let posts: Vec<PostId> = records
        .filter_map(ContextRecord::post)
        .map(PostId::from_raw)
        .collect();
    let text = named_references(&message.text, |reference| reference.kind == "thread");
    let text = truncate_utf16(text.trim(), REPLY_CHARS);
    if posts.is_empty() || text.is_empty() {
        return Ok(());
    }
    let at = now_ms();
    for post in &posts {
        engine.store().post(project, post)?;
        engine
            .store()
            .add_reply(project, post, text, &clock::day_of(at), at)?;
        learn::reconsider(engine, project, post)?;
    }
    Ok(changed(engine, project)?)
}
