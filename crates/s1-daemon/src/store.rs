use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, Row, params};
use s1_protocol::context::ContextReport;
use s1_protocol::event::{PermissionOutcome, StopReason, ThreadEvent, TurnTrigger, Usage};
use s1_protocol::ids::{ItemId, ProjectId, RequestId, ThreadId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus, SystemCode};
use s1_protocol::model::{
    Actor, CreationSource, DoneMark, GitStatus, Organization, PendingPermission, ProjectKind,
    ProjectSummary, ProjectTrackedFolder, ThreadStatus, ThreadSummary, Timestamp,
};
use s1_protocol::ops::{ThreadUpdateParams, TurnSummary};
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::InteractionMode;
use s1_protocol::worktree::WorktreeSetup;
use s1_protocol::{ErrorCode, RpcError};

use crate::sync::LockExt;
use crate::workbench::tool_images;
use row::RowExt;

pub(crate) mod background;
mod checkpoints;
mod connect;
mod devices;
mod events;
pub(crate) mod handoff;
mod history;
mod link_cards;
mod permissions;
mod projects;
mod queue;
mod readers;
mod receipts;
mod recovery;
pub(crate) mod remote;
mod retention;
mod review_guides;
mod rollback;
mod row;
mod schema;
mod tasks;
mod thread_changes;
mod threads;
mod transfers;
mod turns;
pub(crate) mod uploads;
mod workstream_asks;
mod workstream_feed;
mod workstream_folder;
mod workstream_lessons;
mod workstream_routines;
mod workstream_tasks;
mod workstream_watches;
mod workstreams;
pub(crate) mod worktree;

pub(crate) use events::TimelinePage;
pub use queue::{Dispatch, Enqueued, NewMessage, Placement, QueuedMessage, QueuedTransition};
pub(crate) use queue::{QueueMutation, RemovedMessage};
pub(crate) use readers::TimelineReader;
pub(crate) use retention::Space;
pub use tasks::{DelegatedTask, RemoteChild, TaskUpdate};
pub use threads::UpdatedAt;
pub(crate) use threads::{BranchName, Launch, PEER_SESSION, REMOTE_PARENT, ThreadInitialization};
pub use transfers::ContextTransfer;
pub(crate) use workstream_feed::{NewPost, Outside, PostChange, PullPost, StoredPost};
pub(crate) use workstream_folder::{ChangeKind, ChangeRow, NewChange, Writer};
pub(crate) use workstream_lessons::LessonState;
pub(crate) use workstream_routines::{DueRoutine, NewRoutine};
pub(crate) use workstream_tasks::{
    Checked, DoneWake, NewEvent, Note, Outcome, Passed, Report, TaskRow, TaskRun,
};
pub(crate) use workstream_watches::{Looked, NewWatch, StoredWatch};
pub(crate) use workstreams::Fallback;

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
    #[error("thread busy")]
    ThreadBusy,
    #[error("thread changed")]
    ThreadChanged,
    #[error("already resolved")]
    AlreadyResolved,
}

impl StoreError {
    pub(crate) fn is_invalid_data(&self) -> bool {
        matches!(
            self,
            Self::Json(_)
                | Self::Sql(
                    rusqlite::Error::FromSqlConversionFailure(..)
                        | rusqlite::Error::InvalidColumnType(..)
                        | rusqlite::Error::IntegralValueOutOfRange(..)
                )
        )
    }
}

impl From<StoreError> for RpcError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound(kind) => RpcError::new(ErrorCode::NotFound).with("kind", kind),
            StoreError::AlreadyExists => RpcError::new(ErrorCode::AlreadyExists),
            StoreError::ThreadBusy => RpcError::new(ErrorCode::ThreadBusy),
            StoreError::ThreadChanged => RpcError::new(ErrorCode::ThreadChanged),
            StoreError::AlreadyResolved => RpcError::new(ErrorCode::AlreadyResolved),
            other @ (StoreError::Sql(_) | StoreError::Json(_)) => RpcError::internal(other),
        }
    }
}

pub type StoreResult<T> = Result<T, StoreError>;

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
    pub service_tier: Option<String>,
    pub permission_mode: PermissionMode,
    pub interaction_mode: InteractionMode,
    pub created_by: Actor,
    pub creation_source: CreationSource,
}

impl NewThread {
    pub(crate) fn child_of(
        parent: &ThreadSummary,
        created_by: Actor,
        creation_source: CreationSource,
    ) -> Self {
        Self {
            project_id: parent.project_id.clone(),
            parent_thread_id: Some(parent.thread_id.clone()),
            title: String::new(),
            agent_id: parent.agent_id.clone(),
            model_id: parent.model_id.clone(),
            effort: parent.effort.clone(),
            service_tier: parent.service_tier.clone(),
            permission_mode: parent.permission_mode,
            interaction_mode: parent.interaction_mode,
            created_by,
            creation_source,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunRow {
    pub turn_id: TurnId,
    pub stop_reason: Option<StopReason>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub fresh_context: bool,
    pub output_schema: Option<serde_json::Value>,
    pub output: Option<serde_json::Value>,
}

impl RunRow {
    pub fn is_active(&self) -> bool {
        self.ended_at.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub interrupted_threads: Vec<ThreadId>,
    pub expired_permissions: Vec<RequestId>,
    pub failed_delegations: usize,
}

pub const MIN_SPEED_STREAM_MS: i64 = 1_000;

pub struct Store {
    readers: Vec<Mutex<Connection>>,
    conn: Mutex<Connection>,
}

impl Store {
    pub fn path(home: &Path) -> PathBuf {
        home.join("s1code.db")
    }

    pub fn open(path: &Path) -> StoreResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                StoreError::Sql(rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
            })?;
        }
        Self::from_connection(Connection::open(path)?)
    }

    #[cfg(unix)]
    pub(crate) fn check_update_schema(
        path: &Path,
    ) -> Result<(), s1_protocol::update::DaemonUpdateFailure> {
        use s1_protocol::update::DaemonUpdateFailure as Failure;
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| Failure::PreflightFailed)?;
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| Failure::PreflightFailed)?;
        if version > schema::SCHEMA_VERSION {
            return Err(Failure::DatabaseAhead);
        }
        Ok(())
    }

    pub fn open_in_memory() -> StoreResult<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(mut conn: Connection) -> StoreResult<Self> {
        schema::configure(&conn)?;
        schema::migrate(&mut conn)?;
        let readers = readers::open(&conn).unwrap_or_else(|error| {
            tracing::warn!(%error, "timeline readers unavailable, using the primary connection");
            Vec::new()
        });
        Ok(Self {
            readers,
            conn: Mutex::new(conn),
        })
    }
}

