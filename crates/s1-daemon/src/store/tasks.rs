use rusqlite::{OptionalExtension, Row, params};
use s1_protocol::ids::{TaskId, ThreadId, TurnId};
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::Timestamp;
use s1_protocol::model_selection::ModelSelection;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{
    CompletionDelivery, CompletionWake, DelegationMode, InteractionMode, Isolation, ProviderOption,
};
use s1_protocol::workstream::weight::WorkPick;

use super::row::RowExt;
use super::{Store, StoreResult};

use crate::sync::LockExt;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteChild {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<s1_protocol::ids::RequestId>,
    pub environment_id: String,
    pub thread_id: ThreadId,
    pub run_id: TurnId,
    pub label: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parent_archived: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DelegatedTask {
    pub remote_child: Option<RemoteChild>,
    pub remote_stop: Option<DelegationStatus>,
    pub after: Vec<TaskId>,
    pub work: Option<WorkPick>,
    pub task_id: TaskId,
    pub parent_thread_id: ThreadId,
    pub parent_run_id: Option<TurnId>,
    pub child_thread_id: Option<ThreadId>,
    pub title: String,
    pub task: String,
    pub role: Option<String>,
    pub isolation: Isolation,
    pub mode: DelegationMode,
    pub provider_instance_id: String,
    pub model: Option<String>,
    pub options: Vec<ProviderOption>,
    pub runtime_mode: PermissionMode,
    pub interaction_mode: InteractionMode,
    pub status: DelegationStatus,
    pub completion_wake: CompletionWake,
    pub completion_delivery: Option<CompletionDelivery>,
    pub summary: Option<String>,
    pub client_request_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub completed_at: Option<Timestamp>,
}

impl DelegatedTask {
    pub(crate) fn is_queued(&self) -> bool {
        self.status == DelegationStatus::Queued && self.remote_child.is_none()
    }

    pub(crate) fn awaits(&self, task: &DelegatedTask) -> bool {
        !self.status.is_terminal() && self.after.contains(&task.task_id)
    }

    pub fn awaits_wake(&self) -> bool {
        self.status.is_terminal()
            && self.completion_wake == CompletionWake::Always
            && self.completion_delivery == Some(CompletionDelivery::Pending)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskUpdate {
    pub status: Option<DelegationStatus>,
    pub summary: Option<String>,
    pub completion_wake: Option<CompletionWake>,
    pub completion_delivery: Option<CompletionDelivery>,
}

impl TaskUpdate {
    pub fn delivery(delivery: CompletionDelivery) -> Self {
        Self {
            completion_delivery: Some(delivery),
            ..Self::default()
        }
    }

    pub fn wake(wake: CompletionWake) -> Self {
        Self {
            completion_wake: Some(wake),
            ..Self::default()
        }
    }
}

pub(super) const COLUMNS: &str =
    "task_id, parent_thread_id, parent_run_id, child_thread_id, title, task,
    role, isolation, mode, provider_instance_id, model, options_json, runtime_mode,
    interaction_mode, status, completion_wake, completion_delivery, summary, client_request_id,
    created_at, updated_at, completed_at, remote_child, remote_stop, after, work";

pub(super) fn read_task(row: &Row<'_>) -> rusqlite::Result<DelegatedTask> {
    Ok(DelegatedTask {
        task_id: row.id(0)?,
        parent_thread_id: row.id(1)?,
        parent_run_id: row.id_opt(2)?,
        child_thread_id: row.id_opt(3)?,
        title: row.get(4)?,
        task: row.get(5)?,
        role: row.get(6)?,
        isolation: row.parsed(7, Isolation::parse)?,
        mode: row.parsed(8, DelegationMode::parse)?,
        provider_instance_id: row.get(9)?,
        model: row.get(10)?,
        options: row.json(11)?,
        runtime_mode: row.parsed(12, PermissionMode::parse)?,
        interaction_mode: row.parsed(13, InteractionMode::parse)?,
        status: row.parsed(14, DelegationStatus::parse)?,
        completion_wake: row.parsed(15, CompletionWake::parse)?,
        completion_delivery: row.parsed_opt(16, CompletionDelivery::parse)?,
        summary: row.get(17)?,
        client_request_id: row.get(18)?,
        created_at: row.get(19)?,
        updated_at: row.get(20)?,
        completed_at: row.get(21)?,
        remote_child: row.json_opt(22)?,
        remote_stop: row.parsed_opt(23, DelegationStatus::parse)?,
        after: row.json_opt(24)?.unwrap_or_default(),
        work: row.json_opt(25)?,
    })
}

impl Store {
    pub(crate) fn open_remote_tasks(&self) -> StoreResult<Vec<TaskId>> {
        super::row::ids(
            &self.conn.locked(),
            "SELECT task_id FROM delegated_tasks WHERE remote_child IS NOT NULL AND completed_at IS NULL",
            [],
        )
    }

    pub(crate) fn request_remote_stop(
        &self,
        task: &TaskId,
        outcome: DelegationStatus,
        at: Timestamp,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE delegated_tasks SET remote_stop=COALESCE(remote_stop,?2),completion_delivery='disposed',updated_at=?3
             WHERE task_id=?1 AND remote_child IS NOT NULL AND completed_at IS NULL",
            params![task.as_str(),outcome.as_str(),at])?;
        Ok(())
    }

    pub(crate) fn remote_progress(
        &self,
        task: &DelegatedTask,
        remote: &RemoteChild,
        status: DelegationStatus,
        summary: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<bool> {
        let terminal = status.is_terminal();
        let mut db = self.conn.locked();
        let tx = db.transaction()?;
        let recorded=tx.execute(
            "UPDATE delegated_tasks SET status=?3,summary=?4,updated_at=?5,remote_child=?7,
                completed_at=CASE WHEN ?6 THEN ?5 ELSE NULL END,
                completion_delivery=CASE WHEN ?6 THEN COALESCE(completion_delivery,'pending') ELSE completion_delivery END
             WHERE task_id=?1 AND remote_child IS NOT NULL AND completed_at IS NULL AND remote_stop IS ?2",
            params![task.task_id.as_str(),task.remote_stop.map(DelegationStatus::as_str),status.as_str(),summary,at,terminal,serde_json::to_string(remote)?])?==1;
        if recorded
            && task.remote_stop.is_none()
            && let Some(old) = &task.remote_child
        {
            for question in remote
                .questions
                .iter()
                .filter(|q| !old.questions.contains(q))
            {
                let id = crate::mcp::wake::remote_question_key(&task.task_id, question);
                let text = crate::mcp::wake::remote_question_text(&task.task_id, remote, question);
                Self::enqueue_in(
                    &tx,
                    &task.parent_thread_id,
                    &id,
                    super::NewMessage::text(text),
                    at,
                )?;
            }
        }
        tx.commit()?;
        Ok(recorded)
    }

    pub fn insert_task(&self, task: &DelegatedTask) -> StoreResult<()> {
        self.conn.locked().execute(
            &format!(
                "INSERT INTO delegated_tasks ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                 ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)"
            ),
            params![
                task.task_id.as_str(),
                task.parent_thread_id.as_str(),
                task.parent_run_id.as_ref().map(TurnId::as_str),
                task.child_thread_id.as_ref().map(ThreadId::as_str),
                task.title,
                task.task,
                task.role,
                task.isolation.as_str(),
                task.mode.as_str(),
                task.provider_instance_id,
                task.model,
                serde_json::to_string(&task.options)?,
                task.runtime_mode.as_str(),
                task.interaction_mode.as_str(),
                task.status.as_str(),
                task.completion_wake.as_str(),
                task.completion_delivery.map(CompletionDelivery::as_str),
                task.summary,
                task.client_request_id,
                task.created_at,
                task.updated_at,
                task.completed_at,
                task.remote_child
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
                task.remote_stop.map(DelegationStatus::as_str),
                (!task.after.is_empty())
                    .then(|| serde_json::to_string(&task.after))
                    .transpose()?,
                task.work.as_ref().map(serde_json::to_string).transpose()?,
            ],
        )?;
        Ok(())
    }

    pub(crate) fn reassign_task(
        &self,
        task: &TaskId,
        to: &ModelSelection,
        options: &[ProviderOption],
        work: WorkPick,
        at: Timestamp,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE delegated_tasks SET provider_instance_id = ?2, model = ?3, options_json = ?4,
                work = ?5, updated_at = ?6 WHERE task_id = ?1",
            params![
                task.as_str(),
                to.agent_id,
                Some(&to.model_id).filter(|id| !id.is_empty()),
                serde_json::to_string(options)?,
                serde_json::to_string(&work)?,
                at
            ],
        )?;
        Ok(())
    }

    pub(super) fn tasks_where(
        &self,
        filter: &str,
        values: impl rusqlite::Params,
    ) -> StoreResult<Vec<DelegatedTask>> {
        let conn = self.conn.locked();
        super::row::list(
            &conn,
            &format!(
                "SELECT {COLUMNS} FROM delegated_tasks WHERE {filter} ORDER BY created_at, rowid"
            ),
            values,
            read_task,
        )
    }

    pub fn task(&self, task_id: &TaskId) -> StoreResult<Option<DelegatedTask>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                &format!("SELECT {COLUMNS} FROM delegated_tasks WHERE task_id = ?1"),
                [task_id.as_str()],
                read_task,
            )
            .optional()?)
    }

    pub(crate) fn active_delegated_work(
        &self,
        parent: &ThreadId,
    ) -> StoreResult<Vec<s1_protocol::task::BackgroundWork>> {
        let active = self.tasks_where(
            "parent_thread_id = ?1 AND status NOT IN ('completed', 'failed', 'interrupted', 'cancelled')",
            [parent.as_str()],
        )?;
        Ok(active
            .into_iter()
            .map(|task| s1_protocol::task::BackgroundWork {
                delegated: true,
                queued: task.is_queued(),
                ..s1_protocol::task::BackgroundWork::subagent(
                    task.task_id.to_string(),
                    task.child_thread_id,
                    task.title,
                    task.created_at,
                )
            })
            .collect())
    }

    pub fn tasks_for_parent(&self, parent: &ThreadId) -> StoreResult<Vec<DelegatedTask>> {
        self.tasks_where("parent_thread_id = ?1", [parent.as_str()])
    }

    pub fn task_for_child(&self, child: &ThreadId) -> StoreResult<Option<DelegatedTask>> {
        Ok(self
            .tasks_where("child_thread_id = ?1", [child.as_str()])?
            .pop())
    }

    pub(crate) fn finished_remote_task(
        &self,
        parent: &ThreadId,
        env: &str,
        thread: &str,
    ) -> StoreResult<Option<DelegatedTask>> {
        Ok(self.conn.locked().query_row(
            &format!("SELECT {COLUMNS} FROM delegated_tasks WHERE parent_thread_id=?1 AND completed_at IS NOT NULL
                AND json_extract(remote_child,'$.environmentId')=?2 AND json_extract(remote_child,'$.threadId')=?3
                ORDER BY created_at DESC,rowid DESC LIMIT 1"),
            params![parent.as_str(),env,thread],read_task).optional()?)
    }

    pub fn task_for_request(
        &self,
        parent: &ThreadId,
        client_request_id: &str,
    ) -> StoreResult<Option<DelegatedTask>> {
        Ok(self
            .tasks_where(
                "parent_thread_id = ?1 AND client_request_id = ?2",
                [parent.as_str(), client_request_id],
            )?
            .pop())
    }

    pub fn update_task(
        &self,
        task_id: &TaskId,
        update: TaskUpdate,
        at: Timestamp,
    ) -> StoreResult<()> {
        let completed = update.status.is_some_and(DelegationStatus::is_terminal);
        self.conn.locked().execute(
            "UPDATE delegated_tasks SET
                 status = COALESCE(?2, status),
                 summary = COALESCE(?3, summary),
                 completion_wake = COALESCE(?4, completion_wake),
                 completion_delivery = COALESCE(?5, completion_delivery),
                 completed_at = CASE WHEN ?6 THEN ?7 ELSE completed_at END,
                 updated_at = ?7
             WHERE task_id = ?1",
            params![
                task_id.as_str(),
                update.status.map(DelegationStatus::as_str),
                update.summary,
                update.completion_wake.map(CompletionWake::as_str),
                update.completion_delivery.map(CompletionDelivery::as_str),
                completed,
                at,
            ],
        )?;
        Ok(())
    }

    pub fn parents_awaiting_wakes(&self) -> StoreResult<Vec<ThreadId>> {
        super::row::ids(
            &self.conn.locked(),
            "SELECT DISTINCT parent_thread_id FROM delegated_tasks
             WHERE completion_delivery = 'pending' AND completion_wake = 'always'
               AND status IN ('completed', 'failed', 'interrupted', 'cancelled')",
            [],
        )
    }
}

