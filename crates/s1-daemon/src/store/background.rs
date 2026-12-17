use s1_protocol::task::{BackgroundKind, BackgroundWork};

use super::*;

s1_protocol::string_enum! {
    pub enum LossCause {
        Restart => "server_restart",
        Exit => "provider_exit",
    }
}

const MAX_RESTART_LOSSES: u32 = 3;

pub(crate) struct BackgroundNote {
    through: i64,
    session: Option<String>,
    pub text: String,
}

pub(crate) fn maintenance_command(text: &str) -> bool {
    s1_protocol::shell::is_compact_command(text) || text.trim().eq_ignore_ascii_case("/logout")
}

pub(crate) struct RestartTurn {
    pub id: TurnId,
    pub at: Timestamp,
    pub cut_short: bool,
}

fn insert_loss(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadId,
    cause: LossCause,
    lost: &[BackgroundWork],
) -> StoreResult<()> {
    tx.execute(
        "INSERT INTO background_losses(thread_id,cause,work,session_id,restart_source,cut_short)
         SELECT t.thread_id,?2,?3,t.agent_session_id,
             CASE WHEN ?4 AND t.agent_id = t.context_agent_id AND t.agent_id = r.agent_id
                 AND length(trim(t.agent_session_id)) > 0 AND NOT r.stop_requested
                 AND t.archived_at IS NULL AND t.settled_override IS NOT 'settled'
                 AND NOT EXISTS(SELECT 1 FROM pending_permissions WHERE thread_id=t.thread_id AND status='pending')
                 AND ((t.status='completed' AND r.ended_at IS NOT NULL
                        AND r.stop_reason NOT IN ('failed','cancelled') AND ?5)
                   OR (t.status='running' AND r.ended_at IS NULL))
             THEN r.turn_id END, t.status='running'
         FROM threads t LEFT JOIN turns r ON r.rowid = (
             SELECT rowid FROM turns WHERE thread_id=t.thread_id AND rolled_back_at IS NULL
             ORDER BY rowid DESC LIMIT 1)
         WHERE t.thread_id=?1",
        params![
            thread.as_str(),
            cause.as_str(),
            serde_json::to_string(lost)?,
            cause == LossCause::Restart,
            lost.iter().any(BackgroundWork::holds)
        ],
    )?;
    Ok(())
}

