use super::*;
use s1_protocol::env_sync::ThreadChanges;

const MAX_CHANGES: usize = 2048;

pub(crate) struct ThreadListing {
    pub threads: Vec<ThreadSummary>,
    pub count: usize,
    pub changes: ThreadChanges,
}

fn watch(conn: &Connection) -> StoreResult<()> {
    if conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_temp_schema WHERE name='listing_cursor')",
        [],
        |row| row.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    conn.execute_batch(&format!(
        "CREATE TEMP TABLE listing_cursor (current INTEGER, oldest INTEGER, version INTEGER);
         INSERT INTO listing_cursor VALUES(0, 0, -1);
         CREATE TEMP TABLE listing_changes (id TEXT PRIMARY KEY, revision INTEGER NOT NULL) WITHOUT ROWID;
         CREATE INDEX temp.listing_changes_revision ON listing_changes(revision);
         CREATE TEMP TRIGGER listing_trim AFTER INSERT ON listing_changes
         WHEN (SELECT count(*) FROM listing_changes) > {MAX_CHANGES} BEGIN
           UPDATE listing_cursor SET oldest = (SELECT min(revision) FROM listing_changes);
           DELETE FROM listing_changes WHERE revision <= (SELECT oldest FROM listing_cursor);
         END;"
    ))?;
    for (table, key) in [
        ("threads", "thread_id"),
        ("pending_permissions", "thread_id"),
        ("delegated_tasks", "child_thread_id"),
        ("thread_items", "thread_id"),
    ] {
        for (operation, source) in [
            ("INSERT", "NEW"),
            ("DELETE", "OLD"),
            ("UPDATE", "NEW"),
            ("UPDATE", "OLD"),
        ] {
            let question = if table == "thread_items" {
                format!(" AND {source}.kind = 'question'")
            } else {
                String::new()
            };
            let moved = if operation == "UPDATE" && source == "OLD" {
                format!(
                    " AND (OLD.{key} IS NOT NEW.{key}{})",
                    if table == "thread_items" {
                        " OR OLD.kind IS NOT NEW.kind"
                    } else {
                        ""
                    }
                )
            } else {
                String::new()
            };
            conn.execute_batch(&format!(
                "CREATE TEMP TRIGGER listing_{table}_{operation}_{source} AFTER {operation} ON main.{table}
                 WHEN {source}.{key} IS NOT NULL{question}{moved} BEGIN
                   INSERT INTO listing_changes(id, revision) VALUES({source}.{key},(SELECT current + 1 FROM listing_cursor))
                   ON CONFLICT(id) DO UPDATE SET revision=excluded.revision WHERE revision != excluded.revision;
                 END;"
            ))?;
        }
    }
    Ok(())
}

impl Store {
    pub(crate) fn sync_threads(&self, requested: Option<u64>) -> StoreResult<ThreadListing> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        watch(&tx)?;
        let version: i64 = tx.pragma_query_value(None, "data_version", |row| row.get(0))?;
        let (current, mut oldest, last): (u64, u64, i64) = tx.query_row(
            "SELECT current, oldest, version FROM listing_cursor",
            [],
            |row| Ok((row.unsigned(0)?, row.unsigned(1)?, row.get(2)?)),
        )?;
        let cursor = current + 1;
        if last != version {
            tx.execute("DELETE FROM listing_changes", [])?;
            oldest = cursor;
        }
        let after = requested.filter(|seq| *seq >= oldest && *seq <= current);
        let rows = match after {
            Some(seq) => changed(&tx, seq, cursor)?,
            None => {
                let threads = Self::all_threads(&tx)?;
                ThreadListing {
                    count: threads.len(),
                    threads,
                    changes: ThreadChanges {
                        cursor,
                        after: None,
                        ..Default::default()
                    },
                }
            }
        };
        tx.execute(
            "UPDATE listing_cursor SET current=?1,oldest=?2,version=?3",
            params![row::to_db(cursor), row::to_db(oldest), version],
        )?;
        tx.commit()?;
        Ok(rows)
    }
}

