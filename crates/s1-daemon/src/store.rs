use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};
use s1_protocol::event::{PermissionOutcome, StopReason, ThreadEvent, TurnTrigger, Usage};
use s1_protocol::ids::{ClientMsgId, ItemId, ProjectId, RequestId, ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus, SystemCode};
use s1_protocol::model::{
    PendingPermission, ProjectSummary, ThreadStatus, ThreadSummary, Timestamp,
};
use s1_protocol::ops::{ThreadUpdateParams, TurnSummary};
use s1_protocol::permission::PermissionMode;
use s1_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};

use crate::db;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("already exists")]
    AlreadyExists,
    #[error("already resolved")]
    AlreadyResolved,
}

impl From<StoreError> for RpcError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound(kind) => RpcError::new(ErrorCode::NotFound).with("kind", kind),
            StoreError::AlreadyExists => RpcError::new(ErrorCode::AlreadyExists),
            StoreError::AlreadyResolved => RpcError::new(ErrorCode::AlreadyResolved),
            other => RpcError::internal(other),
        }
    }
}

pub type StoreResult<T> = Result<T, StoreError>;

#[derive(Debug, thiserror::Error)]
#[error("unknown stored value {0:?}")]
struct UnknownValue(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionStatus {
    Pending,
    Resolved(PermissionOutcome),
}

impl PermissionStatus {
    const PENDING: &str = "pending";

    fn parse(value: &str) -> Option<Self> {
        if value == Self::PENDING {
            return Some(Self::Pending);
        }
        PermissionOutcome::parse(value).map(Self::Resolved)
    }
}

#[derive(Clone, Debug)]
pub struct NewThread {
    pub project_id: ProjectId,
    pub parent_thread_id: Option<ThreadId>,
    pub title: String,
    pub agent_id: String,
    pub model_id: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: PermissionMode,
    pub orchestration_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessage {
    pub queue_id: String,
    pub thread_id: ThreadId,
    pub client_msg_id: Option<ClientMsgId>,
    pub item_id: ItemId,
    pub text: String,
    pub created_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
struct QueuePayload {
    item_id: ItemId,
    text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Enqueued {
    New(QueuedMessage),
    Duplicate(ItemId),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub interrupted_threads: Vec<ThreadId>,
    pub expired_permissions: Vec<RequestId>,
    pub failed_delegations: usize,
}

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> StoreResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                StoreError::Sql(rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
            })?;
        }
        let mut conn = Connection::open(path)?;
        db::configure(&conn)?;
        db::migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> StoreResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        db::configure(&conn)?;
        db::migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn create_project(
        &self,
        workspace_root: &str,
        name: &str,
        default_agent_id: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<ProjectSummary> {
        let project = ProjectSummary {
            project_id: ProjectId::new(),
            name: name.to_owned(),
            workspace_root: workspace_root.to_owned(),
            default_agent_id: default_agent_id.map(str::to_owned),
            created_at: at,
            updated_at: at,
        };
        let inserted = self.lock().execute(
            "INSERT INTO projects (project_id, name, workspace_root, default_agent_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(workspace_root) DO NOTHING",
            params![
                project.project_id.as_str(),
                project.name,
                project.workspace_root,
                project.default_agent_id,
                at
            ],
        )?;
        if inserted == 0 {
            return Err(StoreError::AlreadyExists);
        }
        Ok(project)
    }

    pub fn project_by_root(&self, workspace_root: &str) -> StoreResult<Option<ProjectSummary>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at
                 FROM projects WHERE workspace_root = ?1",
                [workspace_root],
                project_from_row,
            )
            .optional()?)
    }

    pub fn project(&self, id: &ProjectId) -> StoreResult<ProjectSummary> {
        self.lock()
            .query_row(
                "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at
                 FROM projects WHERE project_id = ?1",
                [id.as_str()],
                project_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound("project"))
    }

    pub fn projects(&self) -> StoreResult<Vec<ProjectSummary>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at
             FROM projects ORDER BY created_at",
        )?;
        let rows = stmt.query_map([], project_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn create_thread(&self, new: NewThread, at: Timestamp) -> StoreResult<ThreadSummary> {
        let thread = ThreadSummary {
            thread_id: ThreadId::new(),
            project_id: new.project_id,
            parent_thread_id: new.parent_thread_id,
            title: new.title,
            agent_id: new.agent_id,
            model_id: new.model_id,
            effort: new.effort,
            permission_mode: new.permission_mode,
            orchestration_enabled: new.orchestration_enabled,
            status: ThreadStatus::Idle,
            last_seq: 0,
            worktree_path: None,
            branch: None,
            archived: false,
            pinned_at: None,
            created_at: at,
            updated_at: at,
        };
        self.lock().execute(
            "INSERT INTO threads (thread_id, project_id, parent_thread_id, title, agent_id, model_id,
                permission_mode, orchestration_enabled, status, created_at, updated_at, effort)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)",
            params![
                thread.thread_id.as_str(),
                thread.project_id.as_str(),
                thread.parent_thread_id.as_ref().map(|t| t.as_str()),
                thread.title,
                thread.agent_id,
                thread.model_id,
                thread.permission_mode.as_str(),
                thread.orchestration_enabled,
                thread.status.as_str(),
                at,
                thread.effort
            ],
        )?;
        Ok(thread)
    }

    pub fn thread(&self, id: &ThreadId) -> StoreResult<ThreadSummary> {
        self.lock()
            .query_row(
                &format!("{THREAD_SELECT} WHERE thread_id = ?1"),
                [id.as_str()],
                thread_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound("thread"))
    }

    pub fn threads(&self) -> StoreResult<Vec<ThreadSummary>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!("{THREAD_SELECT} ORDER BY created_at"))?;
        let rows = stmt.query_map([], thread_from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn agent_session(&self, id: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT agent_session_id FROM threads WHERE thread_id = ?1",
                [id.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }

    pub fn set_agent_session(&self, id: &ThreadId, session: Option<&str>) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE threads SET agent_session_id = ?2 WHERE thread_id = ?1",
            params![id.as_str(), session],
        )?;
        Ok(())
    }

    pub fn set_status(
        &self,
        id: &ThreadId,
        status: ThreadStatus,
        at: Timestamp,
    ) -> StoreResult<ThreadSummary> {
        let changed = self.lock().execute(
            "UPDATE threads SET status = ?2, updated_at = ?3 WHERE thread_id = ?1",
            params![id.as_str(), status.as_str(), at],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("thread"));
        }
        self.thread(id)
    }

    pub fn update_thread(
        &self,
        patch: &ThreadUpdateParams,
        at: Timestamp,
    ) -> StoreResult<ThreadSummary> {
        let pin_only = patch.pinned.is_some()
            && patch.title.is_none()
            && patch.permission_mode.is_none()
            && patch.model_id.is_none()
            && patch.effort.is_none()
            && patch.agent_id.is_none()
            && patch.archived.is_none();
        let changed = self.lock().execute(
            "UPDATE threads SET
                title = COALESCE(?2, title),
                permission_mode = COALESCE(?3, permission_mode),
                model_id = NULLIF(COALESCE(?4, model_id), ''),
                agent_id = COALESCE(?5, agent_id),
                archived_at = CASE WHEN ?6 IS NULL THEN archived_at WHEN ?6 THEN ?7 ELSE NULL END,
                updated_at = CASE WHEN ?10 THEN updated_at ELSE ?7 END,
                effort = NULLIF(COALESCE(?8, effort), ''),
                pinned_at = CASE WHEN ?9 IS NULL THEN pinned_at WHEN ?9 THEN COALESCE(pinned_at, ?7) ELSE NULL END
             WHERE thread_id = ?1",
            params![
                patch.thread_id.as_str(),
                patch.title,
                patch.permission_mode.map(PermissionMode::as_str),
                patch.model_id,
                patch.agent_id,
                patch.archived,
                at,
                patch.effort,
                patch.pinned,
                pin_only
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("thread"));
        }
        self.thread(&patch.thread_id)
    }

    pub fn delete_thread(&self, id: &ThreadId) -> StoreResult<Vec<ThreadId>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let children: Vec<ThreadId> = {
            let mut stmt =
                tx.prepare("SELECT thread_id FROM threads WHERE parent_thread_id = ?1")?;
            let rows = stmt.query_map([id.as_str()], |r| r.get::<_, String>(0))?;
            rows.map(|r| r.map(ThreadId::from_raw))
                .collect::<Result<_, _>>()?
        };
        let changed = tx.execute("DELETE FROM threads WHERE thread_id = ?1", [id.as_str()])?;
        if changed == 0 {
            return Err(StoreError::NotFound("thread"));
        }
        tx.commit()?;
        Ok(children)
    }

    pub fn update_project(
        &self,
        id: &ProjectId,
        name: Option<&str>,
        default_agent_id: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<ProjectSummary> {
        let changed = self.lock().execute(
            "UPDATE projects SET
                name = COALESCE(?2, name),
                default_agent_id = NULLIF(COALESCE(?3, default_agent_id), ''),
                updated_at = ?4
             WHERE project_id = ?1",
            params![id.as_str(), name, default_agent_id, at],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("project"));
        }
        self.project(id)
    }

    pub fn remove_project(&self, id: &ProjectId) -> StoreResult<Vec<ThreadId>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let threads: Vec<ThreadId> = {
            let mut stmt = tx.prepare("SELECT thread_id FROM threads WHERE project_id = ?1")?;
            let rows = stmt.query_map([id.as_str()], |r| r.get::<_, String>(0))?;
            rows.map(|r| r.map(ThreadId::from_raw))
                .collect::<Result<_, _>>()?
        };
        let changed = tx.execute("DELETE FROM projects WHERE project_id = ?1", [id.as_str()])?;
        if changed == 0 {
            return Err(StoreError::NotFound("project"));
        }
        tx.commit()?;
        Ok(threads)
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
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let seq = next_seq(&tx, thread)?;
        insert_event(&tx, thread, seq, event, at)?;
        if let Some(item) = item {
            upsert_item(&tx, thread, item, seq)?;
        }
        bump_thread(&tx, thread, seq, at)?;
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
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let seq = next_seq(&tx, thread)?;
        insert_event(&tx, thread, seq, &event, at)?;
        upsert_item(&tx, thread, item, seq)?;
        tx.execute(
            "DELETE FROM thread_events WHERE thread_id = ?1 AND item_id = ?2 AND event_type = 'agent_delta'",
            params![thread.as_str(), item.item_id.as_str()],
        )?;
        bump_thread(&tx, thread, seq, at)?;
        tx.commit()?;
        Ok(seq)
    }

    pub fn compact_item_events(
        &self,
        thread: &ThreadId,
        item_id: &ItemId,
        keep_seq: u64,
    ) -> StoreResult<usize> {
        Ok(self.lock().execute(
            "DELETE FROM thread_events WHERE thread_id = ?1 AND item_id = ?2 AND event_type = 'item' AND seq < ?3",
            params![thread.as_str(), item_id.as_str(), keep_seq as i64],
        )?)
    }

    pub fn events_after(
        &self,
        thread: &ThreadId,
        after_seq: u64,
        limit: u32,
    ) -> StoreResult<Vec<(u64, ThreadEvent)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT seq, payload_json FROM thread_events
             WHERE thread_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![thread.as_str(), after_seq as i64, limit], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (seq, json) = row?;
            out.push((seq, serde_json::from_str(&json)?));
        }
        Ok(out)
    }

    pub fn event_count_after(&self, thread: &ThreadId, after_seq: u64) -> StoreResult<u64> {
        let count: i64 = self.lock().query_row(
            "SELECT count(*) FROM thread_events WHERE thread_id = ?1 AND seq > ?2",
            params![thread.as_str(), after_seq as i64],
            |r| r.get(0),
        )?;
        Ok(count as u64)
    }

    pub fn snapshot(&self, thread: &ThreadId, limit: u32) -> StoreResult<(u64, Vec<Item>, bool)> {
        let conn = self.lock();
        let last_seq: i64 = conn
            .query_row(
                "SELECT last_seq FROM threads WHERE thread_id = ?1",
                [thread.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound("thread"))?;
        let mut stmt = conn.prepare(
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1
             ORDER BY first_seq DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![thread.as_str(), limit + 1], |r| {
            r.get::<_, String>(0)
        })?;
        let mut items = rows
            .map(|r| Ok(serde_json::from_str(&r?)?))
            .collect::<StoreResult<Vec<Item>>>()?;
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        items.reverse();
        Ok((last_seq as u64, items, has_more))
    }

    pub fn history(
        &self,
        thread: &ThreadId,
        before_item: &ItemId,
        limit: u32,
    ) -> StoreResult<(Vec<Item>, bool)> {
        let conn = self.lock();
        let anchor: i64 = conn
            .query_row(
                "SELECT first_seq FROM thread_items WHERE thread_id = ?1 AND item_id = ?2",
                params![thread.as_str(), before_item.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound("item"))?;
        let mut stmt = conn.prepare(
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND first_seq < ?2
             ORDER BY first_seq DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![thread.as_str(), anchor, limit + 1], |r| {
            r.get::<_, String>(0)
        })?;
        let mut items = rows
            .map(|r| Ok(serde_json::from_str(&r?)?))
            .collect::<StoreResult<Vec<Item>>>()?;
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        items.reverse();
        Ok((items, has_more))
    }

    pub fn item(&self, thread: &ThreadId, item_id: &ItemId) -> StoreResult<Option<Item>> {
        let json: Option<String> = self
            .lock()
            .query_row(
                "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND item_id = ?2",
                params![thread.as_str(), item_id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    pub fn start_turn(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
        trigger: TurnTrigger,
        at: Timestamp,
    ) -> StoreResult<()> {
        self.lock().execute(
            "INSERT INTO turns (turn_id, thread_id, trigger, started_at) VALUES (?1, ?2, ?3, ?4)",
            params![turn.as_str(), thread.as_str(), trigger.as_str(), at],
        )?;
        Ok(())
    }

    pub fn end_turn(
        &self,
        turn: &TurnId,
        stop: StopReason,
        usage: Usage,
        at: Timestamp,
    ) -> StoreResult<()> {
        self.lock().execute(
            "UPDATE turns SET stop_reason = ?2, input_tokens = ?3, output_tokens = ?4, ended_at = ?5,
                context_tokens = ?6, context_window = ?7
             WHERE turn_id = ?1",
            params![
                turn.as_str(),
                stop.as_str(),
                usage.input_tokens.map(|v| v as i64),
                usage.output_tokens.map(|v| v as i64),
                at,
                usage.context_tokens.map(|v| v as i64),
                usage.context_window.map(|v| v as i64)
            ],
        )?;
        Ok(())
    }

    pub fn turns_for(&self, thread: &ThreadId, items: &[Item]) -> StoreResult<Vec<TurnSummary>> {
        let mut ids: Vec<&str> = items.iter().map(|i| i.turn_id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT turn_id, trigger, started_at, ended_at, context_tokens, context_window FROM turns
             WHERE thread_id = ?1 AND turn_id = ?2",
        )?;
        let mut out = Vec::new();
        for id in ids {
            let row = stmt
                .query_row(params![thread.as_str(), id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        parsed(r, 1, TurnTrigger::parse)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                    ))
                })
                .optional()?;
            if let Some((turn_id, trigger, started_at, ended_at, context_tokens, context_window)) =
                row
            {
                out.push(TurnSummary {
                    turn_id: TurnId::from_raw(turn_id),
                    trigger,
                    started_at,
                    ended_at,
                    context_tokens: context_tokens.map(|v| v.max(0) as u64),
                    context_window: context_window.map(|v| v.max(0) as u64),
                });
            }
        }
        out.sort_by_key(|t| t.started_at);
        Ok(out)
    }

    pub fn enqueue_message(
        &self,
        thread: &ThreadId,
        client_msg_id: &ClientMsgId,
        text: &str,
        at: Timestamp,
    ) -> StoreResult<Enqueued> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT item_id FROM thread_items WHERE thread_id = ?1 AND kind = 'user_msg'
                 AND json_extract(payload_json, '$.client_msg_id') = ?2",
                params![thread.as_str(), client_msg_id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(item_id) = existing {
            return Ok(Enqueued::Duplicate(ItemId::from_raw(item_id)));
        }
        let queued: Option<String> = tx
            .query_row(
                "SELECT payload_json FROM thread_queue WHERE thread_id = ?1 AND client_msg_id = ?2",
                params![thread.as_str(), client_msg_id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(json) = queued {
            let payload: QueuePayload = serde_json::from_str(&json)?;
            return Ok(Enqueued::Duplicate(payload.item_id));
        }
        let entry = QueuedMessage {
            queue_id: format!("que_{}", ItemId::new().as_str().trim_start_matches("itm_")),
            thread_id: thread.clone(),
            client_msg_id: Some(client_msg_id.clone()),
            item_id: ItemId::new(),
            text: text.to_owned(),
            created_at: at,
        };
        let payload = serde_json::to_string(&QueuePayload {
            item_id: entry.item_id.clone(),
            text: entry.text.clone(),
        })?;
        tx.execute(
            "INSERT INTO thread_queue (queue_id, thread_id, kind, client_msg_id, payload_json, created_at)
             VALUES (?1, ?2, 'user_msg', ?3, ?4, ?5)",
            params![entry.queue_id, thread.as_str(), client_msg_id.as_str(), payload, at],
        )?;
        tx.commit()?;
        Ok(Enqueued::New(entry))
    }

    pub fn next_queued(&self, thread: &ThreadId) -> StoreResult<Option<QueuedMessage>> {
        let row = self
            .lock()
            .query_row(
                "SELECT queue_id, client_msg_id, payload_json, created_at FROM thread_queue
                 WHERE thread_id = ?1 ORDER BY created_at, rowid LIMIT 1",
                [thread.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((queue_id, client_msg_id, json, created_at)) = row else {
            return Ok(None);
        };
        let payload: QueuePayload = serde_json::from_str(&json)?;
        Ok(Some(QueuedMessage {
            queue_id,
            thread_id: thread.clone(),
            client_msg_id: client_msg_id.map(ClientMsgId::from_raw),
            item_id: payload.item_id,
            text: payload.text,
            created_at,
        }))
    }

    pub fn deliver_queued(
        &self,
        entry: &QueuedMessage,
        turn: &TurnId,
        at: Timestamp,
    ) -> StoreResult<(u64, Item)> {
        let item = Item {
            item_id: entry.item_id.clone(),
            turn_id: turn.clone(),
            status: ItemStatus::Completed,
            body: ItemBody::UserMsg {
                text: entry.text.clone(),
                client_msg_id: entry.client_msg_id.clone(),
                delegated_from: None,
            },
            created_at: at,
            updated_at: at,
        };
        let event = ThreadEvent::for_item(item.clone());
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let seq = next_seq(&tx, &entry.thread_id)?;
        insert_event(&tx, &entry.thread_id, seq, &event, at)?;
        upsert_item(&tx, &entry.thread_id, &item, seq)?;
        tx.execute(
            "DELETE FROM thread_queue WHERE queue_id = ?1",
            [&entry.queue_id],
        )?;
        bump_thread(&tx, &entry.thread_id, seq, at)?;
        tx.commit()?;
        Ok((seq, item))
    }

    pub fn queue_len(&self, thread: &ThreadId) -> StoreResult<u64> {
        let n: i64 = self.lock().query_row(
            "SELECT count(*) FROM thread_queue WHERE thread_id = ?1",
            [thread.as_str()],
            |r| r.get(0),
        )?;
        Ok(n as u64)
    }

    pub fn insert_permission(
        &self,
        permission: &PendingPermission,
        tool_key: Option<&str>,
    ) -> StoreResult<()> {
        self.lock().execute(
            "INSERT INTO pending_permissions (request_id, thread_id, tool_key, kind, scope_key,
                detail_json, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
            params![
                permission.request_id.as_str(),
                permission.thread_id.as_str(),
                tool_key,
                permission.action.as_str(),
                permission.scope.as_ref().map(|s| s.key.as_str()),
                serde_json::to_string(permission)?,
                permission.created_at
            ],
        )?;
        Ok(())
    }

    pub fn permission(
        &self,
        request: &RequestId,
    ) -> StoreResult<(PendingPermission, PermissionStatus)> {
        let (detail, status): (String, PermissionStatus) = self
            .lock()
            .query_row(
                "SELECT detail_json, status FROM pending_permissions WHERE request_id = ?1",
                [request.as_str()],
                |r| Ok((r.get(0)?, parsed(r, 1, PermissionStatus::parse)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound("permission"))?;
        Ok((serde_json::from_str(&detail)?, status))
    }

    pub fn resolve_permission(
        &self,
        request: &RequestId,
        outcome: PermissionOutcome,
        resolved_by: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<PendingPermission> {
        let changed = self.lock().execute(
            "UPDATE pending_permissions SET status = ?2, resolved_by = ?3, resolved_at = ?4
             WHERE request_id = ?1 AND status = 'pending'",
            params![request.as_str(), outcome.as_str(), resolved_by, at],
        )?;
        let (permission, _) = self.permission(request)?;
        if changed == 0 {
            return Err(StoreError::AlreadyResolved);
        }
        Ok(permission)
    }

    pub fn pending_permissions(&self) -> StoreResult<Vec<PendingPermission>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT detail_json FROM pending_permissions WHERE status = 'pending' ORDER BY created_at",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    pub fn reconcile(&self, at: Timestamp) -> StoreResult<RecoveryReport> {
        let mut report = RecoveryReport::default();
        let threads: Vec<ThreadId> = {
            let conn = self.lock();
            let mut stmt = conn.prepare(
                "SELECT thread_id FROM threads WHERE status IN ('running', 'waiting_approval')",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|r| r.map(ThreadId::from_raw))
                .collect::<Result<_, _>>()?
        };
        for thread in &threads {
            self.set_status(thread, ThreadStatus::Interrupted, at)?;
            let turn = self.open_turn(thread)?.unwrap_or_default();
            for mut item in self.unfinished_items(thread, &turn)? {
                item.status = ItemStatus::Cancelled;
                item.updated_at = at;
                self.append(thread, &ThreadEvent::for_item(item), at)?;
            }
            let item = Item::new(
                turn.clone(),
                ItemStatus::Completed,
                ItemBody::system(SystemCode::Interrupted),
                at,
            );
            self.append(thread, &ThreadEvent::System { item }, at)?;
            if self.open_turn(thread)?.is_some() {
                self.end_turn(&turn, StopReason::Failed, Usage::default(), at)?;
            }
        }
        report.interrupted_threads = threads;
        let expired: Vec<RequestId> = {
            let conn = self.lock();
            let mut stmt = conn
                .prepare("SELECT request_id FROM pending_permissions WHERE status = 'pending'")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|r| r.map(RequestId::from_raw))
                .collect::<Result<_, _>>()?
        };
        for request in &expired {
            let permission =
                self.resolve_permission(request, PermissionOutcome::Expired, None, at)?;
            self.append(
                &permission.thread_id,
                &ThreadEvent::Permission {
                    permission: permission.clone(),
                    outcome: Some(PermissionOutcome::Expired),
                },
                at,
            )?;
        }
        report.expired_permissions = expired;
        report.failed_delegations = self.lock().execute(
            "UPDATE delegations SET status = 'failed', final_summary = 'daemon_restarted', completed_at = ?1
             WHERE status IN ('running', 'queued')",
            [at],
        )?;
        Ok(report)
    }

    fn unfinished_items(&self, thread: &ThreadId, turn: &TurnId) -> StoreResult<Vec<Item>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND turn_id = ?2
             ORDER BY first_seq",
        )?;
        let rows = stmt.query_map(params![thread.as_str(), turn.as_str()], |r| {
            r.get::<_, String>(0)
        })?;
        let mut items = Vec::new();
        for json in rows {
            let item: Item = serde_json::from_str(&json?)?;
            if !item.status.is_terminal() {
                items.push(item);
            }
        }
        Ok(items)
    }

    fn open_turn(&self, thread: &ThreadId) -> StoreResult<Option<TurnId>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT turn_id FROM turns WHERE thread_id = ?1 AND ended_at IS NULL
                 ORDER BY started_at DESC LIMIT 1",
                [thread.as_str()],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(TurnId::from_raw))
    }

    pub fn raw_event_types(&self, thread: &ThreadId) -> StoreResult<Vec<(u64, String)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT seq, event_type FROM thread_events WHERE thread_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map([thread.as_str()], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

const THREAD_SELECT: &str =
    "SELECT thread_id, project_id, parent_thread_id, title, agent_id, model_id,
    permission_mode, orchestration_enabled, status, last_seq, worktree_path, branch, archived_at,
    created_at, updated_at, effort, pinned_at FROM threads";

fn project_from_row(r: &Row<'_>) -> rusqlite::Result<ProjectSummary> {
    Ok(ProjectSummary {
        project_id: ProjectId::from_raw(r.get::<_, String>(0)?),
        name: r.get(1)?,
        workspace_root: r.get(2)?,
        default_agent_id: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
    })
}

fn parsed<T>(r: &Row<'_>, index: usize, parse: fn(&str) -> Option<T>) -> rusqlite::Result<T> {
    let value: String = r.get(index)?;
    parse(&value).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(UnknownValue(value)))
    })
}

fn thread_from_row(r: &Row<'_>) -> rusqlite::Result<ThreadSummary> {
    Ok(ThreadSummary {
        thread_id: ThreadId::from_raw(r.get::<_, String>(0)?),
        project_id: ProjectId::from_raw(r.get::<_, String>(1)?),
        parent_thread_id: r.get::<_, Option<String>>(2)?.map(ThreadId::from_raw),
        title: r.get(3)?,
        agent_id: r.get(4)?,
        model_id: r.get(5)?,
        permission_mode: parsed(r, 6, PermissionMode::parse)?,
        orchestration_enabled: r.get(7)?,
        status: parsed(r, 8, ThreadStatus::parse)?,
        last_seq: r.get::<_, i64>(9)? as u64,
        worktree_path: r.get(10)?,
        branch: r.get(11)?,
        archived: r.get::<_, Option<i64>>(12)?.is_some(),
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
        effort: r.get(15)?,
        pinned_at: r.get(16)?,
    })
}

fn next_seq(tx: &rusqlite::Transaction<'_>, thread: &ThreadId) -> StoreResult<u64> {
    let last: i64 = tx
        .query_row(
            "SELECT last_seq FROM threads WHERE thread_id = ?1",
            [thread.as_str()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(StoreError::NotFound("thread"))?;
    Ok(last as u64 + 1)
}

fn insert_event(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    seq: u64,
    event: &ThreadEvent,
    at: Timestamp,
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO thread_events (thread_id, seq, event_type, item_id, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            thread.as_str(),
            seq as i64,
            event.event_type(),
            event.item_id().map(|i| i.as_str()),
            serde_json::to_string(event)?,
            at
        ],
    )?;
    Ok(())
}

fn upsert_item(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    item: &Item,
    seq: u64,
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO thread_items (thread_id, item_id, turn_id, kind, payload_json, first_seq, last_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT(thread_id, item_id) DO UPDATE SET
            kind = excluded.kind, payload_json = excluded.payload_json, last_seq = excluded.last_seq",
        params![
            thread.as_str(),
            item.item_id.as_str(),
            item.turn_id.as_str(),
            item.kind(),
            serde_json::to_string(item)?,
            seq as i64
        ],
    )?;
    Ok(())
}

fn bump_thread(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    seq: u64,
    at: Timestamp,
) -> StoreResult<()> {
    tx.execute(
        "UPDATE threads SET last_seq = ?2, updated_at = ?3 WHERE thread_id = ?1",
        params![thread.as_str(), seq as i64, at],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::DeltaChannel;
    use s1_protocol::item::ActionCode;

    fn setup() -> (Store, ThreadSummary) {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let thread = store
            .create_thread(
                NewThread {
                    project_id: project.project_id,
                    parent_thread_id: None,
                    title: "t".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: Some("high".into()),
                    permission_mode: PermissionMode::ApprovalRequired,
                    orchestration_enabled: false,
                },
                1,
            )
            .unwrap();
        (store, thread)
    }

    fn patch(thread: &ThreadSummary) -> ThreadUpdateParams {
        ThreadUpdateParams {
            thread_id: thread.thread_id.clone(),
            title: None,
            permission_mode: None,
            model_id: None,
            effort: None,
            agent_id: None,
            archived: None,
            pinned: None,
        }
    }

    #[test]
    fn model_and_effort_update_and_clear() {
        let (store, thread) = setup();
        assert_eq!(
            store.thread(&thread.thread_id).unwrap().effort.as_deref(),
            Some("high")
        );
        let mut set = patch(&thread);
        set.model_id = Some("opus".into());
        set.effort = Some("max".into());
        let updated = store.update_thread(&set, 2).unwrap();
        assert_eq!(updated.model_id.as_deref(), Some("opus"));
        assert_eq!(updated.effort.as_deref(), Some("max"));
        let untouched = store.update_thread(&patch(&thread), 3).unwrap();
        assert_eq!(untouched.model_id.as_deref(), Some("opus"));
        let mut clear = patch(&thread);
        clear.model_id = Some(String::new());
        clear.effort = Some(String::new());
        let cleared = store.update_thread(&clear, 4).unwrap();
        assert_eq!(cleared.model_id, None);
        assert_eq!(cleared.effort, None);
    }

    #[test]
    fn pin_sets_and_clears_without_touching_order() {
        let (store, thread) = setup();
        let mut pin = patch(&thread);
        pin.pinned = Some(true);
        let pinned = store.update_thread(&pin, 5).unwrap();
        assert_eq!(pinned.pinned_at, Some(5));
        assert_eq!(pinned.updated_at, thread.updated_at);
        let again = store.update_thread(&pin, 9).unwrap();
        assert_eq!(again.pinned_at, Some(5));
        let mut archive = patch(&thread);
        archive.archived = Some(true);
        let archived = store.update_thread(&archive, 10).unwrap();
        assert!(archived.archived);
        assert_eq!(archived.pinned_at, Some(5));
        let mut unpin = patch(&thread);
        unpin.pinned = Some(false);
        let cleared = store.update_thread(&unpin, 11).unwrap();
        assert_eq!(cleared.pinned_at, None);
        assert_eq!(store.threads().unwrap()[0].pinned_at, None);
    }

    #[test]
    fn end_turn_persists_context_usage() {
        let (store, thread) = setup();
        let turn = TurnId::new();
        store
            .start_turn(&thread.thread_id, &turn, TurnTrigger::User, 2)
            .unwrap();
        let item = agent_item(&turn, "hi", ItemStatus::Completed);
        store
            .append(&thread.thread_id, &ThreadEvent::for_item(item.clone()), 3)
            .unwrap();
        let usage = Usage {
            input_tokens: Some(30_000),
            output_tokens: Some(400),
            context_tokens: Some(21_000),
            context_window: Some(200_000),
        };
        store
            .end_turn(&turn, StopReason::EndTurn, usage, 4)
            .unwrap();
        let turns = store.turns_for(&thread.thread_id, &[item]).unwrap();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].context_tokens, Some(21_000));
        assert_eq!(turns[0].context_window, Some(200_000));
        assert_eq!(turns[0].ended_at, Some(4));
    }

    #[test]
    fn delete_thread_cascades_and_reports_children() {
        let (store, thread) = setup();
        let turn = TurnId::new();
        store
            .append(
                &thread.thread_id,
                &ThreadEvent::for_item(agent_item(&turn, "hi", ItemStatus::Completed)),
                2,
            )
            .unwrap();
        let child = store
            .create_thread(
                NewThread {
                    project_id: thread.project_id.clone(),
                    parent_thread_id: Some(thread.thread_id.clone()),
                    title: "c".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    permission_mode: PermissionMode::ApprovalRequired,
                    orchestration_enabled: false,
                },
                2,
            )
            .unwrap();
        let children = store.delete_thread(&thread.thread_id).unwrap();
        assert_eq!(children, vec![child.thread_id.clone()]);
        assert!(store.thread(&thread.thread_id).is_err());
        assert_eq!(
            store.thread(&child.thread_id).unwrap().parent_thread_id,
            None
        );
        assert!(matches!(
            store.delete_thread(&thread.thread_id),
            Err(StoreError::NotFound("thread"))
        ));
    }

    #[test]
    fn projects_rename_and_remove_with_threads() {
        let (store, thread) = setup();
        let renamed = store
            .update_project(&thread.project_id, Some("renamed"), Some("codex"), 5)
            .unwrap();
        assert_eq!(renamed.name, "renamed");
        assert_eq!(renamed.default_agent_id.as_deref(), Some("codex"));
        let cleared = store
            .update_project(&thread.project_id, None, Some(""), 6)
            .unwrap();
        assert_eq!(cleared.name, "renamed");
        assert_eq!(cleared.default_agent_id, None);
        let removed = store.remove_project(&thread.project_id).unwrap();
        assert_eq!(removed, vec![thread.thread_id.clone()]);
        assert!(store.thread(&thread.thread_id).is_err());
        assert!(store.projects().unwrap().is_empty());
    }

    fn agent_item(turn: &TurnId, text: &str, status: ItemStatus) -> Item {
        Item::new(
            turn.clone(),
            status,
            ItemBody::AgentMsg { text: text.into() },
            2,
        )
    }

    #[test]
    fn projects_are_unique_by_root() {
        let store = Store::open_in_memory().unwrap();
        store.create_project("/a", "a", None, 1).unwrap();
        assert!(matches!(
            store.create_project("/a", "again", None, 2),
            Err(StoreError::AlreadyExists)
        ));
        assert_eq!(store.project_by_root("/a").unwrap().unwrap().name, "a");
        assert_eq!(store.projects().unwrap().len(), 1);
    }

    #[test]
    fn seq_is_contiguous_and_deltas_are_compacted() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        let mut item = agent_item(&turn, "", ItemStatus::Running);
        let mut seqs = Vec::new();
        for chunk in ["Hel", "lo ", "world"] {
            if let ItemBody::AgentMsg { text } = &mut item.body {
                text.push_str(chunk);
            }
            let event = ThreadEvent::AgentDelta {
                item_id: item.item_id.clone(),
                turn_id: turn.clone(),
                channel: DeltaChannel::Message,
                text: chunk.into(),
            };
            seqs.push(store.append_with_item(id, &event, Some(&item), 3).unwrap());
        }
        assert_eq!(seqs, vec![1, 2, 3]);
        let (snap_seq, items, _) = store.snapshot(id, 10).unwrap();
        assert_eq!(snap_seq, 3);
        assert!(matches!(&items[0].body, ItemBody::AgentMsg { text } if text == "Hello world"));
        item.status = ItemStatus::Completed;
        let final_seq = store.finish_message(id, &item, 4).unwrap();
        assert_eq!(final_seq, 4);
        let types = store.raw_event_types(id).unwrap();
        assert_eq!(types, vec![(4, "agent_msg".to_string())]);
        assert_eq!(store.thread(id).unwrap().last_seq, 4);
        assert_eq!(store.events_after(id, 0, 100).unwrap().len(), 1);
    }

    #[test]
    fn snapshot_and_history_page_by_first_seq() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        let mut ids = Vec::new();
        for i in 0..5 {
            let item = agent_item(&turn, &format!("m{i}"), ItemStatus::Completed);
            ids.push(item.item_id.clone());
            store.append(id, &ThreadEvent::for_item(item), 2).unwrap();
        }
        let (_, items, has_more) = store.snapshot(id, 2).unwrap();
        assert!(has_more);
        assert_eq!(
            items.iter().map(|i| &i.item_id).collect::<Vec<_>>(),
            vec![&ids[3], &ids[4]]
        );
        let (older, more) = store.history(id, &ids[3], 2).unwrap();
        assert!(more);
        assert_eq!(
            older.iter().map(|i| &i.item_id).collect::<Vec<_>>(),
            vec![&ids[1], &ids[2]]
        );
        let (oldest, more) = store.history(id, &ids[1], 5).unwrap();
        assert!(!more);
        assert_eq!(oldest.len(), 1);
    }

    #[test]
    fn queue_dedupes_by_client_msg_id_before_and_after_delivery() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let cm = ClientMsgId::from_raw("cm_1");
        let Enqueued::New(entry) = store.enqueue_message(id, &cm, "hi", 5).unwrap() else {
            panic!("expected new");
        };
        assert_eq!(
            store.enqueue_message(id, &cm, "hi", 6).unwrap(),
            Enqueued::Duplicate(entry.item_id.clone())
        );
        let next = store.next_queued(id).unwrap().unwrap();
        assert_eq!(next.item_id, entry.item_id);
        let turn = TurnId::new();
        store.deliver_queued(&next, &turn, 7).unwrap();
        assert_eq!(store.queue_len(id).unwrap(), 0);
        assert_eq!(
            store.enqueue_message(id, &cm, "hi", 8).unwrap(),
            Enqueued::Duplicate(entry.item_id)
        );
    }

    #[test]
    fn permissions_resolve_once() {
        let (store, thread) = setup();
        let permission = PendingPermission {
            request_id: RequestId::new(),
            thread_id: thread.thread_id.clone(),
            item_id: None,
            action: ActionCode::Execute,
            title: None,
            command: Some("cargo test".into()),
            path: None,
            cwd: None,
            scope: None,
            created_at: 3,
        };
        store.insert_permission(&permission, Some("t1")).unwrap();
        assert_eq!(store.pending_permissions().unwrap().len(), 1);
        assert_eq!(
            store.permission(&permission.request_id).unwrap().1,
            PermissionStatus::Pending
        );
        store
            .resolve_permission(
                &permission.request_id,
                PermissionOutcome::ApprovedOnce,
                Some("dev"),
                4,
            )
            .unwrap();
        assert!(matches!(
            store.resolve_permission(&permission.request_id, PermissionOutcome::Denied, None, 5),
            Err(StoreError::AlreadyResolved)
        ));
        assert!(store.pending_permissions().unwrap().is_empty());
        assert_eq!(
            store.permission(&permission.request_id).unwrap().1,
            PermissionStatus::Resolved(PermissionOutcome::ApprovedOnce)
        );
    }

    #[test]
    fn unknown_stored_enum_values_are_errors_not_defaults() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        store.start_turn(id, &turn, TurnTrigger::User, 2).unwrap();
        let item = agent_item(&turn, "x", ItemStatus::Completed);
        store
            .append(id, &ThreadEvent::AgentMsg { item: item.clone() }, 3)
            .unwrap();
        store
            .lock()
            .execute("UPDATE turns SET trigger = 'later'", [])
            .unwrap();
        assert!(store.turns_for(id, &[item]).is_err());
        store
            .lock()
            .execute("UPDATE threads SET status = 'paused'", [])
            .unwrap();
        assert!(store.thread(id).is_err());
        store
            .lock()
            .execute(
                "UPDATE threads SET status = 'idle', permission_mode = 'yolo'",
                [],
            )
            .unwrap();
        assert!(store.thread(id).is_err());
    }

    #[test]
    fn reconcile_interrupts_running_threads_and_expires_permissions() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        store.start_turn(id, &turn, TurnTrigger::User, 2).unwrap();
        store.set_status(id, ThreadStatus::Running, 2).unwrap();
        let permission = PendingPermission {
            request_id: RequestId::new(),
            thread_id: id.clone(),
            item_id: None,
            action: ActionCode::Execute,
            title: None,
            command: None,
            path: None,
            cwd: None,
            scope: None,
            created_at: 3,
        };
        store.insert_permission(&permission, None).unwrap();
        let cm = ClientMsgId::from_raw("cm_q");
        store.enqueue_message(id, &cm, "later", 4).unwrap();
        let running = Item::new(
            turn.clone(),
            ItemStatus::Running,
            ItemBody::ExecCommand {
                command: "cargo test".into(),
                cwd: None,
                exit_code: None,
                duration_ms: None,
                output: Default::default(),
            },
            5,
        );
        store
            .append(
                id,
                &ThreadEvent::Item {
                    item: running.clone(),
                },
                5,
            )
            .unwrap();
        let report = store.reconcile(10).unwrap();
        assert_eq!(
            store.item(id, &running.item_id).unwrap().unwrap().status,
            ItemStatus::Cancelled
        );
        assert_eq!(report.interrupted_threads, vec![id.clone()]);
        assert_eq!(
            report.expired_permissions,
            vec![permission.request_id.clone()]
        );
        assert_eq!(store.thread(id).unwrap().status, ThreadStatus::Interrupted);
        assert_eq!(store.queue_len(id).unwrap(), 1);
        let types: Vec<String> = store
            .raw_event_types(id)
            .unwrap()
            .into_iter()
            .map(|t| t.1)
            .collect();
        assert_eq!(types, vec!["item", "item", "system", "permission"]);
        assert!(store.turns_for(id, &[]).unwrap().is_empty());
    }
}
