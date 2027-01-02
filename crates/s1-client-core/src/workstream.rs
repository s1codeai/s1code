mod tasks;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use s1_protocol::ErrorCode;
use s1_protocol::ids::{RoutineId, ThreadId, WatchId};
use s1_protocol::model::{Actor, ThreadStatus, ThreadSummary, Timestamp};
use s1_protocol::workstream::WorkstreamSource;
use s1_protocol::workstream::feed::{
    FEED_MOST, FEED_PAGE, PostEdit, PostEditParams, WorkstreamFeed, WorkstreamPost,
};
use s1_protocol::workstream::folder::{
    BriefWriteParams, FileEdit, FileEditParams, FolderEntry, MemoryBy, MemoryChange, MemoryEdit,
    MemoryEditParams, MemoryEntry, WorkstreamContents, file_path,
};
use s1_protocol::workstream::routine::{
    RoutineEdit, RoutineEditParams, RoutinePatch, WorkstreamRoutine, WorkstreamRoutines,
};
use s1_protocol::workstream::task::{ProjectTasks, TaskEditParams};
use s1_protocol::workstream::watch::{
    WatchEdit, WatchEditParams, WatchKind, WatchOrigin, WorkstreamWatch, WorkstreamWatches,
    repository_name,
};

use crate::thread_cache::{Cached, Rejected, encode_whole};

const CACHE_VERSION: u32 = 1;
const UNSAVED: u64 = 1 << 62;
const MAX_PENDING: usize = 32;