const THREAD_SELECT: &str =
    "SELECT thread_id, project_id, parent_thread_id, title, agent_id, model_id,
    permission_mode, interaction_mode, status, last_seq, worktree_path, branch, archived_at,
    created_at, updated_at, effort, created_by, creation_source, pinned_at, pin_order_key,
    done_mark, done_at, reopened_at, snoozed_until, snoozed_at, last_snooze_wake_at,
    last_visited_at, git_status,
    (SELECT CASE WHEN completed_at IS NOT NULL THEN json_object(
        'status', status, 'preview', substr(summary, 1, 256), 'completed_at', completed_at) END
     FROM delegated_tasks WHERE child_thread_id = threads.thread_id
       AND parent_thread_id = threads.parent_thread_id ORDER BY rowid LIMIT 1),
    json_extract(context_report, '$.updated_at'),
    COALESCE(
        CASE WHEN status = 'waiting_approval' THEN
        (SELECT json_object('request_id', request_id, 'kind', 'approval', 'created_at', created_at)
         FROM pending_permissions WHERE thread_id = threads.thread_id AND status = 'pending'
         ORDER BY created_at LIMIT 1) END,
        (SELECT json_object('request_id', json_extract(payload_json, '$.request_id'),
                'preview', substr(json_extract(payload_json, '$.questions[0].question'), 1, 256),
                'kind', 'question', 'created_at', json_extract(payload_json, '$.created_at'))
         FROM thread_items WHERE thread_id = threads.thread_id AND kind = 'question'
           AND json_extract(payload_json, '$.status') IN ('pending', 'running')
           AND (threads.status = 'waiting_approval' OR json_extract(payload_json, '$.by_message'))
         ORDER BY first_seq LIMIT 1)), worktree_removed, worktree_recovery, worktree_setup, service_tier, local_checkout_branch, pull_requests, issues, background, latest_user_message_at, organization_revision, configuration_revision, cloud, handoff, remote_parent,
    (SELECT json_object('icon', icon, 'color', color, 'goal', goal, 'child_model', json(child_model),
        'fallback_model', json(fallback_model), 'work_models', json(work_models),
        'child_permission', child_permission, 'child_limit', child_limit,
        'paused', json(CASE WHEN paused THEN 'true' ELSE 'false' END),
        'auto_memory', json(CASE WHEN auto_memory THEN 'true' ELSE 'false' END),
        'revision', revision,
        'asking', json((SELECT json_group_array(DISTINCT p.thread_id) FROM workstream_posts p
            WHERE p.workstream_id = workstreams.thread_id AND p.kind = 'ask' AND NOT p.answered)),
        'unread', (SELECT count(*) FROM workstream_posts p
            WHERE p.workstream_id = workstreams.thread_id AND p.at > seen_at
              AND p.kind != 'ask' AND (muted_topics = '[]' OR NOT EXISTS(
                SELECT 1 FROM json_each(muted_topics) m
                WHERE m.value = json_extract(p.context, '$.topic')))),
        'posted_at', (SELECT max(p.at) FROM workstream_posts p
            WHERE p.workstream_id = workstreams.thread_id AND p.kind != 'ask'))
     FROM workstreams WHERE thread_id = threads.thread_id),
    EXISTS(SELECT 1 FROM delegated_tasks WHERE child_thread_id = threads.thread_id
        AND status = 'queued' AND remote_child IS NULL),
    (SELECT json_object(
        'after', json((SELECT json_group_array(w.child_thread_id) FROM delegated_tasks w
            WHERE w.task_id IN (SELECT value FROM json_each(d.after))
              AND w.status != 'completed' AND w.child_thread_id IS NOT NULL)),
        'quiet', json(CASE WHEN d.quiet_at IS NOT NULL AND d.completed_at IS NULL THEN 'true' ELSE 'false' END),
        'result', (SELECT substr(f.summary, 1, 256) FROM delegated_tasks f
            WHERE f.child_thread_id = threads.thread_id AND f.completed_at IS NOT NULL
            ORDER BY f.rowid DESC LIMIT 1),
        'work', json(d.work))
     FROM delegated_tasks d JOIN workstreams p ON p.thread_id = d.parent_thread_id
     WHERE d.child_thread_id = threads.thread_id ORDER BY d.rowid DESC LIMIT 1),
    run_started_at, replied_at
    FROM threads";

const PROJECT_SELECT: &str =
    "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at, kind, worktree_sparse_patterns_path, tracked_folders
    FROM projects";

fn project_from_row(r: &Row<'_>) -> rusqlite::Result<ProjectSummary> {
    Ok(ProjectSummary {
        project_id: r.id(0)?,
        name: r.get(1)?,
        workspace_root: r.get(2)?,
        default_agent_id: r.get(3)?,
        worktree_sparse_patterns_path: r.get(7)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
        kind: r.parsed(6, ProjectKind::parse)?,
        repository_identity: None,
        tracked_folders: r.json(8)?,
    })
}

fn thread_from_row(r: &Row<'_>) -> rusqlite::Result<ThreadSummary> {
    Ok(ThreadSummary {
        thread_id: r.id(0)?,
        project_id: r.id(1)?,
        parent_thread_id: r.id_opt(2)?,
        remote_parent: r.json_opt(44)?,
        title: r.get(3)?,
        agent_id: r.get(4)?,
        model_id: r.get(5)?,
        permission_mode: r.parsed(6, PermissionMode::parse)?,
        interaction_mode: r.parsed(7, InteractionMode::parse)?,
        status: r.parsed(8, ThreadStatus::parse)?,
        last_seq: r.unsigned(9)?,
        worktree_path: r.get(10)?,
        worktree_removed: r.get(31)?,
        worktree_recovery: r.json_opt(32)?,
        handoff: r.json_opt(43)?,
        worktree_setup: r.parsed_opt(33, WorktreeSetup::parse)?,
        branch: r.get(11)?,
        local_checkout_branch: r.get(35)?,
        git_status: r.json_opt(27)?,
        pull_requests: r.json_opt(36)?.unwrap_or_default(),
        issues: r.json_opt(37)?.unwrap_or_default(),
        delegation_result: r.json_opt(28)?,
        cloud: r.json_opt(42)?,
        workstream: r.json_opt(45)?,
        awaiting_slot: r.get(46)?,
        project_chat: r.json_opt(47)?,
        context_updated_at: r.get(29)?,
        pending_request: r.json_opt(30)?,
        background: r.json_opt(38)?.unwrap_or_default(),
        archived: r.get::<_, Option<i64>>(12)?.is_some(),
        archived_at: r.get(12)?,
        created_at: r.get(13)?,
        latest_user_message_at: r.get(39)?,
        run_started_at: r.get(48)?,
        replied_at: r.get(49)?,
        updated_at: r.get(14)?,
        effort: r.get(15)?,
        service_tier: r.get(34)?,
        created_by: r.parsed(16, Actor::parse)?,
        creation_source: r.parsed(17, CreationSource::parse)?,
        organization: Organization {
            revision: r.unsigned(40)?,
            configuration: r.unsigned(41)?,
            pinned_at: r.get(18)?,
            pin_order_key: r.get(19)?,
            done_mark: r.parsed_opt(20, DoneMark::parse)?,
            done_at: r.get(21)?,
            reopened_at: r.get(22)?,
            snoozed_until: r.get(23)?,
            snoozed_at: r.get(24)?,
            last_snooze_wake_at: r.get(25)?,
            last_visited_at: r.get(26)?,
        },
    })
}

pub(crate) fn setup_in_progress(thread: &ThreadSummary) -> bool {
    thread
        .worktree_setup
        .is_some_and(|stage| thread.worktree_path.is_some() || !stage.is_stopped())
}

fn setup_busy(tx: &Connection, column: &str, id: &str) -> StoreResult<bool> {
    Ok(tx.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM threads WHERE {column}=?1 AND
            ((worktree_setup IS NOT NULL AND (worktree_path IS NOT NULL OR worktree_setup NOT IN ('failed','cancelled','sparse_patterns_unavailable')))
             OR json_extract(handoff,'$.phase') IN ('waiting','preparing','sending','checking')))"
        ),
        [id],
        |row| row.get::<_, bool>(0),
    )?)
}

