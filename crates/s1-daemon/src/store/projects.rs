use super::*;

impl Store {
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
            kind: ProjectKind::Workspace,
            default_agent_id: default_agent_id.map(str::to_owned),
            created_at: at,
            updated_at: at,
        };
        let inserted = self.conn.locked().execute(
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
                "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at, kind
                 FROM projects WHERE kind = ?1 ORDER BY created_at LIMIT 1",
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
             ON CONFLICT(workspace_root) DO UPDATE SET kind = excluded.kind, name = excluded.name, updated_at = excluded.updated_at",
            params![id.as_str(), name, workspace_root, at, scratch],
        )?;
        let project = tx.query_row(
            "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at, kind
             FROM projects WHERE workspace_root = ?1",
            [workspace_root],
            project_from_row,
        )?;
        tx.commit()?;
        Ok((project, true))
    }

    pub fn project_by_root(&self, workspace_root: &str) -> StoreResult<Option<ProjectSummary>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at, kind
                 FROM projects WHERE workspace_root = ?1",
                [workspace_root],
                project_from_row,
            )
            .optional()?)
    }

    pub fn project(&self, id: &ProjectId) -> StoreResult<ProjectSummary> {
        self.conn.locked()
            .query_row(
                "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at, kind
                 FROM projects WHERE project_id = ?1",
                [id.as_str()],
                project_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound("project"))
    }

    pub fn projects(&self) -> StoreResult<Vec<ProjectSummary>> {
        let conn = self.conn.locked();
        row::list(&conn, "SELECT project_id, name, workspace_root, default_agent_id, created_at, updated_at, kind
             FROM projects ORDER BY created_at", [], project_from_row)
    }

    pub fn update_project(
        &self,
        id: &ProjectId,
        name: Option<&str>,
        default_agent_id: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<ProjectSummary> {
        let changed = self.conn.locked().execute(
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
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if setup_busy(&tx, "project_id", id.as_str())? {
            return Err(StoreError::ThreadBusy);
        }
        let threads: Vec<ThreadId> = {
            row::ids(
                &tx,
                "SELECT thread_id FROM threads WHERE project_id = ?1",
                [id.as_str()],
            )?
        };
        checkpoints::queue_cleanups(&tx, "t.project_id = ?1", id.as_str())?;
        let changed = tx.execute("DELETE FROM projects WHERE project_id = ?1", [id.as_str()])?;
        if changed == 0 {
            return Err(StoreError::NotFound("project"));
        }
        tx.commit()?;
        Ok(threads)
    }
}