impl Store {
    pub(super) fn release_background_on_restart(&self, at: Timestamp) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let commands: Vec<(ThreadId, Item)> = row::list(
            &tx,
            "SELECT t.thread_id, i.payload_json FROM threads t
             JOIN json_each(t.background) AS task
             JOIN thread_items i ON i.thread_id = t.thread_id
                AND i.item_id = json_extract(task.value, '$.item_id')
             WHERE t.background IS NOT NULL AND json_extract(task.value, '$.kind') = 'command'",
            [],
            |row| Ok((row.id(0)?, row.json(1)?)),
        )?;
        for (thread, mut item) in commands {
            if !item.status.is_terminal() && matches!(item.body, ItemBody::ExecCommand { .. }) {
                item.status = ItemStatus::Cancelled;
                item.updated_at = at;
                let event = ThreadEvent::for_item(item);
                append_in(&tx, &thread, &event, event.item(), at)?;
            }
        }
        let threads = row::list(
            &tx,
            "SELECT thread_id,background FROM threads WHERE background IS NOT NULL",
            [],
            |row| Ok((row.id::<ThreadId>(0)?, row.json::<Vec<BackgroundWork>>(1)?)),
        )?;
        for (thread, mut lost) in threads {
            let delegated: Vec<String> = row::ids(
                &tx,
                "SELECT task_id FROM delegated_tasks WHERE parent_thread_id=?1 AND child_thread_id IS NOT NULL",
                [thread.as_str()],
            )?;
            lost.retain(|task| !delegated.contains(&task.task_id));
            if !lost.is_empty() {
                insert_loss(&tx, &thread, LossCause::Restart, &lost)?;
            }
        }
        tx.execute(
            "UPDATE threads SET background=NULL WHERE background IS NOT NULL",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn record_background_loss(
        &self,
        thread: &ThreadId,
        cause: LossCause,
        lost: &[BackgroundWork],
        remaining: &[BackgroundWork],
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        insert_loss(&tx, thread, cause, lost)?;
        tx.execute(
            "UPDATE threads SET background=?2 WHERE thread_id=?1",
            params![
                thread.as_str(),
                (!remaining.is_empty())
                    .then(|| serde_json::to_string(remaining))
                    .transpose()?
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn pending_turn(&self, thread: &ThreadId) -> StoreResult<Option<TurnTrigger>> {
        let (restart, queued): (bool, bool) = self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM background_losses WHERE thread_id=?1 AND restart_source IS NOT NULL),
                    EXISTS(SELECT 1 FROM thread_queue WHERE thread_id=?1 AND kind!='held')",
            [thread.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(if restart {
            Some(TurnTrigger::Restart)
        } else {
            queued.then_some(TurnTrigger::User)
        })
    }

    pub(crate) fn stop_if_current(
        &self,
        thread: &ThreadId,
        turn: &s1_protocol::TurnId,
    ) -> StoreResult<bool> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let current = tx.execute("UPDATE turns SET stop_requested=1 WHERE thread_id=?1 AND turn_id=?2 AND ended_at IS NULL AND rolled_back_at IS NULL",
            params![thread.as_str(), turn.as_str()])? != 0;
        if current {
            Self::hold_follow_ups(&tx, thread)?;
        }
        tx.commit()?;
        Ok(current)
    }

    pub(crate) fn request_stop(&self, thread: &ThreadId) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE turns SET stop_requested=1 WHERE rowid=(
                SELECT rowid FROM turns WHERE thread_id=?1 AND rolled_back_at IS NULL ORDER BY rowid DESC LIMIT 1)",
            [thread.as_str()],
        )?;
        Ok(())
    }

    pub(super) fn dismiss_restart(conn: &Connection, thread: &ThreadId) -> StoreResult<()> {
        conn.execute(
            "UPDATE background_losses SET restart_source=NULL
             WHERE thread_id=?1 AND restart_source IS NOT NULL",
            [thread.as_str()],
        )?;
        Ok(())
    }

    pub(crate) fn start_restart_turn(
        &self,
        thread: &ThreadId,
        enabled: bool,
        at: Timestamp,
    ) -> StoreResult<Option<RestartTurn>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let candidate = tx.query_row(
            "SELECT l.cut_short,
                 CASE WHEN NOT l.cut_short THEN 1 WHEN t.status='cancelled' THEN 0 ELSE r.restart_losses+1 END,
                 (SELECT json_extract(payload_json,'$.text') FROM thread_items
                  WHERE thread_id=t.thread_id AND turn_id=r.turn_id AND kind='user_msg'
                    AND COALESCE(json_array_length(payload_json,'$.attachments'),0)=0
                  ORDER BY first_seq DESC LIMIT 1)
             FROM background_losses l JOIN threads t USING(thread_id)
             JOIN turns r ON r.turn_id=l.restart_source
             WHERE t.thread_id=?1 AND ?2 AND l.delivered_turn_id IS NULL AND l.restart_source IS NOT NULL
               AND t.context_agent_id=t.agent_id AND r.agent_id=t.agent_id AND t.agent_session_id=l.session_id
               AND t.archived_at IS NULL AND t.settled_override IS NOT 'settled'
               AND (t.snoozed_until IS NULL OR t.snoozed_until<=?3)
               AND t.status IN ('completed','interrupted','cancelled') AND NOT r.stop_requested
               AND r.rolled_back_at IS NULL AND r.ended_at IS NOT NULL
               AND NOT EXISTS(SELECT 1 FROM turns WHERE thread_id=t.thread_id AND rowid>r.rowid)
               AND NOT EXISTS(SELECT 1 FROM pending_permissions WHERE thread_id=t.thread_id AND status='pending')
             ORDER BY l.id DESC LIMIT 1",
            params![thread.as_str(), enabled, at],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, u32>(1)?, r.get::<_, Option<String>>(2)?)),
        ).optional()?;
        Self::dismiss_restart(&tx, thread)?;
        let mut started = None;
        if let Some((cut_short, losses, message)) = candidate
            && losses <= MAX_RESTART_LOSSES
            && !message.is_some_and(|text| maintenance_command(&text))
        {
            let id = TurnId::new();
            Self::insert_turn(&tx, thread, &id, TurnTrigger::Restart, at, losses)?;
            started = Some(RestartTurn { id, at, cut_short });
        }
        tx.commit()?;
        Ok(started)
    }

    pub(crate) fn background_note(&self, thread: &ThreadId) -> StoreResult<Option<BackgroundNote>> {
        let session = self.agent_session(thread)?;
        let records = row::list(
            &self.conn.locked(),
            "SELECT id,cause,work FROM background_losses
             WHERE thread_id=?1 AND delivered_turn_id IS NULL AND (session_id IS NULL OR session_id=?2)
             ORDER BY id",
            params![thread.as_str(), session],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.parsed(1, LossCause::parse)?,
                    row.json::<Vec<BackgroundWork>>(2)?,
                ))
            },
        )?;
        let Some(&(through, _, _)) = records.last() else {
            return Ok(None);
        };
        let mut notes = Vec::new();
        let mut remaining: usize = 10;
        let mut omitted = 0;
        for group in records.chunk_by(|a, b| a.1 == b.1) {
            let tasks: Vec<_> = group.iter().flat_map(|(_, _, tasks)| tasks).collect();
            let shown = remaining.min(tasks.len());
            if shown > 0 {
                notes.push(loss_note(group[0].1, &tasks[..shown]));
            }
            remaining -= shown;
            omitted += tasks.len() - shown;
        }
        let mut text = notes.join("\n\n");
        if omitted > 0 {
            text.push_str(&format!("\n- and {omitted} more"));
        }
        Ok(Some(BackgroundNote {
            through,
            session,
            text,
        }))
    }

    pub(crate) fn delivered_background_note(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
        note: BackgroundNote,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE background_losses SET delivered_turn_id=?3
             WHERE thread_id=?1 AND id<=?2 AND delivered_turn_id IS NULL AND (session_id IS NULL OR session_id=?4)",
            params![thread.as_str(), note.through, turn.as_str(), note.session],
        )?;
        Ok(())
    }
}

