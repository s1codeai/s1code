use std::collections::HashSet;

use super::*;
use crate::workbench::files::{self, ImageBytes};

use s1_protocol::git_action::{GitActionProgressEvent, GitActionProgressKind};
use s1_protocol::item::{COMPACTION_TOOL, GOAL_TOOL};
use s1_protocol::ops::HistoryWindow;

const REPLAY_BYTES: usize = 512 * 1024;

const GIT_OUTPUT_EVENT_LIMIT: u32 = 192;
const GIT_LIFECYCLE_EVENT_LIMIT: u32 = 64;
const IS_MESSAGE: &str = "kind IN ('user_msg', 'agent_msg')";

pub(crate) struct TimelinePage {
    pub item_count: u64,
    pub pending_requests: usize,
    pub items: Vec<(usize, Item)>,
    pub newest_first: bool,
    pub has_earlier: bool,
    pub has_more: bool,
}

fn item_count(conn: &Connection, thread: &ThreadId) -> StoreResult<u64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM thread_items WHERE thread_id = ?1",
        [thread.as_str()],
        |row| row.unsigned(0),
    )?)
}

fn pending_questions(conn: &Connection, thread: &ThreadId) -> StoreResult<u64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM thread_items WHERE thread_id = ?1 AND kind = 'question'
         AND json_extract(payload_json, '$.status') IN ('pending', 'running')",
        [thread.as_str()],
        |row| row.unsigned(0),
    )?)
}

fn decode_events(rows: Vec<(u64, String)>) -> StoreResult<Vec<(u64, ThreadEvent)>> {
    rows.into_iter()
        .map(|(seq, json)| {
            let mut event = serde_json::from_str(&json)?;
            if let ThreadEvent::Item { item } = &mut event {
                tool_images::project_item(item);
            }
            Ok((seq, event))
        })
        .collect()
}

fn projected_items(
    conn: &Connection,
    thread: &ThreadId,
    before: Option<i64>,
    limit: u32,
    compact: bool,
) -> StoreResult<(Vec<Item>, bool)> {
    let (sql, window) = match before {
        None => (
            "SELECT payload_json, turn_id, first_seq FROM thread_items WHERE thread_id = ?1
                  ORDER BY first_seq DESC LIMIT ?2",
            HistoryWindow::RECENT,
        ),
        Some(_) => (
            "SELECT payload_json, turn_id, first_seq FROM thread_items WHERE thread_id = ?1 AND first_seq < ?3
                      ORDER BY first_seq DESC LIMIT ?2",
            HistoryWindow::EARLIER,
        ),
    };
    let budget = if compact {
        window.bytes
    } else {
        HistoryWindow::RECENT.bytes
    };
    let widest = if compact {
        window.row_limit(limit, true)
    } else {
        limit
    };
    let mut statement = conn.prepare_cached(sql)?;
    let count = i64::from(widest) + 1;
    let mut rows = match before {
        Some(seq) => statement.query(params![thread.as_str(), count, seq])?,
        None => statement.query(params![thread.as_str(), count])?,
    };
    let mut limit = limit as usize;
    let widest = widest as usize;
    let mut items = Vec::new();
    let mut prompts = window.turns();
    let mut bytes = 0;
    let mut buffer = Vec::new();
    while let Some(row) = rows.next()? {
        if items.len() == limit {
            if limit == widest || !has_prompt_ahead(conn, thread, row.get(2)?, widest - limit + 1)?
            {
                return Ok((items, true));
            }
            limit = widest;
        }
        if prompts.full() && !prompts.includes(&row.id(1)?) {
            return Ok((items, true));
        }
        let mut item: Item = serde_json::from_str(&row.get::<_, String>(0)?)?;
        item.ordinal = Some(row.unsigned(2)?);
        tool_images::project_item(&mut item);
        if compact {
            if matches!(item.body, ItemBody::UserMsg { .. }) {
                limit = widest;
            }
            item.compact_command();
            prompts.record(&item);
        }
        buffer.clear();
        serde_json::to_writer(&mut buffer, &item)?;
        bytes += buffer.len();
        if !items.is_empty() && bytes > budget {
            return Ok((items, true));
        }
        items.push(item);
    }
    Ok((items, false))
}

