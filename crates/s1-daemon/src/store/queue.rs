use rusqlite::{OptionalExtension, Row, params};
use s1_protocol::attachment::Attachment;
use s1_protocol::context::MessageContext;
use s1_protocol::event::ThreadEvent;
use s1_protocol::handoff::Origin;
use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId, TurnId};
use s1_protocol::item::{ContextResetReason, DelegatedFrom, Item, ItemBody, ItemStatus};
use s1_protocol::model::{Capabilities, ThreadSummary, Timestamp};
use s1_protocol::ops::ThreadUpdateParams;
use s1_protocol::task::InteractionMode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::row::{self, RowExt};
use super::{Store, StoreResult, append_in, bump_thread, insert_event, next_seq, upsert_item};

use crate::sync::LockExt;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Box<QueuedTransition>>,
    pub queue_id: String,
    pub thread_id: ThreadId,
    pub client_msg_id: Option<ClientMsgId>,
    pub item_id: ItemId,
    pub turn_id: TurnId,
    pub text: String,
    pub delegated_from: Option<DelegatedFrom>,
    pub moved_from: Option<Box<Origin>>,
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
    Resume(&'a str),
    Move(&'a str, Option<&'a str>),
    Restore(&'a RemovedMessage),
    Clear,
}

pub(crate) struct RemovedMessage {
    pub entry: QueuedMessage,
    pub held: bool,
    pub before: Option<String>,
}

impl QueuedMessage {
    pub(crate) fn transfers_history(&self) -> bool {
        !self.fresh_context && self.changes_agent()
    }

    pub(crate) fn changes_agent(&self) -> bool {
        self.transition
            .as_ref()
            .is_some_and(|change| change.handoff.from.agent_id != change.handoff.to.agent_id)
    }

    pub(crate) fn is_user_authored(&self) -> bool {
        self.delegated_from.is_none()
            && self.moved_from.is_none()
            && !crate::mcp::wake::is_wake(self)
    }

    pub(crate) fn is_maintenance(&self) -> bool {
        self.attachments.is_empty() && super::background::maintenance_command(&self.text)
    }

    pub(crate) fn pending_event(&self) -> ThreadEvent {
        ThreadEvent::UserMsg {
            item: self.pending_item(),
        }
    }

    fn pending_item(&self) -> Item {
        let mut item = self.user_item(&self.turn_id, ItemStatus::Pending, self.created_at);
        if let ItemBody::UserMsg { selection, .. } = &mut item.body {
            *selection = self
                .transition
                .as_ref()
                .map(|change| Box::new(change.handoff.to.clone()));
        }
        item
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
                moved_from: self.moved_from.clone(),
                attachments: self.attachments.clone(),
                context: self.context.clone(),
                selection: None,
            },
            created_at: if self.client_msg_id.as_ref()
                == Some(&ClientMsgId::initial(&self.thread_id))
            {
                self.created_at
            } else {
                at
            },
            updated_at: at,
            ordinal: None,
            phase: None,
            omits_steps: false,
        }
    }
}

pub(super) fn queued_in(
    conn: &rusqlite::Connection,
    thread: &ThreadId,
) -> StoreResult<Vec<QueuedMessage>> {
    row::list(
        conn,
        &format!(
            "SELECT {COLUMNS} FROM thread_queue WHERE thread_id = ?1 ORDER BY position, rowid"
        ),
        [thread.as_str()],
        QueueRow::read,
    )?
    .into_iter()
    .map(QueueRow::into_entry)
    .collect()
}

pub(super) fn pending_messages(
    conn: &rusqlite::Connection,
    thread: &ThreadId,
) -> StoreResult<Vec<Item>> {
    let rows = row::list(
        conn,
        &format!(
            "SELECT {COLUMNS} FROM thread_queue WHERE thread_id=?1 AND (kind IN ('follow_up','held') OR client_msg_id=?2
                OR (client_msg_id LIKE 's1-task:%' AND EXISTS(SELECT 1 FROM delegated_tasks
                    JOIN workstreams ON workstreams.thread_id = parent_thread_id WHERE child_thread_id=?1)))
             ORDER BY position, rowid"
        ),
        params![thread.as_str(), ClientMsgId::initial(thread).as_str()],
        QueueRow::read,
    )?;
    rows.into_iter()
        .map(|row| Ok(row.into_entry()?.pending_item()))
        .collect()
}

