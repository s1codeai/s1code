use super::*;
use s1_protocol::handoff::Phase;
use sha2::{Digest, Sha256};

pub(super) fn writable(conn: &Connection, thread: &ThreadId) -> StoreResult<()> {
    let phase = conn
        .prepare_cached("SELECT json_extract(handoff,'$.phase') FROM threads WHERE thread_id=?1")?
        .query_row([thread.as_str()], |row| row.parsed_opt(0, Phase::parse))
        .optional()?
        .flatten();
    if phase.is_some_and(Phase::frozen) {
        return Err(StoreError::ThreadBusy);
    }
    Ok(())
}

use rusqlite::Transaction;
use s1_protocol::{handoff::State, ids::ClientMsgId};

pub(crate) struct Arrival<'a> {
    pub thread: ThreadSummary,
    pub root: &'a str,
    pub receipt: &'a str,
    pub branches: Vec<String>,
    pub session: &'a str,
    pub messages: Vec<(Timestamp, ItemBody)>,
    pub continuation: &'a str,
    pub received_at: Timestamp,
}

pub(crate) struct Changed {
    pub notified: bool,
    pub thread: ThreadSummary,
    pub events: Vec<(u64, ThreadEvent)>,
}

fn can_depart(tx: &Transaction<'_>, thread: &ThreadSummary, stage: &State) -> StoreResult<()> {
    let id = &thread.thread_id;
    let blocked:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM thread_queue WHERE thread_id=?1) OR
        EXISTS(SELECT 1 FROM thread_items WHERE thread_id=?1 AND first_seq>?2 AND kind='user_msg') OR
        EXISTS(SELECT 1 FROM threads WHERE thread_id=?1 AND peer_session IS NOT NULL)",
        params![id.as_str(),row::to_db(stage.after_seq)],|r|r.get(0))?;
    if blocked || thread.worktree_setup.is_some() || thread.worktree_removed || thread.archived {
        return Err(StoreError::ThreadChanged);
    }
    if stage.phase == Phase::Preparing
        && (thread.status.is_busy() || recovery::open_turn(tx, id)?.is_some())
    {
        return Err(StoreError::ThreadBusy);
    }
    Ok(())
}

fn update_card(
    tx: &Transaction<'_>,
    thread: &ThreadId,
    item: &mut Item,
    at: Timestamp,
) -> StoreResult<(u64, ThreadEvent)> {
    item.updated_at = at;
    let mut event = ThreadEvent::for_item(item.clone());
    let (seq, ordinal) = append_positioned(tx, thread, &event, event.item(), at)?;
    if let Some(item) = event.item_mut() {
        item.ordinal = ordinal;
    }
    Ok((seq, event))
}

