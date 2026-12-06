use rusqlite::{OptionalExtension, Row, params};
use s1_protocol::ids::{TaskId, ThreadId, TurnId};
use s1_protocol::item::DelegationStatus;
use s1_protocol::model::Timestamp;
use s1_protocol::permission::PermissionMode;
use s1_protocol::task::{
    CompletionDelivery, CompletionWake, DelegationMode, InteractionMode, Isolation, ProviderOption,
};

use super::{Store, StoreResult, parse_column};

#[derive(Clone, Debug, PartialEq)]
pub struct DelegatedTask {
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

const COLUMNS: &str = "task_id, parent_thread_id, parent_run_id, child_thread_id, title, task,
    role, isolation, mode, provider_instance_id, model, options_json, runtime_mode,
    interaction_mode, status, completion_wake, completion_delivery, summary, client_request_id,
    created_at, updated_at, completed_at";

fn enum_column<T>(
    row: &Row<'_>,
    index: usize,
    parse: fn(&str) -> Option<T>,
) -> rusqlite::Result<T> {
    parse_column(index, &row.get::<_, String>(index)?, parse)
}

fn read_task(row: &Row<'_>) -> rusqlite::Result<DelegatedTask> {
    let options: String = row.get(11)?;
    Ok(DelegatedTask {
        task_id: TaskId::from_raw(row.get::<_, String>(0)?),
        parent_thread_id: ThreadId::from_raw(row.get::<_, String>(1)?),
        parent_run_id: row.get::<_, Option<String>>(2)?.map(TurnId::from_raw),
        child_thread_id: row.get::<_, Option<String>>(3)?.map(ThreadId::from_raw),
        title: row.get(4)?,
        task: row.get(5)?,
        role: row.get(6)?,
        isolation: enum_column(row, 7, Isolation::parse)?,
        mode: enum_column(row, 8, DelegationMode::parse)?,
        provider_instance_id: row.get(9)?,
        model: row.get(10)?,
        options: serde_json::from_str(&options).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(11, rusqlite::types::Type::Text, err.into())
        })?,
        runtime_mode: enum_column(row, 12, PermissionMode::parse)?,
        interaction_mode: enum_column(row, 13, InteractionMode::parse)?,
        status: enum_column(row, 14, DelegationStatus::parse)?,
        completion_wake: enum_column(row, 15, CompletionWake::parse)?,
        completion_delivery: row
            .get::<_, Option<String>>(16)?
            .map(|text| parse_column(16, &text, CompletionDelivery::parse))
            .transpose()?,
        summary: row.get(17)?,
        client_request_id: row.get(18)?,
        created_at: row.get(19)?,
        updated_at: row.get(20)?,
        completed_at: row.get(21)?,
    })
}

impl Store {
    pub fn insert_task(&self, task: &DelegatedTask) -> StoreResult<()> {
        self.lock().execute(
            &format!(
                "INSERT INTO delegated_tasks ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                 ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)"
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
            ],
        )?;
        Ok(())
    }

    fn tasks_where(
        &self,
        filter: &str,
        values: impl rusqlite::Params,
    ) -> StoreResult<Vec<DelegatedTask>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM delegated_tasks WHERE {filter} ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map(values, read_task)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn task(&self, task_id: &TaskId) -> StoreResult<Option<DelegatedTask>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM delegated_tasks WHERE task_id = ?1"
        ))?;
        Ok(stmt.query_row([task_id.as_str()], read_task).optional()?)
    }

    pub fn tasks_for_parent(&self, parent: &ThreadId) -> StoreResult<Vec<DelegatedTask>> {
        self.tasks_where("parent_thread_id = ?1", [parent.as_str()])
    }

    pub fn task_for_child(&self, child: &ThreadId) -> StoreResult<Option<DelegatedTask>> {
        Ok(self
            .tasks_where("child_thread_id = ?1", [child.as_str()])?
            .pop())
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
        self.lock().execute(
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
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT parent_thread_id FROM delegated_tasks
             WHERE completion_delivery = 'pending' AND completion_wake = 'always'
               AND status IN ('completed', 'failed', 'interrupted', 'cancelled')",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .map(|r| r.map(ThreadId::from_raw))
            .collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::model::now_ms;

    use super::*;
    use crate::store::NewThread;

    fn parent(store: &Store) -> ThreadId {
        let project = store.create_project("/tmp/repo", "repo", None, 0).unwrap();
        store
            .create_thread(
                NewThread {
                    project_id: project.project_id,
                    parent_thread_id: None,
                    title: "Parent".into(),
                    agent_id: "claude".into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: PermissionMode::Auto,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
                },
                0,
            )
            .unwrap()
            .thread_id
    }

    fn task(parent: &ThreadId) -> DelegatedTask {
        DelegatedTask {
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

    #[test]
    fn child_threads_include_the_original_delegation_result_on_refresh() {
        let store = Store::open_in_memory().unwrap();
        let owner = parent(&store);
        let child = store
            .create_thread(
                NewThread {
                    project_id: store.thread(&owner).unwrap().project_id,
                    parent_thread_id: Some(owner.clone()),
                    title: "Child".into(),
                    agent_id: "fake".into(),
                    model_id: None,
                    effort: None,
                    service_tier: None,
                    permission_mode: PermissionMode::Auto,
                    interaction_mode: Default::default(),
                    created_by: Default::default(),
                    creation_source: Default::default(),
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
