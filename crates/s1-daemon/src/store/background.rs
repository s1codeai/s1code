use s1_protocol::task::{BackgroundKind, BackgroundWork};

use super::*;

s1_protocol::string_enum! {
    pub enum LossCause {
        Restart => "server_restart",
        Exit => "provider_exit",
    }
}

pub(crate) struct BackgroundNote {
    through: i64,
    pub text: String,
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
        tx.execute("INSERT INTO background_losses(thread_id,cause,work)
            SELECT thread_id,?1,background FROM threads WHERE background IS NOT NULL AND background != '[]'",
            [LossCause::Restart.as_str()])?;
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
        tx.execute(
            "INSERT INTO background_losses(thread_id,cause,work) VALUES (?1,?2,?3)",
            params![
                thread.as_str(),
                cause.as_str(),
                serde_json::to_string(lost)?
            ],
        )?;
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

    pub(crate) fn background_note(&self, thread: &ThreadId) -> StoreResult<Option<BackgroundNote>> {
        let records = row::list(
            &self.conn.locked(),
            "SELECT id,cause,work FROM background_losses WHERE thread_id=?1 AND delivered_turn_id IS NULL ORDER BY id",
            [thread.as_str()],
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
        Ok(Some(BackgroundNote { through, text }))
    }

    pub(crate) fn delivered_background_note(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
        note: BackgroundNote,
    ) -> StoreResult<()> {
        self.conn.locked().execute("UPDATE background_losses SET delivered_turn_id=?3 WHERE thread_id=?1 AND id<=?2 AND delivered_turn_id IS NULL",
            params![thread.as_str(),note.through,turn.as_str()])?;
        Ok(())
    }
}

fn loss_note(cause: LossCause, work: &[&BackgroundWork]) -> String {
    let cause = match cause {
        LossCause::Restart => "the T3 server restarted",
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
                && text.contains("the T3 server restarted")
        );
        assert_eq!(text.matches("- subagent: ").count(), 10);
        assert!(text.ends_with("- and 2 more"));
        assert!(text.contains(&format!("{} …", "x".repeat(158))));
    }
}
