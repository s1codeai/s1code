pub mod tasks;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use nsh_core::prelude::*;
use s1_client_core::source::Source;
use s1_client_core::workstream::{BookEdit, BookPage, BookReply, Workstreams, is_unsaved, stuck};
use s1_protocol::attachment::{Attachment, AttachmentKind, AttachmentRejection};
use s1_protocol::ids::ThreadId;
use s1_protocol::model::Actor;
use s1_protocol::ops::{
    WorkstreamBriefWrite, WorkstreamContentsGet, WorkstreamFeedGet, WorkstreamFeedSeen,
    WorkstreamFileAdd, WorkstreamFileEdit, WorkstreamMemoryEdit, WorkstreamMemoryRead,
    WorkstreamPostEdit, WorkstreamRoutineEdit, WorkstreamRoutinesGet, WorkstreamTaskEdit,
    WorkstreamTasksGet, WorkstreamUpdate, WorkstreamWatchEdit, WorkstreamWatchesGet,
};
use s1_protocol::workstream::card::{
    Happened, Measure, Package, PostCard, Subject, Topic, publisher,
};
use s1_protocol::workstream::event::Event;
use s1_protocol::workstream::feed::{
    self, Basis, FeedParams, FeedSeenParams, NeedKind, PostContext, PostEdit, PostEditParams,
    PostStep, WorkstreamPost,
};
use s1_protocol::workstream::folder::{
    self, BriefWriteParams, FileAddParams, FileEdit, FileEditParams, FolderEntry, MemoryChange,
    MemoryEdit, MemoryEditParams, MemoryEntry, MemoryFileParams,
};
use s1_protocol::workstream::routine::{
    RoutineEdit, RoutineEditParams, RoutinePatch, RoutineSchedule, WorkstreamRoutine,
};
use s1_protocol::workstream::task::{ProjectTasks, TaskEditParams, TasksParams};
use s1_protocol::workstream::watch::{
    WatchEdit, WatchEditParams, WorkstreamWatch, WorkstreamWatches,
};
use s1_protocol::workstream::weight;
use s1_protocol::workstream::{
    self as w, Workstream, WorkstreamLook, WorkstreamRefusal, WorkstreamSource,
    WorkstreamUpdateParams,
};
use s1_protocol::{ErrorCode, RpcError};

use crate::actions::publish_thread;
use crate::attachments::{AttachmentInput, RejectedAttachment};
use crate::bridge::Bridge;
use crate::codes::{
    BasisKind, CardKind, EventKind, FailureCode, MemoryBy, PermissionMode, PostKind, PostVote,
    PullPhase, RoutineRunStatus, StepKind, SystemCode, TaskTrouble, WatchBlock, WatchKind,
    WatchOrigin, WorkReason, WorkRow, WorkstreamColor,
};
use crate::live::{self, Session};
use crate::rpc::{self, Failure, Fallible, thread_ref};
use crate::topics::{self, ThreadKey};
use crate::view::env::ModelSelectionView;
use crate::view::item::ItemView;
use crate::{background, thread_cache, uploads};

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkstreamLookView {
    pub icon: Option<String>,
    pub color: Option<WorkstreamColor>,
}

