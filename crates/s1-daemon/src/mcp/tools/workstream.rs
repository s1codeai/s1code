use std::path::PathBuf;

use s1_protocol::ids::{PostId, RoutineId, ThreadId, WatchId};
use s1_protocol::item::{ActionCode, GOAL_TOOL, ItemBody};
use s1_protocol::model::Actor;
use s1_protocol::permission::PermissionMode;
use s1_protocol::platform::canonicalize;
use s1_protocol::workstream::card::{CARD_ROWS, PostCard, Topic};
use s1_protocol::workstream::feed::{PostContext, PostKind, PostOption, WorkstreamPost};
use s1_protocol::workstream::folder::{MEMORY_INDEX, NOTE_CHARS, note, topic_name};
use s1_protocol::workstream::routine::{
    RoutineEdit, RoutinePatch, RoutineSchedule, WorkstreamRoutine,
};
use s1_protocol::workstream::watch::{
    UpstreamWait, WatchBlock, WatchEdit, WatchEditParams, WatchKind, WorkstreamWatch,
};
use s1_protocol::workstream::{WorkstreamChange, WorkstreamUpdateParams};
use serde::{Deserialize, Serialize};

use super::Context;
use crate::html_render;
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::store::Writer;
use crate::workstream::feed::{self, Draft, Revision};
use crate::workstream::folder::{Book, Contents, Folder, LibraryFile};
use crate::workstream::opening;
use crate::workstream::page::standalone;
use crate::workstream::routines;

const POSTS_LISTED: u32 = 20;

pub(super) fn root(cx: &Context<'_>) -> ToolResult<ThreadId> {
    cx.store()
        .workstream_root(&cx.scope.thread_id)?
        .ok_or_else(|| ToolError::invalid("This thread does not belong to a Project."))
}

pub(super) fn owned(cx: &Context<'_>) -> ToolResult<ThreadId> {
    let project = root(cx)?;
    if project == cx.scope.thread_id {
        Ok(project)
    } else {
        Err(ToolError::invalid("Only the Project itself may do this."))
    }
}

pub(super) fn writer<'a>(cx: &'a Context<'_>) -> Writer<'a> {
    Writer {
        author: Actor::Agent,
        thread: Some(&cx.scope.thread_id),
    }
}

fn book<'a>(cx: &'a Context<'_>, project: &'a ThreadId) -> Book<'a> {
    Book {
        engine: cx.engine,
        project,
        writer: writer(cx),
    }
}

fn required<T>(value: Option<T>, name: &str) -> ToolResult<T> {
    value.ok_or_else(|| ToolError::invalid(format!("Pass `{name}` for this action.")))
}

fn readable(cx: &Context<'_>, requested: &str) -> ToolResult<PathBuf> {
    let caller = cx.caller()?;
    let path = cx.engine.thread_file(&caller.thread_id, requested)?;
    let workspace = canonicalize(cx.engine.thread_workspace(&caller.thread_id)?)
        .map_err(|error| ToolError::invalid(error.to_string()))?;
    if caller.permission_mode != PermissionMode::FullAccess && !path.starts_with(&workspace) {
        return Err(ToolError::new(
            FailureCode::CapabilityDenied,
            "Only full-access threads may save a file from outside their workspace.",
        ));
    }
    Ok(path)
}

