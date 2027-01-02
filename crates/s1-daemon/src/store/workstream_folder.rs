use s1_protocol::workstream::WorkstreamSource;
use s1_protocol::workstream::folder::MemoryChange;

use super::workstreams::{advance, revision};
use super::*;

const CHANGES_KEPT: i64 = 200;

s1_protocol::string_enum! {
    pub enum ChangeKind {
        Brief => "brief",
        Memory => "memory",
        Forgotten => "forgotten",
        Tidied => "tidied",
        File => "file",
        FileGone => "file_gone",
        Goal => "goal",
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Writer<'a> {
    pub author: Actor,
    pub thread: Option<&'a ThreadId>,
}

impl Writer<'static> {
    pub const USER: Self = Self {
        author: Actor::User,
        thread: None,
    };
}

pub(crate) struct NewChange<'a> {
    pub kind: ChangeKind,
    pub path: &'a str,
    pub text: &'a str,
    pub before: Option<&'a str>,
    pub after: Option<&'a str>,
}

pub(crate) struct ChangeRow {
    pub kind: ChangeKind,
    pub path: String,
    pub text: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

pub(crate) struct FileNote {
    pub id: String,
    pub path: String,
    pub pinned: bool,
    pub source: Option<WorkstreamSource>,
}

fn read_change(r: &Row<'_>) -> rusqlite::Result<ChangeRow> {
    Ok(ChangeRow {
        kind: r.parsed(0, ChangeKind::parse)?,
        path: r.get(1)?,
        text: r.get(2)?,
        before: r.get(3)?,
        after: r.get(4)?,
    })
}

fn move_attached(
    tx: &rusqlite::Transaction<'_>,
    id: &ThreadId,
    from: &str,
    to: &str,
) -> StoreResult<()> {
    let posts: Vec<(String, Vec<String>)> = row::list(
        tx,
        "SELECT post_id, files FROM workstream_posts WHERE workstream_id = ?1 AND files <> '[]'",
        [id.as_str()],
        |r| Ok((r.get(0)?, r.json(1)?)),
    )?;
    for (post, mut files) in posts {
        let mut moved = false;
        for file in &mut files {
            let Some(rest) = file.strip_prefix(from) else {
                continue;
            };
            if rest.is_empty() || rest.starts_with('/') {
                *file = format!("{to}{rest}");
                moved = true;
            }
        }
        if moved {
            tx.execute(
                "UPDATE workstream_posts SET files = ?2 WHERE post_id = ?1",
                params![post, serde_json::to_string(&files)?],
            )?;
        }
    }
    Ok(())
}

pub(super) fn record(
    tx: &rusqlite::Transaction<'_>,
    id: &ThreadId,
    change: &NewChange<'_>,
    writer: Writer<'_>,
    at: Timestamp,
) -> StoreResult<u64> {
    let revision = advance(tx, id)?;
    tx.execute(
        "INSERT INTO workstream_changes(workstream_id, revision, kind, path, text, before,
            after, author, source_thread_id, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id.as_str(),
            row::to_db(revision),
            change.kind.as_str(),
            change.path,
            change.text,
            change.before,
            change.after,
            writer.author.as_str(),
            writer.thread.map(ThreadId::as_str),
            at,
        ],
    )?;
    tx.execute(
        "DELETE FROM workstream_changes WHERE workstream_id = ?1 AND revision <= (
            SELECT revision FROM workstream_changes WHERE workstream_id = ?1
            ORDER BY revision DESC LIMIT 1 OFFSET ?2)
         AND revision IS NOT (
            SELECT MAX(revision) FROM workstream_changes WHERE workstream_id = ?1 AND kind = ?3)",
        params![id.as_str(), CHANGES_KEPT, ChangeKind::Goal.as_str()],
    )?;
    Ok(revision)
}

const CHANGE: &str = "SELECT kind, path, text, before, after FROM workstream_changes";

impl Store {
    pub(crate) fn workstream_revision(&self, id: &ThreadId) -> StoreResult<u64> {
        revision(&self.conn.locked(), id)
    }

    pub(crate) fn advance_workstream(&self, id: &ThreadId) -> StoreResult<u64> {
        advance(&self.conn.locked(), id)
    }