impl From<WorkstreamLookView> for WorkstreamLook {
    fn from(look: WorkstreamLookView) -> Self {
        Self {
            icon: look.icon,
            color: look.color.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkModelView {
    pub row: WorkRow,
    pub model: Option<ModelSelectionView>,
}

impl From<WorkModelView> for weight::WorkModelChange {
    fn from(change: WorkModelView) -> Self {
        Self {
            row: change.row.into(),
            model: change.model.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkPickView {
    pub row: WorkRow,
    pub reason: WorkReason,
}

pub fn work_models(table: &weight::WorkModels) -> Vec<WorkModelView> {
    weight::WorkRow::ALL
        .iter()
        .filter_map(|row| {
            Some(WorkModelView {
                row: (*row).into(),
                model: Some(table.get(*row)?.clone().into()),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkstreamView {
    pub icon: Option<String>,
    pub color: Option<WorkstreamColor>,
    pub goal: Option<String>,
    pub child_model: Option<ModelSelectionView>,
    pub fallback_model: Option<ModelSelectionView>,
    pub work_models: Vec<WorkModelView>,
    pub child_permission: PermissionMode,
    pub child_limit: u32,
    pub paused: bool,
    pub auto_memory: bool,
    pub asking: Vec<String>,
    pub unread: u32,
}

impl From<Workstream> for WorkstreamView {
    fn from(stream: Workstream) -> Self {
        Self {
            icon: stream.look.icon,
            color: stream.look.color.bridge(),
            goal: stream.goal,
            child_model: stream.child_model.map(Into::into),
            fallback_model: stream.fallback_model.map(Into::into),
            work_models: work_models(&stream.work_models),
            child_permission: stream.child_permission.into(),
            child_limit: stream.child_limit,
            paused: stream.paused,
            auto_memory: stream.auto_memory,
            asking: stream
                .asking
                .into_iter()
                .map(|id| id.into_string())
                .collect(),
            unread: stream.unread,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkstreamStart {
    pub look: WorkstreamLookView,
    pub fallback_model: Option<ModelSelectionView>,
    pub goal: Option<String>,
    pub opening: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkstreamPatch {
    pub goal: Option<String>,
    pub look: Option<WorkstreamLookView>,
    pub child_model: Option<ModelSelectionView>,
    pub inherit_model: bool,
    pub fallback_model: Option<ModelSelectionView>,
    pub no_fallback: bool,
    pub work_model: Option<WorkModelView>,
    pub child_permission: Option<PermissionMode>,
    pub child_limit: Option<u32>,
    pub paused: Option<bool>,
    pub auto_memory: Option<bool>,
}

impl WorkstreamPatch {
    fn changes(self) -> Vec<w::WorkstreamChange> {
        use w::WorkstreamChange as Change;
        let model = self
            .child_model
            .map(|model| Some(model.into()))
            .or_else(|| self.inherit_model.then_some(None));
        let fallback = self
            .fallback_model
            .map(|model| Some(model.into()))
            .or_else(|| self.no_fallback.then_some(None));
        [
            self.look.map(|look| Change::Look(look.into())),
            self.goal.map(Change::Goal),
            model.map(Change::ChildModel),
            fallback.map(Change::FallbackModel),
            self.work_model
                .map(|change| Change::WorkModel(change.into())),
            self.child_permission
                .map(|mode| Change::ChildPermission(mode.into())),
            self.child_limit.map(Change::ChildLimit),
            self.paused.map(Change::Paused),
            self.auto_memory.map(Change::AutoMemory),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkstreamMemoryView {
    pub name: String,
    pub lines: u32,
    pub modified_at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkstreamNoteView {
    pub id: f64,
    pub text: String,
    pub unsaved: bool,
    pub by_user: bool,
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
    pub at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkstreamFileView {
    pub file_id: Option<String>,
    pub path: String,
    pub folder: bool,
    pub pinned: bool,
    pub mime_type: String,
    pub size_bytes: f64,
    pub modified_at: f64,
    pub file: String,
    pub by_user: bool,
    pub thread_id: Option<String>,
    pub thread_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkstreamUploadView {
    pub id: String,
    pub name: String,
    pub failure: Option<FailureCode>,
    pub failure_detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PostFileView {
    pub path: String,
    pub mime_type: String,
    pub file: String,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PostOptionView {
    pub label: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LessonView {
    pub text: String,
    pub told: bool,
    pub posts: u32,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BasisView {
    pub kind: BasisKind,
    pub thread_id: Option<String>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PostSourceView {
    pub watch_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PublisherView {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct CardRowView {
    pub label: String,
    pub value: Option<String>,
    pub amount: Option<f64>,
    pub good: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct CardDayView {
    pub done: u32,
    pub waiting: u32,
    pub working: u32,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct CardView {
    pub kind: CardKind,
    pub url: Option<String>,
    pub title: Option<String>,
    pub text: Option<String>,
    pub value: Option<String>,
    pub language: Option<String>,
    pub license: Option<String>,
    pub stars: Option<u32>,
    pub votes: Option<u32>,
    pub comments: Option<u32>,
    pub at: Option<f64>,
    pub rows: Vec<CardRowView>,
    pub day: Option<CardDayView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PostStepView {
    pub kind: StepKind,
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SurroundingsView {
    pub named: Vec<String>,
    pub found: Vec<String>,
    pub waits: u32,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PostEventView {
    pub kind: EventKind,
    pub phase: Option<PullPhase>,
    pub trouble: Option<TaskTrouble>,
    pub task_id: Option<String>,
    pub name: String,
    pub place: Option<String>,
    pub version: Option<String>,
    pub number: u32,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PostView {
    pub post_id: String,
    pub thread_id: String,
    pub kind: PostKind,
    pub title: String,
    pub body: Option<String>,
    pub files: Vec<PostFileView>,
    pub pull_request: Option<String>,
    pub options: Vec<PostOptionView>,
    pub waits: bool,
    pub answered: bool,
    pub vote: Option<PostVote>,
    pub learning: bool,
    pub lesson: Option<LessonView>,
    pub basis: Option<BasisView>,
    pub source: Option<PostSourceView>,
    pub url: Option<String>,
    pub card: Option<CardView>,
    pub publisher: Option<PublisherView>,
    pub topic: Option<String>,
    pub event: Option<PostEventView>,
    pub opened: bool,
    pub step: Option<PostStepView>,
    pub around: Option<SurroundingsView>,
    pub stepped: bool,
    pub step_thread: Option<String>,
    pub at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct MemoryEvidenceView {
    pub post_id: String,
    pub title: String,
    pub vote: PostVote,
    pub at: f64,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct MemoryEntryView {
    pub text: String,
    pub by: MemoryBy,
    pub from: Option<String>,
    pub day: Option<String>,
    pub topic: Option<String>,
    pub told: bool,
    pub evidence: Vec<MemoryEvidenceView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UpstreamWaitView {
    pub repository: String,
    pub number: f64,
    pub place: String,
    pub text: String,
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WatchView {
    pub watch_id: String,
    pub kind: WatchKind,
    pub origin: WatchOrigin,
    pub enabled: bool,
    pub repository: Option<String>,
    pub address: Option<String>,
    pub place: Option<String>,
    pub waits: Vec<UpstreamWaitView>,
    pub looked_at: Option<f64>,
    pub posted_at: Option<f64>,
    pub posts: u32,
    pub held_back: u32,
    pub blocked: Option<WatchBlock>,
    pub looking: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SubjectView {
    pub topic: String,
    pub name: Option<String>,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct FeedQuestionView {
    pub thread_id: String,
    pub at: f64,
    pub item: ItemView,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct FeedStoppedView {
    pub thread_id: String,
    pub at: f64,
    pub code: SystemCode,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct RoutineScheduleView {
    pub time: Option<String>,
    pub minutes: Option<u32>,
    pub weekdays: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RoutineRunView {
    pub at: f64,
    pub status: RoutineRunStatus,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RoutineView {
    pub routine_id: String,
    pub name: String,
    pub prompt: String,
    pub schedule: RoutineScheduleView,
    pub enabled: bool,
    pub quiet: bool,
    pub thread_id: Option<String>,
    pub next_at: Option<f64>,
    pub runs: Vec<RoutineRunView>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct RoutineChange {
    pub name: Option<String>,
    pub prompt: Option<String>,
    pub schedule: Option<RoutineScheduleView>,
    pub enabled: Option<bool>,
    pub quiet: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct WorkstreamBookView {
    pub contents_loaded: bool,
    pub feed_loaded: bool,
    pub routines_loaded: bool,
    pub watches_loaded: bool,
    pub error: Option<FailureCode>,
    pub root: String,
    pub brief: String,
    pub memory: Vec<WorkstreamMemoryView>,
    pub entries: Vec<MemoryEntryView>,
    pub notes: Vec<WorkstreamNoteView>,
    pub files: Vec<WorkstreamFileView>,
    pub uploads: Vec<WorkstreamUploadView>,
    pub seen_at: f64,
    pub started_at: f64,
    pub questions: Vec<FeedQuestionView>,
    pub stopped: Vec<FeedStoppedView>,
    pub asks: Vec<PostView>,
    pub posts: Vec<PostView>,
    pub more: bool,
    pub routines: Vec<RoutineView>,
    pub watches: Vec<WatchView>,
    pub subjects: Vec<SubjectView>,
    pub tasks_loaded: bool,
    pub tasks: Vec<tasks::TaskRowView>,
    pub tasks_done: u32,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct MemoryTextView {
    pub text: Option<String>,
    pub error: Option<FailureCode>,
}

impl Fallible for MemoryTextView {
    fn failed(failure: Failure) -> Self {
        Self {
            text: None,
            error: Some(failure.code),
        }
    }
}

struct Origin {
    by_user: bool,
    thread_id: Option<String>,
    thread_title: Option<String>,
}

fn origin(source: Option<WorkstreamSource>) -> Origin {
    let Some(source) = source else {
        return Origin {
            by_user: true,
            thread_id: None,
            thread_title: None,
        };
    };
    Origin {
        by_user: source.author == Actor::User && source.thread_id.is_none(),
        thread_id: source.thread_id.bridge(),
        thread_title: source
            .title
            .map(|title| s1_protocol::context::plain_context_text(&title).into_owned()),
    }
}

fn option(option: feed::PostOption) -> PostOptionView {
    PostOptionView {
        label: option.label,
        detail: option.detail,
    }
}

fn note(change: MemoryChange) -> WorkstreamNoteView {
    let unsaved = is_unsaved(&change);
    let origin = origin(Some(change.source));
    WorkstreamNoteView {
        id: change.id as f64,
        text: change.text,
        unsaved,
        by_user: origin.by_user,
        thread_id: origin.thread_id,
        thread_title: origin.thread_title,
        at: change.at as f64,
    }
}

fn file(entry: FolderEntry) -> WorkstreamFileView {
    let origin = origin(entry.source);
    WorkstreamFileView {
        file_id: entry.id,
        path: entry.path,
        folder: entry.folder,
        pinned: entry.pinned,
        mime_type: entry.mime_type,
        size_bytes: entry.size_bytes as f64,
        modified_at: entry.modified_at as f64,
        file: entry.file,
        by_user: origin.by_user,
        thread_id: origin.thread_id,
        thread_title: origin.thread_title,
    }
}

fn basis(basis: Basis) -> BasisView {
    let (kind, thread_id, text) = match basis {
        Basis::Chat { thread_id } => (BasisKind::Chat, Some(thread_id.into_string()), None),
        Basis::Memory { text } => (BasisKind::Memory, None, Some(text)),
        Basis::Brief { text } => (BasisKind::Brief, None, Some(text)),
        Basis::Place { text } => (BasisKind::Place, None, Some(text)),
        Basis::Repository => (BasisKind::Repository, None, None),
        Basis::Topic { topic } => (BasisKind::Topic, None, Some(topic.as_str().to_owned())),
        Basis::LookAround => (BasisKind::LookAround, None, None),
        Basis::Day => (BasisKind::Day, None, None),
    };
    BasisView {
        kind,
        thread_id,
        text,
    }
}

fn step(step: PostStep) -> PostStepView {
    let (kind, thread_id) = match step {
        PostStep::Tell { thread_id } => (StepKind::Tell, Some(thread_id.into_string())),
        PostStep::Open => (StepKind::Open, None),
        PostStep::Follow => (StepKind::Follow, None),
    };
    PostStepView { kind, thread_id }
}

fn entry(entry: MemoryEntry) -> MemoryEntryView {
    MemoryEntryView {
        text: entry.text,
        by: entry.by.into(),
        from: entry.from,
        day: entry.day,
        topic: entry.topic,
        told: entry.told,
        evidence: entry
            .evidence
            .into_iter()
            .map(|post| MemoryEvidenceView {
                post_id: post.post_id.into_string(),
                title: post.title,
                vote: post.vote.into(),
                at: post.at as f64,
            })
            .collect(),
    }
}

fn watched(watch: WorkstreamWatch) -> WatchView {
    WatchView {
        watch_id: watch.watch_id.into_string(),
        kind: watch.kind.into(),
        origin: watch.origin.into(),
        enabled: watch.enabled,
        repository: watch.repository,
        address: watch.address,
        place: watch.place,
        waits: watch
            .waits
            .into_iter()
            .map(|wait| UpstreamWaitView {
                repository: wait.repository,
                number: wait.number as f64,
                place: wait.place,
                text: wait.text,
                fixed: wait.fixed,
            })
            .collect(),
        looked_at: watch.looked_at.map(|at| at as f64),
        posted_at: watch.posted_at.map(|at| at as f64),
        posts: watch.posts,
        held_back: watch.held_back,
        blocked: watch.blocked.bridge(),
        looking: watch.looking,
    }
}

fn subjects(watches: &WorkstreamWatches) -> Vec<SubjectView> {
    let shown = |subject: &Subject| SubjectView {
        topic: subject.topic.as_str().to_owned(),
        name: subject.name.clone(),
        on: !watches.muted.contains(&subject.topic),
    };
    watches.subjects.iter().map(shown).collect()
}

fn words(points: Vec<String>) -> Vec<CardRowView> {
    points
        .into_iter()
        .map(|label| CardRowView {
            label,
            value: None,
            amount: None,
            good: false,
        })
        .collect()
}

fn measured(rows: Vec<Measure>) -> Vec<CardRowView> {
    rows.into_iter()
        .map(|row| CardRowView {
            label: row.label,
            value: row.shown,
            amount: Some(row.amount),
            good: false,
        })
        .collect()
}

fn packed(packages: Vec<Package>) -> impl Iterator<Item = CardRowView> {
    packages.into_iter().map(|package| CardRowView {
        label: package.name,
        value: Some(package.version),
        amount: None,
        good: false,
    })
}

fn happened(steps: Vec<Happened>) -> Vec<CardRowView> {
    steps
        .into_iter()
        .map(|step| CardRowView {
            label: step.text,
            value: step.at,
            amount: None,
            good: step.fixed,
        })
        .collect()
}

fn card(card: PostCard) -> CardView {
    let blank = |kind| CardView {
        kind,
        url: card.url().map(str::to_owned),
        title: None,
        text: None,
        value: None,
        language: None,
        license: None,
        stars: None,
        votes: None,
        comments: None,
        at: None,
        rows: Vec::new(),
        day: None,
    };
    match card.clone() {
        PostCard::Page { title, .. } => CardView {
            title: Some(title),
            ..blank(CardKind::Page)
        },
        PostCard::Release {
            name,
            version,
            at,
            packages,
            points,
            ..
        } => CardView {
            title: Some(name),
            value: Some(version),
            at: at.map(|at| at as f64),
            rows: packed(packages).chain(words(points)).collect(),
            ..blank(CardKind::Release)
        },
        PostCard::Repository {
            name,
            text,
            language,
            stars,
            license,
            ..
        } => CardView {
            title: Some(name),
            text: Some(text),
            language,
            stars,
            license,
            ..blank(CardKind::Repository)
        },
        PostCard::Discussion {
            title,
            rows,
            votes,
            comments,
            ..
        } => CardView {
            title: Some(title),
            rows: measured(rows),
            votes,
            comments,
            ..blank(CardKind::Discussion)
        },
        PostCard::Failure { title, steps } => CardView {
            title: Some(title),
            rows: happened(steps),
            ..blank(CardKind::Failure)
        },
        PostCard::Number { value, text, rows } => CardView {
            value: Some(value),
            text: Some(text),
            rows: measured(rows),
            ..blank(CardKind::Number)
        },
        PostCard::Idea { points } => CardView {
            rows: words(points),
            ..blank(CardKind::Idea)
        },
        PostCard::Day {
            done,
            waiting,
            working,
        } => CardView {
            day: Some(CardDayView {
                done,
                waiting,
                working,
            }),
            ..blank(CardKind::Day)
        },
    }
}

fn told(event: Event) -> PostEventView {
    let blank = |kind, name| PostEventView {
        kind,
        phase: None,
        trouble: None,
        task_id: None,
        name,
        place: None,
        version: None,
        number: 0,
    };
    match event {
        Event::Pull {
            number,
            phase,
            named,
        } => PostEventView {
            phase: (!named).then(|| phase.into()),
            number,
            ..blank(EventKind::Pull, String::new())
        },
        Event::Checks { workflow, branch } => PostEventView {
            place: Some(branch),
            ..blank(EventKind::Checks, workflow)
        },
        Event::Stuck {
            task_id,
            title,
            trouble,
        } => PostEventView {
            trouble: Some(trouble.into()),
            task_id: Some(task_id.into_string()),
            ..blank(EventKind::Stuck, title)
        },
        Event::Fixed {
            repository,
            number,
            version,
        } => PostEventView {
            place: Some(format!("{repository}#{number}")),
            version,
            ..blank(EventKind::Fixed, String::new())
        },
        Event::Packages {
            name,
            version,
            more,
        } => PostEventView {
            version: Some(version),
            number: more,
            ..blank(EventKind::Packages, name)
        },
    }
}

fn posted(post: WorkstreamPost) -> PostView {
    let context = post.context.clone();
    let url = context.address().map(str::to_owned);
    let publisher = context
        .is_outside()
        .then(|| publisher(url.as_deref()?))
        .flatten()
        .map(|found| PublisherView {
            name: found.name,
            url: found.url,
        });
    let shown = context.shown_card().map(card);
    let PostContext {
        basis: why,
        source,
        link: _,
        step: next,
        around,
        topic,
        card: _,
        event,
    } = context;
    PostView {
        waits: post.waits(),
        post_id: post.post_id.into_string(),
        thread_id: post.thread_id.into_string(),
        kind: post.kind.into(),
        title: post.title,
        body: post.body,
        files: post
            .files
            .into_iter()
            .map(|file| PostFileView {
                path: file.path,
                mime_type: file.mime_type,
                file: file.file,
                missing: file.missing,
            })
            .collect(),
        pull_request: post.pull_request,
        options: post.options.into_iter().map(option).collect(),
        answered: post.answered,
        vote: post.vote.bridge(),
        learning: post.learning,
        lesson: post.lesson.map(|lesson| LessonView {
            text: lesson.text,
            told: lesson.told,
            posts: lesson.posts,
        }),
        basis: why.map(basis),
        source: source.map(|source| PostSourceView {
            watch_id: source.watch_id.into_string(),
            name: source.name,
        }),
        url,
        card: shown,
        publisher,
        topic: topic.map(|topic| topic.as_str().to_owned()),
        event: event.map(told),
        opened: post.opened,
        step: next.map(step),
        around: around.map(|around| SurroundingsView {
            named: around.named,
            found: around.found,
            waits: around.waits,
        }),
        stepped: post.stepped,
        step_thread: post.step_thread.bridge(),
        at: post.at as f64,
    }
}

impl From<RoutineSchedule> for RoutineScheduleView {
    fn from(schedule: RoutineSchedule) -> Self {
        let (time, minutes, weekdays) = match schedule {
            RoutineSchedule::At { time, weekdays } => (Some(time), None, weekdays),
            RoutineSchedule::Every { minutes, weekdays } => (None, Some(minutes), weekdays),
        };
        Self {
            time,
            minutes,
            weekdays: weekdays.into_iter().map(u32::from).collect(),
        }
    }
}

fn schedule(view: RoutineScheduleView) -> Option<RoutineSchedule> {
    let weekdays = view
        .weekdays
        .into_iter()
        .map(|day| u8::try_from(day).ok())
        .collect::<Option<_>>()?;
    let schedule = match (view.time, view.minutes) {
        (Some(time), None) => RoutineSchedule::At { time, weekdays },
        (None, Some(minutes)) => RoutineSchedule::Every { minutes, weekdays },
        (Some(_), Some(_)) | (None, None) => return None,
    };
    schedule.is_valid().then_some(schedule)
}

fn routine(routine: WorkstreamRoutine) -> RoutineView {
    RoutineView {
        routine_id: routine.routine_id.into_string(),
        name: routine.name,
        prompt: routine.prompt,
        schedule: routine.schedule.into(),
        enabled: routine.enabled,
        quiet: routine.quiet,
        thread_id: routine.thread_id.bridge(),
        next_at: routine.next_at.map(|at| at as f64),
        runs: routine
            .runs
            .into_iter()
            .map(|run| RoutineRunView {
                at: run.at as f64,
                status: run.status.into(),
                summary: run.summary,
            })
            .collect(),
    }
}

struct Adding {
    key: ThreadKey,
    folder: Option<String>,
    file: Attachment,
    sending: bool,
    failure: Option<Failure>,
}

#[derive(Default)]
struct Shelves {
    loading: HashSet<(ThreadKey, BookPage)>,
    errors: HashMap<ThreadKey, FailureCode>,
    stuck: HashMap<ThreadKey, Vec<String>>,
    adding: Vec<Adding>,
}

thread_local! {
    static SHELVES: RefCell<Shelves> = RefCell::default();
}

fn feed_view(env_id: &str, view: &mut WorkstreamBookView, books: &Workstreams, id: &ThreadId) {
    let Some(feed) = books.feed(id) else {
        return;
    };
    view.feed_loaded = true;
    view.seen_at = feed.seen_at as f64;
    view.started_at = feed.started_at as f64;
    view.asks = feed.asks.into_iter().map(posted).collect();
    view.posts = feed.posts.into_iter().map(posted).collect();
    view.more = feed.more;
    for need in feed.needs {
        let (thread_id, at) = (need.thread_id.into_string(), need.at as f64);
        match need.need {
            NeedKind::Question { item } => view.questions.push(FeedQuestionView {
                thread_id,
                at,
                item: crate::view::item::item(env_id, &item),
            }),
            NeedKind::Stopped { code, text } => view.stopped.push(FeedStoppedView {
                thread_id,
                at,
                code: code.into(),
                text,
            }),
        }
    }
}

pub fn view(env_id: &str, id: &ThreadId) -> WorkstreamBookView {
    let mut view = crate::state::with_store(env_id, |store| {
        let books = &store.workstreams;
        let mut view = WorkstreamBookView::default();
        if let Some(contents) = books.contents(id) {
            view.contents_loaded = true;
            view.root = contents.root;
            view.brief = contents.brief;
            view.memory = contents
                .memory
                .into_iter()
                .map(|file| WorkstreamMemoryView {
                    name: file.name,
                    lines: file.lines,
                    modified_at: file.modified_at as f64,
                })
                .collect();
            view.entries = contents.entries.into_iter().map(entry).collect();
            view.notes = contents.changes.into_iter().map(note).collect();
            view.files = contents.files.into_iter().map(file).collect();
        }
        feed_view(env_id, &mut view, books, id);
        if let Some(routines) = books.routines(id) {
            view.routines_loaded = true;
            view.routines = routines.routines.into_iter().map(routine).collect();
        }
        if let Some(watches) = books.watches(id) {
            view.watches_loaded = true;
            view.subjects = subjects(&watches);
            view.watches = watches.watches.into_iter().map(watched).collect();
        }
        if let Some(shown) = books.tasks(id) {
            view.tasks_loaded = true;
            view.tasks_done = shown.done;
            view.tasks = shown.tasks.into_iter().map(tasks::row).collect();
        }
        view
    })
    .unwrap_or_default();
    let key = (env_id.to_owned(), id.to_string());
    SHELVES.with_borrow(|shelves| {
        view.error = shelves.errors.get(&key).copied();
        view.uploads = shelves
            .adding
            .iter()
            .filter(|adding| adding.key == key)
            .map(|adding| WorkstreamUploadView {
                id: adding.file.id.clone(),
                name: adding.file.name.clone(),
                failure: adding.failure.as_ref().map(|failure| failure.code),
                failure_detail: adding
                    .failure
                    .as_ref()
                    .and_then(|failure| failure.text("reason"))
                    .map(str::to_owned),
            })
            .collect();
    });
    view
}

fn post(env_id: &str, id: &ThreadId) {
    topics::post_workstream(env_id, id, || view(env_id, id));
}

pub fn listen(env_id: String, thread_id: String, listener: Callback<WorkstreamBookView>) -> Stop {
    let id = ThreadId::from_raw(thread_id.clone());
    let stop = topics::listen(
        |s| &mut s.workstreams,
        (env_id.clone(), thread_id),
        listener,
    );
    background::run(async move {
        if thread_cache::restore_project(&env_id, &id).await {
            post(&env_id, &id);
        }
        refresh(&env_id, &id);
    });
    stop
}

pub fn follow(env_id: &str, all: bool, changed: &[ThreadId]) {
    for thread_id in topics::watched_workstreams(env_id) {
        let id = ThreadId::from_raw(thread_id);
        if all || changed.contains(&id) {
            post(env_id, &id);
        }
        refresh(env_id, &id);
    }
}

fn refresh(env_id: &str, id: &ThreadId) {
    let key = (env_id.to_owned(), id.to_string());
    let listed = crate::actions::capabilities(env_id).project_tasks;
    let found = crate::state::with_store(env_id, |store| {
        let current = store.env().thread(id)?.workstream.as_ref()?.revision;
        let behind: Vec<BookPage> = BookPage::ALL
            .into_iter()
            .filter(|page| listed || *page != BookPage::Tasks)
            .filter(|page| store.workstreams.revision(id, *page) < Some(current))
            .collect();
        Some((behind, stuck(id, store.env().threads())))
    });
    let Some((mut pages, stuck)) = found.flatten() else {
        return;
    };
    SHELVES.with_borrow_mut(|shelves| {
        if shelves.stuck.get(&key) != Some(&stuck) && !pages.contains(&BookPage::Feed) {
            pages.push(BookPage::Feed);
        }
        pages.retain(|page| shelves.loading.insert((key.clone(), *page)));
        if pages.contains(&BookPage::Feed) {
            shelves.stuck.insert(key.clone(), stuck);
        }
    });
    for page in pages {
        let (env_id, id, key) = (env_id.to_owned(), id.clone(), key.clone());
        background::run(async move {
            let result = load(&env_id, &id, page).await;
            let loaded = result.is_ok();
            let settled = SHELVES.with_borrow_mut(|shelves| {
                shelves.loading.remove(&(key.clone(), page));
                let settled = !shelves.loading.iter().any(|(other, _)| *other == key);
                match &result {
                    Ok(()) => shelves.errors.remove(&key),
                    Err(failure) => {
                        shelves.stuck.remove(&key);
                        shelves.errors.insert(key, failure.code)
                    }
                };
                settled
            });
            post(&env_id, &id);
            if loaded {
                refresh(&env_id, &id);
            }
            if settled {
                thread_cache::save_project(&env_id, &id);
            }
        });
    }
}

async fn load(env_id: &str, id: &ThreadId, page: BookPage) -> Result<(), Failure> {
    let project = thread_ref(id.to_string());
    let reply = match page {
        BookPage::Contents => {
            BookReply::Contents(rpc::call::<WorkstreamContentsGet>(env_id, &project).await?)
        }
        BookPage::Feed => {
            let params = FeedParams {
                thread_id: id.clone(),
                limit: feed_limit(env_id, id),
            };
            BookReply::Feed(rpc::call::<WorkstreamFeedGet>(env_id, &params).await?)
        }
        BookPage::Routines => {
            BookReply::Routines(rpc::call::<WorkstreamRoutinesGet>(env_id, &project).await?)
        }
        BookPage::Watches => {
            BookReply::Watches(rpc::call::<WorkstreamWatchesGet>(env_id, &project).await?)
        }
        BookPage::Tasks => {
            let base = saved_tasks(env_id, id);
            let params = TasksParams {
                thread_id: id.clone(),
                known: base.as_ref().map(ProjectTasks::marks).unwrap_or_default(),
            };
            let fresh = rpc::call::<WorkstreamTasksGet>(env_id, &params).await?;
            BookReply::Tasks(fresh.filled(base.as_ref()))
        }
    };
    live::with_live(env_id, |l| l.store.workstreams.received(id, reply));
    Ok(())
}

fn saved_tasks(env_id: &str, id: &ThreadId) -> Option<ProjectTasks> {
    crate::state::with_store(env_id, |store| store.workstreams.saved_tasks(id).cloned()).flatten()
}

fn feed_limit(env_id: &str, id: &ThreadId) -> u32 {
    crate::state::with_store(env_id, |store| store.workstreams.feed_limit(id))
        .unwrap_or(feed::FEED_PAGE)
}

pub async fn show_more(env_id: &str, thread_id: String) -> Result<(), Failure> {
    let id = ThreadId::from_raw(thread_id);
    live::with_live(env_id, |l| l.store.workstreams.show_more(&id));
    load(env_id, &id, BookPage::Feed).await?;
    post(env_id, &id);
    Ok(())
}

pub async fn see_posts(env_id: &str, thread_id: String, at: i64) -> Result<(), Failure> {
    let session = rpc::session(env_id)?;
    let id = ThreadId::from_raw(thread_id);
    let marked = live::with_live(env_id, |l| (l.generation, l.store.see_posts(&id)));
    let shown = |marked: bool| {
        if marked {
            publish_thread(env_id, &id);
        }
    };
    shown(marked.is_some_and(|(_, marked)| marked));
    let params = FeedSeenParams {
        thread_id: id.clone(),
        at,
    };
    let result = session.request::<WorkstreamFeedSeen>(&params).await;
    if result.is_err() {
        live::with_live(env_id, |l| {
            if marked.is_some_and(|(generation, _)| l.generation == generation) {
                l.store.unsee_posts(&id);
            }
        });
        shown(true);
    }
    result?;
    Ok(())
}

pub async fn update(
    env_id: &str,
    thread_id: String,
    patch: WorkstreamPatch,
) -> Result<(), Failure> {
    let id = ThreadId::from_raw(thread_id);
    for change in patch.changes() {
        let params = WorkstreamUpdateParams {
            thread_id: id.clone(),
            change,
        };
        let session = rpc::session(env_id)?;
        let (generation, ticket) = live::with_live(env_id, |l| {
            let now = nsh_core::time::unix_ms() as i64;
            (l.generation, l.store.begin_workstream_edit(&params, now))
        })
        .ok_or(FailureCode::Disconnected)?;
        let ticket = ticket.map_err(FailureCode::from)?;
        publish_thread(env_id, &id);
        let result = session.request::<WorkstreamUpdate>(&params).await;
        live::with_live(env_id, |l| {
            if l.generation == generation {
                l.store.finish_edit(&id, ticket, result.as_ref().ok());
            }
        });
        publish_thread(env_id, &id);
        result?;
    }
    Ok(())
}

async fn send(env_id: &str, session: &Session, edit: &BookEdit) -> Result<BookReply, RpcError> {
    Ok(match edit {
        BookEdit::Brief(params) => {
            BookReply::Contents(session.request::<WorkstreamBriefWrite>(params).await?)
        }
        BookEdit::Memory(params) => {
            BookReply::Contents(session.request::<WorkstreamMemoryEdit>(params).await?)
        }
        BookEdit::File(params) => {
            BookReply::Contents(session.request::<WorkstreamFileEdit>(params).await?)
        }
        BookEdit::Post(params) => {
            BookReply::Feed(session.request::<WorkstreamPostEdit>(params).await?)
        }
        BookEdit::Routine(params) => {
            BookReply::Routines(session.request::<WorkstreamRoutineEdit>(params).await?)
        }
        BookEdit::Watch(params) => {
            BookReply::Watches(session.request::<WorkstreamWatchEdit>(params).await?)
        }
        BookEdit::Task(params) => {
            let base = saved_tasks(env_id, &params.thread_id);
            let params = TaskEditParams {
                known: base.as_ref().map(ProjectTasks::marks).unwrap_or_default(),
                ..params.clone()
            };
            let fresh = session.request::<WorkstreamTaskEdit>(&params).await?;
            BookReply::Tasks(fresh.filled(base.as_ref()))
        }
    })
}

async fn edit(env_id: &str, edit: BookEdit) -> Result<(), Failure> {
    let session = rpc::session(env_id)?;
    let id = edit.thread_id().clone();
    let (generation, ticket) = live::with_live(env_id, |l| {
        let now = nsh_core::time::unix_ms() as i64;
        (l.generation, l.store.workstreams.begin(edit.clone(), now))
    })
    .ok_or(FailureCode::Disconnected)?;
    let ticket = ticket.map_err(FailureCode::from)?;
    post(env_id, &id);
    let result = send(env_id, &session, &edit).await;
    let (reply, outcome) = match result {
        Ok(reply) => (Some(reply), Ok(())),
        Err(error) => (None, Err(error.into())),
    };
    live::with_live(env_id, |l| {
        if l.generation == generation {
            l.store.workstreams.finish(&id, ticket, reply);
        }
    });
    post(env_id, &id);
    if outcome.is_ok() {
        thread_cache::save_project(env_id, &id);
    }
    outcome
}

fn refused(reason: WorkstreamRefusal) -> Failure {
    RpcError::new(ErrorCode::WorkstreamRefused)
        .with("reason", reason.as_str())
        .into()
}

pub async fn write_brief(env_id: &str, thread_id: String, text: String) -> Result<(), Failure> {
    let thread_id = ThreadId::from_raw(thread_id);
    edit(
        env_id,
        BookEdit::Brief(BriefWriteParams { thread_id, text }),
    )
    .await
}

pub async fn read_memory(env_id: &str, thread_id: String, name: String) -> MemoryTextView {
    let params = MemoryFileParams {
        thread_id: ThreadId::from_raw(thread_id),
        name,
    };
    rpc::read::<WorkstreamMemoryRead, _>(env_id, &params, |read| MemoryTextView {
        text: Some(read.text),
        error: None,
    })
    .await
}

fn noted(text: &str) -> Result<String, Failure> {
    folder::note(text).ok_or_else(|| refused(WorkstreamRefusal::MemoryText))
}

pub async fn edit_memory(
    env_id: &str,
    thread_id: String,
    change: MemoryEdit,
) -> Result<(), Failure> {
    let change = match change {
        MemoryEdit::Remember { text } => MemoryEdit::Remember {
            text: noted(&text)?,
        },
        MemoryEdit::Correct { old, text } => MemoryEdit::Correct {
            old,
            text: noted(&text)?,
        },
        MemoryEdit::Forget { .. }
        | MemoryEdit::Write { .. }
        | MemoryEdit::Remove { .. }
        | MemoryEdit::Undo { .. } => change,
    };
    let params = MemoryEditParams {
        thread_id: ThreadId::from_raw(thread_id),
        edit: change,
    };
    edit(env_id, BookEdit::Memory(params)).await
}

pub async fn edit_file(env_id: &str, thread_id: String, change: FileEdit) -> Result<(), Failure> {
    let params = FileEditParams {
        thread_id: ThreadId::from_raw(thread_id),
        edit: change,
    };
    edit(env_id, BookEdit::File(params)).await
}

pub async fn edit_post(
    env_id: &str,
    thread_id: String,
    post_id: String,
    change: PostEdit,
) -> Result<(), Failure> {
    let thread_id = ThreadId::from_raw(thread_id);
    let params = PostEditParams {
        limit: feed_limit(env_id, &thread_id),
        thread_id,
        post_id: post_id.into(),
        edit: change,
    };
    edit(env_id, BookEdit::Post(params)).await
}

pub async fn save_routine(
    env_id: &str,
    thread_id: String,
    routine_id: Option<String>,
    change: RoutineChange,
) -> Result<(), Failure> {
    let schedule = match change.schedule {
        Some(view) => {
            Some(schedule(view).ok_or_else(|| refused(WorkstreamRefusal::RoutineSchedule))?)
        }
        None => None,
    };
    let patch = RoutinePatch {
        name: change.name,
        prompt: change.prompt,
        schedule,
        enabled: change.enabled,
        quiet: change.quiet,
    };
    let change = match routine_id {
        Some(id) => RoutineEdit::Change {
            routine_id: id.into(),
            patch,
        },
        None => RoutineEdit::Create { patch },
    };
    edit_routine(env_id, thread_id, change).await
}

pub async fn edit_routine(
    env_id: &str,
    thread_id: String,
    change: RoutineEdit,
) -> Result<(), Failure> {
    let params = RoutineEditParams {
        thread_id: ThreadId::from_raw(thread_id),
        edit: change,
    };
    edit(env_id, BookEdit::Routine(params)).await
}

pub async fn edit_watch(env_id: &str, thread_id: String, change: WatchEdit) -> Result<(), Failure> {
    let params = WatchEditParams {
        thread_id: ThreadId::from_raw(thread_id),
        edit: change,
    };
    edit(env_id, BookEdit::Watch(params)).await
}

pub async fn switch_topic(
    env_id: &str,
    thread_id: String,
    topic: &str,
    enabled: bool,
) -> Result<(), Failure> {
    let topic = Topic::parse(topic).ok_or_else(|| refused(WorkstreamRefusal::WatchMissing))?;
    edit_watch(env_id, thread_id, WatchEdit::Topic { topic, enabled }).await
}

fn shelve(
    key: &ThreadKey,
    folder: Option<&String>,
    name: String,
    mime: &str,
    source: Source,
) -> Result<(), AttachmentRejection> {
    let mime_type = s1_client_core::attachment::attachment_mime(&name, mime);
    let size_bytes = source.size();
    s1_protocol::attachment::check_upload("application/octet-stream", size_bytes)?;
    uploads::admits(source.in_memory())?;
    let file = Attachment {
        kind: AttachmentKind::File,
        id: String::new(),
        name,
        mime_type,
        size_bytes,
        source: None,
    };
    let file = uploads::add(&key.0, file, Some(source));
    SHELVES.with_borrow_mut(|shelves| {
        shelves.adding.push(Adding {
            key: key.clone(),
            folder: folder.cloned(),
            file,
            sending: false,
            failure: None,
        });
    });
    Ok(())
}

fn shelve_all(
    env_id: &str,
    thread_id: String,
    folder: Option<&String>,
    files: impl IntoIterator<Item = (String, String, Result<Source, AttachmentRejection>)>,
) -> Vec<RejectedAttachment> {
    let key = (env_id.to_owned(), thread_id);
    let mut rejected = Vec::new();
    for (name, mime, source) in files {
        let shelved = source.and_then(|source| shelve(&key, folder, name.clone(), &mime, source));
        if let Err(reason) = shelved {
            rejected.push(RejectedAttachment {
                name,
                reason: reason.into(),
            });
        }
    }
    post(env_id, &ThreadId::from_raw(key.1));
    uploads::start(env_id);
    rejected
}

pub fn add_files(
    env_id: &str,
    thread_id: String,
    folder: Option<&String>,
    files: Vec<AttachmentInput>,
) -> Vec<RejectedAttachment> {
    let files = files.into_iter().map(|file| {
        let source = file.data.map(Source::from);
        (
            file.name,
            file.mime,
            source.ok_or(AttachmentRejection::Unreadable),
        )
    });
    shelve_all(env_id, thread_id, folder, files)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn add_uris(
    env_id: &str,
    thread_id: String,
    folder: Option<&String>,
    uris: &[String],
) -> Vec<RejectedAttachment> {
    use s1_client_core::attachment::{file_name, path_from_uri};
    let files = uris
        .iter()
        .filter_map(|uri| path_from_uri(uri))
        .map(|path| {
            let name = file_name(&path.to_string_lossy());
            (name, String::new(), Source::open(path))
        });
    shelve_all(env_id, thread_id, folder, files)
}

#[cfg(target_arch = "wasm32")]
pub fn add_uris(
    _env_id: &str,
    _thread_id: String,
    _folder: Option<&String>,
    _uris: &[String],
) -> Vec<RejectedAttachment> {
    Vec::new()
}

pub fn holds(upload: &str) -> bool {
    SHELVES.with_borrow(|shelves| shelves.adding.iter().any(|adding| adding.file.id == upload))
}

pub fn dismiss(upload: &str) {
    let gone = SHELVES.with_borrow_mut(|shelves| {
        let index = shelves.adding.iter().position(|a| a.file.id == upload)?;
        Some(shelves.adding.remove(index).key)
    });
    if let Some((env_id, thread_id)) = gone {
        uploads::sweep();
        post(&env_id, &ThreadId::from_raw(thread_id));
    }
}

pub fn uploaded(upload: &str, remote: &Attachment) {
    let key = SHELVES.with_borrow_mut(|shelves| {
        let adding = shelves.adding.iter_mut().find(|a| a.file.id == upload)?;
        (!std::mem::replace(&mut adding.sending, true))
            .then(|| (adding.key.clone(), adding.folder.clone()))
    });
    let Some(((env_id, thread_id), folder)) = key else {
        return;
    };
    let params = FileAddParams {
        thread_id: ThreadId::from_raw(thread_id),
        attachment: remote.clone(),
        folder,
    };
    let upload = upload.to_owned();
    background::run(async move {
        match rpc::call::<WorkstreamFileAdd>(&env_id, &params).await {
            Ok(contents) => {
                live::with_live(&env_id, |l| {
                    let contents = BookReply::Contents(contents);
                    l.store.workstreams.received(&params.thread_id, contents);
                });
                dismiss(&upload);
            }
            Err(failure) => {
                SHELVES.with_borrow_mut(|shelves| {
                    if let Some(adding) = shelves.adding.iter_mut().find(|a| a.file.id == upload) {
                        adding.sending = false;
                        adding.failure = Some(failure);
                    }
                });
                post(&env_id, &params.thread_id);
            }
        }
    });
}
