use std::collections::HashSet;

use s1_protocol::ids::WatchId;
use s1_protocol::workstream::card::{Subject, Topic};
use s1_protocol::workstream::watch::{
    UpstreamWait, WatchBlock, WatchKind, WatchOrigin, WorkstreamWatch, WorkstreamWatches,
};

use super::workstreams::{advance, revision};
use super::*;

const READ_KEPT: Timestamp = 90 * 24 * 60 * 60 * 1_000;

pub(crate) struct NewWatch<'a> {
    pub kind: WatchKind,
    pub origin: WatchOrigin,
    pub enabled: bool,
    pub repository: Option<&'a str>,
    pub address: Option<&'a str>,
    pub topic: Option<&'a Topic>,
    pub place: Option<&'a str>,
    pub waits: &'a [UpstreamWait],
    pub since: Timestamp,
}

pub(crate) struct StoredWatch {
    pub watch: WorkstreamWatch,
    pub since: Timestamp,
    pub failing: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Looked {
    pub since: Option<Timestamp>,
    pub failing: Option<bool>,
    pub waits: Option<Vec<UpstreamWait>>,
    pub held_back: u32,
    pub blocked: Option<WatchBlock>,
}

const WATCH: &str = "SELECT watch_id, kind, origin, enabled, repository, place, waits, looked_at,
    held_back, blocked, since, failing,
    (SELECT count(*) FROM workstream_posts p WHERE p.workstream_id = w.workstream_id
      AND json_extract(p.context, '$.source.watch_id') = w.watch_id),
    (SELECT max(at) FROM workstream_posts p WHERE p.workstream_id = w.workstream_id
      AND json_extract(p.context, '$.source.watch_id') = w.watch_id), address, topic
    FROM workstream_watches w";

fn read_watch(r: &Row<'_>) -> rusqlite::Result<StoredWatch> {
    Ok(StoredWatch {
        watch: WorkstreamWatch {
            watch_id: r.id(0)?,
            kind: r.parsed(1, WatchKind::parse)?,
            origin: r.parsed(2, WatchOrigin::parse)?,
            enabled: r.get(3)?,
            repository: r.get(4)?,
            place: r.get(5)?,
            waits: r.json(6)?,
            looked_at: r.get(7)?,
            held_back: r.get(8)?,
            blocked: r.parsed_opt(9, WatchBlock::parse)?,
            posts: r.get(12)?,
            posted_at: r.get(13)?,
            address: r.get(14)?,
            topic: r.parsed_opt(15, Topic::parse)?,
            looking: false,
        },
        since: r.get(10)?,
        failing: r.get(11)?,
    })
}

fn muted_topics(conn: &Connection, project: &ThreadId) -> StoreResult<Vec<Topic>> {
    Ok(conn.query_row(
        "SELECT muted_topics FROM workstreams WHERE thread_id = ?1",
        [project.as_str()],
        |r| r.json(0),
    )?)
}

impl Store {
    pub(crate) fn watches(&self, project: &ThreadId) -> StoreResult<Vec<StoredWatch>> {
        row::list(
            &self.conn.locked(),
            &format!("{WATCH} WHERE workstream_id = ?1 ORDER BY created_at, rowid"),
            [project.as_str()],
            read_watch,
        )
    }

    pub(crate) fn shown_watches(&self, project: &ThreadId) -> StoreResult<WorkstreamWatches> {
        let watches = self.watches(project)?;
        let muted = self.muted_topics(project)?;
        let subjects = self.subjects(project)?.unwrap_or_else(Subject::always);
        Ok(WorkstreamWatches {
            subjects,
            revision: revision(&self.conn.locked(), project)?,
            watches: watches.into_iter().map(|stored| stored.watch).collect(),
            muted,
        })
    }

    pub(crate) fn muted_topics(&self, project: &ThreadId) -> StoreResult<Vec<Topic>> {
        muted_topics(&self.conn.locked(), project)
    }

    pub(crate) fn subjects(&self, project: &ThreadId) -> StoreResult<Option<Vec<Subject>>> {
        Ok(self.conn.locked().query_row(
            "SELECT subjects FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.json_opt(0),
        )?)
    }

