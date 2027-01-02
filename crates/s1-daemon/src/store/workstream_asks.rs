use s1_protocol::ids::PostId;
use s1_protocol::workstream::ask::{AskAbout, ProjectAsk, card_for};

use super::threads::PROJECT_CHATS;
use super::workstreams::root_of;
use super::*;

const WAITS: &str = "json_extract(i.payload_json, '$.status') IN ('pending', 'running')";

type Published = (u64, ThreadEvent);

fn waiting_cards(conn: &Connection, project: &ThreadId) -> StoreResult<Vec<Item>> {
    row::json_list(
        conn,
        &format!(
            "SELECT i.payload_json FROM thread_items i
             WHERE i.thread_id = ?1 AND i.kind = 'ask' AND {WAITS} ORDER BY i.first_seq"
        ),
        [project.as_str()],
    )
}

fn stored_item(conn: &Connection, thread: &ThreadId, item: &ItemId) -> StoreResult<Option<Item>> {
    Ok(conn
        .prepare_cached(
            "SELECT payload_json FROM thread_items WHERE thread_id = ?1 AND item_id = ?2",
        )?
        .query_row(params![thread.as_str(), item.as_str()], |r| r.json(0))
        .optional()?)
}

fn read_input(
    conn: &Connection,
    chat: &ThreadId,
    asked: &Item,
) -> StoreResult<(AskAbout, ItemStatus)> {
    let open: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM threads WHERE thread_id = ?1 AND archived_at IS NULL)",
        [chat.as_str()],
        |r| r.get(0),
    )?;
    let item = stored_item(conn, chat, &asked.item_id)?;
    let status = match &item {
        Some(item) if open || item.status.is_terminal() => item.status,
        _ => ItemStatus::Cancelled,
    };
    let item = Box::new(item.unwrap_or_else(|| asked.clone()));
    Ok((AskAbout::Input { item }, status))
}

fn read_approval(
    conn: &Connection,
    permission: &PendingPermission,
) -> StoreResult<(AskAbout, ItemStatus)> {
    let status = conn
        .query_row(
            "SELECT status FROM pending_permissions WHERE request_id = ?1",
            [permission.request_id.as_str()],
            |r| r.parsed(0, PermissionStatus::parse),
        )
        .optional()?
        .unwrap_or(PermissionStatus::Resolved(PermissionOutcome::Cancelled));
    let (outcome, status) = match status {
        PermissionStatus::Pending => (None, ItemStatus::Pending),
        PermissionStatus::Resolved(outcome) => (
            Some(outcome),
            match outcome {
                PermissionOutcome::ApprovedOnce
                | PermissionOutcome::ApprovedSession
                | PermissionOutcome::Denied => ItemStatus::Completed,
                PermissionOutcome::Expired | PermissionOutcome::Cancelled => ItemStatus::Cancelled,
            },
        ),
    };
    let permission = Box::new(permission.clone());
    Ok((
        AskAbout::Approval {
            permission,
            outcome,
        },
        status,
    ))
}

const DECISION: &str = "SELECT post_id, thread_id, title, body, options, created_at, answered,
    (SELECT text FROM workstream_replies r WHERE r.post_id = p.post_id ORDER BY reply_id LIMIT 1)
    FROM workstream_posts p";

struct Decision {
    ask: ProjectAsk,
    asked_at: Timestamp,
    status: ItemStatus,
}

fn decision(r: &Row<'_>) -> rusqlite::Result<Decision> {
    let answered: bool = r.get(6)?;
    Ok(Decision {
        asked_at: r.get(5)?,
        status: if answered {
            ItemStatus::Completed
        } else {
            ItemStatus::Pending
        },
        ask: ProjectAsk {
            thread_id: r.id(1)?,
            about: AskAbout::Decision {
                post_id: r.id(0)?,
                title: r.get(2)?,
                body: r.get(3)?,
                options: r.json(4)?,
                answer: r.get(7)?,
            },
        },
    })
}

fn read_again(conn: &Connection, ask: &ProjectAsk) -> StoreResult<(AskAbout, ItemStatus)> {
    match &ask.about {
        AskAbout::Input { item } => read_input(conn, &ask.thread_id, item),
        AskAbout::Approval { permission, .. } => read_approval(conn, permission),
        AskAbout::Decision { post_id, .. } => Ok(conn
            .query_row(
                &format!("{DECISION} WHERE post_id = ?1"),
                [post_id.as_str()],
                decision,
            )
            .optional()?
            .map_or_else(
                || (ask.about.clone(), ItemStatus::Cancelled),
                |now| (now.ask.about, now.status),
            )),
    }
}

