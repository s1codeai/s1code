use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use s1_protocol::ids::ThreadId;
use s1_protocol::model::{Actor, Timestamp, now_ms};
use s1_protocol::workstream::WorkstreamRefusal;
use s1_protocol::workstream::folder::{
    BRIEF_CHARS, BRIEF_FILE, FolderEntry, MEMORY_ARCHIVE, MEMORY_INDEX, MemoryBy, MemoryEntry,
    MemoryFile, PATH_DEPTH, TOPIC_BYTES, WorkstreamContents, file_path, topic_name,
};
use s1_protocol::{ErrorCode, RpcError};

use super::memory::{self, Mark, Refused};
use crate::atomic_file::write_atomic;
use crate::engine::{Engine, configured_home};
use crate::store::{ChangeKind, NewChange, StoreResult, Writer};
use crate::sync::LockExt;

pub(crate) const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
const LISTED: usize = 1_000;
const CHANGES_SHOWN: u32 = 8;

pub(crate) fn refused(reason: WorkstreamRefusal) -> RpcError {
    RpcError::new(ErrorCode::WorkstreamRefused).with("reason", reason.as_str())
}

impl From<Refused> for RpcError {
    fn from(refusal: Refused) -> Self {
        refused(match refusal {
            Refused::Full => WorkstreamRefusal::MemoryFull,
            Refused::Missing => WorkstreamRefusal::MemoryMissing,
            Refused::Ambiguous => WorkstreamRefusal::MemoryAmbiguous,
            Refused::Changed => WorkstreamRefusal::MemoryChanged,
        })
    }
}

pub(crate) fn all(home: &Path) -> Option<PathBuf> {
    configured_home(home).map(|home| home.join("workstreams"))
}

#[derive(Clone)]
pub(crate) struct Folder {
    root: PathBuf,
}

pub(crate) enum Contents<'a> {
    Copy(&'a Path),
    Text(&'a str),
}

fn modified(meta: &std::fs::Metadata) -> Timestamp {
    meta.modified()
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .and_then(|age| i64::try_from(age.as_millis()).ok())
        .unwrap_or_default()
}

fn text_of(path: &Path) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        read => read,
    }
}

fn same_contents(a: &Path, b: &Path) -> io::Result<bool> {
    let (Ok(first), Ok(second)) = (std::fs::metadata(a), std::fs::metadata(b)) else {
        return Ok(false);
    };
    if !second.is_file() || first.len() != second.len() || first.len() > MAX_FILE_BYTES {
        return Ok(false);
    }
    Ok(std::fs::read(a)? == std::fs::read(b)?)
}

fn same_place(a: &Path, b: &Path) -> bool {
    let place = |path| s1_protocol::platform::canonicalize(path).ok();
    place(a).is_some_and(|a| place(b).is_some_and(|b| a == b))
}

impl Folder {
    pub(crate) fn of(home: &Path, project: &ThreadId) -> Self {
        Self {
            root: all(home)
                .unwrap_or_else(|| std::env::temp_dir().join("s1code-workstreams"))
                .join(project.as_str()),
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn files(&self) -> PathBuf {
        self.root.join("files")
    }

    fn memory(&self, name: &str) -> PathBuf {
        self.root.join("memory").join(name)
    }

    pub(crate) fn prepare(&self) -> io::Result<()> {
        std::fs::create_dir_all(self.root.join("memory"))?;
        std::fs::create_dir_all(self.files())
    }

    pub(crate) fn delete(&self) {
        if let Err(error) = std::fs::remove_dir_all(&self.root)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(root = %self.root.display(), %error, "deleting a project's folder failed");
        }
    }

    pub(crate) fn brief(&self) -> io::Result<String> {
        text_of(&self.root.join(BRIEF_FILE))
    }

    pub(crate) fn memory_text(&self, name: &str) -> io::Result<String> {
        text_of(&self.memory(name))
    }

    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(write_atomic(path, |file| file.write_all(text.as_bytes()))?)
    }

    pub(crate) fn memory_files(&self) -> io::Result<Vec<MemoryFile>> {
        let mut files = Vec::new();
        let entries = match std::fs::read_dir(self.root.join("memory")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(files),
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !entry.file_type()?.is_file() || topic_name(&name).as_deref() != Some(&name) {
                continue;
            }
            let meta = entry.metadata()?;
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            let index = name == MEMORY_INDEX;
            let lines = text
                .lines()
                .filter(|line| {
                    if index {
                        memory::read(line).is_some()
                    } else {
                        !line.trim().is_empty()
                    }
                })
                .count();
            files.push(MemoryFile {
                name,
                lines: u32::try_from(lines).unwrap_or(u32::MAX),
                size_bytes: meta.len(),
                modified_at: modified(&meta),
            });
        }
        let rank = |name: &str| match name {
            MEMORY_INDEX => 0,
            MEMORY_ARCHIVE => 2,
            _ => 1,
        };
        files.sort_by(|a, b| {
            rank(&a.name)
                .cmp(&rank(&b.name))
                .then(b.modified_at.cmp(&a.modified_at))
        });
        Ok(files)
    }