pub(super) fn append_in(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    event: &ThreadEvent,
    item: Option<&Item>,
    at: Timestamp,
) -> StoreResult<u64> {
    append_positioned(tx, thread, event, item, at).map(|(seq, _)| seq)
}

fn append_positioned(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    event: &ThreadEvent,
    item: Option<&Item>,
    at: Timestamp,
) -> StoreResult<(u64, Option<u64>)> {
    let seq = next_seq(tx, thread)?;
    insert_event(tx, thread, seq, event, at)?;
    let ordinal = item
        .map(|item| upsert_item(tx, thread, item, seq))
        .transpose()?;
    bump_thread(tx, thread, seq, at)?;
    Ok((seq, ordinal))
}

fn append_item(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    item: Item,
    at: Timestamp,
) -> StoreResult<(u64, ThreadEvent)> {
    let mut event = ThreadEvent::for_item(item);
    let (seq, ordinal) = append_positioned(tx, thread, &event, event.item(), at)?;
    if let Some(item) = event.item_mut() {
        item.ordinal = ordinal;
    }
    Ok((seq, event))
}

pub(super) fn next_seq(tx: &rusqlite::Transaction<'_>, thread: &ThreadId) -> StoreResult<u64> {
    let last = tx
        .prepare_cached("SELECT last_seq FROM threads WHERE thread_id = ?1")?
        .query_row([thread.as_str()], |r| r.unsigned(0))
        .optional()?
        .ok_or(StoreError::NotFound("thread"))?;
    Ok(last + 1)
}