fn answer_cards(
    tx: &Transaction<'_>,
    id: &ThreadId,
    old: Option<&State>,
    next: Option<&State>,
    at: i64,
) -> StoreResult<Vec<(u64, ThreadEvent)>> {
    let chosen = next.or(old).and_then(|state| state.item_id.as_ref());
    let phase = next.map(|state| state.phase);
    let accepting = matches!(phase, Some(Phase::Preparing | Phase::Waiting));
    let mut seen = false;
    let mut events = Vec::new();
    let mut cards:Vec<Item>=row::json_list(tx,"SELECT payload_json FROM thread_items
        WHERE thread_id=?1 AND kind='handoff_request' AND json_extract(payload_json,'$.status') IN ('pending','running') ORDER BY first_seq",[id.as_str()])?;
    for item in &mut cards {
        let status = if chosen == Some(&item.item_id) {
            seen = true;
            match phase {
                Some(Phase::Moved) => ItemStatus::Completed,
                Some(Phase::Failed) => ItemStatus::Failed,
                Some(Phase::Preparing | Phase::Sending | Phase::Waiting | Phase::Checking) => {
                    ItemStatus::Running
                }
                Some(Phase::Received) | None => ItemStatus::Cancelled,
            }
        } else if accepting {
            ItemStatus::Cancelled
        } else {
            continue;
        };
        if item.status != status {
            item.status = status;
            events.push(update_card(tx, id, item, at)?);
        }
    }
    if accepting && chosen.is_some() && !seen {
        return Err(StoreError::AlreadyResolved);
    }
    Ok(events)
}

impl Store {
    pub(crate) fn change_handoff(
        &self,
        id: &ThreadId,
        expected: Option<&State>,
        next: Option<&State>,
        at: Timestamp,
    ) -> StoreResult<Changed> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let thread = threads::read_thread(&tx, id)?;
        if thread.handoff.as_deref() != expected {
            return Err(StoreError::ThreadChanged);
        }
        if let Some(stage) =
            next.filter(|state| matches!(state.phase, Phase::Waiting | Phase::Preparing))
        {
            can_depart(&tx, &thread, stage)?;
        }
        let events = answer_cards(&tx, id, expected, next, at)?;
        let adopt = expected.is_some_and(|s| s.phase == Phase::Received && s.fenced)
            && next.is_some_and(|s| s.phase == Phase::Received && !s.fenced);
        let active = next.is_some_and(|s| s.phase.active());
        tx.execute("UPDATE threads SET handoff=?2,peer_session=CASE WHEN ?3 THEN NULL ELSE peer_session END,
            handoff_key=CASE WHEN ?4 THEN COALESCE(handoff_key,?5) ELSE NULL END WHERE thread_id=?1",
            params![id.as_str(),next.map(serde_json::to_string).transpose()?,adopt,active,uuid::Uuid::new_v4().to_string()])?;
        let mut notified = false;
        if let Some(failure) = next.filter(|s| s.phase == Phase::Failed && s.item_id.is_some())
            && let Some(problem) = failure.error
            && !thread.archived
            && !thread.worktree_removed
            && events.iter().any(|(_, event)| {
                event
                    .item()
                    .is_some_and(|item| item.status == ItemStatus::Failed)
            })
        {
            let key = ClientMsgId::from_raw(format!(
                "{}move:{}",
                crate::mcp::wake::WAKE_CLIENT_PREFIX,
                failure.id
            ));
            let notice = format!(
                "The user approved moving this conversation, but the transfer failed ({problem}). The conversation is still here."
            );
            Self::enqueue_in(&tx, id, &key, NewMessage::text(notice), at)?;
            notified = true;
        }
        let thread = threads::read_thread(&tx, id)?;
        tx.commit()?;
        Ok(Changed {
            thread,
            events,
            notified,
        })
    }

    pub(crate) fn moved_branches(&self, id: &ThreadId) -> StoreResult<Vec<String>> {
        let stored: Option<Vec<String>> = self.conn.locked().query_row(
            "SELECT moved_branches FROM threads WHERE thread_id=?1",
            [id.as_str()],
            |r| r.json_opt(0),
        )?;
        Ok(stored.unwrap_or_default())
    }

    pub(crate) fn handoff_key(&self, id: &ThreadId, stage: &State) -> StoreResult<String> {
        Ok(self.conn.locked().query_row("SELECT handoff_key FROM threads WHERE thread_id=?1 AND json_extract(handoff,'$.id')=?2",
            params![id.as_str(),stage.id],|r|r.get(0))?)
    }

    pub(crate) fn waiting_handoff(&self, id: &ThreadId) -> StoreResult<bool> {
        Ok(self.conn.locked().prepare_cached("SELECT EXISTS(SELECT 1 FROM threads WHERE thread_id=?1 AND handoff IS NOT NULL AND json_extract(handoff,'$.phase')='waiting')")?.query_row([id.as_str()],|r|r.get(0))?)
    }

    pub(crate) fn unsettled_handoffs(&self) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            "SELECT thread_id FROM threads WHERE handoff IS NOT NULL AND
            json_extract(handoff,'$.phase') IN ('waiting','preparing','sending','checking')",
            [],
        )
    }

    pub(crate) fn receive_handoff(&self, input: Arrival<'_>) -> StoreResult<ThreadSummary> {
        let Arrival {
            mut thread,
            root,
            receipt,
            session,
            branches,
            messages,
            continuation,
            received_at,
        } = input;
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let id = thread.thread_id.clone();
        let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE project_id=?1 AND workspace_root=?2)
            AND EXISTS(SELECT 1 FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
            WHERE s.id=?3 AND s.expires_at>?4 AND s.revoked_at IS NULL AND d.revoked_at IS NULL)",
            params![thread.project_id.as_str(),root,session,received_at],|r|r.get(0))?;
        if !valid {
            return Err(StoreError::ThreadChanged);
        }
        let inserted=tx.execute("INSERT OR IGNORE INTO mcp_receipts(command_id,result_json,created_at) VALUES(?1,?2,?3)",
            params![receipt,serde_json::to_string(&id)?,received_at])?;
        if inserted != 1 {
            return Err(StoreError::AlreadyResolved);
        }
        threads::insert_thread(&tx, &thread, BranchName::Final, None)?;
        let state = thread.handoff.as_deref().ok_or(StoreError::ThreadChanged)?;
        let owner = state.fenced.then(|| format!("peer:{session}"));
        tx.execute(
            "UPDATE threads SET handoff=?2,peer_session=?3,title_renamed=1,moved_branches=?4 WHERE thread_id=?1",
            params![id.as_str(), serde_json::to_string(state)?, owner,(!branches.is_empty()).then(||serde_json::to_string(&branches)).transpose()?],
        )?;
        let moved_from = s1_protocol::handoff::Origin {
            environment_id: state.environment_id.clone(),
            thread_id: state
                .other_thread
                .clone()
                .ok_or(StoreError::ThreadChanged)?,
            label: state.label.clone(),
        };
        history::append_messages(&tx, &mut thread, messages)?;
        let key = ClientMsgId::initial(&id);
        let message = NewMessage {
            moved_from: Some(Box::new(moved_from)),
            show_pending: true,
            own_turn: true,
            dispatch: Some(Dispatch {
                configuration: 0,
                digest: Sha256::digest(receipt.as_bytes()).into(),
                session: Some(session.into()),
            }),
            ..NewMessage::text(continuation)
        };
        Self::enqueue_in(&tx, &id, &key, message, received_at)?;
        let thread = threads::read_thread(&tx, &id)?;
        tx.commit()?;
        Ok(thread)
    }
}