fn lead_items(
    conn: &Connection,
    thread: &ThreadId,
    before: Option<&Anchor>,
) -> StoreResult<(Vec<Item>, bool)> {
    let open = recovery::open_turn(conn, thread)?.map(|turn| turn.id);
    let mut statement = conn.prepare_cached(
        "SELECT turn_id, first_seq,
             CASE WHEN turn_id = ?3
                 OR kind NOT IN ('thought', 'plan', 'read_search', 'edit_diff', 'exec_command', 'generic')
                 OR (kind = 'generic' AND (payload_json LIKE '%\"tool\":\"%s1_thread_send\"%'
                     OR payload_json LIKE '%\"tool\":\"' || ?5 || '\"%'))
             THEN payload_json END,
             kind NOT IN ('thought', 'plan') AND payload_json NOT LIKE '%\"tool\":\"' || ?4 || '\"%'
         FROM thread_items WHERE thread_id = ?1 AND first_seq < ?2 ORDER BY first_seq DESC",
    )?;
    let mut rows = statement.query(params![
        thread.as_str(),
        before.map_or(i64::MAX, |anchor| anchor.seq),
        open.as_ref().map(TurnId::as_str),
        COMPACTION_TOOL,
        GOAL_TOOL,
    ])?;
    let mut told: HashSet<TurnId> = before
        .and_then(|anchor| anchor.turn.clone())
        .into_iter()
        .collect();
    let window = HistoryWindow::LEAD;
    let mut items = Vec::new();
    let mut bytes = 0;
    let mut omitted = None;
    while let Some(row) = rows.next()? {
        let turn: TurnId = row.id(0)?;
        let Some(json) = row.get::<_, Option<String>>(2)? else {
            if row.get(3)? {
                omitted = Some(turn);
            }
            continue;
        };
        let mut item: Item = serde_json::from_str(&json)?;
        let wake =
            matches!(&item.body, ItemBody::UserMsg { client_msg_id: Some(id), .. } if id.is_wake());
        if wake && !told.contains(&turn) && open.as_ref() != Some(&turn) {
            continue;
        }
        bytes += json.len();
        if items.len() == window.items as usize || (!items.is_empty() && bytes > window.bytes) {
            return Ok((items, true));
        }
        item.ordinal = Some(row.unsigned(1)?);
        item.omits_steps = omitted.take().as_ref() == Some(&turn);
        tool_images::project_item(&mut item);
        item.compact_command();
        told.insert(turn);
        items.push(item);
    }
    Ok((items, false))
}

struct Anchor {
    seq: i64,
    turn: Option<TurnId>,
}

fn has_prompt_ahead(
    conn: &Connection,
    thread: &ThreadId,
    through: i64,
    remaining: usize,
) -> StoreResult<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM (
             SELECT kind FROM thread_items WHERE thread_id = ?1 AND first_seq <= ?2
             ORDER BY first_seq DESC LIMIT ?3
         ) WHERE kind = 'user_msg')",
        )?
        .query_row(params![thread.as_str(), through, remaining as i64], |row| {
            row.get(0)
        })?)
}

