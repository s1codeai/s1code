use super::threads::{drop_thread, has_open_work};
use super::*;

const PRUNE_BATCH: u32 = 2_000;
const RELEASED_PAGES: u32 = 512;
const PAGES_KEPT_FREE: u64 = 8_192;
const WORTH_REBUILDING: u64 = 256 * 1024 * 1024;
const DUPLICATED: &str = "event_type != 'git_action_progress'";
const ARCHIVED_FAMILIES: &str = "WITH RECURSIVE family(id) AS (
         SELECT thread_id FROM threads WHERE archived_at IS NOT NULL UNION
         SELECT t.thread_id FROM threads t JOIN family f ON t.parent_thread_id = f.id)";
const ARCHIVED_PARENT: &str = "EXISTS(SELECT 1 FROM threads p
     WHERE p.thread_id = threads.parent_thread_id AND p.archived_at IS NOT NULL)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Space {
    Tight,
    Shrinkable,
    NeedsRebuild { live: u64 },
}

fn family(conn: &Connection, root: &ThreadId) -> StoreResult<Vec<ThreadId>> {
    row::ids(
        conn,
        "WITH RECURSIVE family(id) AS (
             SELECT ?1 UNION
             SELECT t.thread_id FROM threads t JOIN family f ON t.parent_thread_id = f.id)
         SELECT id FROM family",
        [root.as_str()],
    )
}

fn quiet_family(
    conn: &Connection,
    root: &ThreadId,
    since: Timestamp,
) -> StoreResult<Option<Vec<ThreadId>>> {
    let members = family(conn, root)?;
    for id in &members {
        let thread = threads::read_thread(conn, id)?;
        if thread.status.is_busy()
            || thread.organization.pinned_at.is_some()
            || thread.background.iter().any(|work| work.holds())
            || setup_busy(conn, "thread_id", id.as_str())?
            || has_open_work(conn, id, since)?
        {
            return Ok(None);
        }
    }
    Ok(Some(members))
}

impl Store {
    pub(crate) fn descendants(&self, root: &ThreadId) -> StoreResult<Vec<ThreadId>> {
        let mut members = family(&self.conn.locked(), root)?;
        members.retain(|id| id != root);
        Ok(members)
    }

    pub(crate) fn thread_ids(&self) -> StoreResult<Vec<ThreadId>> {
        row::ids(&self.conn.locked(), "SELECT thread_id FROM threads", [])
    }