#[derive(Serialize, Deserialize)]
struct QueuePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transition: Option<Box<QueuedTransition>>,
    item_id: ItemId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn_id: Option<TurnId>,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delegated_from: Option<DelegatedFrom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moved_from: Option<Box<Origin>>,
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
    New(Box<QueuedMessage>, Option<u64>),
    Duplicate(ItemId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Back,
    Front,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dispatch {
    pub configuration: u64,
    pub digest: [u8; 32],
    pub session: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedTransition {
    pub handoff: s1_protocol::item::ModelHandoff,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
}

impl QueuedTransition {
    pub fn changes_model(&self) -> bool {
        let pair = &self.handoff;
        pair.from.agent_id != pair.to.agent_id || pair.from.model_id != pair.to.model_id
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewMessage {
    pub transition: Option<Box<QueuedTransition>>,
    pub dispatch: Option<Dispatch>,
    pub show_pending: bool,
    pub text: String,
    pub delegated_from: Option<DelegatedFrom>,
    pub moved_from: Option<Box<Origin>>,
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
const UNSTARTED: &str = "NOT EXISTS (SELECT 1 FROM turns t WHERE t.ended_at IS NULL
     AND t.turn_id = COALESCE(json_extract(thread_queue.payload_json,'$.turn_id'), thread_queue.queue_id))";

struct QueueRow {
    queue_id: String,
    thread_id: ThreadId,
    client_msg_id: Option<ClientMsgId>,
    payload_json: String,
    created_at: Timestamp,
}

fn next_position(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    placement: Placement,
) -> StoreResult<i64> {
    let next = match placement {
        Placement::Back => {
            "SELECT COALESCE(MAX(position), 0) + 1 FROM thread_queue WHERE thread_id = ?1"
        }
        Placement::Front => {
            "SELECT COALESCE(MIN(position), 0) - 1 FROM thread_queue WHERE thread_id = ?1"
        }
    };
    Ok(tx.query_row(next, [thread.as_str()], |r| r.get(0))?)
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
            transition: payload.transition,
            turn_id: payload
                .turn_id
                .unwrap_or_else(|| TurnId::from_raw(self.queue_id.clone())),
            queue_id: self.queue_id,
            thread_id: self.thread_id,
            client_msg_id: self.client_msg_id,
            item_id: payload.item_id,
            text: payload.text,
            delegated_from: payload.delegated_from,
            moved_from: payload.moved_from,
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
        transition: entry.transition.clone(),
        item_id: entry.item_id.clone(),
        turn_id: Some(entry.turn_id.clone()),
        text: entry.text.clone(),
        delegated_from: entry.delegated_from.clone(),
        moved_from: entry.moved_from.clone(),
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
        .prepare_cached(
            "SELECT item_id FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg'
                 AND json_extract(payload_json, '$.client_msg_id') = ?2",
        )?
        .query_row(params![thread.as_str(), client_msg_id.as_str()], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(item_id) = delivered {
        return Ok(Some(ItemId::from_raw(item_id)));
    }
    let queued: Option<String> = conn
        .prepare_cached(
            "SELECT payload_json FROM thread_queue WHERE thread_id = ?1 AND client_msg_id = ?2",
        )?
        .query_row(params![thread.as_str(), client_msg_id.as_str()], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(json) = queued {
        let payload: QueuePayload = serde_json::from_str(&json)?;
        return Ok(Some(payload.item_id));
    }
    Ok(None)
}

fn dispatch_current(
    conn: &rusqlite::Connection,
    thread: &ThreadId,
    item: &ItemId,
) -> StoreResult<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT NOT EXISTS(SELECT 1 FROM dispatches m WHERE m.item_id=?2 AND
              (m.thread_id!=t.thread_id OR m.configuration!=t.configuration_revision OR
               (m.session_id IS NOT NULL AND NOT EXISTS (
                 SELECT 1 FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
                 WHERE s.id=m.session_id AND s.revoked_at IS NULL AND d.revoked_at IS NULL))))
             FROM threads t WHERE thread_id=?1",
        )?
        .query_row(params![thread.as_str(), item.as_str()], |r| r.get(0))?)
}

fn queued_text(conn: &rusqlite::Connection, entry: &QueuedMessage) -> StoreResult<String> {
    conn.prepare_cached(
        "SELECT json_extract(payload_json,'$.text') FROM thread_queue WHERE thread_id=?1 AND queue_id=?2",
    )?
    .query_row(params![entry.thread_id.as_str(), entry.queue_id], |r| r.get(0))
    .optional()?
    .ok_or(super::StoreError::ThreadChanged)
}

fn move_in(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    queue_id: &str,
    before: Option<&str>,
) -> StoreResult<usize> {
    let mut order: Vec<String> = row::list(
        tx,
        "SELECT queue_id FROM thread_queue WHERE thread_id=?1 ORDER BY position, rowid",
        [thread.as_str()],
        |row| row.get(0),
    )?;
    let Some(old) = order.iter().position(|id| id == queue_id) else {
        return Ok(0);
    };
    let moved = order.remove(old);
    let index = before
        .and_then(|before| order.iter().position(|id| id == before))
        .unwrap_or(order.len());
    order.insert(index, moved);
    for (position, id) in order.iter().enumerate() {
        tx.execute(
            "UPDATE thread_queue SET position = ?2 WHERE queue_id = ?1",
            params![id, position as i64 + 1],
        )?;
    }
    Ok(1)
}

fn restore_in(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    removed: &RemovedMessage,
) -> StoreResult<usize> {
    let entry = &removed.entry;
    tx.execute(
        "INSERT INTO thread_queue (queue_id, thread_id, kind, client_msg_id, payload_json, created_at, position)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
        params![
            entry.queue_id,
            thread.as_str(),
            if removed.held { "held" } else { "follow_up" },
            entry.client_msg_id.as_ref().map(ClientMsgId::as_str),
            serde_json::to_string(&payload_of(entry))?,
            entry.created_at,
        ],
    )?;
    move_in(tx, thread, &entry.queue_id, removed.before.as_deref())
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

    pub(crate) fn dispatch_replay(
        &self,
        thread: &ThreadId,
        id: &ClientMsgId,
        digest: &[u8; 32],
    ) -> StoreResult<Option<ItemId>> {
        let conn = self.conn.locked();
        let recorded: Option<(Vec<u8>, String)> = conn
            .prepare_cached(
                "SELECT digest,item_id FROM dispatches WHERE thread_id=?1 AND client_msg_id=?2",
            )?
            .query_row(params![thread.as_str(), id.as_str()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let Some((old, item)) = recorded else {
            return Ok(None);
        };
        if old != digest {
            return Err(super::StoreError::AlreadyExists);
        }
        let active = accepted_item(&conn, thread, id)?;
        if active.as_ref().is_none_or(|a| a.as_str() != item) {
            return Err(super::StoreError::AlreadyResolved);
        }
        Ok(active)
    }

    pub(crate) fn dispatch_current(&self, thread: &ThreadId, item: &ItemId) -> StoreResult<bool> {
        dispatch_current(&self.conn.locked(), thread, item)
    }

    pub(crate) fn dispatchable<'a>(
        &self,
        thread: &ThreadId,
        messages: impl IntoIterator<Item = &'a ItemId>,
    ) -> StoreResult<(ThreadSummary, Vec<ItemId>)> {
        let conn = self.conn.locked();
        let mut refused = Vec::new();
        for item in messages {
            if !dispatch_current(&conn, thread, item)? {
                refused.push(item.clone());
            }
        }
        Ok((super::threads::read_thread(&conn, thread)?, refused))
    }

    pub(super) fn carry_dispatches(
        tx: &rusqlite::Transaction<'_>,
        thread: &ThreadId,
        session: Option<&str>,
        configuration: u64,
    ) -> StoreResult<()> {
        tx.execute(
            "UPDATE dispatches SET configuration=(SELECT configuration_revision FROM threads WHERE thread_id=?1)
             WHERE thread_id=?1 AND configuration=?2
             AND (session_id IS ?3 OR
              (SELECT device_id FROM auth_sessions WHERE id=session_id)=(SELECT device_id FROM auth_sessions WHERE id=?3))",
            params![thread.as_str(), row::to_db(configuration), session],
        )?;
        Ok(())
    }

    pub(crate) fn accepted_item(
        &self,
        thread: &ThreadId,
        client_msg_id: &ClientMsgId,
    ) -> StoreResult<Option<ItemId>> {
        accepted_item(&self.conn.locked(), thread, client_msg_id)
    }

    pub(crate) fn start_queued_turn(
        &self,
        entry: &mut QueuedMessage,
        at: Timestamp,
    ) -> StoreResult<()> {
        use s1_protocol::event::TurnTrigger;
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let text = queued_text(&tx, entry)?;
        let (thread, turn) = (&entry.thread_id, &entry.turn_id);
        Self::insert_turn(&tx, thread, turn, TurnTrigger::User, at, 0)?;
        tx.commit()?;
        entry.text = text;
        Ok(())
    }

    fn select_in(
        tx: &rusqlite::Transaction<'_>,
        entry: &mut QueuedMessage,
        caps: &Capabilities,
        at: Timestamp,
    ) -> StoreResult<bool> {
        let id = &entry.thread_id;
        let current = super::threads::read_thread(tx, id)?;
        let Some(change) = &mut entry.transition else {
            return Ok(false);
        };
        if current.archived || !dispatch_current(tx, id, &entry.item_id)? {
            return Ok(false);
        }
        change.handoff.from = (&current).into();
        let selected = &change.handoff.to;
        let patch = ThreadUpdateParams {
            agent_id: Some(selected.agent_id.clone()),
            model_id: Some(selected.model_id.clone()),
            effort: Some(selected.options.effort.clone().unwrap_or_default()),
            service_tier: Some(selected.options.service_tier.clone().unwrap_or_default()),
            interaction_mode: (!caps.plan).then_some(InteractionMode::Default),
            permission_mode: Some(caps.narrow(current.permission_mode)),
            ..ThreadUpdateParams::new(id.clone())
        };
        let session: Option<String> = tx
            .query_row(
                "SELECT session_id FROM dispatches WHERE item_id=?1",
                [entry.item_id.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        super::threads::patch_thread(tx, &patch, false, at)?;
        let configuration = current.organization.configuration;
        Self::carry_dispatches(tx, id, session.as_deref(), configuration)?;
        Ok(true)
    }

    pub(crate) fn select_queued(
        &self,
        entry: &mut QueuedMessage,
        caps: &Capabilities,
        at: Timestamp,
    ) -> StoreResult<Option<ThreadSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if !Self::select_in(&tx, entry, caps, at)? {
            return Ok(None);
        }
        let updated = super::threads::read_thread(&tx, &entry.thread_id)?;
        tx.commit()?;
        Ok(Some(updated))
    }

    pub(crate) fn start_selected_turn(
        &self,
        entry: &mut QueuedMessage,
        caps: &Capabilities,
        at: Timestamp,
    ) -> StoreResult<Option<ThreadSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        entry.text = queued_text(&tx, entry)?;
        let applied = Self::select_in(&tx, entry, caps, at)?;
        let id = &entry.thread_id;
        Self::insert_turn(
            &tx,
            id,
            &entry.turn_id,
            s1_protocol::event::TurnTrigger::User,
            at,
            0,
        )?;
        let updated = applied
            .then(|| super::threads::read_thread(&tx, id))
            .transpose()?;
        tx.commit()?;
        Ok(updated)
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
            if message.dispatch.is_some() {
                return Err(super::StoreError::AlreadyExists);
            }
            return Ok(Enqueued::Duplicate(item));
        }
        super::handoff::writable(tx, thread)?;
        let entry = QueuedMessage {
            transition: message.transition,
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
            moved_from: message.moved_from,
            own_turn: message.own_turn || message.fresh_context || message.output_schema.is_some(),
            fresh_context: message.fresh_context,
            output_schema: message.output_schema,
            attachments: message.attachments,
            context: message.context,
            created_at: at,
        };
        if let Some(Dispatch {
            configuration,
            digest,
            session,
        }) = message.dispatch
        {
            let inserted = tx.prepare_cached(
                "INSERT INTO dispatches(thread_id,client_msg_id,digest,item_id,configuration,session_id)
                 SELECT thread_id,?2,?3,?4,configuration_revision,?6 FROM threads
                 WHERE thread_id=?1 AND configuration_revision=?5 AND archived_at IS NULL AND
                     (?6 IS NULL OR EXISTS(SELECT 1 FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
                       WHERE s.id=?6 AND s.revoked_at IS NULL AND d.revoked_at IS NULL AND s.expires_at>?7))",
            )?.execute(params![
                    thread.as_str(),
                    client_msg_id.as_str(),
                    digest,
                    entry.item_id.as_str(),
                    row::to_db(configuration),session,at
                ])?;
            if inserted == 0 {
                return Err(super::StoreError::ThreadChanged);
            }
        }
        if !crate::mcp::wake::is_wake(&entry) {
            Store::dismiss_restart(tx, thread)?;
        }
        super::threads::reopen_done(tx, thread, at)?;
        if entry.is_user_authored() {
            tx.execute(
                "UPDATE threads SET latest_user_message_at = ?2 WHERE thread_id = ?1",
                params![thread.as_str(), at],
            )?;
            tx.execute(
                "UPDATE thread_queue SET kind='follow_up' WHERE thread_id=?1 AND kind='held'",
                [thread.as_str()],
            )?;
            tx.execute(
                "UPDATE workstreams SET went_on = 0 WHERE thread_id = ?1",
                [thread.as_str()],
            )?;
            tx.execute(
                &format!(
                    "DELETE FROM thread_queue
                     WHERE thread_id = ?1 AND client_msg_id = ?2 AND {UNSTARTED}"
                ),
                params![thread.as_str(), ClientMsgId::opening().as_str()],
            )?;
        }
        let position = next_position(tx, thread, message.placement)?;
        tx.execute(
            "INSERT INTO thread_queue (queue_id, thread_id, kind, client_msg_id, payload_json,
                 created_at, position)
             VALUES (?1, ?2, ?7, ?3, ?4, ?5, ?6)",
            params![
                entry.queue_id,
                thread.as_str(),
                client_msg_id.as_str(),
                serde_json::to_string(&payload_of(&entry))?,
                at,
                position,
                if message.show_pending {
                    "follow_up"
                } else {
                    "user_msg"
                },
            ],
        )?;
        let seq = message
            .show_pending
            .then(|| append_in(tx, thread, &entry.pending_event(), None, at))
            .transpose()?;
        Ok(Enqueued::New(Box::new(entry), seq))
    }

    pub fn queued(&self, thread: &ThreadId) -> StoreResult<Vec<QueuedMessage>> {
        queued_in(&self.conn.locked(), thread)
    }

    pub fn next_queued(&self, thread: &ThreadId) -> StoreResult<Option<QueuedMessage>> {
        self.conn.locked().prepare_cached(&format!(
            "SELECT {COLUMNS} FROM thread_queue WHERE thread_id=?1 AND kind!='held' ORDER BY position,rowid LIMIT 1"
        ))?.query_row([thread.as_str()], QueueRow::read).optional()?.map(QueueRow::into_entry).transpose()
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
    ) -> StoreResult<(usize, Vec<(u64, ThreadEvent)>)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        super::handoff::writable(&tx, thread)?;
        let before = pending_messages(&tx, thread)?;
        let reorder = matches!(
            mutation,
            QueueMutation::Move(..) | QueueMutation::Restore(..)
        );
        let count = match mutation {
            QueueMutation::Edit(entry, text) => {
                let mut payload = payload_of(entry);
                payload.text = text.to_owned();
                tx.execute(
                    &format!(
                        "UPDATE thread_queue SET payload_json=?3 WHERE thread_id=?1 AND queue_id=?2 AND {UNSTARTED}"
                    ),
                    params![
                        thread.as_str(),
                        entry.queue_id,
                        serde_json::to_string(&payload)?
                    ],
                )?
            }
            QueueMutation::Resume(id) => tx.execute(
                "UPDATE thread_queue SET kind='follow_up' WHERE thread_id=?1 AND queue_id=?2 AND kind IN ('follow_up','held')",
                params![thread.as_str(), id],
            )?,
            QueueMutation::Remove(id) => tx.execute(
                &format!(
                    "DELETE FROM thread_queue WHERE thread_id=?1 AND queue_id=?2 AND {UNSTARTED}"
                ),
                params![thread.as_str(), id],
            )?,
            QueueMutation::Move(id, before) => move_in(&tx, thread, id, before)?,
            QueueMutation::Restore(removed) => restore_in(&tx, thread, removed)?,
            QueueMutation::Clear => tx.execute(
                &format!("DELETE FROM thread_queue WHERE thread_id=?1 AND {UNSTARTED}"),
                [thread.as_str()],
            )?,
        };
        let mut updates = Vec::new();
        if count != 0 {
            let after = pending_messages(&tx, thread)?;
            let at = s1_protocol::model::now_ms();
            let mut publish = |event| -> StoreResult<()> {
                let seq = append_in(&tx, thread, &event, None, at)?;
                updates.push((seq, event));
                Ok(())
            };
            let reordered = reorder && before != after;
            for item in &before {
                if reordered || !after.iter().any(|next| next.item_id == item.item_id) {
                    publish(ThreadEvent::QueuedMessageRemoved {
                        item_id: item.item_id.clone(),
                    })?;
                }
            }
            for item in after {
                if reordered || !before.contains(&item) {
                    publish(ThreadEvent::UserMsg { item })?;
                }
            }
        }
        tx.commit()?;
        Ok((count, updates))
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

    pub(crate) fn removable(&self, entry: QueuedMessage) -> StoreResult<RemovedMessage> {
        let rows: Vec<(String, String)> = row::list(
            &self.conn.locked(),
            "SELECT queue_id, kind FROM thread_queue WHERE thread_id=?1 ORDER BY position, rowid",
            [entry.thread_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let place = rows.iter().position(|(id, _)| *id == entry.queue_id);
        Ok(RemovedMessage {
            held: place.is_some_and(|index| rows[index].1 == "held"),
            before: place
                .and_then(|index| rows.get(index + 1))
                .map(|(id, _)| id.clone()),
            entry,
        })
    }

    pub fn move_queued(
        &self,
        thread: &ThreadId,
        queue_id: &str,
        before: Option<&str>,
    ) -> StoreResult<()> {
        self.mutate_queue(thread, QueueMutation::Move(queue_id, before))?;
        Ok(())
    }

    pub fn clear_queue(&self, thread: &ThreadId) -> StoreResult<usize> {
        Ok(self.mutate_queue(thread, QueueMutation::Clear)?.0)
    }

    pub(crate) fn has_queued(&self) -> StoreResult<bool> {
        Ok(self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM thread_queue q JOIN threads t ON t.thread_id = q.thread_id
             WHERE t.archived_at IS NULL)",
            [],
            |r| r.get(0),
        )?)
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
        if queued_text(&tx, entry)? != entry.text {
            return Err(super::StoreError::ThreadChanged);
        }
        let thread = entry.thread_id.as_str();
        let changed_agent: bool = tx.query_row(
            "SELECT context_agent_id IS NOT NULL AND context_agent_id != agent_id
             FROM threads WHERE thread_id = ?1",
            [thread],
            |row| row.get(0),
        )?;
        let reset = entry.fresh_context || changed_agent;
        let handoff = entry
            .transition
            .as_ref()
            .filter(|t| !entry.fresh_context && t.changes_model())
            .map(|t| Box::new(t.handoff.clone()));
        let boundary = reset || handoff.is_some();
        tx.execute(
            "UPDATE threads SET context_agent_id = agent_id,
             agent_session_id = CASE WHEN ?2 THEN NULL ELSE agent_session_id END,
             context_report = CASE WHEN ?2 THEN NULL ELSE context_report END
             WHERE thread_id = ?1",
            params![thread, reset],
        )?;
        let mut items = Vec::new();
        if boundary {
            items.push(Item::new(
                turn.clone(),
                ItemStatus::Completed,
                ItemBody::ContextReset {
                    reason: ContextResetReason::UserRequested,
                    handoff,
                },
                at,
            ));
        }
        items.push(item);
        let mut events = Vec::with_capacity(items.len());
        let first_seq = next_seq(&tx, &entry.thread_id)?;
        for (offset, item) in items.into_iter().enumerate() {
            let seq = first_seq + offset as u64;
            let first = upsert_item(&tx, &entry.thread_id, &item, seq)?;
            let mut event = ThreadEvent::for_item(item);
            insert_event(&tx, &entry.thread_id, seq, &event, at)?;
            if let Some(item) = event.item_mut() {
                item.ordinal = Some(first);
            }
            events.push((seq, event));
        }
        tx.execute(
            "DELETE FROM thread_queue WHERE queue_id = ?1",
            [&entry.queue_id],
        )?;
        bump_thread(&tx, &entry.thread_id, first_seq + u64::from(boundary), at)?;
        tx.commit()?;
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::permission::PermissionMode;

    use super::*;
    use crate::store::{NewThread, StoreError};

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

    #[test]
    fn revoked_sessions_and_removed_queue_entries_cannot_resume_dispatch() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        store.conn.locked().execute_batch("INSERT INTO client_devices(device_id,device_name,paired_at,last_seen_at) VALUES('d','test',1,1);
            INSERT INTO auth_sessions(id,digest,device_id,expires_at,scopes,issued_at,client_label,last_seen_at)
                VALUES('s','test','d',9223372036854775807,'orchestration:operate',1,'test',1);").unwrap();
        let key = ClientMsgId::new();
        let digest = [7; 32];
        let message = NewMessage {
            dispatch: Some(Dispatch {
                configuration: 0,
                digest,
                session: Some("s".into()),
            }),
            ..NewMessage::text("hello")
        };
        let Enqueued::New(entry, _) = store.enqueue(&id, &key, message.clone(), 1).unwrap() else {
            panic!()
        };
        assert!(store.dispatch_current(&id, &entry.item_id).unwrap());
        assert_eq!(
            store.dispatch_replay(&id, &key, &digest).unwrap(),
            Some(entry.item_id.clone())
        );
        store
            .conn
            .locked()
            .execute("UPDATE auth_sessions SET revoked_at=2 WHERE id='s'", [])
            .unwrap();
        assert!(!store.dispatch_current(&id, &entry.item_id).unwrap());
        assert!(store.enqueue(&id, &ClientMsgId::new(), message, 3).is_err());
        store.remove_queued(&entry.queue_id).unwrap();
        assert!(matches!(
            store.dispatch_replay(&id, &key, &digest),
            Err(super::super::StoreError::AlreadyResolved)
        ));
    }

    fn paired(store: &Store, device: &str, session: &str, expires: i64) {
        let conn = store.conn.locked();
        conn.execute(
            "INSERT OR IGNORE INTO client_devices(device_id,device_name,paired_at,last_seen_at) VALUES(?1,'test',1,1)",
            [device],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO auth_sessions(id,digest,device_id,expires_at,scopes,issued_at,client_label,last_seen_at)
             VALUES(?1,?1,?2,?3,'orchestration:operate',1,'test',1)",
            params![session, device, expires],
        )
        .unwrap();
    }

    fn dispatched(store: &Store, thread: &ThreadId, text: &str, session: Option<&str>) -> ItemId {
        let message = NewMessage {
            dispatch: Some(Dispatch {
                configuration: store.thread(thread).unwrap().organization.configuration,
                digest: [1; 32],
                session: session.map(str::to_owned),
            }),
            ..NewMessage::text(text)
        };
        match store
            .enqueue(thread, &ClientMsgId::from_raw(text), message, 1)
            .unwrap()
        {
            Enqueued::New(entry, _) => entry.item_id,
            Enqueued::Duplicate(_) => panic!("duplicate"),
        }
    }

    #[test]
    fn a_queued_message_outlives_the_session_that_sent_it_but_not_a_revocation() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        paired(&store, "laptop", "first-hour", 2);
        let item = dispatched(&store, &id, "overnight", Some("first-hour"));
        assert!(store.dispatch_current(&id, &item).unwrap());
        store
            .conn
            .locked()
            .execute(
                "UPDATE client_devices SET revoked_at=3 WHERE device_id='laptop'",
                [],
            )
            .unwrap();
        assert!(!store.dispatch_current(&id, &item).unwrap());
    }

    #[test]
    fn a_settings_change_takes_only_the_messages_of_its_own_device_along() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        paired(&store, "laptop", "first-hour", 2);
        paired(&store, "laptop", "second-hour", i64::MAX);
        paired(&store, "phone", "phone", i64::MAX);
        let current = |item: &ItemId| store.dispatch_current(&id, item).unwrap();
        let change = |effort: &str, session: Option<&str>| {
            let patch = s1_protocol::ops::ThreadUpdateParams {
                effort: Some(effort.into()),
                ..s1_protocol::ops::ThreadUpdateParams::new(id.clone())
            };
            store.update_thread(&patch, session, 2).unwrap();
        };
        let local = dispatched(&store, &id, "local", None);
        let laptop = dispatched(&store, &id, "laptop", Some("first-hour"));
        let phone = dispatched(&store, &id, "phone", Some("phone"));
        change("high", Some("second-hour"));
        assert_eq!([&local, &laptop, &phone].map(current), [false, true, false]);
        change("high", None);
        assert_eq!([&local, &laptop, &phone].map(current), [false, true, false]);
        change("low", None);
        assert_eq!(
            [&local, &laptop, &phone].map(current),
            [false, false, false]
        );
        let local = dispatched(&store, &id, "local again", None);
        change("medium", Some("unknown"));
        assert!(!current(&local));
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
            Enqueued::New(entry, _) => *entry,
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
    fn only_a_new_user_send_advances_the_sidebar_timestamp() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        let key = ClientMsgId::new();
        let last_send = || store.thread(&id).unwrap().latest_user_message_at;
        assert_eq!(last_send(), None);
        let Enqueued::New(entry, _) = store.enqueue_message(&id, &key, "first", 1).unwrap() else {
            panic!("expected a new message");
        };
        assert_eq!(last_send(), Some(1));
        let sent = store.deliver_queued(&entry, &entry.turn_id, 2).unwrap();
        assert_eq!(sent[0].1.item().unwrap().ordinal, Some(sent[0].0));
        store.enqueue_message(&id, &key, "first", 3).unwrap();
        let wake = ClientMsgId::from_raw(format!("{}test", crate::mcp::wake::WAKE_CLIENT_PREFIX));
        store
            .enqueue_message(&id, &wake, "task complete", 4)
            .unwrap();
        let delegated = NewMessage {
            delegated_from: Some(DelegatedFrom {
                parent_thread_id: ThreadId::new(),
                agent_id: "fake".into(),
            }),
            ..NewMessage::text("agent follow-up")
        };
        store
            .enqueue(&id, &ClientMsgId::new(), delegated, 5)
            .unwrap();
        assert_eq!(last_send(), Some(1));
        store
            .enqueue_message(&id, &ClientMsgId::new(), "next", 6)
            .unwrap();
        let summary = store
            .set_status(&id, s1_protocol::model::ThreadStatus::Running, 7)
            .unwrap();
        assert_eq!(summary.updated_at, 7);
        assert_eq!(last_send(), Some(6));
    }

    #[test]
    fn a_fresh_context_drops_the_old_context_report() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        let report = s1_protocol::context::ContextReport {
            used: 90_000,
            window: 200_000,
            updated_at: 1,
            ..Default::default()
        };
        store.set_context_report(&id, Some(&report)).unwrap();
        let next = push(&store, &id, "Continue", Placement::Back);
        store.deliver_queued(&next, &next.turn_id, 2).unwrap();
        assert_eq!(store.context_report(&id).unwrap(), Some(report));
        let fresh = QueuedMessage {
            fresh_context: true,
            ..push(&store, &id, "Start over", Placement::Back)
        };
        store.deliver_queued(&fresh, &fresh.turn_id, 3).unwrap();
        assert_eq!(store.context_report(&id).unwrap(), None);
        assert_eq!(store.thread(&id).unwrap().context_updated_at, None);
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
                None,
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
        let Enqueued::New(first, _) = store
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
        let (seq, event) = update.into_iter().next().unwrap();
        assert!(!view.apply(seq, event).list_changed);
        assert_eq!(
            view.items().cloned().collect::<Vec<_>>(),
            store.snapshot(&id, 100).unwrap().1
        );
        let (_, update) = store
            .mutate_queue(&id, QueueMutation::Remove(&first.queue_id))
            .unwrap();
        let (seq, event) = update.into_iter().next().unwrap();
        assert!(view.apply(seq, event).list_changed);
        assert_eq!(view.items().count(), 0);
        assert!(store.snapshot(&id, 100).unwrap().1.is_empty());
        assert_eq!(store.queue_len(&id).unwrap(), 1);
    }

    #[test]
    fn queued_follow_ups_replay_in_order_outside_history_until_delivery() {
        use s1_client_core::thread::ThreadState;
        use s1_protocol::ops::ThreadSubscription;

        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        let first = push(&store, &id, "first", Placement::Back);
        store.deliver_queued(&first, &first.turn_id, 1).unwrap();
        let add = |text: &str| {
            let message = NewMessage {
                show_pending: true,
                own_turn: true,
                ..NewMessage::text(text)
            };
            let key = ClientMsgId::new();
            let Enqueued::New(entry, Some(_)) =
                store.enqueue(&id, &key, message.clone(), 2).unwrap()
            else {
                panic!("missing pending event");
            };
            assert_eq!(
                store.enqueue(&id, &key, message, 2).unwrap(),
                Enqueued::Duplicate(entry.item_id.clone())
            );
            entry
        };
        let a = add("a");
        let b = add("b");
        let mut live = ThreadState::new(id.clone());
        let replay = |live: &mut ThreadState| {
            for (seq, event) in store.events_after(&id, live.last_seq, 50).unwrap() {
                live.apply(seq, event);
            }
            let (snapshot_seq, items, has_more) = store.snapshot(&id, 1).unwrap();
            let mut fresh = ThreadState::new(id.clone());
            fresh.apply_subscription(ThreadSubscription::Snapshot {
                snapshot_seq,
                items,
                turns: Vec::new(),
                has_more,
                git_action_progress: vec![],
            });
            assert_eq!(fresh.queued_messages(), live.queued_messages());
            assert_eq!(fresh.item_ids().last(), live.item_ids().last());
        };
        replay(&mut live);
        assert_eq!(live.item_ids(), &[first.item_id]);
        assert_eq!(
            live.queued_messages(),
            &[a.pending_item(), b.pending_item()]
        );
        store
            .move_queued(&id, &b.queue_id, Some(&a.queue_id))
            .unwrap();
        store.edit_queued(&b, "edited").unwrap();
        replay(&mut live);
        assert!(
            matches!(&live.queued_messages()[0].body, ItemBody::UserMsg { text, .. } if text == "edited")
        );
        let edited = store.next_queued(&id).unwrap().unwrap();
        let removed = store.removable(edited.clone()).unwrap();
        store.remove_queued(&b.queue_id).unwrap();
        replay(&mut live);
        assert_eq!(live.queued_messages(), &[a.pending_item()]);
        store
            .mutate_queue(&id, QueueMutation::Restore(&removed))
            .unwrap();
        replay(&mut live);
        assert_eq!(
            live.queued_messages(),
            &[edited.pending_item(), a.pending_item()]
        );
        store.remove_queued(&b.queue_id).unwrap();
        store.remove_queued(&a.queue_id).unwrap();
        replay(&mut live);
        assert!(live.queued_messages().is_empty());
        store
            .mutate_queue(
                &id,
                QueueMutation::Restore(&RemovedMessage {
                    entry: (*a).clone(),
                    held: false,
                    before: Some(b.queue_id.clone()),
                }),
            )
            .unwrap();
        replay(&mut live);
        assert_eq!(live.queued_messages(), &[a.pending_item()]);
        store.deliver_queued(&a, &a.turn_id, 4).unwrap();
        replay(&mut live);
        assert!(live.queued_messages().is_empty());
        assert_eq!(live.item_ids().last(), Some(&a.item_id));
        add("c");
        add("d");
        store.clear_queue(&id).unwrap();
        replay(&mut live);
        assert!(live.queued_messages().is_empty());
    }

    #[test]
    fn a_message_leaves_the_queue_for_either_its_turn_or_the_person_removing_it() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        let mut removed = push(&store, &id, "removed", Placement::Back);
        let mut started = push(&store, &id, "started", Placement::Back);
        assert!(store.remove_queued(&removed.queue_id).unwrap());
        assert!(matches!(
            store.start_queued_turn(&mut removed, 1),
            Err(StoreError::ThreadChanged)
        ));
        store.edit_queued(&started.clone(), "edited").unwrap();
        store.start_queued_turn(&mut started, 1).unwrap();
        assert_eq!(started.text, "edited");
        assert!(!store.remove_queued(&started.queue_id).unwrap());
        assert_eq!(store.clear_queue(&id).unwrap(), 0);
        store.edit_queued(&started, "too late").unwrap();
        store.deliver_queued(&started, &started.turn_id, 2).unwrap();
        assert_eq!(store.queue_len(&id).unwrap(), 0);
        assert!(matches!(
            store.deliver_queued(&started, &started.turn_id, 2),
            Err(StoreError::ThreadChanged)
        ));
    }

    #[test]
    fn a_message_whose_turn_was_cut_off_before_it_arrived_starts_after_a_restart() {
        let store = Store::open_in_memory().unwrap();
        let id = thread(&store);
        let mut cut = push(&store, &id, "cut off", Placement::Back);
        push(&store, &id, "behind it", Placement::Back);
        for at in [1, 3] {
            store.start_queued_turn(&mut cut, at).unwrap();
            store.reconcile(at + 1).unwrap();
            assert!(store.open_turn(&id).unwrap().is_none());
        }
        let mut next = store.next_queued(&id).unwrap().unwrap();
        assert_eq!(next, cut);
        store.start_queued_turn(&mut next, 5).unwrap();
        store.deliver_queued(&next, &next.turn_id, 6).unwrap();
        assert_eq!(texts(&store, &id), ["behind it"]);
        assert_eq!(store.runs(&id).unwrap().len(), 1);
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