    pub(crate) fn set_subjects(&self, project: &ThreadId, subjects: &[Subject]) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "UPDATE workstreams SET subjects = ?2 WHERE thread_id = ?1",
            params![project.as_str(), serde_json::to_string(subjects)?],
        )?;
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn switch_topic(
        &self,
        project: &ThreadId,
        topic: Topic,
        enabled: bool,
        since: Timestamp,
    ) -> StoreResult<Vec<WatchId>> {
        let of_topic: Vec<WatchId> = self
            .watches(project)?
            .into_iter()
            .map(|stored| stored.watch)
            .filter(|watch| watch.enabled && watch.subject().as_ref() == Some(&topic))
            .map(|watch| watch.watch_id)
            .collect();
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let mut muted = muted_topics(&tx, project)?;
        let resumed = enabled && muted.contains(&topic);
        muted.retain(|other| *other != topic);
        if !enabled {
            muted.push(topic);
        }
        tx.execute(
            "UPDATE workstreams SET muted_topics = ?2 WHERE thread_id = ?1",
            params![project.as_str(), serde_json::to_string(&muted)?],
        )?;
        if resumed {
            for watch in &of_topic {
                tx.execute(
                    "UPDATE workstream_watches SET since = max(since, ?2) WHERE watch_id = ?1",
                    params![watch.as_str(), since],
                )?;
            }
        }
        advance(&tx, project)?;
        tx.commit()?;
        Ok(if resumed { of_topic } else { Vec::new() })
    }

    pub(crate) fn watch_on(&self, project: &ThreadId, kind: WatchKind) -> StoreResult<bool> {
        Ok(self.conn.locked().query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM workstream_watches
                WHERE workstream_id = ?1 AND kind = ?2 AND NOT enabled)",
            params![project.as_str(), kind.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn add_watch(
        &self,
        project: &ThreadId,
        new: &NewWatch<'_>,
        at: Timestamp,
    ) -> StoreResult<Option<WatchId>> {
        let conn = self.conn.locked();
        let id = WatchId::new();
        let added = conn.execute(
            "INSERT OR IGNORE INTO workstream_watches(watch_id, workstream_id, kind, origin,
                enabled, repository, place, waits, since, created_at, address, topic)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id.as_str(),
                project.as_str(),
                new.kind.as_str(),
                new.origin.as_str(),
                new.enabled,
                new.repository,
                new.place,
                serde_json::to_string(new.waits)?,
                new.since,
                at,
                new.address,
                new.topic.map(Topic::as_str)
            ],
        )?;
        if added == 0 {
            return Ok(None);
        }
        advance(&conn, project)?;
        Ok(Some(id))
    }