    pub(crate) fn done_since(&self, cutoff: Timestamp) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            "SELECT thread_id FROM threads WHERE archived_at IS NULL AND done_mark = ?2
                 AND done_at <= ?1 AND NOT EXISTS(SELECT 1 FROM threads p
                     WHERE p.thread_id = threads.parent_thread_id
                       AND (p.archived_at IS NOT NULL OR p.done_mark = ?2))
             ORDER BY done_at",
            params![cutoff, DoneMark::Done.as_str()],
        )
    }

    pub(crate) fn archive_done(
        &self,
        root: &ThreadId,
        cutoff: Timestamp,
        at: Timestamp,
    ) -> StoreResult<Vec<ThreadSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let organization = threads::read_thread(&tx, root)?.organization;
        let due = organization.is_done() && organization.done_at.is_some_and(|at| at <= cutoff);
        if !due || quiet_family(&tx, root, cutoff)?.is_none() {
            return Ok(Vec::new());
        }
        let archived = row::ids(
            &tx,
            "UPDATE threads SET archived_at = ?2
             WHERE archived_at IS NULL
               AND (thread_id = ?1 OR (parent_thread_id = ?1 AND creation_source = ?3))
             RETURNING thread_id",
            params![root.as_str(), at, CreationSource::SideChat.as_str()],
        )?
        .iter()
        .map(|id| threads::read_thread(&tx, id))
        .collect::<StoreResult<Vec<_>>>()?;
        tx.commit()?;
        Ok(archived)
    }

    pub(crate) fn archived_since(&self, cutoff: Timestamp) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            &format!(
                "SELECT thread_id FROM threads WHERE archived_at <= ?1 AND NOT {ARCHIVED_PARENT}
                 ORDER BY archived_at"
            ),
            [cutoff],
        )
    }

    pub(crate) fn delete_archived(
        &self,
        root: &ThreadId,
        cutoff: Timestamp,
    ) -> StoreResult<Vec<ThreadId>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let due = threads::read_thread(&tx, root)?
            .archived_at
            .is_some_and(|at| at <= cutoff);
        let Some(members) = quiet_family(&tx, root, cutoff)?.filter(|_| due) else {
            return Ok(Vec::new());
        };
        for id in &members {
            drop_thread(&tx, id)?;
        }
        tx.commit()?;
        Ok(members)
    }

    pub(crate) fn unpruned(&self) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            &format!(
                "{ARCHIVED_FAMILIES} SELECT id FROM family
                 WHERE EXISTS(SELECT 1 FROM thread_events e WHERE e.thread_id = id AND {DUPLICATED})
                   AND NOT EXISTS(SELECT 1 FROM turns t WHERE t.thread_id = id AND t.ended_at IS NULL
                                  AND t.rolled_back_at IS NULL)"
            ),
            [],
        )
    }

    pub(crate) fn archived_remote_work(&self) -> StoreResult<Vec<DelegatedTask>> {
        self.tasks_where(
            &format!(
                "remote_child IS NOT NULL AND completed_at IS NOT NULL
                 AND json_extract(remote_child, '$.parentArchived') IS NULL
                 AND parent_thread_id IN ({ARCHIVED_FAMILIES} SELECT id FROM family)
                 GROUP BY json_extract(remote_child, '$.environmentId'),
                          json_extract(remote_child, '$.threadId')"
            ),
            [],
        )
    }

    pub(crate) fn wrapped_up(&self, remote: &RemoteChild) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE delegated_tasks
             SET remote_child = json_set(remote_child, '$.parentArchived', json('true'))
             WHERE completed_at IS NOT NULL
               AND json_extract(remote_child, '$.environmentId') = ?1
               AND json_extract(remote_child, '$.threadId') = ?2",
            params![remote.environment_id, remote.thread_id.as_str()],
        )?;
        Ok(())
    }

    pub(crate) fn prune_events(&self, id: &ThreadId) -> StoreResult<bool> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE threads SET events_pruned_to = last_seq
             WHERE thread_id = ?1 AND events_pruned_to < last_seq",
            [id.as_str()],
        )?;
        let removed = tx.execute(
            &format!(
                "DELETE FROM thread_events WHERE rowid IN (
                     SELECT rowid FROM thread_events WHERE thread_id = ?1 AND {DUPLICATED}
                       AND seq <= (SELECT events_pruned_to FROM threads WHERE thread_id = ?1)
                     LIMIT ?2)"
            ),
            params![id.as_str(), PRUNE_BATCH],
        )?;
        tx.commit()?;
        Ok(removed == PRUNE_BATCH as usize)
    }

    pub(crate) fn space(&self) -> StoreResult<Space> {
        let conn = self.conn.locked();
        let read = |name: &str| conn.pragma_query_value(None, name, |row| row.unsigned(0));
        let (free, page) = (read("freelist_count")?, read("page_size")?);
        if read("auto_vacuum")? == row::from_db(schema::INCREMENTAL) {
            return Ok(if free > PAGES_KEPT_FREE {
                Space::Shrinkable
            } else {
                Space::Tight
            });
        }
        Ok(if free * page >= WORTH_REBUILDING {
            Space::NeedsRebuild {
                live: (read("page_count")? - free) * page,
            }
        } else {
            Space::Tight
        })
    }

    pub(crate) fn release_pages(&self) -> StoreResult<()> {
        let conn = self.conn.locked();
        let mut release = conn.prepare(&format!("PRAGMA incremental_vacuum({RELEASED_PAGES})"))?;
        let mut rows = release.query([])?;
        while rows.next()?.is_some() {}
        Ok(())
    }

    pub(crate) fn rebuild(&self, wanted: impl Fn() -> bool + Send) -> StoreResult<()> {
        let conn = self.conn.locked();
        let stop = conn.get_interrupt_handle();
        let (finished, running) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    running.recv_timeout(std::time::Duration::from_millis(50))
                {
                    if !wanted() {
                        stop.interrupt();
                    }
                }
            });
            let result = conn.execute_batch(
                "PRAGMA auto_vacuum = INCREMENTAL; VACUUM; PRAGMA wal_checkpoint(TRUNCATE);",
            );
            drop(finished);
            Ok(result?)
        })
    }
}

#[cfg(test)]
mod tests;
