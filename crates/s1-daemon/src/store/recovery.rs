use super::*;

impl Store {
    pub fn reconcile(&self, at: Timestamp) -> StoreResult<RecoveryReport> {
        let mut report = RecoveryReport::default();
        let threads: Vec<ThreadId> = {
            let conn = self.conn.locked();
            row::ids(
                &conn,
                "SELECT thread_id FROM threads WHERE status IN ('running', 'waiting_approval')",
                [],
            )?
        };
        for thread in &threads {
            self.set_status(thread, ThreadStatus::Interrupted, at)?;
            let open_turn = self.open_turn(thread)?;
            let turn = open_turn.clone().unwrap_or_default();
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
            if let Some(turn_id) = open_turn {
                self.end_turn(&turn_id, StopReason::Failed, Usage::default(), at)?;
                self.append(
                    thread,
                    &ThreadEvent::TurnEnded {
                        turn_id,
                        stop_reason: StopReason::Failed,
                        at,
                        usage: Usage::default(),
                    },
                    at,
                )?;
            }
        }
        report.interrupted_threads = threads;
        let expired: Vec<RequestId> = {
            let conn = self.conn.locked();
            row::ids(
                &conn,
                "SELECT request_id FROM pending_permissions WHERE status = 'pending'",
                [],
            )?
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
        report.failed_delegations = self.conn.locked().execute(
            "UPDATE delegated_tasks SET status = 'interrupted', completion_delivery = 'pending',
                 completed_at = ?1, updated_at = ?1
             WHERE status IN ('queued', 'starting', 'running', 'waiting')",
            [at],
        )?;
        Ok(report)
    }

    pub(super) fn unfinished_items(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Vec<Item>> {
        let conn = self.conn.locked();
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

    pub(super) fn open_turn(&self, thread: &ThreadId) -> StoreResult<Option<TurnId>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT turn_id FROM turns WHERE thread_id = ?1 AND ended_at IS NULL
                 ORDER BY started_at DESC LIMIT 1",
                [thread.as_str()],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(TurnId::from_raw))
    }
}