impl Store {
    pub(crate) fn remote_task_item(
        &self,
        parent: &ThreadId,
        id: &TaskId,
    ) -> StoreResult<Option<(u64, s1_protocol::event::ThreadEvent)>> {
        use s1_protocol::{
            event::ThreadEvent,
            item::{Item, ItemBody},
        };
        let mut db = self.conn.locked();
        let tx = db.transaction()?;
        let task = tx
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM delegated_tasks
            WHERE parent_thread_id=?1 AND task_id=?2 AND remote_child IS NOT NULL"
                ),
                params![parent.as_str(), id.as_str()],
                read_task,
            )
            .optional()?;
        let Some(task) = task else { return Ok(None) };
        let Some(remote) = task.remote_child else {
            return Ok(None);
        };
        let previous: Option<Item> = tx
            .query_row(
                "SELECT payload_json FROM thread_items WHERE thread_id=?1 AND kind='delegation'
             AND json_extract(payload_json,'$.task_id')=?2 ORDER BY first_seq DESC LIMIT 1",
                params![parent.as_str(), id.as_str()],
                |r| r.json(0),
            )
            .optional()?;
        let Some(mut item) = previous else {
            return Ok(None);
        };
        let ItemBody::Delegation {
            task_status,
            conclusion,
            child_thread_id,
            child_environment_id,
            ..
        } = &mut item.body
        else {
            return Ok(None);
        };
        if *task_status == task.status
            && *conclusion == task.summary
            && child_thread_id.as_ref() == Some(&remote.thread_id)
            && child_environment_id.as_ref() == Some(&remote.environment_id)
        {
            return Ok(None);
        }
        *child_thread_id = Some(remote.thread_id);
        *child_environment_id = Some(remote.environment_id);
        *task_status = task.status;
        *conclusion = task.summary;
        let at = item.updated_at.max(task.updated_at);
        item.updated_at = at;
        let mut event = ThreadEvent::for_item(item);
        let (seq, ordinal) = super::append_positioned(&tx, parent, &event, event.item(), at)?;
        if let Some(item) = event.item_mut() {
            item.ordinal = ordinal;
        }
        tx.commit()?;
        Ok(Some((seq, event)))
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::model::now_ms;

    use super::*;
    use crate::store::NewThread;
    use crate::store::fixtures::delegated_task as task;

    fn parent(store: &Store) -> ThreadId {
        let project = store.create_project("/tmp/repo", "repo", None, 0).unwrap();
        store
            .create_thread(
                NewThread {
                    title: "Parent".into(),
                    agent_id: "claude".into(),
                    permission_mode: PermissionMode::Auto,
                    ..crate::store::fixtures::new_thread(project.project_id)
                },
                0,
            )
            .unwrap()
            .thread_id
    }

    #[test]
    fn background_counts_a_shared_child_once_and_keeps_its_first_active_task_id() {
        let store = Store::open_in_memory().unwrap();
        let owner = parent(&store);
        let child = store
            .create_thread(
                crate::store::fixtures::new_thread(store.thread(&owner).unwrap().project_id),
                1,
            )
            .unwrap()
            .thread_id;
        let mut initial = task(&owner);
        initial.child_thread_id = Some(child.clone());
        store.insert_task(&initial).unwrap();
        let mut followup = task(&owner);
        followup.child_thread_id = Some(child.clone());
        followup.client_request_id = None;
        store.insert_task(&followup).unwrap();
        let rosters = crate::mcp::roster::Rosters::default();
        let hub = crate::rpc::hub::Hub::new();
        let mut events = hub.subscribe_env();
        let roster_child = ThreadId::new();
        let native = s1_protocol::task::BackgroundWork::subagent(
            "native".into(),
            Some(roster_child),
            "Native".into(),
            1,
        );
        rosters.start_native(&owner, native.clone());
        let monitor = s1_provider::BackgroundTask {
            task_id: "monitor".into(),
            tool_key: None,
            kind: s1_protocol::task::BackgroundKind::Monitor,
            description: Some("CI".into()),
            command: Some("tail -f log".into()),
            auto_awaited: true,
            scheduled_at: None,
        };
        rosters.replace(&owner, vec![monitor]);
        let publish = || crate::mcp::roster::publish(&store, &hub, &rosters, &owner);
        let mut published = || {
            let thread = crate::rpc::hub::next_thread_upsert(&mut events, &owner);
            assert_eq!(thread.background, store.thread(&owner).unwrap().background);
            thread.background
        };
        publish();
        let work = published();
        assert_eq!(
            work.iter().map(|w| w.task_id.as_str()).collect::<Vec<_>>(),
            ["monitor", "native", initial.task_id.as_str()]
        );
        assert_eq!(work[0].label.as_deref(), Some("CI"));
        assert_eq!(work[0].command.as_deref(), Some("tail -f log"));
        assert!(work[0].awaited);
        assert_eq!(work[1], native);
        assert_eq!(work[2].child_thread_id.as_ref(), Some(&child));
        assert!(work.iter().all(|w| w.holds()));
        let seq = hub.env_seq();
        publish();
        assert_eq!(hub.env_seq(), seq);

        let shared = s1_protocol::task::BackgroundWork::subagent(
            "shared".into(),
            Some(child.clone()),
            "Shared".into(),
            1,
        );
        rosters.start_native(&owner, shared.clone());
        publish();
        assert_eq!(published(), [work[0].clone(), native, shared]);
        rosters.end_native(&owner, "shared");
        store
            .update_task(
                &initial.task_id,
                TaskUpdate {
                    status: Some(DelegationStatus::Completed),
                    ..TaskUpdate::default()
                },
                1234,
            )
            .unwrap();
        publish();
        assert_eq!(published()[2].task_id, followup.task_id.as_str());
        rosters
            .release(
                &store,
                &hub,
                &owner,
                crate::store::background::LossCause::Exit,
            )
            .unwrap();
        let remaining = published();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].task_id, followup.task_id.as_str());
        let note = store.background_note(&owner).unwrap().unwrap().text;
        assert!(note.contains("- subagent: Native (id native)"));
        assert!(!note.contains(followup.task_id.as_str()));

        store.reconcile(1235).unwrap();
        assert!(store.thread(&owner).unwrap().background.is_empty());
        assert_eq!(
            store.task(&followup.task_id).unwrap().unwrap().status,
            DelegationStatus::Interrupted
        );
        let note = store.background_note(&owner).unwrap().unwrap().text;
        assert!(!note.contains(followup.task_id.as_str()));
        let seq = hub.env_seq();
        publish();
        assert_eq!(hub.env_seq(), seq);
    }

    #[test]
    fn child_threads_include_the_original_delegation_result_on_refresh() {
        let store = Store::open_in_memory().unwrap();
        let owner = parent(&store);
        let child = store
            .create_thread(
                NewThread {
                    parent_thread_id: Some(owner.clone()),
                    title: "Child".into(),
                    permission_mode: PermissionMode::Auto,
                    ..crate::store::fixtures::new_thread(store.thread(&owner).unwrap().project_id)
                },
                1,
            )
            .unwrap();
        let mut row = task(&owner);
        row.child_thread_id = Some(child.thread_id.clone());
        store.insert_task(&row).unwrap();
        store
            .update_task(
                &row.task_id,
                TaskUpdate {
                    status: Some(DelegationStatus::Completed),
                    summary: Some("Reviewed the parser.".into()),
                    ..TaskUpdate::default()
                },
                5,
            )
            .unwrap();
        let mut follow_up = task(&owner);
        follow_up.child_thread_id = Some(child.thread_id.clone());
        follow_up.client_request_id = None;
        store.insert_task(&follow_up).unwrap();
        let listed = store
            .threads()
            .unwrap()
            .into_iter()
            .find(|t| t.thread_id == child.thread_id)
            .unwrap();
        let result = listed.delegation_result.unwrap();
        assert_eq!(result.status, DelegationStatus::Completed);
        assert_eq!(result.preview.as_deref(), Some("Reviewed the parser."));
        assert_eq!(result.completed_at, 5);
    }

    #[test]
    fn tasks_round_trip_with_typed_columns() {
        let store = Store::open_in_memory().unwrap();
        let parent = parent(&store);
        let row = task(&parent);
        store.insert_task(&row).unwrap();
        assert_eq!(store.task(&row.task_id).unwrap(), Some(row.clone()));
        assert_eq!(
            store.task_for_request(&parent, "req-1").unwrap(),
            Some(row.clone())
        );
        assert!(store.parents_awaiting_wakes().unwrap().is_empty());

        let at = now_ms();
        store
            .update_task(
                &row.task_id,
                TaskUpdate {
                    status: Some(DelegationStatus::Completed),
                    summary: Some("Done".into()),
                    completion_delivery: Some(CompletionDelivery::Pending),
                    ..TaskUpdate::default()
                },
                at,
            )
            .unwrap();
        let done = store.task(&row.task_id).unwrap().unwrap();
        assert!(done.awaits_wake());
        assert_eq!(done.completed_at, Some(at));
        assert_eq!(store.parents_awaiting_wakes().unwrap(), vec![parent]);

        store
            .update_task(
                &row.task_id,
                TaskUpdate::delivery(CompletionDelivery::Delivered),
                at,
            )
            .unwrap();
        assert!(!store.task(&row.task_id).unwrap().unwrap().awaits_wake());
    }
}
