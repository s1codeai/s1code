use super::*;

pub(crate) struct OpenTurn {
    pub id: TurnId,
    pub stop_requested: bool,
}

impl Store {
    pub fn reconcile(&self, at: Timestamp) -> StoreResult<RecoveryReport> {
        self.release_background_on_restart(at)?;
        let mut report = RecoveryReport::default();
        let threads: Vec<ThreadId> = {
            let conn = self.conn.locked();
            row::ids(
                &conn,
                "SELECT thread_id FROM threads WHERE status IN ('running', 'waiting_approval')",
                [],
            )?
        };
        let mut interrupted = Vec::with_capacity(threads.len());
        for thread in threads {
            if self.open_turn(&thread)?.is_some() || !self.awaits_reply(&thread)? {
                interrupted.push(thread);
            }
        }
        let threads = interrupted;
        for thread in &threads {
            let status = if self.awaits_reply(thread)? {
                ThreadStatus::WaitingApproval
            } else {
                ThreadStatus::Interrupted
            };
            self.set_status(thread, status, at)?;
            let open_turn = self.open_turn(thread)?.map(|turn| turn.id);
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

    fn awaits_reply(&self, thread: &ThreadId) -> StoreResult<bool> {
        Ok(self
            .question_items(thread)?
            .iter()
            .any(|item| !item.status.is_terminal() && item.body.answered_by_message()))
    }

    pub(super) fn unfinished_items(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Vec<Item>> {
        row::json_filter_map(
            &self.conn.locked(),
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND turn_id = ?2
             ORDER BY first_seq",
            params![thread.as_str(), turn.as_str()],
            |item: Item| {
                (!item.status.is_terminal() && !item.body.answered_by_message()).then_some(item)
            },
        )
    }

    pub(crate) fn open_turn(&self, thread: &ThreadId) -> StoreResult<Option<OpenTurn>> {
        open_turn(&self.conn.locked(), thread)
    }
}

pub(super) fn open_turn(conn: &Connection, thread: &ThreadId) -> StoreResult<Option<OpenTurn>> {
    Ok(conn
        .prepare_cached(
            "SELECT turn_id, stop_requested FROM turns
             WHERE rowid = (SELECT rowid FROM turns WHERE thread_id = ?1 ORDER BY rowid DESC LIMIT 1)
               AND ended_at IS NULL AND rolled_back_at IS NULL",
        )?
        .query_row([thread.as_str()], |r| {
            Ok(OpenTurn {
                id: r.id(0)?,
                stop_requested: r.get(1)?,
            })
        })
        .optional()?)
}
