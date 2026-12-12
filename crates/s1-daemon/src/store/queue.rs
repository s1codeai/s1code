use rusqlite::{OptionalExtension, Row, params};
use s1_protocol::attachment::Attachment;
use s1_protocol::context::MessageContext;
use s1_protocol::event::ThreadEvent;
use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId, TurnId};
use s1_protocol::item::{ContextResetReason, DelegatedFrom, Item, ItemBody, ItemStatus};
use s1_protocol::model::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::row::{self, RowExt};
use super::{Store, StoreResult, append_in, bump_thread, insert_event, next_seq, upsert_item};

use crate::sync::LockExt;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessage {
    pub queue_id: String,
    pub thread_id: ThreadId,
    pub client_msg_id: Option<ClientMsgId>,
    pub item_id: ItemId,
    pub turn_id: TurnId,
    pub text: String,
    pub delegated_from: Option<DelegatedFrom>,
    pub fresh_context: bool,
    pub output_schema: Option<Value>,
    pub own_turn: bool,
    pub attachments: Vec<Attachment>,
    pub context: Option<MessageContext>,
    pub created_at: Timestamp,
}

pub(crate) enum QueueMutation<'a> {
    Edit(&'a QueuedMessage, &'a str),
    Remove(&'a str),
    Clear,
}

impl QueuedMessage {
    pub(super) fn pending_item(&self) -> Item {
        self.user_item(&self.turn_id, ItemStatus::Pending, self.created_at)
    }

    fn user_item(&self, turn: &TurnId, status: ItemStatus, at: Timestamp) -> Item {
        Item {
            item_id: self.item_id.clone(),
            turn_id: turn.clone(),
            status,
            body: ItemBody::UserMsg {
                text: self.text.clone(),
                client_msg_id: self.client_msg_id.clone(),
                delegated_from: self.delegated_from.clone(),
                attachments: self.attachments.clone(),
                context: self.context.clone(),
            },
            created_at: if self.client_msg_id.as_ref()
                == Some(&ClientMsgId::initial(&self.thread_id))
            {
                self.created_at
            } else {
                at
            },
            updated_at: at,
        }
    }
}

pub(super) fn pending_initial(
    conn: &rusqlite::Connection,
    thread: &ThreadId,
) -> StoreResult<Option<Item>> {
    let row = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM thread_queue WHERE thread_id=?1 AND client_msg_id=?2"),
            params![thread.as_str(), ClientMsgId::initial(thread).as_str()],
            QueueRow::read,
        )
        .optional()?;
    row.map(QueueRow::into_entry)
        .transpose()
        .map(|entry| entry.map(|entry| entry.pending_item()))
}

#[derive(Serialize, Deserialize)]
struct QueuePayload {
    item_id: ItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn_id: Option<TurnId>,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delegated_from: Option<DelegatedFrom>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fresh_context: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_schema: Option<Value>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    own_turn: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<MessageContext>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Enqueued {
    New(Box<QueuedMessage>),
    Duplicate(ItemId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Back,
    Front,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewMessage {
    pub text: String,
    pub delegated_from: Option<DelegatedFrom>,
    pub fresh_context: bool,
    pub output_schema: Option<Value>,
    pub own_turn: bool,
    pub attachments: Vec<Attachment>,
    pub context: Option<MessageContext>,
    pub placement: Placement,
}

impl NewMessage {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

const COLUMNS: &str = "queue_id, thread_id, client_msg_id, payload_json, created_at";

struct QueueRow {
    queue_id: String,
    thread_id: ThreadId,
    client_msg_id: Option<ClientMsgId>,
    payload_json: String,
    created_at: Timestamp,
}

impl QueueRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            queue_id: row.get(0)?,
            thread_id: row.id(1)?,
            client_msg_id: row.id_opt(2)?,
            payload_json: row.get(3)?,
            created_at: row.get(4)?,
        })
    }

    fn into_entry(self) -> StoreResult<QueuedMessage> {
        let payload: QueuePayload = serde_json::from_str(&self.payload_json)?;
        Ok(QueuedMessage {
            turn_id: payload
                .turn_id
                .unwrap_or_else(|| TurnId::from_raw(self.queue_id.clone())),
            queue_id: self.queue_id,
            thread_id: self.thread_id,
            client_msg_id: self.client_msg_id,
            item_id: payload.item_id,
            text: payload.text,
            delegated_from: payload.delegated_from,
            fresh_context: payload.fresh_context,
            output_schema: payload.output_schema,
            own_turn: payload.own_turn,
            attachments: payload.attachments,
            context: payload.context,
            created_at: self.created_at,
        })
    }
}