fn loss_note(cause: LossCause, work: &[&BackgroundWork]) -> String {
    let cause = match cause {
        LossCause::Restart => "the s1code daemon restarted",
        LossCause::Exit => "the agent runtime process exited",
    };
    let mut lines = vec![format!(
        "Note: {cause}, and this background work was cancelled before it finished. It will not report back on its own, so resume or restart what you still need and wait for its result:"
    )];
    for task in work {
        let kind = match task.kind {
            BackgroundKind::Subagent => "subagent",
            BackgroundKind::Command => "shell",
            BackgroundKind::Monitor => "monitor",
            BackgroundKind::BackgroundTask => "task",
        };
        let label = match task
            .label
            .as_deref()
            .filter(|label| !label.trim().is_empty())
        {
            Some(label) => format!("{label} (id {})", task.task_id),
            None => task.task_id.clone(),
        };
        let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
        let label = if label.encode_utf16().count() > 160 {
            format!("{}…", s1_protocol::context::truncate_utf16(&label, 159))
        } else {
            label
        };
        lines.push(format!("- {kind}: {label}"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_session(prompt: &str) -> (Store, ThreadId) {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/tmp/repo", "Repo", None, 0).unwrap();
        let thread = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 1)
            .unwrap()
            .thread_id;
        let Enqueued::New(entry, _) = store
            .enqueue_message(&thread, &s1_protocol::ids::ClientMsgId::new(), prompt, 2)
            .unwrap()
        else {
            panic!("expected a new prompt")
        };
        let turn = entry.turn_id.clone();
        store
            .start_turn(&thread, &turn, TurnTrigger::User, 3)
            .unwrap();
        store.deliver_queued(&entry, &turn, 3).unwrap();
        store.set_agent_session(&thread, Some("native")).unwrap();
        store.set_status(&thread, ThreadStatus::Running, 4).unwrap();
        (store, thread)
    }

    #[test]
    fn restart_requires_the_same_session_and_an_unblocked_source() {
        let task = BackgroundWork::subagent("child".into(), None, "Review".into(), 4);
        for case in [
            "stopped", "approval", "missing", "replaced", "/compact", "newer", "snoozed", "settled",
        ] {
            let (store, thread) = active_session(case);
            store
                .set_background(&thread, std::slice::from_ref(&task))
                .unwrap();
            if case == "stopped" {
                store.request_stop(&thread).unwrap();
            }
            if case == "approval" {
                store
                    .set_status(&thread, ThreadStatus::WaitingApproval, 5)
                    .unwrap();
            }
            if case == "missing" {
                store.set_agent_session(&thread, None).unwrap();
            }
            store.reconcile(6).unwrap();
            if case == "replaced" {
                store
                    .set_agent_session(&thread, Some("new-session"))
                    .unwrap();
                assert!(store.background_note(&thread).unwrap().is_none());
            }
            if case == "newer" {
                let turn = TurnId::new();
                store
                    .start_turn(&thread, &turn, TurnTrigger::User, 7)
                    .unwrap();
                store
                    .end_turn(&turn, StopReason::EndTurn, Usage::default(), 8)
                    .unwrap();
            }
            if case == "snoozed" || case == "settled" {
                let organization = Organization {
                    snoozed_until: (case == "snoozed").then_some(100),
                    settled_override: (case == "settled").then_some(SettledOverride::Settled),
                    ..Organization::default()
                };
                store
                    .set_organization(&thread, &organization, UpdatedAt::Keep, 8)
                    .unwrap();
            }
            assert!(
                store
                    .start_restart_turn(&thread, true, 9)
                    .unwrap()
                    .is_none(),
                "{case}"
            );
            assert_eq!(store.pending_turn(&thread).unwrap(), None);
        }
    }

    #[test]
    fn a_crash_loop_stops_after_three_continuations() {
        let (store, thread) = active_session("Review");
        for n in 1..=4 {
            store
                .set_background(
                    &thread,
                    &[BackgroundWork::subagent(
                        n.to_string(),
                        None,
                        "Review".into(),
                        n,
                    )],
                )
                .unwrap();
            store.reconcile(10 * n).unwrap();
            store.reconcile(10 * n + 1).unwrap();
            let turn = store.start_restart_turn(&thread, true, 10 * n + 2).unwrap();
            assert_eq!(
                turn.as_ref().map(|turn| turn.cut_short),
                (n <= 3).then_some(true)
            );
            assert!(
                store
                    .start_restart_turn(&thread, true, 10 * n + 3)
                    .unwrap()
                    .is_none()
            );
            if turn.is_some() {
                store
                    .set_status(&thread, ThreadStatus::Running, 10 * n + 4)
                    .unwrap();
            }
        }
        assert!(store.background_note(&thread).unwrap().is_some());
    }

    #[test]
    fn restart_note_limits_labels_and_lists_ten_entries() {
        let title = format!("{} 😺", "x".repeat(158));
        let work: Vec<_> = (0..12)
            .map(|id| {
                BackgroundWork::subagent(id.to_string(), Some(ThreadId::new()), title.clone(), 1)
            })
            .collect();
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/tmp/repo", "Repo", None, 0).unwrap();
        let thread = store
            .create_thread(crate::store::fixtures::new_thread(project.project_id), 1)
            .unwrap()
            .thread_id;
        store
            .record_background_loss(&thread, LossCause::Exit, &work[..5], &[])
            .unwrap();
        store
            .record_background_loss(&thread, LossCause::Restart, &work[5..], &[])
            .unwrap();
        let text = store.background_note(&thread).unwrap().unwrap().text;
        assert!(
            text.contains("the agent runtime process exited")
                && text.contains("the s1code daemon restarted")
        );
        assert_eq!(text.matches("- subagent: ").count(), 10);
        assert!(text.ends_with("- and 2 more"));
        assert!(text.contains(&format!("{} …", "x".repeat(158))));
    }
}