    pub(crate) fn listing(&self) -> io::Result<Vec<FolderEntry>> {
        let files = self.files();
        let mut found = Vec::new();
        let mut open = vec![(files.clone(), 0)];
        while let Some((dir, depth)) = open.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                entries => entries?,
            };
            for entry in entries {
                let entry = entry?;
                let kind = entry.file_type()?;
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                if hidden || kind.is_symlink() || found.len() >= LISTED {
                    continue;
                }
                let (path, meta) = (entry.path(), entry.metadata()?);
                let Ok(below) = path.strip_prefix(&files) else {
                    continue;
                };
                let name = below
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                let mime_type = if kind.is_dir() {
                    String::new()
                } else {
                    s1_protocol::asset::workspace_preview(&name).1
                };
                if kind.is_dir() && depth + 1 < PATH_DEPTH {
                    open.push((path.clone(), depth + 1));
                }
                found.push(FolderEntry {
                    id: None,
                    path: name,
                    folder: kind.is_dir(),
                    pinned: false,
                    mime_type,
                    size_bytes: if kind.is_dir() { 0 } else { meta.len() },
                    modified_at: modified(&meta),
                    file: path.to_string_lossy().into_owned(),
                    source: None,
                });
            }
        }
        found.sort_by(|a, b| {
            b.folder
                .cmp(&a.folder)
                .then(b.modified_at.cmp(&a.modified_at))
        });
        Ok(found)
    }

    pub(crate) fn inside(&self, path: &Path) -> Option<String> {
        let files = s1_protocol::platform::canonicalize(self.files()).ok()?;
        let path = s1_protocol::platform::canonicalize(path).ok()?;
        let below = path.strip_prefix(files).ok()?;
        file_path(&below.to_string_lossy())
    }

    pub(crate) fn save(&self, name: &str, contents: &Contents<'_>) -> Result<String, RpcError> {
        let name = file_path(name).ok_or_else(|| refused(WorkstreamRefusal::FileName))?;
        let size = match contents {
            Contents::Copy(path) => {
                let meta = std::fs::metadata(path).map_err(RpcError::internal)?;
                if !meta.is_file() {
                    return Err(refused(WorkstreamRefusal::NotAFile));
                }
                meta.len()
            }
            Contents::Text(text) => text.len() as u64,
        };
        if size > MAX_FILE_BYTES {
            return Err(refused(WorkstreamRefusal::FileTooLarge));
        }
        let target = self.files().join(&name);
        if target.is_dir() {
            return Err(refused(WorkstreamRefusal::FileName));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(RpcError::internal)?;
        }
        match contents {
            Contents::Copy(path) if self.inside(path).as_deref() == Some(&name) => Ok(()),
            Contents::Copy(path) => std::fs::copy(path, &target).map(|_| ()),
            Contents::Text(text) => self.write(&target, text),
        }
        .map_err(RpcError::internal)?;
        Ok(name)
    }

    pub(crate) fn name_beside(&self, name: &str, source: &Path) -> Result<String, RpcError> {
        let name = file_path(name).ok_or_else(|| refused(WorkstreamRefusal::FileName))?;
        if same_contents(source, &self.files().join(&name)).map_err(RpcError::internal)? {
            return Ok(name);
        }
        self.free_name(&name)
            .ok_or_else(|| refused(WorkstreamRefusal::FileName))
    }

    pub(crate) fn free_name(&self, name: &str) -> Option<String> {
        let name = file_path(name)?;
        let files = self.files();
        if !files.join(&name).exists() {
            return Some(name);
        }
        let split = name
            .rfind('/')
            .map_or(0, |at| at + 1)
            .max(name.rfind('.').unwrap_or(name.len()));
        let (stem, extension) = name.split_at(split);
        (2..1_000)
            .map(|number| format!("{stem} {number}{extension}"))
            .find(|name| !files.join(name).exists())
    }
}

pub(crate) fn publish(engine: &Engine, project: &ThreadId) -> StoreResult<()> {
    engine
        .hub()
        .thread_upserted(&engine.store().thread(project)?);
    Ok(())
}