impl TimelineReader<'_> {
    pub(crate) fn git_progress_through(
        &self,
        thread: &ThreadId,
        seq: u64,
    ) -> StoreResult<Vec<GitActionProgressEvent>> {
        row::json_filter_map(
            self.0,
            "SELECT payload_json FROM thread_events INDEXED BY idx_events_item
             WHERE thread_id = ?1 AND item_id IS NULL AND event_type = 'git_action_progress'
               AND seq <= ?2 ORDER BY seq",
            params![thread.as_str(), row::to_db(seq)],
            |event: ThreadEvent| match event {
                ThreadEvent::GitActionProgress { progress } => Some(*progress),
                other => {
                    tracing::error!(thread = %thread, event = other.event_type(), "invalid Git progress row");
                    None
                }
            },
        )
    }

    pub(crate) fn replay(
        &self,
        thread: &ThreadId,
        after_seq: u64,
        limit: u32,
    ) -> StoreResult<Option<Vec<(u64, ThreadEvent)>>> {
        let Ok(after) = i64::try_from(after_seq) else {
            return Ok(None);
        };
        let (raw, ordinals) = {
            let conn = self.0;
            let (last, pruned): (i64, i64) = conn.query_row(
                "SELECT last_seq, events_pruned_to FROM threads WHERE thread_id = ?1",
                [thread.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            if after >= last {
                return Ok((after == last).then(Vec::new));
            }
            if after < pruned {
                return Ok(None);
            }
            let mut select = conn.prepare_cached(
                "SELECT e.seq, octet_length(e.payload_json), e.payload_json, i.first_seq
                 FROM thread_events e LEFT JOIN thread_items i
                   ON i.thread_id = e.thread_id AND i.item_id = e.item_id
                 WHERE e.thread_id = ?1 AND e.seq > ?2 ORDER BY e.seq LIMIT (?3 + 1)",
            )?;
            let mut rows = select.query(params![thread.as_str(), after, limit])?;
            let mut bytes = 0;
            let mut raw = Vec::new();
            let mut ordinals = Vec::new();
            while let Some(row) = rows.next()? {
                bytes += row.unsigned(1)? as usize + 96;
                if raw.len() == limit as usize || bytes > REPLAY_BYTES {
                    return Ok(None);
                }
                raw.push((row.unsigned(0)?, row.get(2)?));
                ordinals.push(row.get::<_, Option<i64>>(3)?.map(row::from_db));
            }
            (raw, ordinals)
        };
        let mut events = decode_events(raw)?;
        for ((_, event), ordinal) in events.iter_mut().zip(ordinals) {
            if let Some(item) = event.item_mut() {
                item.ordinal = ordinal;
            }
        }
        Ok(Some(events))
    }

    pub(crate) fn is_lead(&self, thread: &ThreadId) -> StoreResult<bool> {
        Ok(self
            .0
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM workstreams WHERE thread_id = ?1)")?
            .query_row([thread.as_str()], |r| r.get(0))?)
    }

    pub(crate) fn snapshot_page(
        &self,
        thread: &ThreadId,
        limit: u32,
        compact: bool,
    ) -> StoreResult<(u64, Vec<Item>, bool)> {
        let last_seq = self.last_seq(thread)?;
        let (items, has_more) = projected_items(self.0, thread, None, limit, compact)?;
        Ok((last_seq, self.with_pending(thread, items)?, has_more))
    }

    pub(crate) fn lead_snapshot(&self, thread: &ThreadId) -> StoreResult<(u64, Vec<Item>, bool)> {
        let last_seq = self.last_seq(thread)?;
        let (items, has_more) = lead_items(self.0, thread, None)?;
        Ok((last_seq, self.with_pending(thread, items)?, has_more))
    }

    fn last_seq(&self, thread: &ThreadId) -> StoreResult<u64> {
        self.0
            .query_row(
                "SELECT last_seq FROM threads WHERE thread_id = ?1",
                [thread.as_str()],
                |r| r.unsigned(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound("thread"))
    }

    fn with_pending(&self, thread: &ThreadId, mut items: Vec<Item>) -> StoreResult<Vec<Item>> {
        let pending = queue::pending_messages(self.0, thread)?;
        items.reverse();
        items.extend(pending);
        Ok(items)
    }

    fn anchor(&self, thread: &ThreadId, before_item: &ItemId) -> StoreResult<Anchor> {
        let anchor = self
            .0
            .query_row(
                "SELECT first_seq, turn_id FROM thread_items WHERE thread_id = ?1 AND item_id = ?2",
                params![thread.as_str(), before_item.as_str()],
                |r| {
                    Ok(Anchor {
                        seq: r.get(0)?,
                        turn: Some(r.id(1)?),
                    })
                },
            )
            .optional()?;
        match anchor {
            Some(anchor) => Ok(anchor),
            None if queue::pending_messages(self.0, thread)?
                .iter()
                .any(|item| &item.item_id == before_item) =>
            {
                Ok(Anchor {
                    seq: i64::MAX,
                    turn: None,
                })
            }
            None => Err(StoreError::NotFound("item")),
        }
    }

    pub(crate) fn history_page(
        &self,
        thread: &ThreadId,
        before_item: &ItemId,
        limit: u32,
        compact: bool,
    ) -> StoreResult<(Vec<Item>, bool)> {
        let anchor = self.anchor(thread, before_item)?;
        let (mut items, has_more) =
            projected_items(self.0, thread, Some(anchor.seq), limit, compact)?;
        items.reverse();
        Ok((items, has_more))
    }

    pub(crate) fn lead_history(
        &self,
        thread: &ThreadId,
        before_item: &ItemId,
    ) -> StoreResult<(Vec<Item>, bool)> {
        let anchor = self.anchor(thread, before_item)?;
        let (mut items, has_more) = lead_items(self.0, thread, Some(&anchor))?;
        items.reverse();
        Ok((items, has_more))
    }

    pub(crate) fn turn_items(&self, thread: &ThreadId, turn: &TurnId) -> StoreResult<Vec<Item>> {
        let mut statement = self.0.prepare_cached(
            "SELECT payload_json, first_seq FROM thread_items
             WHERE thread_id = ?1 AND turn_id = ?2 ORDER BY first_seq DESC LIMIT ?3",
        )?;
        let window = HistoryWindow::RECENT;
        let mut rows =
            statement.query(params![thread.as_str(), turn.as_str(), window.turn_items])?;
        let mut items = Vec::new();
        let mut bytes = 0;
        while let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            bytes += json.len();
            if !items.is_empty() && bytes > window.bytes {
                break;
            }
            let mut item: Item = serde_json::from_str(&json)?;
            item.ordinal = Some(row.unsigned(1)?);
            tool_images::project_item(&mut item);
            item.compact_command();
            items.push(item);
        }
        items.reverse();
        Ok(items)
    }

    pub(crate) fn item_ordinal(&self, thread: &ThreadId, item: &str) -> StoreResult<Option<u64>> {
        Ok(self
            .0
            .query_row(
                "SELECT first_seq FROM thread_items WHERE thread_id = ?1 AND item_id = ?2",
                params![thread.as_str(), item],
                |r| r.unsigned(0),
            )
            .optional()?)
    }
}

pub(super) fn messages_in(
    conn: &Connection,
    thread: &ThreadId,
    turn: &TurnId,
) -> StoreResult<Vec<ItemBody>> {
    let items: Vec<Item> = row::json_list(
        conn,
        "SELECT payload_json FROM thread_items
         WHERE thread_id = ?1 AND turn_id = ?2 AND kind = 'user_msg' ORDER BY first_seq",
        params![thread.as_str(), turn.as_str()],
    )?;
    Ok(items.into_iter().map(|item| item.body).collect())
}