    pub(crate) fn record_change(
        &self,
        id: &ThreadId,
        change: &NewChange<'_>,
        writer: Writer<'_>,
        at: Timestamp,
    ) -> StoreResult<u64> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let revision = record(&tx, id, change, writer, at)?;
        tx.commit()?;
        Ok(revision)
    }

    pub(crate) fn memory_changes(
        &self,
        id: &ThreadId,
        limit: u32,
    ) -> StoreResult<Vec<MemoryChange>> {
        row::list(
            &self.conn.locked(),
            "SELECT revision, text, c.created_at, author, source_thread_id, t.title
             FROM workstream_changes c LEFT JOIN threads t ON t.thread_id = source_thread_id
             WHERE workstream_id = ?1 AND kind = 'memory' ORDER BY revision DESC LIMIT ?2",
            params![id.as_str(), limit],
            |r| {
                Ok(MemoryChange {
                    id: r.unsigned(0)?,
                    text: r.get(1)?,
                    at: r.get(2)?,
                    source: WorkstreamSource {
                        author: r.parsed(3, Actor::parse)?,
                        thread_id: r.id_opt(4)?,
                        title: r.get(5)?,
                    },
                })
            },
        )
    }

    pub(crate) fn change(&self, id: &ThreadId, revision: u64) -> StoreResult<ChangeRow> {
        self.conn
            .locked()
            .query_row(
                &format!("{CHANGE} WHERE workstream_id = ?1 AND revision = ?2"),
                params![id.as_str(), row::to_db(revision)],
                read_change,
            )
            .optional()?
            .ok_or(StoreError::NotFound("change"))
    }

    pub(crate) fn drop_change(&self, id: &ThreadId, revision: u64) -> StoreResult<()> {
        self.conn.locked().execute(
            "DELETE FROM workstream_changes WHERE workstream_id = ?1 AND revision = ?2",
            params![id.as_str(), row::to_db(revision)],
        )?;
        Ok(())
    }

    pub(crate) fn changes_since(
        &self,
        id: &ThreadId,
        reader: &ThreadId,
        since: u64,
    ) -> StoreResult<(u64, Vec<ChangeRow>)> {
        let conn = self.conn.locked();
        let rows = row::list(
            &conn,
            &format!(
                "{CHANGE} WHERE workstream_id = ?1 AND revision > ?2
                 AND source_thread_id IS NOT ?3 ORDER BY revision"
            ),
            params![id.as_str(), row::to_db(since), reader.as_str()],
            read_change,
        )?;
        Ok((revision(&conn, id)?, rows))
    }

    pub(crate) fn forgotten(&self, id: &ThreadId) -> StoreResult<Vec<String>> {
        row::list(
            &self.conn.locked(),
            "SELECT text FROM workstream_changes WHERE workstream_id = ?1 AND kind = 'forgotten'
             ORDER BY revision DESC LIMIT 40",
            [id.as_str()],
            |r| r.get(0),
        )
    }

    pub(crate) fn file_notes(&self, id: &ThreadId) -> StoreResult<Vec<FileNote>> {
        row::list(
            &self.conn.locked(),
            "SELECT path, pinned, author, source_thread_id, t.title, file_id
             FROM workstream_files LEFT JOIN threads t ON t.thread_id = source_thread_id
             WHERE workstream_id = ?1",
            [id.as_str()],
            |r| {
                let author = r.parsed_opt(2, Actor::parse)?;
                let (thread_id, title) = (r.id_opt(3)?, r.get(4)?);
                Ok(FileNote {
                    id: r.get(5)?,
                    path: r.get(0)?,
                    pinned: r.get(1)?,
                    source: author.map(|author| WorkstreamSource {
                        author,
                        thread_id,
                        title,
                    }),
                })
            },
        )
    }

    pub(crate) fn note_file(
        &self,
        id: &ThreadId,
        path: &str,
        writer: Writer<'_>,
    ) -> StoreResult<String> {
        Ok(self.conn.locked().query_row(
            "INSERT INTO workstream_files(workstream_id, path, author, source_thread_id, file_id)
             VALUES(?1, ?2, ?3, ?4, lower(hex(randomblob(8))))
             ON CONFLICT(workstream_id, path) DO UPDATE SET author=excluded.author,
                source_thread_id=excluded.source_thread_id RETURNING file_id",
            params![
                id.as_str(),
                path,
                writer.author.as_str(),
                writer.thread.map(ThreadId::as_str)
            ],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn file_id(&self, id: &ThreadId, path: &str) -> StoreResult<String> {
        Ok(self.conn.locked().query_row(
            "INSERT INTO workstream_files(workstream_id, path, file_id)
             VALUES(?1, ?2, lower(hex(randomblob(8))))
             ON CONFLICT(workstream_id, path) DO UPDATE SET path=path RETURNING file_id",
            params![id.as_str(), path],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn pin_file(&self, id: &ThreadId, path: &str, pinned: bool) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "INSERT INTO workstream_files(workstream_id, path, pinned, file_id)
             VALUES(?1, ?2, ?3, lower(hex(randomblob(8))))
             ON CONFLICT(workstream_id, path) DO UPDATE SET pinned=excluded.pinned",
            params![id.as_str(), path, pinned],
        )?;
        advance(&conn, id)?;
        Ok(())
    }

    pub(crate) fn move_file_notes(
        &self,
        id: &ThreadId,
        from: &str,
        to: Option<&str>,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let below = format!("{from}/");
        if let Some(to) = to {
            tx.execute(
                "UPDATE OR REPLACE workstream_files SET path = ?3 || substr(path, length(?2) + 1)
                 WHERE workstream_id = ?1 AND (path = ?2 OR substr(path, 1, length(?4)) = ?4)",
                params![id.as_str(), from, to, below],
            )?;
            move_attached(&tx, id, from, to)?;
        } else {
            tx.execute(
                "DELETE FROM workstream_files
                 WHERE workstream_id = ?1 AND (path = ?2 OR substr(path, 1, length(?3)) = ?3)",
                params![id.as_str(), from, below],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