    pub(crate) fn switch_watch(
        &self,
        project: &ThreadId,
        id: &WatchId,
        enabled: bool,
        since: Timestamp,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        let changed = conn.execute(
            "UPDATE workstream_watches SET
                since = CASE WHEN ?3 AND NOT enabled THEN max(since, ?4) ELSE since END, enabled = ?3
             WHERE workstream_id = ?1 AND watch_id = ?2",
            params![project.as_str(), id.as_str(), enabled, since],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("watch"));
        }
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn remove_watch(&self, project: &ThreadId, id: &WatchId) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "DELETE FROM workstream_watches
             WHERE workstream_id = ?1 AND watch_id = ?2 AND origin IN ('added', 'found')",
            params![project.as_str(), id.as_str()],
        )?;
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn looked(
        &self,
        project: &ThreadId,
        id: &WatchId,
        looked: &Looked,
        at: Timestamp,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "UPDATE workstream_watches SET looked_at = ?2, since = COALESCE(?3, since),
                failing = COALESCE(?4, failing), waits = COALESCE(?5, waits), held_back = ?6,
                blocked = ?7 WHERE watch_id = ?1",
            params![
                id.as_str(),
                at,
                looked.since,
                looked.failing,
                looked
                    .waits
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
                looked.held_back,
                looked.blocked.map(WatchBlock::as_str)
            ],
        )?;
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn set_waits(&self, project: &ThreadId, waits: &[UpstreamWait]) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstream_watches SET waits = ?2 WHERE workstream_id = ?1 AND kind = 'upstream'",
            params![project.as_str(), serde_json::to_string(waits)?],
        )?;
        Ok(())
    }

    pub(crate) fn unread(
        &self,
        project: &ThreadId,
        keys: &[String],
    ) -> StoreResult<HashSet<String>> {
        let fresh: Vec<String> = row::list(
            &self.conn.locked(),
            "SELECT value FROM json_each(?2) WHERE value NOT IN (
                SELECT key FROM workstream_read WHERE workstream_id = ?1)",
            params![project.as_str(), serde_json::to_string(keys)?],
            |r| r.get(0),
        )?;
        Ok(fresh.into_iter().collect())
    }

    pub(crate) fn mark_read(
        &self,
        project: &ThreadId,
        keys: &[String],
        at: Timestamp,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "INSERT OR REPLACE INTO workstream_read(workstream_id, key, at)
             SELECT ?1, value, ?3 FROM json_each(?2)",
            params![project.as_str(), serde_json::to_string(keys)?, at],
        )?;
        conn.execute(
            "DELETE FROM workstream_read WHERE workstream_id = ?1 AND at < ?2",
            params![project.as_str(), at - READ_KEPT],
        )?;
        Ok(())
    }

    pub(crate) fn may_ask(&self, project: &ThreadId, day: &str, most: u32) -> StoreResult<bool> {
        Ok(self.conn.locked().execute(
            "UPDATE workstreams SET asked = iif(asked_on IS ?2, asked, 0) + 1, asked_on = ?2
             WHERE thread_id = ?1 AND iif(asked_on IS ?2, asked, 0) < ?3",
            params![project.as_str(), day, most],
        )? > 0)
    }

    pub(crate) fn thought_of(&self, project: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self.conn.locked().query_row(
            "SELECT thought_of FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn set_thought_of(&self, project: &ThreadId, text: &str) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstreams SET thought_of = ?2 WHERE thread_id = ?1",
            params![project.as_str(), text],
        )?;
        Ok(())
    }

    pub(crate) fn is_told(&self, project: &ThreadId, url: &str) -> StoreResult<bool> {
        Ok(self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM workstream_posts WHERE workstream_id = ?1
             AND json_extract(context, '$.link.url') = ?2)",
            params![project.as_str(), url],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn looked_around_at(&self, project: &ThreadId) -> StoreResult<Option<Timestamp>> {
        Ok(self.conn.locked().query_row(
            "SELECT looked_around_at FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn mark_looked_around(&self, project: &ThreadId, at: Timestamp) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstreams SET looked_around_at = ?2 WHERE thread_id = ?1",
            params![project.as_str(), at],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::workstream_feed::tests::project;
    use super::*;

    fn peer(repository: &str) -> NewWatch<'_> {
        NewWatch {
            kind: WatchKind::Peer,
            origin: WatchOrigin::Found,
            enabled: false,
            repository: Some(repository),
            address: None,
            topic: None,
            place: None,
            waits: &[],
            since: 10,
        }
    }

    #[test]
    fn a_repository_is_watched_once_and_starts_when_it_is_switched_on() {
        let store = Store::open_in_memory().unwrap();
        let project = project(&store);
        let id = store.add_watch(&project, &peer("a/b"), 1).unwrap().unwrap();
        assert!(
            store
                .add_watch(&project, &peer("A/B"), 2)
                .unwrap()
                .is_none()
        );
        store.switch_watch(&project, &id, true, 50).unwrap();
        store.switch_watch(&project, &id, true, 90).unwrap();
        let [watch] = &store.watches(&project).unwrap()[..] else {
            panic!("one watch");
        };
        assert!(watch.watch.enabled);
        assert_eq!(watch.since, 50);
        let looked = Looked {
            since: Some(70),
            held_back: 2,
            ..Default::default()
        };
        store.looked(&project, &id, &looked, 80).unwrap();
        let shown = store.shown_watches(&project).unwrap();
        assert_eq!(shown.watches[0].held_back, 2);
        assert_eq!(shown.watches[0].looked_at, Some(80));
        store.remove_watch(&project, &id).unwrap();
        assert!(store.watches(&project).unwrap().is_empty());
        assert!(store.watch_on(&project, WatchKind::Daily).unwrap());
    }
}
