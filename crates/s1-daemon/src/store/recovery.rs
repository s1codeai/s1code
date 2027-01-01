use super::*;

const FOLLOWS_CLOUD_AGENT: &str = "threads.cloud IS NOT NULL AND threads.agent_session_id IS NOT NULL AND threads.status = 'running'";

pub(crate) struct OpenTurn {
    pub id: TurnId,
    pub stop_requested: bool,
}

impl Store {
    pub fn reconcile(&self, at: Timestamp) -> StoreResult<RecoveryReport> {
        self.withdraw_turns_without_their_message()?;
        self.release_background_on_restart(at)?;
        let mut report = RecoveryReport::default();
        let threads: Vec<ThreadId> = {
            let conn = self.conn.locked();
            row::ids(
                &conn,
                &format!(
                    "SELECT thread_id FROM threads
                     WHERE status IN ('running', 'waiting_approval') AND NOT ({FOLLOWS_CLOUD_AGENT})"
                ),
                [],
            )?
        };
        for thread in &self.cloud_followers()? {
            let Some(turn) = self.open_turn(thread)? else {
                continue;
            };
            self.cancel_unfinished(thread, &turn.id, at)?;
        }
        for thread in &threads {
            self.set_status(thread, ThreadStatus::Interrupted, at)?;
            let open_turn = self.open_turn(thread)?.map(|turn| turn.id);
            let turn = open_turn.clone().unwrap_or_default();
            self.cancel_unfinished(thread, &turn, at)?;
            let item = Item::new(
                turn.clone(),
                ItemStatus::Completed,
                ItemBody::system(SystemCode::Interrupted),
                at,
            );
            self.append(thread, &ThreadEvent::System { item }, at)?;
            if let Some(turn_id) = open_turn {
                self.fail_turn(thread, turn_id, at)?;
            }
        }
        for (thread, turn, last_seen) in self.abandoned_turns()? {
            self.cancel_unfinished(&thread, &turn, last_seen)?;
            self.fail_turn(&thread, turn, last_seen)?;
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
            &format!(
                "UPDATE delegated_tasks SET status = 'interrupted', completion_delivery = 'pending',
                     completed_at = ?1, updated_at = ?1
                 WHERE remote_child IS NULL AND status IN ('starting', 'running', 'waiting')
                   AND NOT EXISTS (SELECT 1 FROM threads
                     WHERE thread_id = child_thread_id AND {FOLLOWS_CLOUD_AGENT})"
            ),
            [at],
        )?;
        for project in self.workstream_ids()? {
            let chats = self.project_chats(&project)?;
            self.refresh_asks(&project, &chats, at)?;
        }
        Ok(report)
    }

    fn withdraw_turns_without_their_message(&self) -> StoreResult<()> {
        self.conn.locked().execute(
            "DELETE FROM turns WHERE turn_id IN (
                SELECT COALESCE(json_extract(payload_json, '$.turn_id'), queue_id) FROM thread_queue)",
            [],
        )?;
        Ok(())
    }

    fn fail_turn(&self, thread: &ThreadId, turn_id: TurnId, at: Timestamp) -> StoreResult<()> {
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
        Ok(())
    }

    fn abandoned_turns(&self) -> StoreResult<Vec<(ThreadId, TurnId, Timestamp)>> {
        row::list(
            &self.conn.locked(),
            &format!(
                "SELECT t.thread_id, t.turn_id, COALESCE(
                     (SELECT MAX(json_extract(i.payload_json, '$.updated_at')) FROM thread_items i
                      WHERE i.thread_id = t.thread_id AND i.turn_id = t.turn_id), t.started_at)
                 FROM turns t JOIN threads USING (thread_id)
                 WHERE t.ended_at IS NULL AND t.rolled_back_at IS NULL
                   AND NOT ({FOLLOWS_CLOUD_AGENT} AND t.rowid =
                     (SELECT MAX(rowid) FROM turns WHERE thread_id = threads.thread_id))
                 ORDER BY t.rowid"
            ),
            [],
            |r| Ok((r.id(0)?, r.id(1)?, r.get(2)?)),
        )
    }

    pub(crate) fn cloud_followers(&self) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            &format!("SELECT thread_id FROM threads WHERE {FOLLOWS_CLOUD_AGENT}"),
            [],
        )
    }

    fn cancel_unfinished(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
        at: Timestamp,
    ) -> StoreResult<()> {
        for mut item in self.unfinished_items(thread, turn)? {
            item.status = ItemStatus::Cancelled;
            if let ItemBody::LinkRequest { request } = &mut item.body {
                request.outcome = s1_protocol::peer::Outcome::Cancelled;
            }
            item.updated_at = at;
            self.append(thread, &ThreadEvent::for_item(item), at)?;
        }
        Ok(())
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
                (!item.status.is_terminal()
                    && !item.body.answered_by_message()
                    && !matches!(
                        item.body,
                        ItemBody::HandoffRequest { .. } | ItemBody::Ask { .. }
                    ))
                .then_some(item)
            },
        )
    }

    pub(crate) fn open_turn(&self, thread: &ThreadId) -> StoreResult<Option<OpenTurn>> {
        open_turn(&self.conn.locked(), thread)
    }

    pub(crate) fn steerable_turn(&self, thread: &ThreadId) -> StoreResult<Option<TurnId>> {
        let conn = self.conn.locked();
        let Some(turn) = open_turn(&conn, thread)?.filter(|turn| !turn.stop_requested) else {
            return Ok(None);
        };
        let prompt: Option<(String, u32)> = conn
            .prepare_cached(
                "SELECT json_extract(payload_json,'$.text'),
                        COALESCE(json_array_length(payload_json,'$.attachments'),0)
                 FROM thread_items WHERE thread_id=?1 AND turn_id=?2 AND kind='user_msg'
                 ORDER BY first_seq LIMIT 1",
            )?
            .query_row(params![thread.as_str(), turn.id.as_str()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let maintenance = prompt.is_some_and(|(text, attachments)| {
            attachments == 0 && super::background::maintenance_command(&text)
        });
        Ok((!maintenance).then_some(turn.id))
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