impl Store {
    pub(crate) fn append_git_progress(
        &self,
        thread: &ThreadId,
        event: &ThreadEvent,
        at: Timestamp,
    ) -> StoreResult<u64> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let seq = next_seq(&tx, thread)?;
        insert_event(&tx, thread, seq, event, at)?;
        tx.execute(
            "UPDATE threads SET last_seq = ?2 WHERE thread_id = ?1",
            params![thread.as_str(), row::to_db(seq)],
        )?;
        let output = matches!(
            event,
            ThreadEvent::GitActionProgress { progress }
                if matches!(progress.progress, GitActionProgressKind::HookOutput { .. })
        );
        let limit = if output {
            GIT_OUTPUT_EVENT_LIMIT
        } else {
            GIT_LIFECYCLE_EVENT_LIMIT
        };
        tx.execute(
            "DELETE FROM thread_events WHERE rowid IN (
                 SELECT rowid FROM thread_events INDEXED BY idx_events_item
                 WHERE thread_id = ?1 AND item_id IS NULL AND event_type = 'git_action_progress'
                   AND (json_extract(payload_json, '$.progress.kind') = 'hook_output') = ?2
                 ORDER BY seq DESC LIMIT -1 OFFSET ?3)",
            params![thread.as_str(), output, limit],
        )?;
        tx.commit()?;
        Ok(seq)
    }

    #[cfg(test)]
    pub(crate) fn git_progress_through(
        &self,
        thread: &ThreadId,
        seq: u64,
    ) -> StoreResult<Vec<GitActionProgressEvent>> {
        self.read_timeline(|reader| reader.git_progress_through(thread, seq))
    }

    pub fn append(
        &self,
        thread: &ThreadId,
        event: &ThreadEvent,
        at: Timestamp,
    ) -> StoreResult<u64> {
        self.append_with_item(thread, event, event.item(), at)
    }

    pub fn append_with_item(
        &self,
        thread: &ThreadId,
        event: &ThreadEvent,
        item: Option<&Item>,
        at: Timestamp,
    ) -> StoreResult<u64> {
        self.record(thread, event, item, at, false)
            .map(|(seq, _)| seq)
    }

    pub fn finish_message(
        &self,
        thread: &ThreadId,
        item: &Item,
        at: Timestamp,
    ) -> StoreResult<u64> {
        self.append_live(thread, &mut ThreadEvent::for_item(item.clone()), at)
    }

    pub(crate) fn append_live(
        &self,
        thread: &ThreadId,
        event: &mut ThreadEvent,
        at: Timestamp,
    ) -> StoreResult<u64> {
        let (seq, ordinal) = self.record(thread, event, event.item(), at, true)?;
        if let Some(item) = event.item_mut() {
            item.ordinal = ordinal;
        }
        Ok(seq)
    }

    fn record(
        &self,
        thread: &ThreadId,
        event: &ThreadEvent,
        item: Option<&Item>,
        at: Timestamp,
        compact_deltas: bool,
    ) -> StoreResult<(u64, Option<u64>)> {
        let image = self.capture_viewed_image(thread, item)?;
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let position = append_positioned(&tx, thread, event, item, at)?;
        if let Some((id, image)) = image {
            tx.execute(
                "INSERT INTO viewed_images (thread_id, item_id, mime_type, data) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(thread_id, item_id) DO NOTHING",
                params![thread.as_str(), id.as_str(), image.mime_type, image.data],
            )?;
        }
        if compact_deltas
            && let ThreadEvent::AgentMsg { item } | ThreadEvent::Thought { item } = event
        {
            tx.execute(
                "DELETE FROM thread_events WHERE thread_id = ?1 AND item_id = ?2 AND event_type = 'agent_delta'",
                params![thread.as_str(), item.item_id.as_str()],
            )?;
        }
        tx.commit()?;
        Ok(position)
    }

    fn capture_viewed_image<'a>(
        &self,
        thread: &ThreadId,
        item: Option<&'a Item>,
    ) -> StoreResult<Option<(&'a ItemId, ImageBytes)>> {
        let Some(item) = item else { return Ok(None) };
        let Some(path) = item.viewed_image() else {
            return Ok(None);
        };
        if self
            .item(thread, &item.item_id)?
            .is_some_and(|old| old.viewed_image().is_some())
        {
            return Ok(None);
        }
        if self.cloud_host(thread)?.is_some() {
            return Ok(None);
        }
        match self
            .thread_workspace(thread)
            .and_then(|root| files::read_image_bytes(&root, path))
        {
            Ok(image) => Ok(Some((&item.item_id, image))),
            Err(error) => {
                tracing::debug!(%thread, item = %item.item_id, code = ?error.code, "viewed image unavailable");
                Ok(None)
            }
        }
    }

    pub(crate) fn viewed_image(
        &self,
        thread: &ThreadId,
        item: &ItemId,
    ) -> StoreResult<Option<ImageBytes>> {
        self.read_timeline(|reader| {
            Ok(reader.0.query_row(
                "SELECT mime_type, data FROM viewed_images WHERE thread_id = ?1 AND item_id = ?2",
                params![thread.as_str(), item.as_str()],
                |row| Ok(ImageBytes { mime_type: row.get(0)?, data: row.get(1)? }),
            ).optional()?)
        })
    }

    pub fn compact_item_events(
        &self,
        thread: &ThreadId,
        item_id: &ItemId,
        keep_seq: u64,
    ) -> StoreResult<usize> {
        Ok(self.conn.locked().execute(
            "DELETE FROM thread_events WHERE thread_id = ?1 AND item_id = ?2 AND event_type = 'item' AND seq < ?3",
            params![thread.as_str(), item_id.as_str(), row::to_db(keep_seq)],
        )?)
    }

    pub fn events_after(
        &self,
        thread: &ThreadId,
        after_seq: u64,
        limit: u32,
    ) -> StoreResult<Vec<(u64, ThreadEvent)>> {
        let rows = row::list(
            &self.conn.locked(),
            "SELECT seq, payload_json FROM thread_events WHERE thread_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
            params![thread.as_str(), row::to_db(after_seq), limit],
            |r| Ok((r.unsigned(0)?, r.get::<_, String>(1)?)),
        )?;
        decode_events(rows)
    }

    pub(crate) fn replay(
        &self,
        thread: &ThreadId,
        after_seq: u64,
        limit: u32,
    ) -> StoreResult<Option<Vec<(u64, ThreadEvent)>>> {
        self.read_timeline(|reader| reader.replay(thread, after_seq, limit))
    }

    pub fn snapshot(&self, thread: &ThreadId, limit: u32) -> StoreResult<(u64, Vec<Item>, bool)> {
        self.snapshot_page(thread, limit, false)
    }

    pub(crate) fn snapshot_page(
        &self,
        thread: &ThreadId,
        limit: u32,
        compact: bool,
    ) -> StoreResult<(u64, Vec<Item>, bool)> {
        self.read_timeline(|reader| reader.snapshot_page(thread, limit, compact))
    }

    pub fn history(
        &self,
        thread: &ThreadId,
        before_item: &ItemId,
        limit: u32,
    ) -> StoreResult<(Vec<Item>, bool)> {
        self.history_page(thread, before_item, limit, false)
    }

    pub(crate) fn history_page(
        &self,
        thread: &ThreadId,
        before_item: &ItemId,
        limit: u32,
        compact: bool,
    ) -> StoreResult<(Vec<Item>, bool)> {
        self.read_timeline(|reader| reader.history_page(thread, before_item, limit, compact))
    }

    pub(crate) fn item_ordinal(&self, thread: &ThreadId, item: &str) -> StoreResult<Option<u64>> {
        self.read_timeline(|reader| reader.item_ordinal(thread, item))
    }

    pub fn item(&self, thread: &ThreadId, item_id: &ItemId) -> StoreResult<Option<Item>> {
        let json: Option<String> = self
            .conn
            .locked()
            .query_row(
                "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND item_id = ?2",
                params![thread.as_str(), item_id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    pub fn timeline(&self, thread: &ThreadId) -> StoreResult<Vec<Item>> {
        row::json_list(
            &self.conn.locked(),
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1 ORDER BY first_seq ASC",
            params![thread.as_str()],
        )
    }

    pub(crate) fn item_count(&self, thread: &ThreadId) -> StoreResult<u64> {
        item_count(&self.conn.locked(), thread)
    }

    pub(crate) fn has_user_message(&self, thread: &ThreadId) -> StoreResult<bool> {
        Ok(self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg')",
            [thread.as_str()],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn first_request(&self, thread: &ThreadId) -> StoreResult<Option<String>> {
        let item: Option<Item> = self
            .conn
            .locked()
            .query_row(
                "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg'
                 ORDER BY first_seq LIMIT 1",
                [thread.as_str()],
                |row| row.json(0),
            )
            .optional()?;
        Ok(item.and_then(|item| match item.body {
            ItemBody::UserMsg { text, .. } => Some(text),
            _ => None,
        }))
    }

    pub(crate) fn latest_agent_message(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Option<Item>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND kind = 'agent_msg' AND turn_id = ?2
             ORDER BY first_seq DESC LIMIT 1",
                params![thread.as_str(), turn.as_str()],
                |row| row.json(0),
            )
            .optional()?)
    }

    pub(crate) fn latest_system_item(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Option<Item>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND kind = 'system' AND turn_id = ?2
             ORDER BY first_seq DESC LIMIT 1",
                params![thread.as_str(), turn.as_str()],
                |row| row.json(0),
            )
            .optional()?)
    }

    pub(crate) fn question_item(
        &self,
        thread: &ThreadId,
        request: &RequestId,
    ) -> StoreResult<Option<Item>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND kind = 'question'
               AND json_extract(payload_json, '$.request_id') = ?2",
                params![thread.as_str(), request.as_str()],
                |row| row.json(0),
            )
            .optional()?)
    }

    pub(crate) fn spoken_since(
        &self,
        thread: &ThreadId,
        since: Timestamp,
    ) -> StoreResult<Vec<Item>> {
        let mut items: Vec<Item> = row::json_list(
            &self.conn.locked(),
            "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND kind IN ('user_msg', 'agent_msg')
               AND turn_id IN (SELECT turn_id FROM turns WHERE thread_id = ?1
                   AND started_at >= ?2 AND rolled_back_at IS NULL)
             ORDER BY first_seq DESC LIMIT 60",
            params![thread.as_str(), since],
        )?;
        items.reverse();
        Ok(items)
    }

    pub(crate) fn latest_delegation(
        &self,
        parent: &ThreadId,
        child: &ThreadId,
    ) -> StoreResult<Option<Item>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND kind = 'delegation'
               AND json_extract(payload_json, '$.child_thread_id') = ?2
             ORDER BY first_seq DESC LIMIT 1",
                params![parent.as_str(), child.as_str()],
                |row| row.json(0),
            )
            .optional()?)
    }

    pub(crate) fn attachment_items(&self, thread: &ThreadId) -> StoreResult<Vec<Item>> {
        row::json_list(
            &self.conn.locked(),
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg'
             AND json_array_length(payload_json, '$.attachments') > 0 ORDER BY first_seq",
            [thread.as_str()],
        )
    }

    pub(crate) fn visit_handoff_items(
        &self,
        thread: &ThreadId,
        current: &TurnId,
        mut include: impl FnMut(&Item) -> bool,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        let mut stmt = conn.prepare(
            "SELECT i.payload_json FROM thread_items i
             LEFT JOIN turns t ON t.turn_id=i.turn_id AND t.thread_id=i.thread_id
             WHERE i.thread_id=?1 AND i.turn_id!=?2 AND t.rolled_back_at IS NULL
             AND i.kind IN ('user_msg','agent_msg','sent_message','edit_diff','proposed_plan','context_reset')
             ORDER BY i.first_seq DESC",
        )?;
        let mut rows = stmt.query(params![thread.as_str(), current.as_str()])?;
        while let Some(row) = rows.next()? {
            let item: Item = row.json(0)?;
            if matches!(item.body, ItemBody::ContextReset { handoff: None, .. }) || !include(&item)
            {
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn visit_side_chat_messages(
        &self,
        transfer: &ContextTransfer,
        mut include: impl FnMut(&Item) -> bool,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        let mut stmt = conn.prepare(&format!(
            "SELECT i.payload_json FROM thread_items i
             JOIN turns t ON t.turn_id = i.turn_id AND t.thread_id = i.thread_id
             LEFT JOIN turns fork ON fork.turn_id = ?2 AND fork.thread_id = i.thread_id
                  AND fork.rolled_back_at IS NULL
             WHERE i.thread_id = ?1 AND {IS_MESSAGE} AND t.rolled_back_at IS NULL
               AND (fork.turn_id IS NULL OR (t.started_at, t.rowid) <= (fork.started_at, fork.rowid))
             ORDER BY i.first_seq DESC"
        ))?;
        let mut rows = stmt.query(params![
            transfer.source_thread_id.as_str(),
            transfer.source_run_id.as_ref().map(TurnId::as_str)
        ])?;
        while let Some(row) = rows.next()? {
            if !include(&row.json(0)?) {
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn message_items(&self, thread: &ThreadId) -> StoreResult<Vec<Item>> {
        row::json_list(
            &self.conn.locked(),
            &format!(
                "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND {IS_MESSAGE} ORDER BY first_seq"
            ),
            [thread.as_str()],
        )
    }

    pub(crate) fn user_wrote_before(
        &self,
        thread: &ThreadId,
        turn: Option<&TurnId>,
    ) -> StoreResult<Option<Timestamp>> {
        let conn = self.conn.locked();
        let mut read = conn.prepare_cached(
            "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND kind = 'user_msg' AND turn_id IS NOT ?2
             ORDER BY first_seq DESC",
        )?;
        let mut rows = read.query(params![thread.as_str(), turn.map(TurnId::as_str)])?;
        while let Some(row) = rows.next()? {
            let item: Item = row.json(0)?;
            if item.body.is_user_authored() {
                return Ok(Some(item.created_at));
            }
        }
        Ok(None)
    }

    pub(crate) fn messages_of_turn(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Vec<ItemBody>> {
        messages_in(&self.conn.locked(), thread, turn)
    }

    pub(crate) fn question_items(&self, thread: &ThreadId) -> StoreResult<Vec<Item>> {
        row::json_list(
            &self.conn.locked(),
            "SELECT payload_json FROM thread_items
             WHERE thread_id = ?1 AND kind = 'question' ORDER BY first_seq",
            [thread.as_str()],
        )
    }

    pub(crate) fn has_pending_question(&self, thread: &ThreadId) -> StoreResult<bool> {
        Ok(pending_questions(&self.conn.locked(), thread)? > 0)
    }

    pub(crate) fn open_question_ids(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Vec<RequestId>> {
        let conn = self.conn.locked();
        let mut stmt = conn.prepare(
            "SELECT json_extract(payload_json, '$.request_id') FROM thread_items
             WHERE thread_id = ?1 AND turn_id = ?2 AND kind = 'question'
             AND json_extract(payload_json, '$.status') IN ('pending', 'running')
             ORDER BY first_seq",
        )?;
        let ids = stmt
            .query_map([thread.as_str(), turn.as_str()], |row| {
                row.get::<_, String>(0)
            })?
            .map(|id| id.map(RequestId::from_raw))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }

    pub(crate) fn timeline_page(
        &self,
        thread: &ThreadId,
        item_id: Option<&ItemId>,
        activity: bool,
        after: Option<i64>,
        before: Option<usize>,
        limit: usize,
    ) -> StoreResult<TimelinePage> {
        let conn = self.conn.locked();
        let total = item_count(&conn, thread)?;
        let approvals = conn.query_row(
            "SELECT count(*) FROM pending_permissions WHERE thread_id = ?1 AND status = 'pending'",
            [thread.as_str()],
            |row| row.unsigned(0),
        )?;
        let newest_first = before.is_some() || after.is_none();
        let mut page = TimelinePage {
            item_count: total,
            pending_requests: (approvals + pending_questions(&conn, thread)?) as usize,
            items: Vec::new(),
            newest_first,
            has_earlier: false,
            has_more: false,
        };
        if let Some(id) = item_id {
            let found = conn
                .query_row(
                    "SELECT (SELECT count(*) FROM thread_items
                         WHERE thread_id = ?1 AND first_seq < i.first_seq), i.payload_json
                 FROM thread_items i WHERE i.thread_id = ?1 AND i.item_id = ?2",
                    params![thread.as_str(), id.as_str()],
                    |row| Ok((row.unsigned(0)? as usize, row.json(1)?)),
                )
                .optional()?;
            page.items.extend(found);
            return Ok(page);
        }
        let order = if newest_first { "DESC" } else { "ASC" };
        let mut index = conn.prepare(&format!(
            "SELECT rowid, {IS_MESSAGE} FROM thread_items WHERE thread_id = ?1 ORDER BY first_seq {order}"
        ))?;
        let mut payload = conn.prepare("SELECT payload_json FROM thread_items WHERE rowid = ?1")?;
        let rows = index.query_map([thread.as_str()], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, bool>(1)?))
        })?;
        for (offset, row) in rows.enumerate() {
            let (rowid, message) = row?;
            if !activity && !message {
                continue;
            }
            let position = if newest_first {
                total as usize - 1 - offset
            } else {
                offset
            };
            if before.is_some_and(|end| position >= end) {
                page.has_more = true;
                continue;
            }
            if after.is_some_and(|start| position as i64 <= start) {
                page.has_earlier = true;
                if newest_first {
                    break;
                }
                continue;
            }
            if page.items.len() == limit {
                page.has_earlier |= newest_first;
                page.has_more |= !newest_first;
                break;
            }
            let item = payload.query_row([rowid], |row| row.json(0))?;
            page.items.push((position, item));
        }
        Ok(page)
    }

    pub fn raw_event_types(&self, thread: &ThreadId) -> StoreResult<Vec<(u64, String)>> {
        let conn = self.conn.locked();
        row::list(
            &conn,
            "SELECT seq, event_type FROM thread_events WHERE thread_id = ?1 ORDER BY seq",
            [thread.as_str()],
            |r| Ok((r.unsigned(0)?, r.get::<_, String>(1)?)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::git_action::{GitActionProgressStream, GitStackedAction};
    use s1_protocol::ids::ClientMsgId;
    use s1_protocol::item::ActionCode;
    use s1_protocol::workstream::{Workstream, WorkstreamLook};

    fn busy_lead(store: &Store, rounds: usize) -> (ThreadId, Vec<TurnId>) {
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let thread = store
            .create_thread(fixtures::new_thread(project.project_id), 1)
            .unwrap()
            .thread_id;
        let stream = Workstream::new(WorkstreamLook::default(), PermissionMode::Auto);
        workstreams::write(&store.conn.locked(), &thread, &stream).unwrap();
        let mut turns = Vec::new();
        let mut at = 2;
        let mut write = |turn: &TurnId, body: ItemBody| {
            at += 1;
            let item = Item::new(turn.clone(), ItemStatus::Completed, body, at);
            store
                .append(&thread, &ThreadEvent::for_item(item), at)
                .unwrap();
        };
        let user = |wake: bool| ItemBody::UserMsg {
            text: "Go".into(),
            client_msg_id: Some(if wake {
                ClientMsgId::from_raw(format!("s1-wake:{}", TurnId::new()))
            } else {
                ClientMsgId::new()
            }),
            delegated_from: None,
            moved_from: None,
            attachments: Vec::new(),
            context: None,
            selection: None,
        };
        for round in 0..rounds {
            for wake in [false, true, true] {
                let turn = TurnId::new();
                write(&turn, user(wake));
                for _ in 0..4 {
                    let result = Some(serde_json::json!("x".repeat(2_000)));
                    write(
                        &turn,
                        ItemBody::generic(ActionCode::Call, "lookup", None, result),
                    );
                }
                if !wake || round % 2 == 0 {
                    let text = format!("Round {round}");
                    write(&turn, ItemBody::AgentMsg { text });
                }
                turns.push(turn);
            }
        }
        (thread, turns)
    }

    #[test]
    fn a_lead_page_marks_where_it_leaves_steps_out() {
        let store = Store::open_in_memory().unwrap();
        let (thread, _) = busy_lead(&store, 0);
        let mut at = 10;
        let mut play = |kinds: &[&str]| {
            let turn = TurnId::new();
            for kind in kinds {
                at += 1;
                let text = String::from(*kind);
                let body = match *kind {
                    "ask" => ItemBody::UserMsg {
                        text,
                        client_msg_id: Some(ClientMsgId::new()),
                        delegated_from: None,
                        moved_from: None,
                        attachments: Vec::new(),
                        context: None,
                        selection: None,
                    },
                    "thought" => ItemBody::Thought {
                        text,
                        duration_ms: None,
                    },
                    "plan" => ItemBody::Plan { entries: vec![] },
                    "compaction" => ItemBody::compaction(),
                    "call" => ItemBody::generic(ActionCode::Call, "lookup", None, None),
                    "goal" => ItemBody::generic(ActionCode::Call, GOAL_TOOL, None, None),
                    "send" => ItemBody::generic(
                        ActionCode::Call,
                        "mcp__s1code__s1_thread_send",
                        None,
                        None,
                    ),
                    "run" => serde_json::from_value(
                        serde_json::json!({"kind": "exec_command", "command": "ls"}),
                    )
                    .unwrap(),
                    _ => ItemBody::AgentMsg { text },
                };
                let item = Item::new(turn.clone(), ItemStatus::Completed, body, at);
                store
                    .append(&thread, &ThreadEvent::for_item(item), at)
                    .unwrap();
            }
        };
        play(&["ask", "one", "thought", "plan", "compaction", "two"]);
        play(&[
            "ask", "one", "run", "thought", "two", "send", "three", "call",
        ]);
        play(&["ask", "goal", "call", "one"]);
        let (_, items, _) = store
            .read_timeline(|reader| reader.lead_snapshot(&thread))
            .unwrap();
        let told: Vec<_> = items
            .iter()
            .map(|item| {
                let name = match &item.body {
                    ItemBody::UserMsg { .. } => "ask",
                    ItemBody::AgentMsg { text } => text.as_str(),
                    ItemBody::Generic { tool, .. } if tool == GOAL_TOOL => "goal",
                    _ => "send",
                };
                (name, item.omits_steps)
            })
            .collect();
        assert_eq!(
            told,
            [
                ("ask", false),
                ("one", false),
                ("two", false),
                ("ask", false),
                ("one", true),
                ("two", false),
                ("send", false),
                ("three", true),
                ("ask", false),
                ("goal", true),
                ("one", false),
            ]
        );
    }

    #[test]
    fn a_lead_opens_on_messages_and_reads_the_steps_of_one_turn_on_demand() {
        let store = Store::open_in_memory().unwrap();
        let (thread, turns) = busy_lead(&store, 60);
        let read = |before: Option<&ItemId>| {
            store
                .read_timeline(|reader| match before {
                    None => {
                        let (_, items, more) = reader.lead_snapshot(&thread)?;
                        Ok((items, more))
                    }
                    Some(before) => reader.lead_history(&thread, before),
                })
                .unwrap()
        };
        let (first, more) = read(None);
        assert_eq!(first.len(), HistoryWindow::LEAD.items as usize);
        assert!(more);
        let said = |items: &[Item]| {
            let told = |item: &&Item| matches!(item.body, ItemBody::AgentMsg { .. });
            items.iter().filter(told).count()
        };
        assert!(said(&first) >= 35, "{}", said(&first));
        assert!(serde_json::to_vec(&first).unwrap().len() < 60 * 1024);

        let mut all = first;
        while let (mut earlier, more) = read(Some(&all[0].item_id))
            && !earlier.is_empty()
        {
            earlier.extend(all);
            all = earlier;
            if !more {
                break;
            }
        }
        assert_eq!(said(&all), 60 + 2 * 30);
        assert_eq!(all.len() - said(&all), 60 + 2 * 30);
        assert!(all.is_sorted_by_key(|item| item.ordinal));

        let steps = store
            .read_timeline(|reader| reader.turn_items(&thread, &turns[1]))
            .unwrap();
        assert_eq!(steps.len(), 6);
        assert!(steps.iter().all(|item| item.ordinal.is_some()));
        assert!(
            store
                .read_timeline(|reader| reader.is_lead(&thread))
                .unwrap()
        );
    }

    #[test]
    fn git_progress_prunes_only_its_own_class_and_replays_through_the_snapshot() {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let create = || {
            store
                .create_thread(fixtures::new_thread(project.project_id.clone()), 1)
                .unwrap()
                .thread_id
        };
        let thread = create();
        let other = create();
        let append = |id: &ThreadId, action_id: &str, progress| {
            let event = ThreadEvent::GitActionProgress {
                progress: Box::new(GitActionProgressEvent {
                    action_id: action_id.into(),
                    action: GitStackedAction::Commit,
                    cwd: "/w".into(),
                    progress,
                }),
            };
            assert!(event.item_id().is_none());
            store.append_git_progress(id, &event, 2).unwrap()
        };
        let start = || GitActionProgressKind::ActionStarted { phases: vec![] };
        append(&other, "other", start());
        let turn = TurnId::new();
        store
            .append(
                &thread,
                &ThreadEvent::TurnStarted {
                    turn_id: turn.clone(),
                    trigger: TurnTrigger::User,
                    at: 2,
                },
                2,
            )
            .unwrap();
        let item = Item::new(
            turn,
            ItemStatus::Completed,
            ItemBody::AgentMsg { text: "hi".into() },
            3,
        );
        store
            .append(&thread, &ThreadEvent::for_item(item), 3)
            .unwrap();
        append(
            &thread,
            "output",
            GitActionProgressKind::HookOutput {
                hook_name: None,
                stream: GitActionProgressStream::Stdout,
                text: "ok".into(),
            },
        );
        for i in 0..GIT_LIFECYCLE_EVENT_LIMIT {
            append(&thread, &i.to_string(), start());
        }
        let last = append(&thread, "later", start());
        let retained = store.git_progress_through(&thread, last - 1).unwrap();
        assert_eq!(retained.len(), GIT_LIFECYCLE_EVENT_LIMIT as usize);
        assert_eq!(retained[0].action_id, "output");
        assert_eq!(retained[1].action_id, "1");
        assert_eq!(
            store
                .git_progress_through(&thread, last)
                .unwrap()
                .last()
                .unwrap()
                .action_id,
            "later"
        );
        assert_eq!(
            store.git_progress_through(&other, last).unwrap()[0].action_id,
            "other"
        );
        assert_eq!(
            &store.raw_event_types(&thread).unwrap()[..2],
            &[(1, "turn_started".into()), (2, "agent_msg".into())]
        );
    }
}
