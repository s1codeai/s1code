use super::*;

impl Store {
    pub fn create_project(
        &self,
        workspace_root: &str,
        name: &str,
        default_agent_id: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<ProjectSummary> {
        self.insert_project(
            ProjectId::new(),
            workspace_root,
            name,
            default_agent_id,
            Vec::new(),
            at,
        )
    }

    pub(crate) fn insert_project(
        &self,
        project_id: ProjectId,
        workspace_root: &str,
        name: &str,
        default_agent_id: Option<&str>,
        tracked_folders: Vec<ProjectTrackedFolder>,
        at: Timestamp,
    ) -> StoreResult<ProjectSummary> {
        let project = ProjectSummary {
            project_id,
            name: name.to_owned(),
            workspace_root: workspace_root.to_owned(),
            kind: ProjectKind::Workspace,
            repository_identity: None,
            default_agent_id: default_agent_id.map(str::to_owned),
            worktree_sparse_patterns_path: None,
            created_at: at,
            updated_at: at,
            tracked_folders,
        };
        let inserted = self.conn.locked().execute(
            "INSERT INTO projects (project_id, name, workspace_root, default_agent_id, created_at, updated_at, tracked_folders)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)
             ON CONFLICT(workspace_root) DO NOTHING",
            params![
                project.project_id.as_str(),
                project.name,
                project.workspace_root,
                project.default_agent_id,
                at,
                serde_json::to_string(&project.tracked_folders)?
            ],
        )?;
        if inserted == 0 {
            return Err(StoreError::AlreadyExists);
        }
        Ok(project)
    }

    pub(crate) fn project_at(&self, workspace_root: &str) -> StoreResult<Option<ProjectSummary>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                &format!("{PROJECT_SELECT} WHERE workspace_root = ?1"),
                [workspace_root],
                project_from_row,
            )
            .optional()?)
    }

    pub fn ensure_scratch_project(
        &self,
        workspace_root: &str,
        name: &str,
        at: Timestamp,
    ) -> StoreResult<(ProjectSummary, bool)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let scratch = ProjectKind::Scratch.as_str();
        let existing = tx
            .query_row(
                &format!("{PROJECT_SELECT} WHERE kind = ?1 ORDER BY created_at LIMIT 1"),
                [scratch],
                project_from_row,
            )
            .optional()?;
        if let Some(project) = existing {
            return Ok((project, false));
        }
        let id = ProjectId::new();
        tx.execute(
            "INSERT INTO projects (project_id, name, workspace_root, default_agent_id, created_at, updated_at, kind)
             VALUES (?1, ?2, ?3, NULL, ?4, ?4, ?5)
             ON CONFLICT(workspace_root) DO UPDATE SET kind = excluded.kind, name = excluded.name, updated_at = excluded.updated_at, tracked_folders = excluded.tracked_folders",
            params![id.as_str(), name, workspace_root, at, scratch],
        )?;
        let project = tx.query_row(
            &format!("{PROJECT_SELECT} WHERE workspace_root = ?1"),
            [workspace_root],
            project_from_row,
        )?;
        tx.commit()?;
        Ok((project, true))
    }

    pub fn project(&self, id: &ProjectId) -> StoreResult<ProjectSummary> {
        self.conn
            .locked()
            .query_row(
                &format!("{PROJECT_SELECT} WHERE project_id = ?1"),
                [id.as_str()],
                project_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound("project"))
    }

    pub fn projects(&self) -> StoreResult<Vec<ProjectSummary>> {
        row::list(
            &self.conn.locked(),
            &format!("{PROJECT_SELECT} ORDER BY created_at"),
            [],
            project_from_row,
        )
    }

    pub fn update_project(
        &self,
        id: &ProjectId,
        name: Option<&str>,
        default_agent_id: Option<&str>,
        sparse_patterns: Option<Option<&str>>,
        tracked_folders: Option<&[ProjectTrackedFolder]>,
        at: Timestamp,
    ) -> StoreResult<ProjectSummary> {
        let tracked_folders = tracked_folders.map(serde_json::to_string).transpose()?;
        let conn = self.conn.locked();
        let changed = conn.execute(
            "UPDATE projects SET
                name = COALESCE(?2, name),
                default_agent_id = NULLIF(COALESCE(?3, default_agent_id), ''),
                worktree_sparse_patterns_path = CASE WHEN ?5 THEN ?6 ELSE worktree_sparse_patterns_path END,
                tracked_folders = COALESCE(?7, tracked_folders),
                updated_at = ?4
             WHERE project_id = ?1",
            params![id.as_str(), name, default_agent_id, at, sparse_patterns.is_some(), sparse_patterns.flatten(), tracked_folders],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("project"));
        }
        Ok(conn.query_row(
            &format!("{PROJECT_SELECT} WHERE project_id = ?1"),
            [id.as_str()],
            project_from_row,
        )?)
    }

    pub fn remove_project(&self, id: &ProjectId) -> StoreResult<Vec<ThreadId>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if setup_busy(&tx, "project_id", id.as_str())? {
            return Err(StoreError::ThreadBusy);
        }
        let threads: Vec<ThreadId> = row::ids(
            &tx,
            "SELECT thread_id FROM threads WHERE project_id = ?1",
            [id.as_str()],
        )?;
        checkpoints::queue_cleanups(&tx, "t.project_id = ?1", id.as_str())?;
        let changed = tx.execute("DELETE FROM projects WHERE project_id = ?1", [id.as_str()])?;
        if changed == 0 {
            return Err(StoreError::NotFound("project"));
        }
        tx.commit()?;
        Ok(threads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracked_folders_round_trip_and_reject_corrupt_json() {
        let store = Store::open_in_memory().unwrap();
        let folders = vec![ProjectTrackedFolder {
            path: "/shared".into(),
            name: "Shared".into(),
        }];
        let id = ProjectId::new();
        let created = store
            .insert_project(id.clone(), "/work", "Work", None, folders.clone(), 1)
            .unwrap();
        assert_eq!(created, store.project(&id).unwrap());
        assert_eq!(created.tracked_folders, folders);
        let renamed = store
            .update_project(&id, Some("Renamed"), None, None, None, 2)
            .unwrap();
        assert_eq!(renamed.tracked_folders, folders);
        let cleared = store
            .update_project(&id, None, None, None, Some(&[]), 3)
            .unwrap();
        assert!(cleared.tracked_folders.is_empty());
        assert_eq!(store.project_at("/work").unwrap(), Some(cleared));

        store
            .conn
            .locked()
            .execute(
                "UPDATE projects SET tracked_folders = 'broken' WHERE project_id = ?1",
                [id.as_str()],
            )
            .unwrap();
        assert!(matches!(store.project(&id), Err(StoreError::Sql(_))));
        assert!(matches!(store.projects(), Err(StoreError::Sql(_))));
    }
}