fn changed(tx: &rusqlite::Transaction<'_>, after: u64, cursor: u64) -> StoreResult<ThreadListing> {
    let since = row::to_db(after);
    let threads = row::list(
        tx,
        &format!(
        "{THREAD_SELECT} WHERE thread_id IN (SELECT id FROM listing_changes WHERE revision > ?1)
         ORDER BY created_at"
    ),
        [since],
        thread_from_row,
    )?;
    let removed = row::ids(
        tx,
        "SELECT id FROM listing_changes WHERE revision > ?1
         AND NOT EXISTS(SELECT 1 FROM threads WHERE thread_id=id) ORDER BY id",
        [since],
    )?;
    let count = tx.query_row("SELECT count(*) FROM threads", [], |row| row.unsigned(0))? as usize;
    Ok(ThreadListing {
        threads,
        count,
        changes: ThreadChanges {
            cursor,
            after: Some(after),
            removed,
            ..Default::default()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_can_resume_independently_across_updates_deletes_and_rollbacks() {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let new = || fixtures::new_thread(project.project_id.clone());
        let first = store.create_thread(new(), 2).unwrap();
        let a = store.sync_threads(None).unwrap();
        assert_eq!(a.threads, std::slice::from_ref(&first));
        let second = store.create_thread(new(), 3).unwrap();
        let b = store.sync_threads(None).unwrap();
        assert_eq!(b.count, 2);
        let mut patch = ThreadUpdateParams::new(first.thread_id.clone());
        for name in ["draft", "final"] {
            patch.title = Some(name.into());
            store.update_thread(&patch, None, 4).unwrap();
        }
        let changed = store.sync_threads(Some(b.changes.cursor)).unwrap();
        assert_eq!(changed.changes.after, Some(b.changes.cursor));
        assert_eq!(changed.threads.len(), 1);
        assert_eq!(changed.threads[0].title, "final");
        {
            let mut conn = store.conn.locked();
            let tx = conn.transaction().unwrap();
            tx.execute("DELETE FROM threads", []).unwrap();
            tx.rollback().unwrap();
        }
        let stable = store.sync_threads(Some(changed.changes.cursor)).unwrap();
        assert_eq!(stable.count, 2);
        assert!(stable.threads.is_empty() && stable.changes.removed.is_empty());
        store.delete_thread(&first.thread_id).unwrap();
        let resumed = store.sync_threads(Some(a.changes.cursor)).unwrap();
        assert_eq!(resumed.changes.after, Some(a.changes.cursor));
        assert_eq!(resumed.changes.removed, [first.thread_id]);
        assert_eq!(resumed.threads, [second]);
        assert_eq!(resumed.count, 1);
        assert!(
            store
                .sync_threads(Some(u64::MAX))
                .unwrap()
                .changes
                .after
                .is_none()
        );
    }

    #[test]
    fn a_change_to_an_approval_alone_invalidates_the_waiting_thread() {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let thread = store
            .create_thread(fixtures::new_thread(project.project_id), 2)
            .unwrap();
        store
            .conn
            .locked()
            .execute("UPDATE threads SET status='waiting_approval'", [])
            .unwrap();
        let before = store.sync_threads(None).unwrap().changes.cursor;
        let permission = fixtures::permission(thread.thread_id.clone());
        store.insert_permission(&permission, None).unwrap();
        let waiting = store.sync_threads(Some(before)).unwrap();
        assert_eq!(waiting.threads, [store.thread(&thread.thread_id).unwrap()]);
        store
            .resolve_permission(&permission.request_id, PermissionOutcome::Denied, None, 5)
            .unwrap();
        let answered = store.sync_threads(Some(waiting.changes.cursor)).unwrap();
        assert_eq!(answered.threads, [store.thread(&thread.thread_id).unwrap()]);
        assert_ne!(waiting.threads, answered.threads);
    }

    #[test]
    fn external_writes_invalidate_all_prior_cursors() {
        let dir = tempfile::tempdir().unwrap();
        let path = Store::path(dir.path());
        let store = Store::open(&path).unwrap();
        let other = Store::open(&path).unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let before = store.sync_threads(None).unwrap().changes.cursor;
        let thread = other
            .create_thread(fixtures::new_thread(project.project_id), 2)
            .unwrap();
        let first = store.sync_threads(Some(before)).unwrap();
        assert_eq!(first.changes.after, None);
        assert_eq!(first.threads, [thread]);
        assert_eq!(
            store.sync_threads(Some(before)).unwrap().changes.after,
            None
        );
        let stable = store.sync_threads(Some(first.changes.cursor)).unwrap();
        assert!(stable.threads.is_empty());
        assert_eq!(stable.count, 1);
        assert_eq!(stable.changes.after, Some(first.changes.cursor));
    }

    #[test]
    fn the_change_log_stays_bounded_even_when_nobody_reconnects() {
        let store = Store::open_in_memory().unwrap();
        let before = store.sync_threads(None).unwrap().changes.cursor;
        {
            let conn = store.conn.locked();
            conn.execute(
                "WITH RECURSIVE ids(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM ids WHERE i<?1)
                 INSERT INTO listing_changes SELECT i,2 FROM ids",
                [MAX_CHANGES as i64 + 1],
            )
            .unwrap();
            let entries: i64 = conn
                .query_row("SELECT count(*) FROM listing_changes", [], |row| row.get(0))
                .unwrap();
            assert!(entries <= MAX_CHANGES as i64);
        }
        let reset = store.sync_threads(Some(before)).unwrap();
        assert!(reset.changes.after.is_none());
        let resumed = store.sync_threads(Some(reset.changes.cursor)).unwrap();
        assert_eq!(resumed.changes.after, Some(reset.changes.cursor));
    }
}