fn payload_of(entry: &QueuedMessage) -> QueuePayload {
    QueuePayload {
        item_id: entry.item_id.clone(),
        turn_id: Some(entry.turn_id.clone()),
        text: entry.text.clone(),
        delegated_from: entry.delegated_from.clone(),
        fresh_context: entry.fresh_context,
        output_schema: entry.output_schema.clone(),
        own_turn: entry.own_turn,
        attachments: entry.attachments.clone(),
        context: entry.context.clone(),
    }
}

fn accepted_item(
    conn: &rusqlite::Connection,
    thread: &ThreadId,
    client_msg_id: &ClientMsgId,
) -> StoreResult<Option<ItemId>> {
    let delivered: Option<String> = conn
        .query_row(
            "SELECT item_id FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg'
                 AND json_extract(payload_json, '$.client_msg_id') = ?2",
            params![thread.as_str(), client_msg_id.as_str()],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(item_id) = delivered {
        return Ok(Some(ItemId::from_raw(item_id)));
    }
    let queued: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM thread_queue WHERE thread_id = ?1 AND client_msg_id = ?2",
            params![thread.as_str(), client_msg_id.as_str()],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(json) = queued {
        let payload: QueuePayload = serde_json::from_str(&json)?;
        return Ok(Some(payload.item_id));
    }
    Ok(None)
}

impl Store {
    pub(crate) fn can_seed_title(
        &self,
        thread: &ThreadId,
        seed: &str,
        message: &ClientMsgId,
    ) -> StoreResult<bool> {
        let conn = self.conn.locked();
        let title: Option<String> = conn.query_row(
            "SELECT title FROM threads WHERE thread_id = ?1 AND NOT title_renamed AND archived_at IS NULL",
            [thread.as_str()],
            |row| row.get(0),
        ).optional()?;
        let Some(title) = title else {
            return Ok(false);
        };
        if !crate::titles::replaceable_title(&title, seed) {
            return Ok(false);
        }
        for query in [
            "SELECT json_extract(payload_json,'$.client_msg_id'), json_extract(payload_json,'$.text'),
                    json_array_length(payload_json,'$.attachments')
             FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg' ORDER BY first_seq",
            "SELECT client_msg_id, json_extract(payload_json,'$.text'), json_array_length(payload_json,'$.attachments')
             FROM thread_queue WHERE thread_id = ?1 ORDER BY rowid",
        ] {
            let mut statement = conn.prepare(query)?;
            let mut rows = statement.query([thread.as_str()])?;
            while let Some(row) = rows.next()? {
                let has_attachments = row.get::<_, Option<i64>>(2)?.is_some_and(|count| count > 0);
                if has_attachments || !super::background::maintenance_command(&row.get::<_, String>(1)?) {
                    return Ok(row.id_opt::<ClientMsgId>(0)?.as_ref() == Some(message));
                }
            }
        }
        Ok(false)
    }

    pub(crate) fn accepted_item(
        &self,
        thread: &ThreadId,
        client_msg_id: &ClientMsgId,
    ) -> StoreResult<Option<ItemId>> {
        accepted_item(&self.conn.locked(), thread, client_msg_id)
    }

    pub fn enqueue_message(
        &self,
        thread: &ThreadId,
        client_msg_id: &ClientMsgId,
        text: &str,
        at: Timestamp,
    ) -> StoreResult<Enqueued> {
        self.enqueue(thread, client_msg_id, NewMessage::text(text), at)
    }

    pub fn enqueue(
        &self,
        thread: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
        at: Timestamp,
    ) -> StoreResult<Enqueued> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let result = Self::enqueue_in(&tx, thread, client_msg_id, message, at)?;
        tx.commit()?;
        Ok(result)
    }

    pub(super) fn enqueue_in(
        tx: &rusqlite::Transaction<'_>,
        thread: &ThreadId,
        client_msg_id: &ClientMsgId,
        message: NewMessage,
        at: Timestamp,
    ) -> StoreResult<Enqueued> {
        if let Some(item) = accepted_item(tx, thread, client_msg_id)? {
            return Ok(Enqueued::Duplicate(item));
        }
        let entry = QueuedMessage {
            queue_id: format!(
                "que_{}",
                ItemId::new().as_str().trim_start_matches(ItemId::PREFIX)
            ),
            thread_id: thread.clone(),
            client_msg_id: Some(client_msg_id.clone()),
            item_id: ItemId::new(),
            turn_id: TurnId::new(),
            text: message.text,
            delegated_from: message.delegated_from,
            own_turn: message.own_turn || message.fresh_context || message.output_schema.is_some(),
            fresh_context: message.fresh_context,
            output_schema: message.output_schema,
            attachments: message.attachments,
            context: message.context,
            created_at: at,
        };
        if !crate::mcp::wake::is_wake(&entry) {
            Store::dismiss_restart(tx, thread)?;
        }
        let position: i64 = match message.placement {
            Placement::Back => tx.query_row(
                "SELECT COALESCE(MAX(position), 0) + 1 FROM thread_queue WHERE thread_id = ?1",
                [thread.as_str()],
                |r| r.get(0),
            )?,
            Placement::Front => tx.query_row(
                "SELECT COALESCE(MIN(position), 0) - 1 FROM thread_queue WHERE thread_id = ?1",
                [thread.as_str()],
                |r| r.get(0),
            )?,
        };
        tx.execute(
            "INSERT INTO thread_queue (queue_id, thread_id, kind, client_msg_id, payload_json,
                 created_at, position)
             VALUES (?1, ?2, 'user_msg', ?3, ?4, ?5, ?6)",
            params![
                entry.queue_id,
                thread.as_str(),
                client_msg_id.as_str(),
                serde_json::to_string(&payload_of(&entry))?,
                at,
                position
            ],
        )?;
        Ok(Enqueued::New(Box::new(entry)))
    }

    pub fn queued(&self, thread: &ThreadId) -> StoreResult<Vec<QueuedMessage>> {
        let rows = row::list(
            &self.conn.locked(),
            &format!(
                "SELECT {COLUMNS} FROM thread_queue WHERE thread_id = ?1 ORDER BY position, rowid"
            ),
            [thread.as_str()],
            QueueRow::read,
        )?;
        rows.into_iter().map(QueueRow::into_entry).collect()
    }

    pub fn next_queued(&self, thread: &ThreadId) -> StoreResult<Option<QueuedMessage>> {
        Ok(self.queued(thread)?.into_iter().next())
    }

    pub fn queued_run(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Option<QueuedMessage>> {
        Ok(self
            .queued(thread)?
            .into_iter()
            .find(|entry| entry.turn_id == *turn))
    }

    pub(crate) fn mutate_queue(
        &self,
        thread: &ThreadId,
        mutation: QueueMutation<'_>,
    ) -> StoreResult<(usize, Option<(u64, ThreadEvent)>)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let before = pending_initial(&tx, thread)?;
        let count = match mutation {
            QueueMutation::Edit(entry, text) => {
                let mut payload = payload_of(entry);
                payload.text = text.to_owned();
                tx.execute(
                    "UPDATE thread_queue SET payload_json=?3 WHERE thread_id=?1 AND queue_id=?2",
                    params![
                        thread.as_str(),
                        entry.queue_id,
                        serde_json::to_string(&payload)?
                    ],
                )?
            }
            QueueMutation::Remove(id) => tx.execute(
                "DELETE FROM thread_queue WHERE thread_id=?1 AND queue_id=?2",
                params![thread.as_str(), id],
            )?,
            QueueMutation::Clear => tx.execute(
                "DELETE FROM thread_queue WHERE thread_id=?1",
                [thread.as_str()],
            )?,
        };
        let mut update = None;
        if count != 0
            && let Some(before) = before
        {
            let after = pending_initial(&tx, thread)?;
            if after.as_ref() != Some(&before) {
                let event = match after {
                    Some(item) => ThreadEvent::UserMsg { item },
                    None => ThreadEvent::QueuedMessageRemoved {
                        item_id: before.item_id,
                    },
                };
                let seq = append_in(&tx, thread, &event, None, s1_protocol::model::now_ms())?;
                update = Some((seq, event));
            }
        }
        tx.commit()?;
        Ok((count, update))
    }

    pub fn edit_queued(&self, entry: &QueuedMessage, text: &str) -> StoreResult<()> {
        self.mutate_queue(&entry.thread_id, QueueMutation::Edit(entry, text))?;
        Ok(())
    }

    pub fn remove_queued(&self, queue_id: &str) -> StoreResult<bool> {
        let thread = self
            .conn
            .locked()
            .query_row(
                "SELECT thread_id FROM thread_queue WHERE queue_id=?1",
                [queue_id],
                |row| row.id::<ThreadId>(0),
            )
            .optional()?;
        let Some(thread) = thread else {
            return Ok(false);
        };
        Ok(self
            .mutate_queue(&thread, QueueMutation::Remove(queue_id))?
            .0
            != 0)
    }

    pub fn move_queued(
        &self,
        thread: &ThreadId,
        queue_id: &str,
        before: Option<&str>,
    ) -> StoreResult<()> {
        let mut order: Vec<String> = self
            .queued(thread)?
            .into_iter()
            .map(|entry| entry.queue_id)
            .filter(|id| id != queue_id)
            .collect();
        let index = before
            .and_then(|before| order.iter().position(|id| id == before))
            .unwrap_or(order.len());
        order.insert(index, queue_id.to_owned());
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        for (position, id) in order.iter().enumerate() {
            tx.execute(
                "UPDATE thread_queue SET position = ?2 WHERE queue_id = ?1",
                params![id, position as i64 + 1],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_queue(&self, thread: &ThreadId) -> StoreResult<usize> {
        Ok(self.mutate_queue(thread, QueueMutation::Clear)?.0)
    }

    pub fn queue_len(&self, thread: &ThreadId) -> StoreResult<u64> {
        Ok(self.conn.locked().query_row(
            "SELECT count(*) FROM thread_queue WHERE thread_id = ?1",
            [thread.as_str()],
            |r| r.unsigned(0),
        )?)
    }

    pub fn deliver_queued(
        &self,
        entry: &QueuedMessage,
        turn: &TurnId,
        at: Timestamp,
    ) -> StoreResult<Vec<(u64, ThreadEvent)>> {
        let item = entry.user_item(turn, ItemStatus::Completed, at);
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let thread = entry.thread_id.as_str();
        let changed_agent: bool = tx.query_row(
            "SELECT context_agent_id IS NOT NULL AND context_agent_id != agent_id
             FROM threads WHERE thread_id = ?1",
            [thread],
            |row| row.get(0),
        )?;
        let reset = entry.fresh_context || changed_agent;
        tx.execute(
            "UPDATE threads SET context_agent_id = agent_id,
             agent_session_id = CASE WHEN ?2 THEN NULL ELSE agent_session_id END
             WHERE thread_id = ?1",
            params![thread, reset],
        )?;
        let mut items = Vec::new();
        if reset {
            items.push(Item::new(
                turn.clone(),
                ItemStatus::Completed,
                ItemBody::ContextReset {
                    reason: ContextResetReason::UserRequested,
                },
                at,
            ));
        }
        items.push(item);
        let mut events = Vec::with_capacity(items.len());
        let first_seq = next_seq(&tx, &entry.thread_id)?;
        for (offset, item) in items.into_iter().enumerate() {
            let seq = first_seq + offset as u64;
            upsert_item(&tx, &entry.thread_id, &item, seq)?;
            let event = ThreadEvent::for_item(item);
            insert_event(&tx, &entry.thread_id, seq, &event, at)?;
            events.push((seq, event));
        }
        tx.execute(
            "DELETE FROM thread_queue WHERE queue_id = ?1",
            [&entry.queue_id],
        )?;
        bump_thread(&tx, &entry.thread_id, first_seq + u64::from(reset), at)?;
        tx.commit()?;
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::permission::PermissionMode;

    use super::*;
    use crate::store::NewThread;

    fn thread(store: &Store) -> ThreadId {
        let project = store.create_project("/tmp/q", "q", None, 0).unwrap();
        store
            .create_thread(
                NewThread {
                    permission_mode: PermissionMode::FullAccess,
                    ..crate::store::fixtures::new_thread(project.project_id)
                },
                0,
            )
            .unwrap()
            .thread_id
    }

    fn push(store: &Store, thread: &ThreadId, text: &str, placement: Placement) -> QueuedMessage {
        let message = NewMessage {
            placement,
            ..NewMessage::text(text)
        };
        match store
            .enqueue(thread, &ClientMsgId::from_raw(text), message, 1)
            .unwrap()
        {
            Enqueued::New(entry) => *entry,
            Enqueued::Duplicate(_) => panic!("duplicate"),
        }
    }

    fn texts(store: &Store, thread: &ThreadId) -> Vec<String> {
        store
            .queued(thread)
            .unwrap()
            .into_iter()
            .map(|entry| entry.text)
            .collect()
    }

    #[test]
    fn only_the_first_non_maintenance_prompt_can_seed_a_title() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        let compact = push(&store, &id, "/compact", Placement::Back);
        store.deliver_queued(&compact, &compact.turn_id, 2).unwrap();
        let first = push(&store, &id, "First prompt", Placement::Back);
        let later = push(&store, &id, "Follow up", Placement::Back);
        let eligible = |entry: &QueuedMessage, seed| {
            store
                .can_seed_title(&id, seed, entry.client_msg_id.as_ref().unwrap())
                .unwrap()
        };
        assert!(!eligible(&first, "Different title"));
        assert!(eligible(&first, "t"));
        assert!(!eligible(&later, "t"));
        store.deliver_queued(&first, &first.turn_id, 3).unwrap();
        assert!(!eligible(&later, "t"));
        store
            .update_thread(
                &s1_protocol::ops::ThreadUpdateParams {
                    title: Some("First prompt".into()),
                    ..s1_protocol::ops::ThreadUpdateParams::new(id.clone())
                },
                4,
            )
            .unwrap();
        assert!(!eligible(&first, "First prompt"));
    }

    #[test]
    fn pending_initial_snapshot_tracks_edits_and_withdrawal_before_delivery() {
        use s1_client_core::thread::ThreadState;
        use s1_protocol::ops::ThreadSubscription;

        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        let Enqueued::New(first) = store
            .enqueue_message(&id, &ClientMsgId::initial(&id), "Original prompt", 1)
            .unwrap()
        else {
            panic!("expected new entry")
        };
        store
            .enqueue_message(&id, &ClientMsgId::new(), "Later prompt", 2)
            .unwrap();
        let (snapshot_seq, items, has_more) = store.snapshot(&id, 100).unwrap();
        assert_eq!(items, [first.pending_item()]);
        let mut view = ThreadState::new(id.clone());
        view.apply_subscription(ThreadSubscription::Snapshot {
            snapshot_seq,
            items,
            turns: Vec::new(),
            has_more,
            git_action_progress: vec![],
        });
        let (_, update) = store
            .mutate_queue(&id, QueueMutation::Edit(&first, "Edited prompt"))
            .unwrap();
        let (seq, event) = update.unwrap();
        assert!(!view.apply(seq, event).list_changed);
        assert_eq!(
            view.items().cloned().collect::<Vec<_>>(),
            store.snapshot(&id, 100).unwrap().1
        );
        let (_, update) = store
            .mutate_queue(&id, QueueMutation::Remove(&first.queue_id))
            .unwrap();
        let (seq, event) = update.unwrap();
        assert!(view.apply(seq, event).list_changed);
        assert_eq!(view.items().count(), 0);
        assert!(store.snapshot(&id, 100).unwrap().1.is_empty());
        assert_eq!(store.queue_len(&id).unwrap(), 1);
    }

    #[test]
    fn queue_keeps_placement_order_and_moves_entries() {
        let store = Store::open_in_memory().unwrap();
        let thread = thread(&store);
        let a = push(&store, &thread, "a", Placement::Back);
        push(&store, &thread, "b", Placement::Back);
        let front = push(&store, &thread, "front", Placement::Front);
        assert_eq!(texts(&store, &thread), ["front", "a", "b"]);
        store.move_queued(&thread, &front.queue_id, None).unwrap();
        assert_eq!(texts(&store, &thread), ["a", "b", "front"]);
        store
            .move_queued(&thread, &front.queue_id, Some(&a.queue_id))
            .unwrap();
        assert_eq!(texts(&store, &thread), ["front", "a", "b"]);
        let found = store.queued_run(&thread, &a.turn_id).unwrap().unwrap();
        store.edit_queued(&found, "a2").unwrap();
        assert!(store.remove_queued(&front.queue_id).unwrap());
        assert_eq!(texts(&store, &thread), ["a2", "b"]);
        assert_eq!(
            store.next_queued(&thread).unwrap().unwrap().turn_id,
            a.turn_id
        );
    }
}