impl Store {
    pub(crate) fn pending_moves(&self, id: &ThreadId) -> StoreResult<Vec<ItemId>> {
        row::list(
            &self.conn.locked(),
            "SELECT item_id FROM thread_items WHERE thread_id=?1
            AND kind='handoff_request' AND json_extract(payload_json,'$.status')='pending'",
            [id.as_str()],
            |r| r.id(0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::fixtures::new_thread;
    use s1_protocol::handoff::Problem;
    use serde_json::json;

    fn state() -> State {
        State {
            id: "move".into(),
            phase: Phase::Received,
            environment_id: "source".into(),
            label: "Source".into(),
            project_id: None,
            item_id: None,
            other_thread: Some(ThreadId::new()),
            error: None,
            fenced: true,
            after_seq: 0,
        }
    }

    #[test]
    fn the_receipt_history_and_continuation_commit_together_and_a_refusal_excludes_late_arrivals() {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/work", "test", None, 0).unwrap();
        store.conn.locked().execute_batch("INSERT INTO client_devices(device_id,device_name,paired_at,last_seen_at) VALUES('d','peer',1,1);
            INSERT INTO auth_sessions(id,digest,device_id,expires_at,scopes,issued_at,client_label,last_seen_at)
                VALUES('s','test','d',100,'orchestration:operate',1,'test',1);").unwrap();
        let import = |receipt: &'static str, at| {
            let mut thread = new_thread(project.project_id.clone()).summary(ThreadId::new(), at);
            thread.handoff = Some(Box::new(state()));
            store.receive_handoff(Arrival {
                thread,
                root: "/work",
                receipt,
                branches: vec!["s1code/moved/01234567/1-child".into()],
                session: "s",
                messages: vec![
                    (
                        4,
                        ItemBody::UserMsg {
                            text: "Original question".into(),
                            client_msg_id: None,
                            delegated_from: None,
                            moved_from: None,
                            attachments: Vec::new(),
                            context: None,
                            selection: None,
                        },
                    ),
                    (
                        5,
                        ItemBody::AgentMsg {
                            text: "source history".into(),
                        },
                    ),
                ],
                continuation: "next",
                received_at: at,
            })
        };
        let accepted = import("one", 10).unwrap();
        assert_eq!(accepted.latest_user_message_at, Some(4));
        let id = &accepted.thread_id;
        assert_eq!(
            store.moved_branches(id).unwrap(),
            vec!["s1code/moved/01234567/1-child"]
        );
        assert!(import("one", 11).is_err());
        assert_eq!(store.receipt("one").unwrap(), Some(json!(id)));
        assert!(matches!(
            import("expired", 101),
            Err(StoreError::ThreadChanged)
        ));
        assert!(store.receipt("expired").unwrap().is_none());
        store.save_receipt("late", &json!(null), 12).unwrap();
        assert!(import("late", 13).is_err());
        assert_eq!(store.threads().unwrap().len(), 1);
        let pending = store.next_queued(id).unwrap().unwrap();
        assert_eq!(pending.text, "next");
        assert!(!pending.is_user_authored());
        let origin = pending.moved_from.as_deref().unwrap();
        assert_eq!(origin.environment_id, "source");
        assert_eq!(origin.label, "Source");
        assert_eq!(
            Some(&origin.thread_id),
            accepted.handoff.as_ref().unwrap().other_thread.as_ref()
        );
        assert_eq!(store.queue_len(id).unwrap(), 1);
        assert!(
            crate::mcp::context_transfer::handoff_context(&store, id, &pending.turn_id)
                .unwrap()
                .contains("source history")
        );
        assert_eq!(
            store.peer_session_for_thread(id).unwrap().as_deref(),
            Some("peer:s")
        );
        let before = accepted.handoff.as_deref().unwrap();
        let mut adopted = before.clone();
        adopted.fenced = false;
        store
            .change_handoff(id, Some(before), Some(&adopted), 14)
            .unwrap();
        assert!(store.peer_session_for_thread(id).unwrap().is_none());
        assert!(store.change_handoff(id, Some(before), None, 15).is_err());
    }

    #[test]
    fn an_accepted_move_that_fails_queues_one_notice_alongside_its_card() {
        use s1_protocol::{
            event::{StopReason, Usage},
            handoff::Proposal,
        };
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("notice.db");
        let store = Store::open(&db).unwrap();
        let project = store.create_project("/work", "test", None, 0).unwrap();
        let thread = store
            .create_thread(new_thread(project.project_id), 0)
            .unwrap();
        let id = &thread.thread_id;
        let turn = TurnId::new();
        store.start_turn(id, &turn, TurnTrigger::User, 1).unwrap();
        let request = Item::new(
            turn.clone(),
            ItemStatus::Pending,
            ItemBody::HandoffRequest {
                request: Box::new(Proposal {
                    environment_id: None,
                    label: None,
                    project_id: None,
                    continuation_prompt: None,
                }),
            },
            2,
        );
        let item_id = request.item_id.clone();
        store.save_request_card(id, request, None).unwrap();
        store
            .end_turn(&turn, StopReason::EndTurn, Usage::default(), 3)
            .unwrap();
        let moving = State {
            phase: Phase::Preparing,
            item_id: Some(item_id.clone()),
            fenced: false,
            other_thread: None,
            ..state()
        };
        store.change_handoff(id, None, Some(&moving), 4).unwrap();
        assert_eq!(store.queue_len(id).unwrap(), 0);
        let failed = State {
            phase: Phase::Failed,
            error: Some(Problem::Diverged),
            ..moving.clone()
        };
        store
            .change_handoff(id, Some(&moving), Some(&failed), 5)
            .unwrap();
        assert!(
            store
                .change_handoff(id, Some(&moving), Some(&failed), 6)
                .is_err()
        );
        store.change_handoff(id, Some(&failed), None, 7).unwrap();
        assert_eq!(
            store.item(id, &item_id).unwrap().unwrap().status,
            ItemStatus::Failed
        );
        drop(store);
        let store = Store::open(&db).unwrap();
        store.reconcile(8).unwrap();
        assert!(store.unsettled_handoffs().unwrap().is_empty());
        assert_eq!(store.queue_len(id).unwrap(), 1);
        let wake = store.next_queued(id).unwrap().unwrap();
        assert!(crate::mcp::wake::is_wake(&wake));
        assert!(wake.text.contains("diverged"));
    }

    #[test]
    fn a_queued_message_while_waiting_for_a_turn_prevents_departure() {
        let store = Store::open_in_memory().unwrap();
        let project = store.create_project("/work", "test", None, 0).unwrap();
        let thread = store
            .create_thread(new_thread(project.project_id), 0)
            .unwrap();
        let id = &thread.thread_id;
        let waiting = State {
            phase: Phase::Waiting,
            fenced: false,
            ..state()
        };
        store.change_handoff(id, None, Some(&waiting), 1).unwrap();
        store
            .enqueue_message(id, &ClientMsgId::new(), "keep this here", 2)
            .unwrap();
        let key = store.handoff_key(id, &waiting).unwrap();
        let moving = State {
            phase: Phase::Preparing,
            ..waiting.clone()
        };
        assert!(
            store
                .change_handoff(id, Some(&waiting), Some(&moving), 3)
                .is_err()
        );
        assert_eq!(store.handoff_key(id, &waiting).unwrap(), key);
        let failed = State {
            phase: Phase::Failed,
            error: Some(Problem::Changed),
            ..waiting.clone()
        };
        store
            .change_handoff(id, Some(&waiting), Some(&failed), 4)
            .unwrap();
        assert!(store.handoff_key(id, &waiting).is_err());
        assert!(store.unsettled_handoffs().unwrap().is_empty());
        assert_eq!(
            store.next_queued(id).unwrap().unwrap().text,
            "keep this here"
        );
    }
}
