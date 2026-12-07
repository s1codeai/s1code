use super::*;

fn projected_items<P: rusqlite::Params>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> StoreResult<Vec<Item>> {
    let mut items: Vec<Item> = row::json_list(conn, sql, params)?;
    items.iter_mut().for_each(tool_images::project_item);
    Ok(items)
}

impl Store {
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
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let seq = append_in(&tx, thread, event, item, at)?;
        tx.commit()?;
        Ok(seq)
    }

    pub fn finish_message(
        &self,
        thread: &ThreadId,
        item: &Item,
        at: Timestamp,
    ) -> StoreResult<u64> {
        let event = ThreadEvent::for_item(item.clone());
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let seq = append_in(&tx, thread, &event, Some(item), at)?;
        tx.execute(
            "DELETE FROM thread_events WHERE thread_id = ?1 AND item_id = ?2 AND event_type = 'agent_delta'",
            params![thread.as_str(), item.item_id.as_str()],
        )?;
        tx.commit()?;
        Ok(seq)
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
        let rows: Vec<(u64, String)> = row::list(
            &self.conn.locked(),
            "SELECT seq, payload_json FROM thread_events
             WHERE thread_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
            params![thread.as_str(), row::to_db(after_seq), limit],
            |r| Ok((r.unsigned(0)?, r.get(1)?)),
        )?;
        let mut out = Vec::new();
        for (seq, json) in rows {
            let mut event = serde_json::from_str(&json)?;
            if let ThreadEvent::Item { item } = &mut event {
                tool_images::project_item(item);
            }
            out.push((seq, event));
        }
        Ok(out)
    }

    pub fn event_count_after(&self, thread: &ThreadId, after_seq: u64) -> StoreResult<u64> {
        Ok(self.conn.locked().query_row(
            "SELECT count(*) FROM thread_events WHERE thread_id = ?1 AND seq > ?2",
            params![thread.as_str(), row::to_db(after_seq)],
            |r| r.unsigned(0),
        )?)
    }

    pub fn snapshot(&self, thread: &ThreadId, limit: u32) -> StoreResult<(u64, Vec<Item>, bool)> {
        let conn = self.conn.locked();
        let last_seq = conn
            .query_row(
                "SELECT last_seq FROM threads WHERE thread_id = ?1",
                [thread.as_str()],
                |r| r.unsigned(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound("thread"))?;
        let mut items = projected_items(
            &conn,
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1
             ORDER BY first_seq DESC LIMIT ?2",
            params![thread.as_str(), limit + 1],
        )?;
        if let Some(pending) = queue::pending_initial(&conn, thread)? {
            items.insert(0, pending);
        }
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        items.reverse();
        Ok((last_seq, items, has_more))
    }

    pub fn history(
        &self,
        thread: &ThreadId,
        before_item: &ItemId,
        limit: u32,
    ) -> StoreResult<(Vec<Item>, bool)> {
        let conn = self.conn.locked();
        let anchor: Option<i64> = conn
            .query_row(
                "SELECT first_seq FROM thread_items WHERE thread_id = ?1 AND item_id = ?2",
                params![thread.as_str(), before_item.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        let anchor = match anchor {
            Some(seq) => seq,
            None if queue::pending_initial(&conn, thread)?
                .is_some_and(|item| &item.item_id == before_item) =>
            {
                i64::MAX
            }
            None => return Err(StoreError::NotFound("item")),
        };
        let mut items = projected_items(
            &conn,
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND first_seq < ?2
             ORDER BY first_seq DESC LIMIT ?3",
            params![thread.as_str(), anchor, limit + 1],
        )?;
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        items.reverse();
        Ok((items, has_more))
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