#[derive(Clone, Debug)]
pub enum BookEdit {
    Brief(BriefWriteParams),
    Memory(MemoryEditParams),
    File(FileEditParams),
    Post(PostEditParams),
    Routine(RoutineEditParams),
    Watch(WatchEditParams),
    Task(TaskEditParams),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BookPage {
    Contents,
    Feed,
    Routines,
    Watches,
    Tasks,
}

impl BookPage {
    pub const ALL: [Self; 5] = [
        Self::Contents,
        Self::Feed,
        Self::Routines,
        Self::Watches,
        Self::Tasks,
    ];
}

#[derive(Clone, Debug)]
pub enum BookReply {
    Contents(WorkstreamContents),
    Feed(WorkstreamFeed),
    Routines(WorkstreamRoutines),
    Watches(WorkstreamWatches),
    Tasks(ProjectTasks),
}

impl BookReply {
    fn page(&self) -> BookPage {
        match self {
            Self::Contents(_) => BookPage::Contents,
            Self::Feed(_) => BookPage::Feed,
            Self::Routines(_) => BookPage::Routines,
            Self::Watches(_) => BookPage::Watches,
            Self::Tasks(_) => BookPage::Tasks,
        }
    }
}

impl BookEdit {
    pub fn thread_id(&self) -> &ThreadId {
        match self {
            Self::Brief(params) => &params.thread_id,
            Self::Memory(params) => &params.thread_id,
            Self::File(params) => &params.thread_id,
            Self::Post(params) => &params.thread_id,
            Self::Routine(params) => &params.thread_id,
            Self::Watch(params) => &params.thread_id,
            Self::Task(params) => &params.thread_id,
        }
    }
}

#[derive(Clone, Debug)]
struct Pending {
    ticket: u32,
    at: Timestamp,
    edit: BookEdit,
}

fn below(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn show_file(edit: &FileEdit, at: Timestamp, files: &mut Vec<FolderEntry>) {
    match edit {
        FileEdit::Folder { path } => {
            let Some(path) = file_path(path) else { return };
            if !files.iter().any(|file| file.path == path) {
                files.insert(
                    0,
                    FolderEntry {
                        id: None,
                        path,
                        folder: true,
                        pinned: false,
                        mime_type: String::new(),
                        size_bytes: 0,
                        modified_at: at,
                        file: String::new(),
                        source: None,
                    },
                );
            }
        }
        FileEdit::Move { path, to } => {
            let Some(to) = file_path(to) else { return };
            for file in files.iter_mut().filter(|file| below(&file.path, path)) {
                file.path = format!("{to}{}", &file.path[path.len()..]);
            }
        }
        FileEdit::Pin { path, pinned } => {
            for file in files.iter_mut().filter(|file| file.path == *path) {
                file.pinned = *pinned;
            }
        }
        FileEdit::Remove { path } => files.retain(|file| !below(&file.path, path)),
    }
}

fn show_memory(edit: &MemoryEdit, entries: &mut Vec<MemoryEntry>) {
    match edit {
        MemoryEdit::Remember { text } => entries.insert(
            0,
            MemoryEntry {
                text: text.trim().to_owned(),
                by: MemoryBy::You,
                from: None,
                day: None,
                topic: None,
                told: false,
                evidence: Vec::new(),
            },
        ),
        MemoryEdit::Correct { old, text } => {
            for entry in entries.iter_mut().filter(|entry| entry.text == *old) {
                text.trim().clone_into(&mut entry.text);
                entry.told = !entry.evidence.is_empty();
                if entry.by == MemoryBy::Chat {
                    entry.by = MemoryBy::You;
                    entry.from = None;
                }
            }
        }
        MemoryEdit::Forget { text } => entries.retain(|entry| entry.text != *text),
        MemoryEdit::Write { .. } | MemoryEdit::Remove { .. } | MemoryEdit::Undo { .. } => (),
    }
}

impl Pending {
    fn show_contents(&self, contents: &mut WorkstreamContents) {
        match &self.edit {
            BookEdit::Brief(params) => contents.brief.clone_from(&params.text),
            BookEdit::Memory(params) => {
                show_memory(&params.edit, &mut contents.entries);
                match &params.edit {
                    MemoryEdit::Remember { text } => contents.changes.insert(
                        0,
                        MemoryChange {
                            id: UNSAVED | u64::from(self.ticket),
                            text: text.clone(),
                            source: WorkstreamSource {
                                author: Actor::User,
                                thread_id: None,
                                title: None,
                            },
                            at: self.at,
                        },
                    ),
                    MemoryEdit::Remove { name } => {
                        contents.memory.retain(|file| file.name != *name);
                    }
                    MemoryEdit::Undo { id } => contents.changes.retain(|change| change.id != *id),
                    MemoryEdit::Write { .. }
                    | MemoryEdit::Correct { .. }
                    | MemoryEdit::Forget { .. } => (),
                }
            }
            BookEdit::File(params) => show_file(&params.edit, self.at, &mut contents.files),
            BookEdit::Post(_) | BookEdit::Routine(_) | BookEdit::Watch(_) | BookEdit::Task(_) => (),
        }
    }

    fn show_lesson(edit: &MemoryEdit, post: &mut WorkstreamPost) {
        match edit {
            MemoryEdit::Correct { old, text } => {
                if let Some(lesson) = post.lesson.as_mut().filter(|lesson| lesson.text == *old) {
                    text.trim().clone_into(&mut lesson.text);
                    lesson.told = true;
                }
            }
            MemoryEdit::Forget { text } => {
                post.lesson.take_if(|lesson| lesson.text == *text);
            }
            MemoryEdit::Remember { .. }
            | MemoryEdit::Write { .. }
            | MemoryEdit::Remove { .. }
            | MemoryEdit::Undo { .. } => (),
        }
    }

    fn show_post(&self, post: &mut WorkstreamPost) {
        if let BookEdit::Memory(params) = &self.edit {
            Self::show_lesson(&params.edit, post);
        }
        let BookEdit::Post(params) = &self.edit else {
            return;
        };
        if params.post_id != post.post_id {
            return;
        }
        match &params.edit {
            PostEdit::Reply { .. } => {
                post.learning |= post.vote.is_some();
                post.answered = true;
            }
            PostEdit::Pick { .. } => post.answered = true,
            PostEdit::Vote { vote } => {
                if post.vote != *vote {
                    post.vote = *vote;
                    post.lesson = None;
                    post.learning = vote.is_some();
                }
            }
            PostEdit::Step { .. } => post.stepped = true,
            PostEdit::Opened => post.opened = true,
            PostEdit::Remove => (),
        }
    }

    fn removes(&self, post: &WorkstreamPost) -> bool {
        matches!(&self.edit, BookEdit::Post(params)
            if params.post_id == post.post_id && params.edit == PostEdit::Remove)
    }

    fn show_routines(&self, shown: &mut WorkstreamRoutines) {
        let BookEdit::Routine(params) = &self.edit else {
            return;
        };
        match &params.edit {
            RoutineEdit::Create { patch } => {
                if let RoutinePatch {
                    name: Some(name),
                    prompt: Some(prompt),
                    schedule: Some(schedule),
                    ..
                } = patch
                {
                    shown.routines.push(WorkstreamRoutine {
                        routine_id: RoutineId::from_raw(format!("unsaved_{}", self.ticket)),
                        name: name.clone(),
                        prompt: prompt.clone(),
                        schedule: schedule.clone(),
                        enabled: patch.enabled.unwrap_or(true),
                        quiet: patch.quiet.unwrap_or(true),
                        thread_id: None,
                        next_at: None,
                        runs: Vec::new(),
                    });
                }
            }
            RoutineEdit::Change { routine_id, patch } => {
                for routine in shown
                    .routines
                    .iter_mut()
                    .filter(|routine| routine.routine_id == *routine_id)
                {
                    let patch = patch.clone();
                    routine.name = patch.name.unwrap_or(std::mem::take(&mut routine.name));
                    routine.prompt = patch.prompt.unwrap_or(std::mem::take(&mut routine.prompt));
                    routine.schedule = patch.schedule.unwrap_or(routine.schedule.clone());
                    routine.enabled = patch.enabled.unwrap_or(routine.enabled);
                    routine.quiet = patch.quiet.unwrap_or(routine.quiet);
                }
            }
            RoutineEdit::Remove { routine_id } => shown
                .routines
                .retain(|routine| routine.routine_id != *routine_id),
            RoutineEdit::Run { .. } => (),
        }
    }
}

impl Pending {
    fn show_watches(&self, shown: &mut WorkstreamWatches) {
        let BookEdit::Watch(params) = &self.edit else {
            return;
        };
        let watches = &mut shown.watches;
        match &params.edit {
            WatchEdit::Switch { watch_id, enabled } => {
                for watch in watches.iter_mut().filter(|w| w.watch_id == *watch_id) {
                    watch.enabled = *enabled;
                }
            }
            WatchEdit::Look { watch_id } => {
                for watch in watches.iter_mut().filter(|w| w.watch_id == *watch_id) {
                    watch.looking = true;
                }
            }
            WatchEdit::Remove { watch_id } => watches.retain(|w| w.watch_id != *watch_id),
            WatchEdit::Topic { topic, enabled } => {
                shown.muted.retain(|other| other != topic);
                if !enabled {
                    shown.muted.push(topic.clone());
                }
            }
            WatchEdit::Add { repository } => {
                let known = |name: &String| {
                    watches.iter().any(|watch| {
                        watch.kind == WatchKind::Peer
                            && watch
                                .repository
                                .as_ref()
                                .is_some_and(|known| known.eq_ignore_ascii_case(name))
                    })
                };
                if let Some(name) = repository_name(repository).filter(|name| !known(name)) {
                    watches.push(WorkstreamWatch {
                        watch_id: WatchId::from_raw(format!("unsaved_{}", self.ticket)),
                        kind: WatchKind::Peer,
                        address: None,
                        topic: None,
                        origin: WatchOrigin::Added,
                        enabled: true,
                        repository: Some(name),
                        place: None,
                        waits: Vec::new(),
                        looked_at: None,
                        posted_at: None,
                        posts: 0,
                        held_back: 0,
                        blocked: None,
                        looking: true,
                    });
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Pages {
    contents: Option<WorkstreamContents>,
    feed: Option<WorkstreamFeed>,
    routines: Option<WorkstreamRoutines>,
    watches: Option<WorkstreamWatches>,
    tasks: Option<ProjectTasks>,
}

impl Pages {
    fn revision(&self, page: BookPage) -> Option<u64> {
        match page {
            BookPage::Contents => self.contents.as_ref().map(|page| page.revision),
            BookPage::Feed => self.feed.as_ref().map(|page| page.revision),
            BookPage::Routines => self.routines.as_ref().map(|page| page.revision),
            BookPage::Watches => self.watches.as_ref().map(|page| page.revision),
            BookPage::Tasks => self.tasks.as_ref().map(|page| page.revision),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CachedBook {
    version: u32,
    thread_id: ThreadId,
    pages: Pages,
}

impl CachedBook {
    #[cfg(all(test, feature = "remote"))]
    pub(crate) fn empty(thread_id: &ThreadId) -> Self {
        Self {
            version: CACHE_VERSION,
            thread_id: thread_id.clone(),
            pages: Pages::default(),
        }
    }
}

impl Cached for CachedBook {
    const SUFFIX: &'static str = ".project";

    fn encode(self) -> Option<Vec<u8>> {
        encode_whole(&self)
    }

    fn decode(bytes: &[u8], thread_id: &ThreadId) -> Result<Self, Rejected> {
        let cached: Self = serde_json::from_slice(bytes).map_err(|_| Rejected::Malformed)?;
        if cached.version != CACHE_VERSION {
            return Err(Rejected::Version);
        }
        if cached.thread_id != *thread_id {
            return Err(Rejected::OtherThread);
        }
        Ok(cached)
    }
}

#[derive(Clone, Debug, Default)]
struct Book {
    pages: Pages,
    unconfirmed: Vec<BookPage>,
    limit: Option<u32>,
    pending: Vec<Pending>,
}

#[derive(Clone, Debug, Default)]
pub struct Workstreams {
    books: BTreeMap<ThreadId, Book>,
    ticket: u32,
}

pub fn stuck<'a>(
    project: &ThreadId,
    threads: impl Iterator<Item = &'a ThreadSummary>,
) -> Vec<String> {
    let threads: Vec<&ThreadSummary> = threads
        .filter(|thread| thread.parent_thread_id.is_some())
        .collect();
    let mut inside = vec![project];
    let mut at = 0;
    let mut found = Vec::new();
    while let Some(parent) = inside.get(at).copied() {
        at += 1;
        for thread in &threads {
            let id = &thread.thread_id;
            if thread.parent_thread_id.as_ref() != Some(parent) || inside.contains(&id) {
                continue;
            }
            inside.push(id);
            if let Some(request) = &thread.pending_request {
                found.push(request.request_id.to_string());
            } else if thread.status == ThreadStatus::Failed {
                found.push(format!("{id} {}", thread.updated_at));
            }
        }
    }
    found
}

pub fn is_unsaved(change: &MemoryChange) -> bool {
    change.id >= UNSAVED
}

fn newer(known: Option<u64>, fresh: u64) -> bool {
    known.is_none_or(|known| fresh >= known)
}

impl Book {
    fn confirmed(&self, page: BookPage) -> Option<u64> {
        self.pages
            .revision(page)
            .filter(|_| !self.unconfirmed.contains(&page))
    }

    fn shown_posts(&self, posts: &[WorkstreamPost]) -> Vec<WorkstreamPost> {
        let mut posts = posts.to_vec();
        for pending in &self.pending {
            posts.retain(|post| !pending.removes(post));
            for post in &mut posts {
                pending.show_post(post);
            }
        }
        posts
    }
}

impl Workstreams {
    pub fn contents(&self, id: &ThreadId) -> Option<WorkstreamContents> {
        let book = self.books.get(id)?;
        let mut shown = book.pages.contents.clone()?;
        for pending in &book.pending {
            pending.show_contents(&mut shown);
        }
        Some(shown)
    }

    pub fn feed(&self, id: &ThreadId) -> Option<WorkstreamFeed> {
        let book = self.books.get(id)?;
        let feed = book.pages.feed.as_ref()?;
        let mut asks = book.shown_posts(&feed.asks);
        asks.retain(WorkstreamPost::waits);
        let muted = self
            .watches(id)
            .map(|shown| shown.muted)
            .unwrap_or_default();
        let mut posts = book.shown_posts(&feed.posts);
        posts.retain(|post| {
            post.context
                .topic
                .as_ref()
                .is_none_or(|topic| !muted.contains(topic))
        });
        Some(WorkstreamFeed {
            posts,
            asks,
            ..feed.clone()
        })
    }

    pub fn feed_limit(&self, id: &ThreadId) -> u32 {
        self.books
            .get(id)
            .and_then(|book| book.limit)
            .unwrap_or(FEED_PAGE)
    }

    pub fn show_more(&mut self, id: &ThreadId) -> u32 {
        let limit = (self.feed_limit(id) + FEED_PAGE).min(FEED_MOST);
        self.books.entry(id.clone()).or_default().limit = Some(limit);
        limit
    }

    pub fn watches(&self, id: &ThreadId) -> Option<WorkstreamWatches> {
        let book = self.books.get(id)?;
        let mut shown = book.pages.watches.clone()?;
        for pending in &book.pending {
            pending.show_watches(&mut shown);
        }
        Some(shown)
    }

    pub fn routines(&self, id: &ThreadId) -> Option<WorkstreamRoutines> {
        let book = self.books.get(id)?;
        let mut shown = book.pages.routines.clone()?;
        for pending in &book.pending {
            pending.show_routines(&mut shown);
        }
        Some(shown)
    }

    pub fn tasks(&self, id: &ThreadId) -> Option<ProjectTasks> {
        let book = self.books.get(id)?;
        let mut shown = book.pages.tasks.clone()?;
        for pending in &book.pending {
            if let BookEdit::Task(params) = &pending.edit {
                tasks::show(&params.edit, pending.at, &mut shown);
            }
        }
        Some(shown)
    }

    pub fn saved_tasks(&self, id: &ThreadId) -> Option<&ProjectTasks> {
        self.books.get(id)?.pages.tasks.as_ref()
    }

    pub fn revision(&self, id: &ThreadId, page: BookPage) -> Option<u64> {
        self.books.get(id)?.confirmed(page)
    }

    pub fn opened(&self, id: &ThreadId) -> bool {
        self.books.get(id).is_some_and(|book| {
            BookPage::ALL
                .into_iter()
                .any(|page| book.pages.revision(page).is_some())
        })
    }

    pub fn cached(&self, id: &ThreadId) -> Option<CachedBook> {
        let mut pages = self.opened(id).then(|| self.books[id].pages.clone())?;
        if let Some(feed) = &mut pages.feed {
            feed.needs.clear();
            feed.more |= feed.posts.len() > FEED_PAGE as usize;
            feed.posts.truncate(FEED_PAGE as usize);
        }
        Some(CachedBook {
            version: CACHE_VERSION,
            thread_id: id.clone(),
            pages,
        })
    }

    pub fn restore(&mut self, cached: CachedBook) -> bool {
        if self.opened(&cached.thread_id) {
            return false;
        }
        let book = self.books.entry(cached.thread_id).or_default();
        book.pages = cached.pages;
        book.unconfirmed = BookPage::ALL.to_vec();
        true
    }

    pub fn received(&mut self, id: &ThreadId, reply: BookReply) {
        let book = self.books.entry(id.clone()).or_default();
        let page = reply.page();
        let known = book.confirmed(page);
        let pages = &mut book.pages;
        match reply {
            BookReply::Contents(fresh) => {
                if newer(known, fresh.revision) {
                    pages.contents = Some(fresh);
                }
            }
            BookReply::Feed(fresh) => {
                let shorter = known == Some(fresh.revision)
                    && pages
                        .feed
                        .as_ref()
                        .is_some_and(|known| fresh.posts.len() < known.posts.len());
                if !shorter && newer(known, fresh.revision) {
                    pages.feed = Some(fresh);
                }
            }
            BookReply::Routines(fresh) => {
                if newer(known, fresh.revision) {
                    pages.routines = Some(fresh);
                }
            }
            BookReply::Watches(fresh) => {
                if newer(known, fresh.revision) {
                    pages.watches = Some(fresh);
                }
            }
            BookReply::Tasks(fresh) => {
                if newer(known, fresh.revision) {
                    pages.tasks = Some(fresh);
                }
            }
        }
        book.unconfirmed.retain(|other| *other != page);
    }

    pub fn begin(&mut self, edit: BookEdit, at: Timestamp) -> Result<u32, ErrorCode> {
        let ticket = self.ticket;
        let book = self.books.entry(edit.thread_id().clone()).or_default();
        if book.pending.len() >= MAX_PENDING {
            return Err(ErrorCode::ServerBusy);
        }
        book.pending.push(Pending { ticket, at, edit });
        self.ticket = ticket.wrapping_add(1);
        Ok(ticket)
    }

    pub fn finish(&mut self, id: &ThreadId, ticket: u32, reply: Option<BookReply>) {
        if let Some(book) = self.books.get_mut(id) {
            book.pending.retain(|pending| pending.ticket != ticket);
        }
        if let Some(reply) = reply {
            self.received(id, reply);
        }
    }

    pub(crate) fn forget(&mut self, id: &ThreadId) {
        self.books.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::ids::PostId;
    use s1_protocol::item::SystemCode;
    use s1_protocol::workstream::card::Topic;
    use s1_protocol::workstream::feed::{FeedNeed, Lesson, NeedKind, PostKind, PostOption, Vote};
    use s1_protocol::workstream::routine::RoutineSchedule;

    use super::*;

    fn project() -> ThreadId {
        ThreadId::from_raw("thr_project")
    }

    fn file(path: &str) -> FolderEntry {
        FolderEntry {
            id: Some(path.into()),
            path: path.into(),
            folder: false,
            pinned: false,
            mime_type: "text/plain".into(),
            size_bytes: 1,
            modified_at: 1,
            file: format!("/home/{path}"),
            source: None,
        }
    }

    fn contents(revision: u64, files: &[&str]) -> BookReply {
        BookReply::Contents(WorkstreamContents {
            revision,
            files: files.iter().map(|path| file(path)).collect(),
            ..Default::default()
        })
    }

    fn post(id: &str) -> WorkstreamPost {
        WorkstreamPost {
            post_id: PostId::from_raw(id),
            thread_id: ThreadId::from_raw("thr_chat"),
            kind: PostKind::Ask,
            title: "Delete the old cache?".into(),
            body: None,
            files: Vec::new(),
            pull_request: None,
            options: vec![PostOption {
                label: "Delete".into(),
                detail: None,
            }],
            answered: false,
            vote: None,
            learning: false,
            lesson: None,
            context: Default::default(),
            stepped: false,
            opened: false,
            step_thread: None,
            created_at: 1,
            at: 1,
        }
    }

    fn feed(revision: u64, posts: Vec<WorkstreamPost>) -> BookReply {
        BookReply::Feed(WorkstreamFeed {
            revision,
            posts,
            ..Default::default()
        })
    }

    fn answer(id: &str, edit: PostEdit) -> BookEdit {
        BookEdit::Post(PostEditParams {
            thread_id: project(),
            post_id: PostId::from_raw(id),
            edit,
            limit: FEED_PAGE,
        })
    }

    fn file_edit(edit: FileEdit) -> BookEdit {
        BookEdit::File(FileEditParams {
            thread_id: project(),
            edit,
        })
    }

    fn paths(books: &Workstreams) -> Vec<String> {
        let contents = books.contents(&project()).unwrap();
        contents.files.into_iter().map(|file| file.path).collect()
    }

    #[test]
    fn an_answer_shows_at_once_and_a_refusal_takes_it_back() {
        let mut books = Workstreams::default();
        books.received(&project(), feed(1, vec![post("a"), post("b")]));
        let ticket = books
            .begin(answer("a", PostEdit::Pick { option: 0 }), 5)
            .unwrap();
        let shown = books.feed(&project()).unwrap().posts;
        assert!(shown[0].answered && !shown[0].waits() && shown[1].waits());
        books.finish(&project(), ticket, None);
        assert!(books.feed(&project()).unwrap().posts[0].waits());
    }

    #[test]
    fn a_saved_project_shows_its_pages_until_the_daemon_confirms_them() {
        let mut open = Workstreams::default();
        assert!(open.cached(&project()).is_none());
        open.received(&project(), contents(7, &["plan.md"]));
        let stopped = FeedNeed {
            thread_id: ThreadId::from_raw("thr_chat"),
            at: 1,
            need: NeedKind::Stopped {
                code: SystemCode::AgentError,
                text: None,
            },
        };
        let posts = (0..=FEED_PAGE).map(|n| post(&format!("post_{n}")));
        let reply = BookReply::Feed(WorkstreamFeed {
            revision: 7,
            needs: vec![stopped],
            posts: posts.collect(),
            ..Default::default()
        });
        open.received(&project(), reply);
        let saved = open.cached(&project()).unwrap();
        let bytes = saved.clone().encode().unwrap();
        assert_eq!(CachedBook::decode(&bytes, &project()), Ok(saved.clone()));
        let other = ThreadId::from_raw("thr_other");
        assert_eq!(
            CachedBook::decode(&bytes, &other),
            Err(Rejected::OtherThread)
        );

        let mut fresh = Workstreams::default();
        assert!(fresh.restore(saved.clone()));
        assert!(!fresh.restore(saved));
        assert_eq!(paths(&fresh), ["plan.md"]);
        let shown = fresh.feed(&project()).unwrap();
        assert_eq!(shown.posts.len(), FEED_PAGE as usize);
        assert!(shown.more && shown.needs.is_empty());
        for page in BookPage::ALL {
            assert_eq!(fresh.revision(&project(), page), None);
        }
        fresh.received(&project(), contents(3, &["notes.md"]));
        assert_eq!(paths(&fresh), ["notes.md"]);
        assert_eq!(fresh.revision(&project(), BookPage::Contents), Some(3));
    }

    #[test]
    fn a_question_leaves_the_message_box_as_soon_as_it_is_answered() {
        let mut books = Workstreams::default();
        let reply = BookReply::Feed(WorkstreamFeed {
            revision: 1,
            asks: vec![post("a"), post("b")],
            ..Default::default()
        });
        books.received(&project(), reply);
        let ticket = books
            .begin(answer("a", PostEdit::Pick { option: 0 }), 5)
            .unwrap();
        let open = |books: &Workstreams| books.feed(&project()).unwrap().asks.len();
        assert_eq!(open(&books), 1);
        books.finish(&project(), ticket, None);
        assert_eq!(open(&books), 2);
    }

    #[test]
    fn a_vote_shows_at_once_and_its_lesson_follows_the_memory() {
        let mut books = Workstreams::default();
        let mut learned = post("a");
        learned.vote = Some(Vote::Up);
        learned.lesson = Some(Lesson {
            text: "Numbers first".into(),
            told: false,
            posts: 1,
        });
        books.received(&project(), feed(1, vec![learned, post("b")]));
        let shown = |books: &Workstreams| books.feed(&project()).unwrap().posts;
        let press = |vote| PostEdit::Vote { vote };
        books
            .begin(answer("b", press(Some(Vote::Down))), 5)
            .unwrap();
        assert_eq!(shown(&books)[1].vote, Some(Vote::Down));
        assert!(shown(&books)[1].learning);

        let memory = |edit| {
            BookEdit::Memory(MemoryEditParams {
                thread_id: project(),
                edit,
            })
        };
        let correct = MemoryEdit::Correct {
            old: "Numbers first".into(),
            text: "Lead with the number".into(),
        };
        books.begin(memory(correct), 6).unwrap();
        let lesson = shown(&books)[0].lesson.clone().unwrap();
        assert_eq!(
            (lesson.text.as_str(), lesson.told),
            ("Lead with the number", true)
        );
        books.begin(answer("a", press(None)), 7).unwrap();
        let first = &shown(&books)[0];
        assert!(first.vote.is_none() && first.lesson.is_none() && !first.learning);
    }

    #[test]
    fn older_posts_stay_when_a_shorter_page_of_the_same_state_arrives_late() {
        let mut books = Workstreams::default();
        assert_eq!(books.feed_limit(&project()), FEED_PAGE);
        assert_eq!(books.show_more(&project()), 2 * FEED_PAGE);
        books.received(&project(), feed(3, vec![post("a"), post("b")]));
        books.received(&project(), feed(3, vec![post("a")]));
        assert_eq!(books.feed(&project()).unwrap().posts.len(), 2);
        books.received(&project(), feed(4, vec![post("a")]));
        assert_eq!(books.feed(&project()).unwrap().posts.len(), 1);
    }

    #[test]
    fn a_watch_switches_and_appears_before_the_daemon_answers() {
        let mut books = Workstreams::default();
        let watch = WorkstreamWatch {
            watch_id: WatchId::from_raw("wat_1"),
            kind: WatchKind::Peer,
            origin: WatchOrigin::Found,
            enabled: false,
            repository: Some("a/b".into()),
            address: None,
            topic: None,
            place: None,
            waits: Vec::new(),
            looked_at: None,
            posted_at: None,
            posts: 0,
            held_back: 0,
            blocked: None,
            looking: false,
        };
        let reply = WorkstreamWatches {
            revision: 1,
            watches: vec![watch],
            subjects: Vec::new(),
            muted: Vec::new(),
        };
        books.received(&project(), BookReply::Watches(reply));
        let edits = [
            WatchEdit::Switch {
                watch_id: WatchId::from_raw("wat_1"),
                enabled: true,
            },
            WatchEdit::Add {
                repository: "https://github.com/c/d".into(),
            },
            WatchEdit::Add {
                repository: "A/B".into(),
            },
            WatchEdit::Add {
                repository: "nothing".into(),
            },
        ];
        for edit in edits {
            let thread_id = project();
            books
                .begin(BookEdit::Watch(WatchEditParams { thread_id, edit }), 5)
                .unwrap();
        }
        let shown = books.watches(&project()).unwrap().watches;
        let names: Vec<_> = shown
            .iter()
            .map(|watch| (watch.repository.as_deref().unwrap(), watch.enabled))
            .collect();
        assert_eq!(names, [("a/b", true), ("c/d", true)]);
    }

    #[test]
    fn news_of_a_topic_leaves_as_soon_as_it_is_switched_off() {
        let mut books = Workstreams::default();
        let mut news = post("news");
        news.context.topic = Some(Topic::peers());
        books.received(&project(), feed(1, vec![news, post("own")]));
        books.received(&project(), BookReply::Watches(WorkstreamWatches::default()));
        let mut switch = |enabled| {
            let edit = WatchEdit::Topic {
                topic: Topic::peers(),
                enabled,
            };
            let thread_id = project();
            books
                .begin(BookEdit::Watch(WatchEditParams { thread_id, edit }), 5)
                .unwrap();
            let posts = books.feed(&project()).unwrap().posts.into_iter();
            posts
                .map(|post| post.post_id.into_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(switch(false), ["own"]);
        assert_eq!(switch(true), ["news", "own"]);
    }

    #[test]
    fn file_edits_reach_everything_below_a_folder() {
        let mut books = Workstreams::default();
        books.received(&project(), contents(1, &["a/x.txt", "ab.txt"]));
        let moved = books
            .begin(
                file_edit(FileEdit::Move {
                    path: "a".into(),
                    to: "b/c".into(),
                }),
                5,
            )
            .unwrap();
        assert_eq!(paths(&books), ["b/c/x.txt", "ab.txt"]);
        books.finish(
            &project(),
            moved,
            Some(contents(2, &["b/c/x.txt", "ab.txt"])),
        );
        let gone = FileEdit::Remove { path: "b".into() };
        books.begin(file_edit(gone), 6).unwrap();
        assert_eq!(paths(&books), ["ab.txt"]);
    }

    #[test]
    fn a_late_reply_never_replaces_a_newer_page() {
        let mut books = Workstreams::default();
        books.received(&project(), contents(4, &["new.txt"]));
        books.received(&project(), contents(3, &["old.txt"]));
        assert_eq!(paths(&books), ["new.txt"]);
        let revision = |page| books.revision(&project(), page);
        assert_eq!(revision(BookPage::Contents), Some(4));
        assert_eq!(revision(BookPage::Feed), None);
    }

    #[test]
    fn routines_switch_off_before_the_daemon_answers() {
        let mut books = Workstreams::default();
        let routine = |enabled| WorkstreamRoutine {
            routine_id: RoutineId::from_raw("rtn_1"),
            name: "Measure".into(),
            prompt: "Measure the launch".into(),
            schedule: RoutineSchedule::Every {
                minutes: 60,
                weekdays: Vec::new(),
            },
            enabled,
            quiet: true,
            thread_id: None,
            next_at: Some(9),
            runs: Vec::new(),
        };
        books.received(
            &project(),
            BookReply::Routines(WorkstreamRoutines {
                revision: 1,
                routines: vec![routine(true)],
            }),
        );
        let patch = RoutinePatch {
            enabled: Some(false),
            ..Default::default()
        };
        let edit = RoutineEdit::Change {
            routine_id: RoutineId::from_raw("rtn_1"),
            patch,
        };
        books
            .begin(
                BookEdit::Routine(RoutineEditParams {
                    thread_id: project(),
                    edit,
                }),
                5,
            )
            .unwrap();
        assert_eq!(
            books.routines(&project()).unwrap().routines,
            [routine(false)]
        );
    }
}
