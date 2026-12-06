use super::*;

impl Store {
    pub fn insert_permission(
        &self,
        permission: &PendingPermission,
        tool_key: Option<&str>,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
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
            .conn
            .locked()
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
        let changed = self.conn.locked().execute(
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
        let conn = self.conn.locked();
        row::json_list(
            &conn,
            "SELECT detail_json FROM pending_permissions WHERE status = 'pending' ORDER BY created_at",
            [],
        )
    }
}