fn open_requests(
    conn: &Connection,
    project: &ThreadId,
    chats: &[ThreadId],
) -> StoreResult<Vec<(Timestamp, ProjectAsk)>> {
    let mut open: Vec<_> = row::list(
        conn,
        &format!("{DECISION} WHERE workstream_id = ?1 AND kind = 'ask' AND NOT answered"),
        [project.as_str()],
        decision,
    )?
    .into_iter()
    .map(|found| (found.asked_at, found.ask))
    .collect();
    let permissions: Vec<PendingPermission> = row::json_list(
        conn,
        "SELECT detail_json FROM pending_permissions WHERE status = 'pending' ORDER BY rowid",
        [],
    )?;
    for permission in permissions {
        if root_of(conn, &permission.thread_id)?.as_ref() == Some(project) {
            let asked_at = permission.created_at;
            let ask = ProjectAsk {
                thread_id: permission.thread_id.clone(),
                about: AskAbout::Approval {
                    permission: Box::new(permission),
                    outcome: None,
                },
            };
            open.push((asked_at, ask));
        }
    }
    let inputs: Vec<(ThreadId, Item)> = row::list(
        conn,
        &format!(
            "{PROJECT_CHATS} SELECT i.thread_id, i.payload_json
             FROM json_each(?3) c JOIN thread_items i ON i.thread_id = c.value
             JOIN threads t ON t.thread_id = i.thread_id
             WHERE i.thread_id IN under AND t.archived_at IS NULL
               AND i.kind IN ('question', 'secret_request') AND {WAITS} ORDER BY i.rowid"
        ),
        params![
            project.as_str(),
            CreationSource::SideChat.as_str(),
            serde_json::to_string(chats)?
        ],
        |r| Ok((r.id(0)?, r.json(1)?)),
    )?;
    for (thread_id, item) in inputs {
        let asked_at = item.created_at;
        let about = AskAbout::Input {
            item: Box::new(item),
        };
        open.push((asked_at, ProjectAsk { thread_id, about }));
    }
    open.sort_by_key(|(at, _)| *at);
    Ok(open)
}

pub(super) fn latest_turn(conn: &Connection, thread: &ThreadId) -> StoreResult<TurnId> {
    Ok(conn
        .query_row(
            "SELECT turn_id FROM turns WHERE thread_id = ?1 AND rolled_back_at IS NULL
             ORDER BY rowid DESC LIMIT 1",
            [thread.as_str()],
            |r| r.id(0),
        )
        .optional()?
        .unwrap_or_default())
}

pub(super) fn close_decision(
    tx: &rusqlite::Transaction<'_>,
    project: &ThreadId,
    post: &PostId,
    status: ItemStatus,
    at: Timestamp,
) -> StoreResult<Option<Published>> {
    let card = stored_item(tx, project, &card_for(post.as_str()))?;
    card.filter(|card| !card.status.is_terminal())
        .map(|card| {
            let closed = Item {
                status,
                updated_at: at,
                ..card
            };
            append_item(tx, project, closed, at)
        })
        .transpose()
}

impl Store {
    pub(crate) fn refresh_asks(
        &self,
        project: &ThreadId,
        chats: &[ThreadId],
        at: Timestamp,
    ) -> StoreResult<Vec<Published>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let mut events = Vec::new();
        for card in waiting_cards(&tx, project)? {
            let ItemBody::Ask { ask } = &card.body else {
                continue;
            };
            let (about, status) = read_again(&tx, ask)?;
            if status == card.status && about == ask.about {
                continue;
            }
            let ask = Box::new(ProjectAsk {
                thread_id: ask.thread_id.clone(),
                about,
            });
            let card = Item {
                status,
                body: ItemBody::Ask { ask },
                updated_at: at,
                ..card
            };
            events.push(append_item(&tx, project, card, at)?);
        }
        for (asked_at, ask) in open_requests(&tx, project, chats)? {
            let id = ask.card_id();
            let known = stored_item(&tx, project, &id)?;
            if known
                .as_ref()
                .is_some_and(|card| !card.status.is_terminal())
            {
                continue;
            }
            let body = ItemBody::Ask { ask: Box::new(ask) };
            let card = match known {
                Some(card) => Item {
                    status: ItemStatus::Pending,
                    body,
                    updated_at: at,
                    ..card
                },
                None => Item {
                    item_id: id,
                    created_at: asked_at,
                    ..Item::new(latest_turn(&tx, project)?, ItemStatus::Pending, body, at)
                },
            };
            events.push(append_item(&tx, project, card, at)?);
        }
        tx.commit()?;
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::item::Question;
    use s1_protocol::workstream::feed::PostKind;

    use super::super::workstream_feed::tests::{post, project};
    use super::*;