pub(crate) struct LibraryFile {
    pub id: String,
    pub path: String,
}

pub(crate) struct Book<'a> {
    pub engine: &'a Engine,
    pub project: &'a ThreadId,
    pub writer: Writer<'a>,
}

impl Book<'_> {
    pub(crate) fn folder(&self) -> Folder {
        Folder::of(&self.engine.home(), self.project)
    }

    fn source(&self) -> StoreResult<String> {
        let Some(thread) = self.writer.thread else {
            return Ok(match self.writer.author {
                Actor::User => memory::YOU,
                Actor::Agent | Actor::System => memory::VOTES,
            }
            .into());
        };
        let title = self.engine.store().thread(thread)?.title;
        let title: String = title.chars().filter(|c| !matches!(c, '(' | ')')).collect();
        Ok(match title.trim() {
            "" | memory::YOU | memory::VOTES => "chat".into(),
            title => title.to_owned(),
        })
    }

    fn apply(
        &self,
        kind: ChangeKind,
        name: &str,
        text: &str,
        after: Option<&str>,
    ) -> Result<(), RpcError> {
        let folder = self.folder();
        let path = folder.memory(name);
        let before = text_of(&path).map_err(RpcError::internal)?;
        match after {
            Some(after) => folder.write(&path, after),
            None => std::fs::remove_file(&path),
        }
        .map_err(RpcError::internal)?;
        self.engine.store().record_change(
            self.project,
            &NewChange {
                kind,
                path: name,
                text,
                before: Some(&before),
                after: Some(after.unwrap_or_default()),
            },
            self.writer,
            now_ms(),
        )?;
        Ok(())
    }

    pub(crate) fn write_brief(&self, text: &str) -> Result<(), RpcError> {
        if text.chars().count() > BRIEF_CHARS {
            return Err(refused(WorkstreamRefusal::BriefTooLong));
        }
        let folder = self.folder();
        folder
            .write(&folder.root.join(BRIEF_FILE), text)
            .map_err(RpcError::internal)?;
        self.engine.store().record_change(
            self.project,
            &NewChange {
                kind: ChangeKind::Brief,
                path: BRIEF_FILE,
                text: "",
                before: None,
                after: None,
            },
            self.writer,
            now_ms(),
        )?;
        Ok(publish(self.engine, self.project)?)
    }

    pub(crate) fn remember(
        &self,
        text: &str,
        detail: Option<(&str, &str)>,
    ) -> Result<bool, RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let from = self.source()?;
        let day = super::clock::today();
        let index = self
            .folder()
            .memory_text(MEMORY_INDEX)
            .map_err(RpcError::internal)?;
        let mark = Mark {
            day: &day,
            from: &from,
            topic: detail.map(|(topic, _)| topic),
        };
        let next = memory::add(&index, text, &mark)?;
        if let Some((topic, detail)) = detail {
            self.write_topic(topic, detail)?;
        }
        let Some(next) = next else {
            return Ok(false);
        };
        self.apply(ChangeKind::Memory, MEMORY_INDEX, text, Some(&next))?;
        publish(self.engine, self.project)?;
        Ok(true)
    }

    fn write_topic(&self, name: &str, detail: &str) -> Result<(), RpcError> {
        if name == MEMORY_INDEX || name == MEMORY_ARCHIVE || detail.len() > TOPIC_BYTES {
            return Err(refused(WorkstreamRefusal::MemoryTopic));
        }
        let folder = self.folder();
        let mut text = detail.trim_end().to_owned();
        text.push('\n');
        folder
            .write(&folder.memory(name), &text)
            .map_err(RpcError::internal)
    }

    pub(crate) fn correct(&self, old: &str, text: &str) -> Result<(), RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let from = self.source()?;
        let day = super::clock::today();
        let index = self
            .folder()
            .memory_text(MEMORY_INDEX)
            .map_err(RpcError::internal)?;
        let mark = Mark {
            day: &day,
            from: &from,
            topic: None,
        };
        let next = memory::replace(&index, old, text, &mark)?;
        self.apply(ChangeKind::Memory, MEMORY_INDEX, text, Some(&next))?;
        Ok(publish(self.engine, self.project)?)
    }

    pub(crate) fn restate(
        &self,
        old: &str,
        new: Option<&str>,
        kind: ChangeKind,
    ) -> Result<(), RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let day = super::clock::today();
        let index = self
            .folder()
            .memory_text(MEMORY_INDEX)
            .map_err(RpcError::internal)?;
        let next = memory::restate(&index, old, new.map(|text| (text, day.as_str())))?;
        self.apply(kind, MEMORY_INDEX, new.unwrap_or(old), Some(&next))?;
        let told = self.writer.author == Actor::User;
        self.engine
            .store()
            .reword_lesson(self.project, old, new, told)?;
        Ok(publish(self.engine, self.project)?)
    }

    pub(crate) fn forget(&self, words: &str) -> Result<usize, RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let folder = self.folder();
        let mut removed = 0;
        for file in folder.memory_files().map_err(RpcError::internal)? {
            let text = folder.memory_text(&file.name).map_err(RpcError::internal)?;
            let Some(next) = memory::forget(&text, words) else {
                continue;
            };
            removed += text.lines().count() - next.lines().count();
            self.apply(ChangeKind::Forgotten, &file.name, words, Some(&next))?;
        }
        if removed == 0 {
            return Err(Refused::Missing.into());
        }
        publish(self.engine, self.project)?;
        Ok(removed)
    }

    pub(crate) fn archive(&self, seen: &str, drop: &[usize]) -> Result<(), RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let folder = self.folder();
        let index = folder
            .memory_text(MEMORY_INDEX)
            .map_err(RpcError::internal)?;
        if index != seen {
            return Err(Refused::Changed.into());
        }
        let (gone, kept): (Vec<_>, Vec<_>) = index
            .lines()
            .enumerate()
            .partition(|(at, _)| drop.contains(at));
        let lines = |lines: Vec<(usize, &str)>| {
            lines
                .into_iter()
                .map(|(_, line)| format!("{line}\n"))
                .collect::<String>()
        };
        let archive = folder
            .memory_text(MEMORY_ARCHIVE)
            .map_err(RpcError::internal)?;
        let archive = format!("{archive}{}", lines(gone));
        folder
            .write(&folder.memory(MEMORY_ARCHIVE), &archive)
            .map_err(RpcError::internal)?;
        self.apply(ChangeKind::Tidied, MEMORY_INDEX, "", Some(&lines(kept)))?;
        Ok(publish(self.engine, self.project)?)
    }

    pub(crate) fn rewrite(&self, name: &str, before: &str, text: &str) -> Result<(), RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let name = topic_name(name).ok_or_else(|| refused(WorkstreamRefusal::MemoryTopic))?;
        if text.len() > TOPIC_BYTES {
            return Err(refused(WorkstreamRefusal::MemoryTooLong));
        }
        let current = self
            .folder()
            .memory_text(&name)
            .map_err(RpcError::internal)?;
        if current != before {
            return Err(Refused::Changed.into());
        }
        self.apply(ChangeKind::Memory, &name, "", Some(text))?;
        Ok(publish(self.engine, self.project)?)
    }

    pub(crate) fn remove_topic(&self, name: &str) -> Result<(), RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let name = topic_name(name)
            .filter(|name| name != MEMORY_INDEX)
            .ok_or_else(|| refused(WorkstreamRefusal::MemoryTopic))?;
        self.apply(ChangeKind::Memory, &name, "", None)?;
        Ok(publish(self.engine, self.project)?)
    }

    pub(crate) fn undo(&self, id: u64) -> Result<(), RpcError> {
        let _guard = self.engine.workstream_folder.locked();
        let change = self.engine.store().change(self.project, id)?;
        let (Some(before), Some(after)) = (&change.before, &change.after) else {
            return Err(Refused::Changed.into());
        };
        let folder = self.folder();
        let current = folder
            .memory_text(&change.path)
            .map_err(RpcError::internal)?;
        let next = memory::undo(&current, before, after)?;
        self.apply(
            ChangeKind::Forgotten,
            &change.path,
            &change.text,
            Some(&next),
        )?;
        self.engine.store().drop_change(self.project, id)?;
        Ok(publish(self.engine, self.project)?)
    }

    pub(crate) fn save_file(
        &self,
        name: &str,
        contents: &Contents<'_>,
    ) -> Result<LibraryFile, RpcError> {
        let path = self.folder().save(name, contents)?;
        let id = self
            .engine
            .store()
            .note_file(self.project, &path, self.writer)?;
        self.file_changed(ChangeKind::File, &path)?;
        Ok(LibraryFile { id, path })
    }

    pub(crate) fn kept_file(&self, path: &str) -> Result<LibraryFile, RpcError> {
        let (path, file) = self.existing(path)?;
        if !file.is_file() {
            return Err(refused(WorkstreamRefusal::NotAFile));
        }
        let id = self.engine.store().file_id(self.project, &path)?;
        Ok(LibraryFile { id, path })
    }

    fn file_changed(&self, kind: ChangeKind, path: &str) -> Result<(), RpcError> {
        self.engine.store().record_change(
            self.project,
            &NewChange {
                kind,
                path,
                text: "",
                before: None,
                after: None,
            },
            self.writer,
            now_ms(),
        )?;
        Ok(publish(self.engine, self.project)?)
    }

    fn existing(&self, path: &str) -> Result<(String, PathBuf), RpcError> {
        let path = file_path(path).ok_or_else(|| refused(WorkstreamRefusal::FileName))?;
        let file = self.folder().files().join(&path);
        if file.symlink_metadata().is_err() {
            return Err(refused(WorkstreamRefusal::FileMissing));
        }
        Ok((path, file))
    }

    pub(crate) fn make_folder(&self, path: &str) -> Result<(), RpcError> {
        let path = file_path(path).ok_or_else(|| refused(WorkstreamRefusal::FileName))?;
        std::fs::create_dir_all(self.folder().files().join(&path)).map_err(RpcError::internal)?;
        self.file_changed(ChangeKind::File, &path)
    }

    pub(crate) fn move_file(&self, from: &str, to: &str) -> Result<String, RpcError> {
        let (from, source) = self.existing(from)?;
        let to = file_path(to).ok_or_else(|| refused(WorkstreamRefusal::FileName))?;
        if from == to {
            return Ok(to);
        }
        let target = self.folder().files().join(&to);
        if (target.symlink_metadata().is_ok() && !same_place(&source, &target))
            || to.starts_with(&format!("{from}/"))
        {
            return Err(refused(WorkstreamRefusal::FileExists));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(RpcError::internal)?;
        }
        std::fs::rename(source, target).map_err(RpcError::internal)?;
        self.engine
            .store()
            .move_file_notes(self.project, &from, Some(&to))?;
        self.file_changed(ChangeKind::File, &to)?;
        Ok(to)
    }

    pub(crate) fn remove_file(&self, path: &str) -> Result<(), RpcError> {
        let (path, file) = self.existing(path)?;
        if file.is_dir() {
            std::fs::remove_dir_all(file)
        } else {
            std::fs::remove_file(file)
        }
        .map_err(RpcError::internal)?;
        self.engine
            .store()
            .move_file_notes(self.project, &path, None)?;
        self.file_changed(ChangeKind::FileGone, &path)
    }

    pub(crate) fn pin(&self, path: &str, pinned: bool) -> Result<(), RpcError> {
        let (path, _) = self.existing(path)?;
        self.engine.store().pin_file(self.project, &path, pinned)?;
        Ok(publish(self.engine, self.project)?)
    }
}

