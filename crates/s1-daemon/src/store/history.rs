use super::*;

fn owns(conn: &Connection, id: &ThreadId, instance: &str, native: &str) -> StoreResult<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM threads WHERE thread_id=?1 OR (context_agent_id=?2 AND agent_session_id=?3))",params![id.as_str(),instance,native],|r|r.get(0))?)
}

impl Store {
    pub(crate) fn owns_history(
        &self,
        id: &ThreadId,
        instance: &str,
        native: &str,
    ) -> StoreResult<bool> {
        owns(&self.conn.locked(), id, instance, native)
    }
    pub(crate) fn import_history(
        &self,
        thread: &mut ThreadSummary,
        expected_root: &str,
        native: &str,
        items: Vec<(Timestamp, ItemBody)>,
    ) -> StoreResult<bool> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE project_id=?1 AND workspace_root=?2)",
            params![thread.project_id.as_str(), expected_root],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreError::NotFound("project"));
        }
        if owns(&tx, &thread.thread_id, &thread.agent_id, native)? {
            return Ok(false);
        }
        threads::insert_thread(&tx, thread, BranchName::Final, None)?;
        tx.execute(
            "UPDATE threads SET agent_session_id=?2, context_agent_id=agent_id WHERE thread_id=?1",
            params![thread.thread_id.as_str(), native],
        )?;
        append_messages(&tx, thread, items)?;
        tx.commit()?;
        Ok(true)
    }
}

pub(super) fn append_messages(
    tx: &rusqlite::Transaction<'_>,
    thread: &mut ThreadSummary,
    items: Vec<(Timestamp, ItemBody)>,
) -> StoreResult<()> {
    thread.latest_user_message_at = items
        .iter()
        .filter_map(|(at, body)| body.is_user_authored().then_some(*at))
        .max();
    tx.execute(
        "UPDATE threads SET latest_user_message_at=?2 WHERE thread_id=?1",
        params![thread.thread_id.as_str(), thread.latest_user_message_at],
    )?;
    let mut turn = TurnId::new();
    for (at, body) in items {
        let user = matches!(body, ItemBody::UserMsg { .. });
        if user {
            turn = TurnId::new();
        }
        let item = Item::new(turn.clone(), ItemStatus::Completed, body, at);
        let event = if user {
            ThreadEvent::UserMsg { item: item.clone() }
        } else {
            ThreadEvent::AgentMsg { item: item.clone() }
        };
        thread.last_seq = append_in(
            tx,
            &thread.thread_id,
            &event,
            Some(&item),
            thread.updated_at,
        )?;
    }
    Ok(())
}