    fn asked(store: &Store, chat: &ThreadId, by_message: bool) -> ItemId {
        let body = ItemBody::Question {
            request_id: RequestId::new(),
            questions: vec![Question {
                id: "0".into(),
                header: String::new(),
                question: if by_message { "Later?" } else { "Now?" }.into(),
                options: Vec::new(),
                multi_select: false,
            }],
            answers: None,
            by_message,
            answered_by_agent: false,
        };
        let turn = store.open_turn(chat).unwrap().unwrap().id;
        let item = Item::new(turn, ItemStatus::Pending, body, 3);
        let id = item.item_id.clone();
        store.append(chat, &ThreadEvent::for_item(item), 3).unwrap();
        card_for(id.as_str())
    }

    fn chat_of(store: &Store, project: &ThreadId) -> ThreadId {
        let parent = store.thread(project).unwrap();
        let new = NewThread::child_of(&parent, Actor::Agent, CreationSource::Mcp);
        let chat = store.create_thread(new, 2).unwrap().thread_id;
        store
            .start_turn(&chat, &TurnId::new(), TurnTrigger::User, 2)
            .unwrap();
        store
            .set_status(&chat, ThreadStatus::WaitingApproval, 2)
            .unwrap();
        chat
    }

    fn cards(store: &Store, project: &ThreadId) -> Vec<(ItemId, ItemStatus)> {
        let items = store.timeline(project).unwrap().into_iter();
        items
            .filter(|item| matches!(item.body, ItemBody::Ask { .. }))
            .map(|item| (item.item_id, item.status))
            .collect()
    }

    #[test]
    fn a_restart_ends_what_nobody_can_answer_any_more_and_keeps_the_rest() {
        let store = Store::open_in_memory().unwrap();
        let project = project(&store);
        let chat = chat_of(&store, &project);
        let blocking = asked(&store, &chat, false);
        let later = asked(&store, &chat, true);
        let permission = PendingPermission {
            created_at: 4,
            ..fixtures::permission(chat.clone())
        };
        store.insert_permission(&permission, None).unwrap();
        let chats = std::slice::from_ref(&chat);
        assert_eq!(store.refresh_asks(&project, chats, 5).unwrap().len(), 3);
        assert!(store.refresh_asks(&project, chats, 6).unwrap().is_empty());
        let decision = card_for(post(&store, &project, PostKind::Ask, 7).as_str());

        store.reconcile(8).unwrap();
        let approval = card_for(permission.request_id.as_str());
        assert_eq!(
            cards(&store, &project),
            [
                (blocking, ItemStatus::Cancelled),
                (later, ItemStatus::Pending),
                (approval.clone(), ItemStatus::Cancelled),
                (decision, ItemStatus::Pending),
            ]
        );
        let ended = store.item(&project, &approval).unwrap().unwrap();
        let ItemBody::Ask { ask } = ended.body else {
            panic!("{ended:?}");
        };
        assert!(matches!(
            ask.about,
            AskAbout::Approval {
                outcome: Some(PermissionOutcome::Expired),
                ..
            }
        ));
        store.reconcile(9).unwrap();
        assert_eq!(cards(&store, &project).len(), 4);
    }

    #[test]
    fn a_question_waits_again_when_its_chat_leaves_the_archive() {
        let store = Store::open_in_memory().unwrap();
        let project = project(&store);
        let chat = chat_of(&store, &project);
        let later = asked(&store, &chat, true);
        let chats = std::slice::from_ref(&chat);
        store.refresh_asks(&project, chats, 4).unwrap();
        for (archived, status) in [(true, ItemStatus::Cancelled), (false, ItemStatus::Pending)] {
            let mut change = ThreadUpdateParams::new(chat.clone());
            change.archived = Some(archived);
            store.update_thread(&change, None, 5).unwrap();
            store.refresh_asks(&project, chats, 6).unwrap();
            assert_eq!(cards(&store, &project), [(later.clone(), status)]);
        }
    }

    #[test]
    fn a_side_chat_answers_its_own_questions_but_its_approvals_come_to_the_project() {
        let store = Store::open_in_memory().unwrap();
        let project = project(&store);
        let parent = store.thread(&project).unwrap();
        let new = NewThread::child_of(&parent, Actor::User, CreationSource::SideChat);
        let side = store.create_thread(new, 2).unwrap().thread_id;
        store
            .start_turn(&side, &TurnId::new(), TurnTrigger::User, 2)
            .unwrap();
        asked(&store, &side, false);
        let permission = fixtures::permission(side.clone());
        store.insert_permission(&permission, None).unwrap();
        store
            .refresh_asks(&project, std::slice::from_ref(&side), 5)
            .unwrap();
        let approval = card_for(permission.request_id.as_str());
        assert_eq!(cards(&store, &project), [(approval, ItemStatus::Pending)]);
    }
}