pub(super) fn insert_event(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    seq: u64,
    event: &ThreadEvent,
    at: Timestamp,
) -> StoreResult<()> {
    tx.prepare_cached(
        "INSERT INTO thread_events (thread_id, seq, event_type, item_id, payload_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?
    .execute(params![
        thread.as_str(),
        row::to_db(seq),
        event.event_type(),
        event.item_id().map(|i| i.as_str()),
        serde_json::to_string(tool_images::project_event(event).as_ref())?,
        at
    ])?;
    Ok(())
}

pub(super) fn upsert_item(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    item: &Item,
    seq: u64,
) -> StoreResult<u64> {
    let first = tx.prepare_cached(
        "INSERT INTO thread_items (thread_id, item_id, turn_id, kind, payload_json, first_seq, last_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT(thread_id, item_id) DO UPDATE SET
            kind = excluded.kind, payload_json = excluded.payload_json, last_seq = excluded.last_seq RETURNING first_seq",
    )?
    .query_row(params![
        thread.as_str(),
        item.item_id.as_str(),
        item.turn_id.as_str(),
        item.kind(),
        serde_json::to_string(item)?,
        row::to_db(seq)
    ], |row| row.unsigned(0))?;
    Ok(first)
}

pub(super) fn bump_thread(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    seq: u64,
    at: Timestamp,
) -> StoreResult<()> {
    tx.prepare_cached("UPDATE threads SET last_seq = ?2, updated_at = ?3 WHERE thread_id = ?1")?
        .execute(params![thread.as_str(), row::to_db(seq), at])?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod fixtures {
    use s1_protocol::ids::{ProjectId, RequestId, TaskId, ThreadId};
    use s1_protocol::item::{ActionCode, DelegationStatus};
    use s1_protocol::model::{Actor, CreationSource, PendingPermission};
    use s1_protocol::permission::PermissionMode;
    use s1_protocol::task::{
        CompletionWake, DelegationMode, InteractionMode, Isolation, ProviderOption,
    };

    use super::{DelegatedTask, NewThread};

    pub(crate) fn make_project(store: &super::Store, thread: &ThreadId) {
        use crate::sync::LockExt;

        let look = s1_protocol::workstream::WorkstreamLook::default();
        let stream = s1_protocol::workstream::Workstream::new(look, PermissionMode::Auto);
        super::workstreams::write(&store.conn.locked(), thread, &stream).unwrap();
    }

    pub(crate) fn new_thread(project_id: ProjectId) -> NewThread {
        NewThread {
            project_id,
            parent_thread_id: None,
            title: "t".into(),
            agent_id: "fake".into(),
            model_id: None,
            effort: None,
            service_tier: None,
            permission_mode: PermissionMode::ApprovalRequired,
            interaction_mode: InteractionMode::default(),
            created_by: Actor::default(),
            creation_source: CreationSource::default(),
        }
    }

    pub(crate) fn delegated_task(parent: &ThreadId) -> DelegatedTask {
        DelegatedTask {
            remote_child: None,
            remote_stop: None,
            after: Vec::new(),
            work: None,
            task_id: TaskId::new(),
            parent_thread_id: parent.clone(),
            parent_run_id: None,
            child_thread_id: None,
            title: "Review".into(),
            task: "Review the auth flow".into(),
            role: Some("review".into()),
            isolation: Isolation::Worktree,
            mode: DelegationMode::Async,
            provider_instance_id: "codex".into(),
            model: None,
            options: vec![ProviderOption {
                id: "reasoningEffort".into(),
                value: "high".into(),
            }],
            runtime_mode: PermissionMode::Auto,
            interaction_mode: InteractionMode::Default,
            status: DelegationStatus::Starting,
            completion_wake: CompletionWake::Always,
            completion_delivery: None,
            summary: None,
            client_request_id: Some("req-1".into()),
            created_at: 1,
            updated_at: 1,
            completed_at: None,
        }
    }

    pub(crate) fn permission(thread_id: ThreadId) -> PendingPermission {
        PendingPermission {
            request_id: RequestId::new(),
            thread_id,
            item_id: None,
            action: ActionCode::Execute,
            title: None,
            command: None,
            path: None,
            cwd: None,
            scope: None,
            created_at: 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::DeltaChannel;
    use s1_protocol::ids::ClientMsgId;

    fn setup() -> (Store, ThreadSummary) {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let thread = store
            .create_thread(
                NewThread {
                    effort: Some("high".into()),
                    ..fixtures::new_thread(project.project_id)
                },
                1,
            )
            .unwrap();
        (store, thread)
    }

    #[test]
    fn a_departing_thread_cannot_dispatch_restart_or_roll_back_until_the_result_is_known() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let token = ClientMsgId::new();
        let status = |state: &str| {
            let encoded = serde_json::json!({"id":"test","environment_id":"peer","label":"work","phase":state});
            store
                .conn
                .locked()
                .execute(
                    "UPDATE threads SET handoff=?1 WHERE thread_id=?2",
                    params![encoded.to_string(), id.as_str()],
                )
                .unwrap();
        };

        for phase in ["preparing", "sending", "checking", "moved"] {
            status(phase);
            assert_eq!(
                store
                    .listed_threads(None, false)
                    .unwrap()
                    .iter()
                    .any(|t| &t.thread_id == id),
                phase != "moved"
            );
            assert_eq!(&store.thread(id).unwrap().thread_id, id);
            assert!(
                matches!(
                    store.enqueue_message(id, &token, "late", 1),
                    Err(StoreError::ThreadBusy)
                ),
                "{phase}"
            );
            assert!(
                matches!(
                    store.start_turn(id, &TurnId::new(), TurnTrigger::User, 2),
                    Err(StoreError::ThreadBusy)
                ),
                "{phase}"
            );
            assert!(
                matches!(store.roll_back(id, 0, None, 3), Err(StoreError::ThreadBusy)),
                "{phase}"
            );
            if phase != "moved" {
                assert!(matches!(
                    store.delete_thread(id),
                    Err(StoreError::ThreadBusy)
                ));
                assert!(matches!(
                    store.remove_project(&thread.project_id),
                    Err(StoreError::ThreadBusy)
                ));
            }
        }
        status("failed");
        assert!(
            store
                .listed_threads(None, false)
                .unwrap()
                .iter()
                .any(|t| &t.thread_id == id)
        );
        store.enqueue_message(id, &token, "here", 4).unwrap();
        assert_eq!(store.queue_len(id).unwrap(), 1);
    }

    #[test]
    fn native_child_bindings_are_scoped_to_the_parent_and_its_provider_session() {
        let (store, parent) = setup();
        let other = store
            .create_thread(fixtures::new_thread(parent.project_id.clone()), 2)
            .unwrap();
        let launch = |parent: &ThreadSummary, session: &str| {
            store
                .set_agent_session(&parent.thread_id, Some(session))
                .unwrap();
            store
                .native_child(parent, "call", "Reviewer".into(), None, 3)
                .unwrap()
                .thread_id
        };
        let first = launch(&parent, "session");
        assert_ne!(launch(&other, "session"), first);
        assert_ne!(launch(&parent, "another"), first);
        assert_eq!(launch(&parent, "session"), first);
        assert_eq!(store.agent_session(&first).unwrap(), None);
    }

    fn patch(thread: &ThreadSummary) -> ThreadUpdateParams {
        ThreadUpdateParams::new(thread.thread_id.clone())
    }

    #[test]
    fn interaction_mode_round_trips() {
        let (store, thread) = setup();
        assert_eq!(thread.interaction_mode, InteractionMode::Default);
        let plan = store
            .update_thread(
                &ThreadUpdateParams {
                    interaction_mode: Some(InteractionMode::Plan),
                    ..patch(&thread)
                },
                None,
                1,
            )
            .unwrap();
        assert_eq!(plan.interaction_mode, InteractionMode::Plan);
        assert_eq!(
            store.thread(&thread.thread_id).unwrap().interaction_mode,
            InteractionMode::Plan
        );
    }

    #[test]
    fn model_options_update_and_clear() {
        let (store, thread) = setup();
        assert_eq!(
            store.thread(&thread.thread_id).unwrap().effort.as_deref(),
            Some("high")
        );
        let mut set = patch(&thread);
        set.model_id = Some("opus".into());
        set.effort = Some("max".into());
        set.service_tier = Some("fast".into());
        let updated = store.update_thread(&set, None, 2).unwrap();
        assert_eq!(updated.model_id.as_deref(), Some("opus"));
        assert_eq!(updated.effort.as_deref(), Some("max"));
        assert_eq!(updated.service_tier.as_deref(), Some("fast"));
        let untouched = store.update_thread(&patch(&thread), None, 3).unwrap();
        assert_eq!(untouched.model_id.as_deref(), Some("opus"));
        let mut clear = patch(&thread);
        clear.model_id = Some(String::new());
        clear.effort = Some(String::new());
        let cleared = store.update_thread(&clear, None, 4).unwrap();
        assert_eq!(cleared.model_id, None);
        assert_eq!(cleared.effort, None);
        assert_eq!(cleared.service_tier, None);
    }

    #[test]
    fn pin_sets_and_clears_without_touching_order() {
        let (store, thread) = setup();
        let mut pin = patch(&thread);
        pin.pinned = Some(true);
        let pinned = store.update_thread(&pin, None, 5).unwrap();
        assert_eq!(pinned.organization.pinned_at, Some(5));
        assert_eq!(pinned.updated_at, thread.updated_at);
        let again = store.update_thread(&pin, None, 9).unwrap();
        assert_eq!(again.organization.pinned_at, Some(5));
        let mut archive = patch(&thread);
        archive.archived = Some(true);
        let archived = store.update_thread(&archive, None, 10).unwrap();
        assert!(archived.archived);
        assert_eq!(archived.organization.pinned_at, Some(5));
        let mut unpin = patch(&thread);
        unpin.pinned = Some(false);
        let cleared = store.update_thread(&unpin, None, 11).unwrap();
        assert_eq!(cleared.organization.pinned_at, None);
        assert_eq!(store.threads().unwrap()[0].organization.pinned_at, None);
        for (since, kept) in [(5, 5), (99, 12)] {
            pin.pinned_at = Some(since);
            let back = store.update_thread(&pin, None, 12).unwrap();
            assert_eq!(back.organization.pinned_at, Some(kept));
            store.update_thread(&unpin, None, 13).unwrap();
        }
    }

    #[test]
    fn context_reports_persist_until_the_agent_changes() {
        let (store, thread) = setup();
        assert_eq!(store.context_report(&thread.thread_id).unwrap(), None);
        let report = ContextReport {
            used: 33_000,
            window: 200_000,
            updated_at: 7,
            ..ContextReport::default()
        };
        let summary = store
            .set_context_report(&thread.thread_id, Some(&report))
            .unwrap();
        assert_eq!(summary.context_updated_at, Some(7));
        assert_eq!(
            store.context_report(&thread.thread_id).unwrap(),
            Some(report)
        );
        let mut same = patch(&thread);
        same.title = Some("renamed".into());
        store.update_thread(&same, None, 8).unwrap();
        assert!(store.context_report(&thread.thread_id).unwrap().is_some());
        let mut switch = patch(&thread);
        switch.agent_id = Some("other".into());
        let switched = store.update_thread(&switch, None, 9).unwrap();
        assert_eq!(switched.context_updated_at, None);
        assert_eq!(store.context_report(&thread.thread_id).unwrap(), None);
        assert!(matches!(
            store.context_report(&ThreadId::new()),
            Err(StoreError::NotFound("thread"))
        ));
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
            stream_ms: Some(8_000),
            stream_tokens: Some(380),
            model_id: Some("gpt-5.4".into()),
            cache_read_tokens: Some(20_000),
            cache_write_tokens: Some(0),
            ..Usage::default()
        };
        store
            .end_turn(&turn, StopReason::EndTurn, usage, 4)
            .unwrap();
        let turns = store.turns_for(&thread.thread_id, &[item]).unwrap();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].output_tokens, Some(400));
        assert_eq!(turns[0].stream_ms, Some(8_000));
        assert_eq!(turns[0].stream_tokens, Some(380));
        assert_eq!(turns[0].model_id.as_deref(), Some("gpt-5.4"));
        let buckets = store.usage_buckets(0).unwrap();
        assert_eq!(buckets.len(), 1);
        assert_eq!(
            (
                buckets[0].turns,
                buckets[0].input_tokens,
                buckets[0].output_tokens
            ),
            (1, 30_000, 400)
        );
        assert_eq!(
            (buckets[0].stream_ms, buckets[0].stream_tokens),
            (8_000, 380)
        );
        assert_eq!(buckets[0].model_id.as_deref(), Some("gpt-5.4"));
        assert_eq!(buckets[0].cost_nanos, None);
        assert_eq!(buckets[0].priced_turns, 0);
        assert!(store.usage_buckets(10).unwrap().is_empty());
        assert_eq!(turns[0].context_tokens, Some(21_000));
        assert_eq!(turns[0].context_window, Some(200_000));
        assert_eq!(turns[0].ended_at, Some(4));
    }

    #[test]
    fn batched_turns_match_point_lookups_and_decode_only_the_first_ready_checkpoint() {
        use s1_protocol::checkpoint::{Checkpoint, CheckpointFile, CheckpointStatus};
        let (store, thread) = setup();
        let mut update = patch(&thread);
        update.model_id = Some("model-for-batch".into());
        store.update_thread(&update, None, 0).unwrap();
        let id = &thread.thread_id;
        let mut items = Vec::new();
        for n in (0..12).rev() {
            let turn = TurnId::from_raw(format!("turn-{n:02}"));
            store
                .start_turn(id, &turn, TurnTrigger::User, n / 4)
                .unwrap();
            items.push(agent_item(&turn, "reply", ItemStatus::Completed));
        }
        let first = &items[0].turn_id;
        for (ordinal, status) in [
            (1, CheckpointStatus::Missing),
            (2, CheckpointStatus::Ready),
            (3, CheckpointStatus::Ready),
            (4, CheckpointStatus::Ready),
        ] {
            store
                .record_checkpoint(&Checkpoint {
                    thread_id: id.clone(),
                    ordinal,
                    turn_id: Some(if ordinal == 4 {
                        TurnId::new()
                    } else {
                        first.clone()
                    }),
                    status,
                    files: vec![CheckpointFile {
                        path: format!("file-{ordinal}"),
                        additions: 1,
                        deletions: 0,
                    }],
                    captured_at: 5,
                })
                .unwrap();
        }
        store
            .conn
            .locked()
            .execute(
                "UPDATE checkpoints SET files_json = 'invalid' WHERE ordinal >= 3",
                [],
            )
            .unwrap();
        let mut expected = items
            .iter()
            .flat_map(|item| store.turns_for(id, std::slice::from_ref(item)).unwrap())
            .collect::<Vec<_>>();
        expected.reverse();
        assert_eq!(expected[0].model_id.as_deref(), Some("model-for-batch"));
        assert_eq!(expected[0].checkpoint_files, None);
        assert_eq!(
            expected[11].checkpoint_files.as_ref().unwrap()[0].path,
            "file-2"
        );
        items.push(items[0].clone());
        items.push(agent_item(&TurnId::new(), "unmatched", ItemStatus::Pending));
        assert_eq!(store.turns_for(id, &items).unwrap(), expected);
        store
            .conn
            .locked()
            .execute(
                "UPDATE checkpoints SET files_json = 'invalid' WHERE ordinal = 2",
                [],
            )
            .unwrap();
        assert!(store.turns_for(id, &items).is_err());
    }

    #[test]
    fn usage_keeps_reported_cost_and_the_identity_at_turn_start() {
        let (store, thread) = setup();
        let mut update = patch(&thread);
        update.model_id = Some("claude-opus-5-5".into());
        store.update_thread(&update, None, 2).unwrap();
        let turn = TurnId::new();
        store
            .start_turn(&thread.thread_id, &turn, TurnTrigger::User, 3)
            .unwrap();
        update.model_id = Some("claude-sonnet-5-5".into());
        store.update_thread(&update, None, 4).unwrap();
        let resolved = store
            .end_turn(
                &turn,
                StopReason::EndTurn,
                Usage {
                    input_tokens: Some(1_000),
                    output_tokens: Some(2_000),
                    cache_read_tokens: Some(0),
                    cache_write_tokens: Some(0),
                    reported_cost_nanos: Some(15_000_000),
                    ..Default::default()
                },
                5,
            )
            .unwrap();
        assert_eq!(resolved.as_deref(), Some("claude-opus-5-5"));
        let bucket = &store.usage_buckets(0).unwrap()[0];
        assert_eq!(bucket.model_id.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(bucket.cost_nanos, Some(15_000_000));
        assert_eq!(bucket.priced_turns, 1);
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
                    parent_thread_id: Some(thread.thread_id.clone()),
                    title: "c".into(),
                    ..fixtures::new_thread(thread.project_id.clone())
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
    fn listing_filters_projects_children_and_archives_before_loading_summaries() {
        let (store, root) = setup();
        let project = &root.project_id;
        let other = store.create_project("/other", "other", None, 2).unwrap();
        let peer = store
            .create_thread(fixtures::new_thread(other.project_id), 3)
            .unwrap();
        let child = store
            .create_thread(
                NewThread {
                    parent_thread_id: Some(root.thread_id.clone()),
                    ..fixtures::new_thread(project.clone())
                },
                4,
            )
            .unwrap();
        let archived = store
            .create_thread(fixtures::new_thread(project.clone()), 5)
            .unwrap();
        let mut update = patch(&archived);
        update.archived = Some(true);
        let archived = store.update_thread(&update, None, 6).unwrap();
        assert_eq!(
            store
                .listed_threads(Some(project), false)
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&root)
        );
        assert_eq!(
            store.listed_threads(None, false).unwrap(),
            [root.clone(), peer]
        );
        assert_eq!(
            store.listed_threads(Some(project), true).unwrap(),
            [root.clone(), child.clone()]
        );
        assert_eq!(
            store.project_threads(project).unwrap(),
            [root, child, archived]
        );
    }

    #[test]
    fn projects_rename_and_remove_with_threads() {
        let (store, thread) = setup();
        let renamed = store
            .update_project(
                &thread.project_id,
                Some("renamed"),
                Some("codex"),
                None,
                None,
                5,
            )
            .unwrap();
        assert_eq!(renamed.name, "renamed");
        assert_eq!(renamed.default_agent_id.as_deref(), Some("codex"));
        let cleared = store
            .update_project(&thread.project_id, None, Some(""), None, None, 6)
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
    fn sql_enum_literals_match_their_enums() {
        use s1_protocol::checkpoint::CheckpointStatus;
        use s1_protocol::item::DelegationStatus;
        use s1_protocol::task::{CompletionDelivery, CompletionWake, TransferStatus};
        let pairs = [
            ("waiting_approval", ThreadStatus::WaitingApproval.as_str()),
            ("running", ThreadStatus::Running.as_str()),
            ("pending", PermissionStatus::PENDING),
            ("failed", WorktreeSetup::Failed.as_str()),
            ("cancelled", WorktreeSetup::Cancelled.as_str()),
            ("creating", WorktreeSetup::Creating.as_str()),
            ("fetching_base", WorktreeSetup::FetchingBase.as_str()),
            ("queued", DelegationStatus::Queued.as_str()),
            ("starting", DelegationStatus::Starting.as_str()),
            ("running", DelegationStatus::Running.as_str()),
            ("waiting", DelegationStatus::Waiting.as_str()),
            ("completed", DelegationStatus::Completed.as_str()),
            ("failed", DelegationStatus::Failed.as_str()),
            ("interrupted", DelegationStatus::Interrupted.as_str()),
            ("cancelled", DelegationStatus::Cancelled.as_str()),
            ("pending", CompletionDelivery::Pending.as_str()),
            ("always", CompletionWake::Always.as_str()),
            ("pending", TransferStatus::Pending.as_str()),
            ("ready", CheckpointStatus::Ready.as_str()),
        ];
        for (literal, value) in pairs {
            assert_eq!(literal, value);
        }
        assert_eq!(
            serde_json::to_value([ItemStatus::Pending, ItemStatus::Running]).unwrap(),
            serde_json::json!(["pending", "running"])
        );
    }

    #[test]
    fn projects_are_unique_by_root() {
        let store = Store::open_in_memory().unwrap();
        store.create_project("/a", "a", None, 1).unwrap();
        assert!(matches!(
            store.create_project("/a", "again", None, 2),
            Err(StoreError::AlreadyExists)
        ));
        let projects = store.projects().unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "a");
    }

    #[test]
    fn the_scratch_project_is_created_once_and_adopts_an_old_root() {
        let store = Store::open_in_memory().unwrap();
        let old = store
            .create_project("/h/scratch", "Scratch", None, 1)
            .unwrap();
        assert_eq!(old.kind, ProjectKind::Workspace);
        let (adopted, changed) = store
            .ensure_scratch_project("/h/scratch", "No workspace", 2)
            .unwrap();
        assert!(changed);
        assert_eq!(adopted.project_id, old.project_id);
        assert_eq!(adopted.kind, ProjectKind::Scratch);
        assert_eq!(adopted.name, "No workspace");
        let (again, changed) = store
            .ensure_scratch_project("/elsewhere", "No workspace", 3)
            .unwrap();
        assert!(!changed);
        assert_eq!(again, adopted);
        assert_eq!(store.projects().unwrap().len(), 1);
        let fresh = Store::open_in_memory().unwrap();
        let (created, changed) = fresh
            .ensure_scratch_project("/h/scratch", "No workspace", 1)
            .unwrap();
        assert!(changed);
        assert!(created.is_scratch());
        assert_eq!(fresh.project(&created.project_id).unwrap(), created);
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
        assert_eq!(store.item_count(id).unwrap(), 1);
        assert_eq!(store.message_items(id).unwrap(), [item.clone()]);
        let (snap_seq, items, _) = store.snapshot(id, 10).unwrap();
        assert_eq!(snap_seq, 3);
        assert!(matches!(&items[0].body, ItemBody::AgentMsg { text } if text == "Hello world"));
        item.status = ItemStatus::Completed;
        let mut event = ThreadEvent::for_item(item);
        let final_seq = store.append_live(id, &mut event, 4).unwrap();
        assert_eq!(event.item().unwrap().ordinal, Some(seqs[0]));
        assert_eq!(final_seq, 4);
        let types = store.raw_event_types(id).unwrap();
        assert_eq!(types, vec![(4, "agent_msg".to_string())]);
        assert_eq!(store.thread(id).unwrap().last_seq, 4);
        assert_eq!(store.events_after(id, 0, 100).unwrap().len(), 1);
        assert!(store.replay(id, 0, 1).unwrap().is_some());
        assert!(store.replay(id, 0, 0).unwrap().is_none());
        assert!(store.replay(id, final_seq, 0).unwrap().is_some());
        assert!(store.replay(id, final_seq + 1, 1).unwrap().is_none());
        assert!(store.replay(id, u64::MAX, 1).unwrap().is_none());
    }

    #[test]
    fn replay_budget_counts_bytes_even_for_few_events() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let item = Item::new(
            TurnId::new(),
            ItemStatus::Running,
            ItemBody::AgentMsg {
                text: "中".repeat(11000),
            },
            1,
        );
        for _ in 0..32 {
            store
                .append(id, &ThreadEvent::for_item(item.clone()), 1)
                .unwrap();
        }
        assert!(store.replay(id, 0, 2000).unwrap().is_none());
        assert!(store.replay(id, 31, 2000).unwrap().is_some());
    }

    #[test]
    fn the_chat_opens_on_ten_prompts_and_pages_back_forty_at_a_time() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        for n in 0..55 {
            let turn = TurnId::new();
            let prompt: Item = serde_json::from_value(serde_json::json!({
                "item_id":format!("u{n}"),"turn_id":turn,"status":"completed","created_at":n,"updated_at":n,
                "kind":"user_msg","text":format!("prompt {n}")
            })).unwrap();
            let answer = agent_item(&turn, "reply", ItemStatus::Completed);
            for item in [prompt, answer] {
                store.append(id, &ThreadEvent::for_item(item), n).unwrap();
            }
        }
        let (_, first, more) = store.snapshot_page(id, 50, true).unwrap();
        assert!(more);
        assert_eq!(first.len(), 20);
        assert_eq!(first[0].item_id.as_str(), "u45");
        let (earlier, more) = store
            .history_page(id, &first[0].item_id, 150, true)
            .unwrap();
        assert!(more);
        assert_eq!(earlier.len(), 80);
        assert_eq!(earlier[0].item_id.as_str(), "u5");
        let (oldest, more) = store
            .history_page(id, &earlier[0].item_id, 150, true)
            .unwrap();
        assert!(!more);
        assert_eq!(oldest.len(), 10);
        let mut all = [oldest, earlier, first].concat();
        assert!(all.windows(2).all(|pair| pair[0].ordinal < pair[1].ordinal));
        all.iter_mut().for_each(|item| item.ordinal = None);
        assert_eq!(all, store.timeline(id).unwrap());
        assert_eq!(store.snapshot(id, 50).unwrap().1.len(), 50);
        store.conn.locked().execute(
            "UPDATE thread_items SET payload_json = x'ff' WHERE thread_id = ?1 AND item_id = 'u0'",
            [id.as_str()],
        ).unwrap();
        let (_, first, _) = store.snapshot_page(id, 50, true).unwrap();
        let (earlier, _) = store
            .history_page(id, &first[0].item_id, 150, true)
            .unwrap();
        let error = store
            .history_page(id, &earlier[0].item_id, 150, true)
            .unwrap_err();
        assert!(error.is_invalid_data());
    }

    #[test]
    fn a_long_turn_opens_whole_and_a_promptless_chat_keeps_the_short_window() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        for n in 0..250 {
            let item = agent_item(&turn, &format!("step {n}"), ItemStatus::Completed);
            store.append(id, &ThreadEvent::for_item(item), n).unwrap();
        }
        let (_, agent_only, more) = store.snapshot_page(id, 75, true).unwrap();
        assert!(more);
        assert_eq!(agent_only.len(), 75);
        let prompt: Item = serde_json::from_value(serde_json::json!({
            "item_id":"u0","turn_id":TurnId::new(),"status":"completed","created_at":200,"updated_at":200,
            "kind":"user_msg","text":"go"
        }))
        .unwrap();
        store
            .append(id, &ThreadEvent::for_item(prompt), 300)
            .unwrap();
        for n in 0..300 {
            let item = agent_item(&turn, &format!("tool {n}"), ItemStatus::Completed);
            store
                .append(id, &ThreadEvent::for_item(item), 301 + n)
                .unwrap();
        }
        let (_, window, more) = store.snapshot_page(id, 75, true).unwrap();
        assert!(more);
        assert_eq!(window.len(), 500);
        assert!(window.iter().any(|item| item.item_id.as_str() == "u0"));
        assert_eq!(store.snapshot(id, 75).unwrap().1.len(), 75);
    }

    #[test]
    fn snapshot_and_history_page_by_first_seq() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        let mut ids = Vec::new();
        let mut seqs = Vec::new();
        let mut first = None;
        for i in 0..5 {
            let item = agent_item(&turn, &format!("m{i}"), ItemStatus::Completed);
            ids.push(item.item_id.clone());
            first.get_or_insert_with(|| item.clone());
            seqs.push(store.append(id, &ThreadEvent::for_item(item), 2).unwrap());
        }
        let ordinals = |items: &[Item]| items.iter().map(|i| i.ordinal).collect::<Vec<_>>();
        let (_, items, has_more) = store.snapshot(id, 2).unwrap();
        assert!(has_more);
        assert_eq!(
            items.iter().map(|i| &i.item_id).collect::<Vec<_>>(),
            vec![&ids[3], &ids[4]]
        );
        assert_eq!(ordinals(&items), [Some(seqs[3]), Some(seqs[4])]);
        let (older, more) = store.history(id, &ids[3], 2).unwrap();
        assert!(more);
        assert_eq!(
            older.iter().map(|i| &i.item_id).collect::<Vec<_>>(),
            vec![&ids[1], &ids[2]]
        );
        assert_eq!(ordinals(&older), [Some(seqs[1]), Some(seqs[2])]);
        let (oldest, more) = store.history(id, &ids[1], 5).unwrap();
        assert!(!more);
        assert_eq!(oldest.len(), 1);

        let settled = first.unwrap();
        let resettled = store
            .append(id, &ThreadEvent::for_item(settled), 3)
            .unwrap();
        let replayed = store.replay(id, seqs[4], 10).unwrap().unwrap();
        assert_eq!(replayed.len(), 1);
        assert_eq!(replayed[0].0, resettled);
        assert_eq!(replayed[0].1.item().unwrap().ordinal, Some(seqs[0]));
    }

    #[test]
    fn timeline_page_decodes_only_returned_items_but_counts_all_requests() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        let older = agent_item(&turn, "older", ItemStatus::Completed);
        let question = Item::new(
            turn.clone(),
            ItemStatus::Running,
            ItemBody::Question {
                request_id: RequestId::new(),
                questions: Vec::new(),
                answers: None,
                by_message: false,
                answered_by_agent: false,
            },
            3,
        );
        let newer = agent_item(&turn, "newer", ItemStatus::Completed);
        for item in [older, question, newer.clone()] {
            store.append(id, &ThreadEvent::for_item(item), 4).unwrap();
        }
        store
            .insert_permission(&fixtures::permission(id.clone()), None)
            .unwrap();
        store
            .conn
            .locked()
            .execute(
                "UPDATE thread_items SET payload_json = '{}' WHERE first_seq = 1",
                [],
            )
            .unwrap();
        let page = store.timeline_page(id, None, false, None, None, 1).unwrap();
        assert_eq!(page.item_count, 3);
        assert_eq!(page.pending_requests, 2);
        assert_eq!(page.items, [(2, newer)]);
        assert!(page.has_earlier);
        assert!(
            store
                .timeline_page(id, None, false, None, Some(2), 1)
                .is_err()
        );
    }

    #[test]
    fn latest_runs_resolve_ties_and_ignore_rolled_back_turns() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let completed = TurnId::new();
        let active = TurnId::new();
        for run in [&completed, &active] {
            store.start_turn(id, run, TurnTrigger::User, 4).unwrap();
        }
        store
            .end_turn(&completed, StopReason::EndTurn, Usage::default(), 5)
            .unwrap();
        let runs = store.runs(id).unwrap();
        assert_eq!(store.latest_run(id, false).unwrap().as_ref(), runs.last());
        assert_eq!(store.latest_run(id, true).unwrap().as_ref(), runs.first());
        assert_eq!(store.last_run(id).unwrap(), Some(active));
        store.roll_back(id, 1, None, 6).unwrap();
        assert_eq!(store.last_run(id).unwrap(), Some(completed));
        store.roll_back(id, 0, None, 7).unwrap();
        assert_eq!(store.latest_run(id, true).unwrap(), None);
    }

    #[test]
    fn rollback_keeps_other_threads_and_recovers_only_the_latest_live_turn() {
        use s1_protocol::checkpoint::{Checkpoint, CheckpointStatus};
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let sibling = store
            .create_thread(fixtures::new_thread(thread.project_id), 2)
            .unwrap()
            .thread_id;
        let [first, second, third] = std::array::from_fn(|_| TurnId::new());
        let reply =
            |turn: &TurnId| ThreadEvent::for_item(agent_item(turn, "hi", ItemStatus::Completed));
        for target in [id, &sibling] {
            store
                .record_checkpoint(&Checkpoint {
                    thread_id: target.clone(),
                    ordinal: 0,
                    turn_id: None,
                    status: CheckpointStatus::Ready,
                    files: Vec::new(),
                    captured_at: 1,
                })
                .unwrap();
        }
        for turn in [&first, &second, &third] {
            store.start_turn(id, turn, TurnTrigger::User, 3).unwrap();
            store.append(id, &reply(turn), 4).unwrap();
            store.append(&sibling, &reply(turn), 4).unwrap();
            assert!(store.turns_missing_checkpoints().unwrap().is_empty());
            store
                .end_turn(turn, StopReason::EndTurn, Usage::default(), 5)
                .unwrap();
        }
        assert_eq!(
            store.turns_missing_checkpoints().unwrap(),
            std::slice::from_ref(&third)
        );
        let (removed, seq, event) = store.roll_back(id, 1, Some("cursor"), 6).unwrap();
        assert_eq!(removed, [second, third]);
        assert_eq!(event, ThreadEvent::RolledBack { turn_ids: removed });
        assert_eq!(seq, 4);
        assert_eq!(store.timeline(id).unwrap()[0].turn_id, first);
        assert_eq!(store.item_count(id).unwrap(), 1);
        assert_eq!(store.item_count(&sibling).unwrap(), 3);
        assert_eq!(store.turns_missing_checkpoints().unwrap(), [first]);
        assert!(store.roll_back(id, 1, None, 7).unwrap().0.is_empty());
        assert_eq!(store.item_count(id).unwrap(), 1);
        assert_eq!(
            store
                .conn
                .locked()
                .query_row(
                    "SELECT count(*) FROM turns WHERE rolled_back_at = 6",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            2
        );
        store.roll_back(id, 0, None, 8).unwrap();
        assert!(store.turns_missing_checkpoints().unwrap().is_empty());
    }

    #[test]
    fn side_chat_reads_only_the_budgeted_tail_through_the_fork() {
        use s1_protocol::task::TransferKind;
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let side = store
            .create_thread(fixtures::new_thread(thread.project_id), 2)
            .unwrap();
        let fork = TurnId::new();
        let later = TurnId::new();
        for run in [&fork, &later] {
            store.start_turn(id, run, TurnTrigger::User, 3).unwrap();
        }
        let long = "文".repeat(9_000);
        for (turn, text) in [
            (&fork, "omitted"),
            (&fork, long.as_str()),
            (&fork, "in scope"),
            (&later, "too new"),
        ] {
            let item = agent_item(turn, text, ItemStatus::Completed);
            store.append(id, &ThreadEvent::for_item(item), 4).unwrap();
        }
        store
            .conn
            .locked()
            .execute(
                "UPDATE thread_items SET payload_json = '{}' WHERE first_seq = 1",
                [],
            )
            .unwrap();
        store
            .insert_transfer(&ContextTransfer::pending(
                TransferKind::SideChat,
                id,
                &side.thread_id,
                Some(fork),
                Actor::User,
                4,
            ))
            .unwrap();
        let context = crate::mcp::context_transfer::transferred_context(&store, &side.thread_id)
            .unwrap()
            .unwrap();
        assert!(context.text.chars().count() <= 8_000);
        assert!(context.text.contains("Assistant: …文"));
        assert!(context.text.contains("Assistant: in scope"));
        assert!(!context.text.contains("too new"));
        assert!(store.timeline(id).is_err());
    }

    #[test]
    fn queue_dedupes_by_client_msg_id_before_and_after_delivery() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let cm = ClientMsgId::from_raw("cm_1");
        let Enqueued::New(entry, _) = store.enqueue_message(id, &cm, "hi", 5).unwrap() else {
            panic!("expected new");
        };
        assert_eq!(
            store.enqueue_message(id, &cm, "hi", 6).unwrap(),
            Enqueued::Duplicate(entry.item_id.clone())
        );
        let next = store.next_queued(id).unwrap().unwrap();
        assert_eq!(next.item_id, entry.item_id);
        assert_eq!(store.item_count(id).unwrap(), 0);
        let turn = TurnId::new();
        store.deliver_queued(&next, &turn, 7).unwrap();
        assert_eq!(store.queue_len(id).unwrap(), 0);
        assert_eq!(store.item_count(id).unwrap(), 1);
        assert_eq!(
            store.enqueue_message(id, &cm, "hi", 8).unwrap(),
            Enqueued::Duplicate(entry.item_id)
        );
    }

    #[test]
    fn permissions_resolve_once() {
        let (store, thread) = setup();
        let permission = PendingPermission {
            command: Some("cargo test".into()),
            ..fixtures::permission(thread.thread_id.clone())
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
            .conn
            .locked()
            .execute("UPDATE turns SET trigger = 'later'", [])
            .unwrap();
        assert!(store.turns_for(id, &[item]).is_err());
        store
            .conn
            .locked()
            .execute("UPDATE threads SET status = 'paused'", [])
            .unwrap();
        assert!(store.thread(id).is_err());
        store
            .conn
            .locked()
            .execute(
                "UPDATE threads SET status = 'idle', permission_mode = 'yolo'",
                [],
            )
            .unwrap();
        assert!(store.thread(id).is_err());
    }

    #[test]
    fn reconcile_closes_commands_left_on_settled_turns() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        store.start_turn(id, &turn, TurnTrigger::User, 1).unwrap();
        let item = Item::new(
            turn.clone(),
            ItemStatus::Running,
            ItemBody::ExecCommand {
                command: "make".into(),
                cwd: None,
                exit_code: None,
                duration_ms: None,
                output: Default::default(),
            },
            2,
        );
        store
            .append(id, &ThreadEvent::for_item(item.clone()), 2)
            .unwrap();
        let task = serde_json::from_value(
            serde_json::json!({"kind":"command","task_id":"job","item_id":item.item_id}),
        )
        .unwrap();
        store.set_background(id, &[task]).unwrap();
        store
            .end_turn(&turn, StopReason::EndTurn, Usage::default(), 3)
            .unwrap();
        store.set_status(id, ThreadStatus::Completed, 3).unwrap();
        store.reconcile(4).unwrap();
        assert_eq!(
            store.item(id, &item.item_id).unwrap().unwrap().status,
            ItemStatus::Cancelled
        );
        assert_eq!(store.thread(id).unwrap().status, ThreadStatus::Completed);
        assert!(store.thread(id).unwrap().background.is_empty());
    }

    #[test]
    fn reconcile_keeps_questions_answered_by_message() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let question = |turn: &TurnId| {
            Item::new(
                turn.clone(),
                ItemStatus::Pending,
                ItemBody::Question {
                    request_id: RequestId::new(),
                    questions: Vec::new(),
                    answers: None,
                    by_message: true,
                    answered_by_agent: false,
                },
                2,
            )
        };
        let ended = TurnId::new();
        store.start_turn(id, &ended, TurnTrigger::User, 1).unwrap();
        let kept = question(&ended);
        store
            .append(id, &ThreadEvent::for_item(kept.clone()), 2)
            .unwrap();
        store
            .end_turn(&ended, StopReason::EndTurn, Usage::default(), 3)
            .unwrap();
        store.set_status(id, ThreadStatus::Completed, 3).unwrap();
        let open = TurnId::new();
        store.start_turn(id, &open, TurnTrigger::User, 5).unwrap();
        store
            .set_status(id, ThreadStatus::WaitingApproval, 5)
            .unwrap();
        let lost = question(&open);
        store
            .append(id, &ThreadEvent::for_item(lost.clone()), 6)
            .unwrap();
        store.reconcile(7).unwrap();
        let summary = store.thread(id).unwrap();
        assert_eq!(summary.status, ThreadStatus::Interrupted);
        assert_eq!(
            summary.pending_request.map(|request| request.kind),
            Some(s1_protocol::model::PendingRequestKind::Question)
        );
        assert!(store.open_turn(id).unwrap().is_none());
        for item in [kept, lost] {
            assert_eq!(
                store.item(id, &item.item_id).unwrap().unwrap().status,
                ItemStatus::Pending
            );
        }
    }

    #[test]
    fn reconcile_closes_an_older_turn_whose_end_was_never_saved() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let (lost, latest) = (TurnId::new(), TurnId::new());
        store.start_turn(id, &lost, TurnTrigger::User, 2).unwrap();
        let body = ItemBody::Thought {
            text: "Looking".into(),
            duration_ms: None,
        };
        let thought = Item::new(lost.clone(), ItemStatus::Running, body, 3);
        store
            .append(id, &ThreadEvent::for_item(thought.clone()), 3)
            .unwrap();
        store
            .start_turn(id, &latest, TurnTrigger::User, 50)
            .unwrap();
        store
            .end_turn(&latest, StopReason::EndTurn, Usage::default(), 60)
            .unwrap();
        store.set_status(id, ThreadStatus::Completed, 60).unwrap();
        store.reconcile(100).unwrap();
        assert_eq!(store.thread(id).unwrap().status, ThreadStatus::Completed);
        assert_eq!(
            store.item(id, &thought.item_id).unwrap().unwrap().status,
            ItemStatus::Cancelled
        );
        let ended: Vec<_> = store
            .events_after(id, 0, 100)
            .unwrap()
            .into_iter()
            .filter_map(|(_, event)| match event {
                ThreadEvent::TurnEnded { turn_id, at, .. } => Some((turn_id, at)),
                _ => None,
            })
            .collect();
        assert_eq!(ended, vec![(lost, 3)]);
    }

    #[test]
    fn reconcile_interrupts_running_threads_and_expires_permissions() {
        let (store, thread) = setup();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        store.start_turn(id, &turn, TurnTrigger::User, 2).unwrap();
        store.set_status(id, ThreadStatus::Running, 2).unwrap();
        let permission = fixtures::permission(id.clone());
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
        assert_eq!(
            types,
            vec!["item", "item", "system", "turn_ended", "permission"]
        );
        assert!(store.turns_for(id, &[]).unwrap().is_empty());
    }
}