fn entries(engine: &Engine, project: &ThreadId, index: &str) -> StoreResult<Vec<MemoryEntry>> {
    let mut evidence = engine.store().evidence(project)?;
    let mut entries: Vec<MemoryEntry> = memory::lines(index)
        .map(|line| {
            let from = line.mark.map(|mark| mark.from);
            let by = match from {
                None | Some(memory::YOU) => MemoryBy::You,
                Some(memory::VOTES) => MemoryBy::Votes,
                Some(_) => MemoryBy::Chat,
            };
            let found = evidence.remove(line.text);
            MemoryEntry {
                text: line.text.to_owned(),
                by,
                from: from.filter(|_| by == MemoryBy::Chat).map(str::to_owned),
                day: line.mark.map(|mark| mark.day.to_owned()),
                topic: line.mark.and_then(|mark| mark.topic).map(str::to_owned),
                told: found.as_ref().is_some_and(|found| found.told),
                evidence: found.map(|found| found.posts).unwrap_or_default(),
            }
        })
        .collect();
    entries.reverse();
    Ok(entries)
}

pub(crate) fn contents(
    engine: &Engine,
    project: &ThreadId,
) -> Result<WorkstreamContents, RpcError> {
    let folder = Folder::of(&engine.home(), project);
    let mut files = folder.listing().map_err(RpcError::internal)?;
    for note in engine.store().file_notes(project)? {
        if let Some(file) = files.iter_mut().find(|file| file.path == note.path) {
            file.id = Some(note.id);
            file.pinned = note.pinned;
            file.source = note.source;
        }
    }
    Ok(WorkstreamContents {
        revision: engine.store().workstream_revision(project)?,
        root: folder.root().to_string_lossy().into_owned(),
        brief: folder.brief().map_err(RpcError::internal)?,
        memory: folder.memory_files().map_err(RpcError::internal)?,
        entries: entries(
            engine,
            project,
            &folder
                .memory_text(MEMORY_INDEX)
                .map_err(RpcError::internal)?,
        )?,
        changes: engine.store().memory_changes(project, CHANGES_SHOWN)?,
        files,
    })
}