fn name_of(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MemoryAction {
    Read,
    Save,
    Replace,
    Forget,
}

#[derive(Debug, Deserialize)]
pub struct MemoryArgs {
    action: MemoryAction,
    text: Option<String>,
    old: Option<String>,
    topic: Option<String>,
    detail: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MemoryView {
    #[serde(skip_serializing_if = "Option::is_none")]
    memory: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'static str>,
}

fn told(message: &'static str) -> MemoryView {
    MemoryView {
        memory: None,
        message: Some(message),
    }
}

pub fn memory(cx: &Context<'_>, args: &MemoryArgs) -> ToolResult<MemoryView> {
    let project = root(cx)?;
    let book = book(cx, &project);
    let topic = match args.topic.as_deref() {
        Some(topic) => {
            Some(topic_name(topic).ok_or_else(|| ToolError::invalid("Name the topic in words."))?)
        }
        None => None,
    };
    let text = || {
        note(required(args.text.as_deref(), "text")?).ok_or_else(|| {
            ToolError::invalid(format!(
                "Save one sentence of at most {NOTE_CHARS} characters. Put more in `detail` with a `topic`."
            ))
        })
    };
    match args.action {
        MemoryAction::Read => {
            let name = topic.as_deref().unwrap_or(MEMORY_INDEX);
            let memory = book
                .folder()
                .memory_text(name)
                .map_err(|error| ToolError::invalid(error.to_string()))?;
            Ok(MemoryView {
                memory: Some(memory),
                message: None,
            })
        }
        MemoryAction::Save => {
            let detail = match (topic.as_deref(), args.detail.as_deref()) {
                (Some(topic), Some(detail)) => Some((topic, detail)),
                (None, Some(_)) => {
                    return Err(ToolError::invalid(
                        "Pass `topic` to say where `detail` goes.",
                    ));
                }
                (Some(_), None) => {
                    return Err(ToolError::invalid("Pass `detail`, or leave `topic` out."));
                }
                (None, None) => None,
            };
            Ok(told(if book.remember(&text()?, detail)? {
                "Saved. The user sees it."
            } else {
                "Already in memory."
            }))
        }
        MemoryAction::Replace => {
            let old = required(args.old.as_deref(), "old")?.trim();
            if old.is_empty() {
                return Err(ToolError::invalid(
                    "Pass `old`: words of the line to replace.",
                ));
            }
            book.correct(old, &text()?)?;
            Ok(told("Replaced."))
        }
        MemoryAction::Forget => {
            let words = required(args.text.as_deref(), "text")?.trim();
            if words.chars().count() < 3 {
                return Err(ToolError::invalid(
                    "Pass `text`: words that name what to forget.",
                ));
            }
            book.forget(words)?;
            Ok(told("Forgotten."))
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FilesAction {
    List,
    Save,
    Show,
    Move,
    Remove,
}

#[derive(Debug, Deserialize)]
pub struct FilesArgs {
    action: FilesAction,
    path: Option<String>,
    html: Option<String>,
    to: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileLine {
    path: String,
    size_bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct FilesView {
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saved: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<FileLine>>,
}

enum Source {
    File(PathBuf),
    Page(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Existing {
    Replace,
    Keep,
}

async fn save_file(
    cx: &Context<'_>,
    project: &ThreadId,
    source: Source,
    name: String,
    existing: Existing,
) -> ToolResult<LibraryFile> {
    let (engine, project) = (cx.engine.clone(), project.clone());
    let thread = cx.scope.thread_id.clone();
    let saved = crate::engine::blocking(move || {
        let book = Book {
            engine: &engine,
            project: &project,
            writer: Writer {
                author: Actor::Agent,
                thread: Some(&thread),
            },
        };
        let name = match (existing, &source) {
            (Existing::Keep, Source::File(source)) => book.folder().name_beside(&name, source)?,
            (Existing::Keep, Source::Page(_)) | (Existing::Replace, _) => name,
        };
        book.save_file(
            &name,
            &match &source {
                Source::File(path) => Contents::Copy(path),
                Source::Page(text) => Contents::Text(text),
            },
        )
    })
    .await??;
    Ok(saved)
}

fn page(cx: &Context<'_>, name: &str, html: &str) -> ToolResult<String> {
    let images = cx.caller()?.permission_mode == PermissionMode::FullAccess;
    let invalid = |error: html_render::RenderError| ToolError::new(error.code(), error.message());
    let html = html_render::prepare(html, images).map_err(invalid)?;
    let title = name.strip_suffix(".html").unwrap_or(name);
    standalone(title.rsplit('/').next().unwrap_or(title), &html)
        .map_err(|error| ToolError::invalid(error.to_string()))
}

async fn show(cx: &Context<'_>, file: LibraryFile) -> FilesView {
    let card = ItemBody::ProjectFile {
        file_id: file.id,
        path: file.path.clone(),
    };
    let shown = cx.engine.runtime(&cx.scope.thread_id).show(card).await;
    FilesView {
        folder: None,
        saved: Some(file.path),
        message: Some(if shown.is_ok() {
            "The user sees it as a card in this chat. Say only what it does not."
        } else {
            "It is in the library. No card was shown, this chat has no running turn."
        }),
        files: None,
    }
}

pub async fn files(cx: &Context<'_>, args: FilesArgs) -> ToolResult<FilesView> {
    let project = root(cx)?;
    let done = |saved: Option<String>| FilesView {
        folder: None,
        saved,
        message: None,
        files: None,
    };
    match args.action {
        FilesAction::List => {
            let folder = Folder::of(&cx.engine.home(), &project);
            let files = folder
                .listing()
                .map_err(|error| ToolError::invalid(error.to_string()))?;
            Ok(FilesView {
                folder: Some(folder.files().to_string_lossy().into_owned()),
                saved: None,
                message: None,
                files: Some(
                    files
                        .into_iter()
                        .filter(|file| !file.folder)
                        .map(|file| FileLine {
                            path: file.path,
                            size_bytes: file.size_bytes,
                        })
                        .collect(),
                ),
            })
        }
        FilesAction::Save => {
            let (source, name) = match (args.path, args.html) {
                (Some(path), None) => {
                    let source = readable(cx, &path)?;
                    let name = args.to.unwrap_or_else(|| name_of(&source));
                    (Source::File(source), name)
                }
                (None, Some(html)) => {
                    let mut name = required(args.to, "to")?;
                    if !name.ends_with(".html") {
                        name.push_str(".html");
                    }
                    (Source::Page(page(cx, &name, &html)?), name)
                }
                (Some(_), Some(_)) | (None, None) => {
                    return Err(ToolError::invalid("Pass exactly one of `path` or `html`."));
                }
            };
            let saved = save_file(cx, &project, source, name, Existing::Replace).await?;
            Ok(show(cx, saved).await)
        }
        FilesAction::Show => {
            let path = required(args.path, "path")?;
            let folder = Folder::of(&cx.engine.home(), &project);
            let name = folder.inside(std::path::Path::new(&path)).unwrap_or(path);
            let kept = book(cx, &project).kept_file(&name)?;
            Ok(show(cx, kept).await)
        }
        FilesAction::Move => {
            let to = required(args.to.as_deref(), "to")?;
            let from = required(args.path.as_deref(), "path")?;
            let moved = book(cx, &project).move_file(from, to)?;
            Ok(done(Some(moved)))
        }
        FilesAction::Remove => {
            book(cx, &project).remove_file(required(args.path.as_deref(), "path")?)?;
            Ok(done(None))
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct BriefArgs {
    text: String,
}

#[derive(Debug, Serialize)]
pub struct Saved {
    message: &'static str,
}

pub fn brief(cx: &Context<'_>, args: &BriefArgs) -> ToolResult<Saved> {
    let project = owned(cx)?;
    book(cx, &project).write_brief(&args.text)?;
    Ok(Saved {
        message: "Saved. Every new chat reads it.",
    })
}

#[derive(Debug, Deserialize)]
pub struct GoalArgs {
    goal: String,
}

pub async fn goal(cx: &Context<'_>, args: GoalArgs) -> ToolResult<Saved> {
    let project = cx.store().thread(&owned(cx)?)?;
    let before = project.workstream.and_then(|stream| stream.goal);
    let change = WorkstreamUpdateParams {
        thread_id: project.thread_id,
        change: WorkstreamChange::Goal(args.goal),
    };
    let saved = cx.engine.update_workstream(&change, writer(cx))?;
    let goal = saved.workstream.and_then(|stream| stream.goal);
    if goal == before {
        return Ok(Saved {
            message: "This already is the goal.",
        });
    }
    let line = ItemBody::Generic {
        action: ActionCode::Call,
        tool: GOAL_TOOL.into(),
        server: None,
        target: goal,
        input: None,
        result: None,
        viewed_image_path: None,
    };
    let shown = cx.engine.runtime(&cx.scope.thread_id).show(line).await;
    Ok(Saved {
        message: if shown.is_ok() {
            "Saved. The user sees a line with it in this chat, do not repeat it."
        } else {
            "Saved. No line was shown, this chat has no running turn."
        },
    })
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PostAction {
    Post,
    Edit,
    Remove,
    List,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostArgs {
    action: PostAction,
    id: Option<String>,
    kind: Option<PostKind>,
    title: Option<String>,
    body: Option<String>,
    files: Option<Vec<String>>,
    pull_request: Option<String>,
    card: Option<PostCard>,
    topic: Option<Topic>,
}

#[derive(Debug, Deserialize)]
pub struct AskArgs {
    title: String,
    body: Option<String>,
    files: Option<Vec<String>>,
    #[serde(default)]
    options: Vec<PostOption>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostLine {
    id: String,
    kind: PostKind,
    title: String,
    mine: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    waits_for_user: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct PostView {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    posts: Option<Vec<PostLine>>,
}

async fn attached(
    cx: &Context<'_>,
    project: &ThreadId,
    files: Vec<String>,
) -> ToolResult<Vec<String>> {
    let folder = Folder::of(&cx.engine.home(), project);
    let mut names = Vec::new();
    for file in files {
        let kept = folder
            .inside(std::path::Path::new(&file))
            .or_else(|| folder.inside(&folder.files().join(&file)));
        names.push(match kept {
            Some(name) => name,
            None => {
                let source = readable(cx, &file)?;
                let name = name_of(&source);
                save_file(cx, project, Source::File(source), name, Existing::Keep)
                    .await?
                    .path
            }
        });
    }
    Ok(names)
}

fn pull_request(url: Option<String>) -> ToolResult<Option<String>> {
    match url.map(|url| url.trim().to_owned()) {
        Some(url) if url.starts_with("https://") && url.len() < 500 => Ok(Some(url)),
        Some(_) => Err(ToolError::invalid(
            "`pullRequest` is the pull request's full URL.",
        )),
        None => Ok(None),
    }
}

fn belongs_to_an_update(url: Option<&String>, kind: PostKind) -> ToolResult<()> {
    match (url, kind) {
        (None, _) | (Some(_), PostKind::Update) => Ok(()),
        (Some(_), PostKind::Ask | PostKind::Idea) => Err(ToolError::invalid(
            "Only an update takes `pullRequest`, and a pull request has one. Name it in the text instead.",
        )),
    }
}

fn checked_card(card: Option<PostCard>) -> ToolResult<Option<PostCard>> {
    let refused = || {
        ToolError::invalid(format!(
            "The card is too long or not complete: at most {CARD_ROWS} rows, short words, public https addresses."
        ))
    };
    card.map(|card| card.checked().ok_or_else(refused))
        .transpose()
}

fn topics(cx: &Context<'_>, project: &ThreadId) -> ToolResult<Vec<Topic>> {
    let subjects = cx.store().shown_watches(project)?.subjects;
    Ok(subjects.into_iter().map(|subject| subject.topic).collect())
}

fn known_topic(cx: &Context<'_>, project: &ThreadId, topic: &Topic) -> ToolResult<()> {
    let topics = topics(cx, project)?;
    if topics.contains(topic) {
        return Ok(());
    }
    let names: Vec<&str> = topics.iter().map(Topic::as_str).collect();
    Err(ToolError::invalid(format!(
        "`topic` is one of {}.",
        names.join(", ")
    )))
}

fn line(cx: &Context<'_>, post: WorkstreamPost) -> PostLine {
    PostLine {
        waits_for_user: post.waits(),
        mine: post.thread_id == cx.scope.thread_id,
        id: post.post_id.into_string(),
        kind: post.kind,
        title: post.title,
    }
}

fn added(cx: &Context<'_>, project: &ThreadId, draft: &Draft) -> ToolResult<PostView> {
    let id = feed::add(cx.engine, project, &cx.scope.thread_id, draft)?;
    Ok(PostView {
        id: Some(id.into_string()),
        message: Some(match draft.kind {
            PostKind::Update => "Posted. Do not repeat it in chat.",
            PostKind::Ask | PostKind::Idea => {
                "Posted. The answer arrives here as a message. Go on with what does not depend on it, or end your turn."
            }
        }),
        posts: None,
    })
}

pub async fn ask(cx: &Context<'_>, args: AskArgs) -> ToolResult<PostView> {
    let project = root(cx)?;
    if args.options.len() == 1 {
        return Err(ToolError::invalid(
            "Offer at least two `options`, or none for a free answer.",
        ));
    }
    if project == cx.scope.thread_id && opening::user_came_first(cx.store(), &project)? {
        return Err(ToolError::refused(
            "The user has written to you and comes first. Ask nothing. Follow their words if you have them, otherwise end your turn.",
        ));
    }
    let draft = Draft {
        kind: PostKind::Ask,
        title: args.title,
        body: args.body,
        files: attached(cx, &project, args.files.unwrap_or_default()).await?,
        pull_request: None,
        options: args.options,
        context: PostContext::default(),
    };
    added(cx, &project, &draft)
}

pub async fn post(cx: &Context<'_>, args: PostArgs) -> ToolResult<PostView> {
    let project = root(cx)?;
    let author = &cx.scope.thread_id;
    let id = || required(args.id.as_deref().map(PostId::from), "id");
    match args.action {
        PostAction::Post => {
            let kind = args.kind.unwrap_or(PostKind::Update);
            if kind == PostKind::Ask {
                return Err(ToolError::invalid("Ask the user with `project_ask`."));
            }
            if author == &project && !cx.store().watch_on(&project, WatchKind::Findings)? {
                return Err(ToolError::invalid(
                    "The user switched off the Project's own posts. Say it in this chat, only if they need it.",
                ));
            }
            belongs_to_an_update(args.pull_request.as_ref(), kind)?;
            if let Some(topic) = &args.topic {
                known_topic(cx, &project, topic)?;
            }
            let draft = Draft {
                kind,
                title: required(args.title, "title")?,
                body: args.body,
                files: attached(cx, &project, args.files.unwrap_or_default()).await?,
                pull_request: pull_request(args.pull_request)?,
                options: Vec::new(),
                context: PostContext {
                    card: checked_card(args.card)?,
                    topic: args.topic,
                    ..Default::default()
                },
            };
            added(cx, &project, &draft)
        }
        PostAction::Edit => {
            let id = id()?;
            let before = feed::own(cx.engine, &project, author, &id)?;
            belongs_to_an_update(args.pull_request.as_ref(), before.post.kind)?;
            let files = match args.files {
                Some(files) => Some(attached(cx, &project, files).await?),
                None => None,
            };
            let change = Revision {
                title: args.title,
                body: args.body,
                files,
                pull_request: pull_request(args.pull_request)?,
                card: checked_card(args.card)?,
            };
            let kept = feed::revise(cx.engine, &project, author, &id, &change)?;
            let joined = kept != id;
            Ok(PostView {
                id: joined.then(|| kept.into_string()),
                message: Some(if joined {
                    "This pull request already had a post. Both are now one, under this `id`."
                } else {
                    "Updated."
                }),
                ..Default::default()
            })
        }
        PostAction::Remove => {
            let id = id()?;
            feed::own(cx.engine, &project, author, &id)?;
            feed::remove(cx.engine, &project, &id, Actor::Agent)?;
            Ok(PostView {
                message: Some("Removed."),
                ..Default::default()
            })
        }
        PostAction::List => {
            let mut posts = cx.store().open_asks(&project)?;
            posts.extend(cx.store().newest_posts(&project, POSTS_LISTED)?);
            Ok(PostView {
                posts: Some(
                    posts
                        .into_iter()
                        .map(|stored| line(cx, stored.post))
                        .collect(),
                ),
                ..Default::default()
            })
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ScheduleAction {
    List,
    Create,
    Change,
    Run,
    Remove,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleArgs {
    action: ScheduleAction,
    id: Option<String>,
    name: Option<String>,
    prompt: Option<String>,
    time: Option<String>,
    every_minutes: Option<u32>,
    weekdays: Option<Vec<u8>>,
    enabled: Option<bool>,
    quiet: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ScheduleView {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    routines: Vec<WorkstreamRoutine>,
}

fn schedule(args: &ScheduleArgs) -> ToolResult<Option<RoutineSchedule>> {
    let weekdays = args.weekdays.clone().unwrap_or_default();
    match (&args.time, args.every_minutes) {
        (Some(_), Some(_)) => Err(ToolError::invalid(
            "Pass `time` or `everyMinutes`, not both.",
        )),
        (Some(time), None) => Ok(Some(RoutineSchedule::At {
            time: time.clone(),
            weekdays,
        })),
        (None, Some(minutes)) => Ok(Some(RoutineSchedule::Every { minutes, weekdays })),
        (None, None) if args.weekdays.is_some() => Err(ToolError::invalid(
            "Pass `time` or `everyMinutes` with `weekdays`.",
        )),
        (None, None) => Ok(None),
    }
}

pub async fn schedules(cx: &Context<'_>, args: ScheduleArgs) -> ToolResult<ScheduleView> {
    let project = owned(cx)?;
    let id = || required(args.id.as_deref().map(RoutineId::from), "id");
    let patch = RoutinePatch {
        schedule: schedule(&args)?,
        name: args.name.clone(),
        prompt: args.prompt.clone(),
        enabled: args.enabled,
        quiet: args.quiet,
    };
    let edit = match args.action {
        ScheduleAction::List => None,
        ScheduleAction::Create => Some(RoutineEdit::Create { patch }),
        ScheduleAction::Change => Some(RoutineEdit::Change {
            routine_id: id()?,
            patch,
        }),
        ScheduleAction::Run => Some(RoutineEdit::Run { routine_id: id()? }),
        ScheduleAction::Remove => Some(RoutineEdit::Remove { routine_id: id()? }),
    };
    let id = match edit {
        Some(edit) => routines::edit(cx.engine, &project, edit).await?,
        None => None,
    };
    Ok(ScheduleView {
        id: id.map(RoutineId::into_string),
        routines: cx.store().routines(&project)?.routines,
    })
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WatchAction {
    List,
    Add,
    Switch,
    Look,
    Remove,
}

#[derive(Debug, Deserialize)]
pub struct WatchArgs {
    action: WatchAction,
    id: Option<String>,
    repository: Option<String>,
    topic: Option<Topic>,
    enabled: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct WatchLine {
    id: WatchId,
    kind: WatchKind,
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    address: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    waits: Vec<UpstreamWait>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked: Option<WatchBlock>,
}

#[derive(Debug, Serialize)]
pub struct WatchView {
    watches: Vec<WatchLine>,
    topics: Vec<Topic>,
    #[serde(rename = "offTopics", skip_serializing_if = "Vec::is_empty")]
    muted: Vec<Topic>,
}

fn watched(watch: WorkstreamWatch) -> WatchLine {
    WatchLine {
        id: watch.watch_id,
        kind: watch.kind,
        enabled: watch.enabled,
        repository: watch.repository,
        address: watch.address,
        waits: watch.waits,
        blocked: watch.blocked,
    }
}

pub async fn watches(cx: &Context<'_>, args: WatchArgs) -> ToolResult<WatchView> {
    let project = owned(cx)?;
    let watch_id = || required(args.id.as_deref().map(WatchId::from), "id");
    let edit = match args.action {
        WatchAction::List => None,
        WatchAction::Add => Some(WatchEdit::Add {
            repository: required(args.repository.clone(), "repository")?,
        }),
        WatchAction::Switch => {
            let enabled = required(args.enabled, "enabled")?;
            Some(match args.topic {
                Some(topic) => {
                    known_topic(cx, &project, &topic)?;
                    WatchEdit::Topic { topic, enabled }
                }
                None => WatchEdit::Switch {
                    watch_id: watch_id()?,
                    enabled,
                },
            })
        }
        WatchAction::Look => Some(WatchEdit::Look {
            watch_id: watch_id()?,
        }),
        WatchAction::Remove => Some(WatchEdit::Remove {
            watch_id: watch_id()?,
        }),
    };
    let shown = match edit {
        Some(edit) => {
            let params = WatchEditParams {
                thread_id: project,
                edit,
            };
            cx.engine.edit_workstream_watch(params).await?
        }
        None => cx.engine.workstream_watches(&project)?,
    };
    Ok(WatchView {
        topics: shown
            .subjects
            .into_iter()
            .map(|subject| subject.topic)
            .collect(),
        watches: shown.watches.into_iter().map(watched).collect(),
        muted: shown.muted,
    })
}
