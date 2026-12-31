use super::*;
use s1_protocol::ids::ClientMsgId;

impl Store {
    pub(crate) fn save_request_card(
        &self,
        thread: &ThreadId,
        item: Item,
        wake: Option<String>,
    ) -> StoreResult<(u64, ThreadEvent)> {
        let mut db = self.conn.locked();
        let tx = db.transaction()?;
        if item.status == ItemStatus::Pending {
            let turn = recovery::open_turn(&tx, thread)?.ok_or(StoreError::ThreadChanged)?;
            if turn.stop_requested || turn.id != item.turn_id {
                return Err(StoreError::ThreadChanged);
            }
        } else {
            let current: bool=tx.query_row(
                 "SELECT EXISTS(SELECT 1 FROM thread_items
                  WHERE thread_id=?1 AND item_id=?2 AND kind=?3 AND json_extract(payload_json,'$.status')='pending')",
                 params![thread.as_str(),item.item_id.as_str(),item.body.kind()],|row|row.get(0))?;
            if !current {
                return Err(StoreError::AlreadyResolved);
            }
        }
        let at = item.updated_at;
        if let Some(wake) = wake {
            let id = ClientMsgId::from_raw(format!(
                "{}link:{}",
                crate::mcp::wake::WAKE_CLIENT_PREFIX,
                item.item_id
            ));
            Self::enqueue_in(&tx, thread, &id, NewMessage::text(wake), at)?;
        }
        let mut event = ThreadEvent::for_item(item);
        let (seq, ordinal) = append_positioned(&tx, thread, &event, event.item(), at)?;
        if let Some(item) = event.item_mut() {
            item.ordinal = ordinal;
        }
        tx.commit()?;
        Ok((seq, event))
    }

    pub(crate) fn pending_link_cards(&self, thread: &ThreadId) -> StoreResult<Vec<Item>> {
        row::json_list(
            &self.conn.locked(),
            "SELECT payload_json FROM thread_items WHERE thread_id=?1 AND kind='link_request'
             AND json_extract(payload_json,'$.status')='pending' ORDER BY first_seq",
            [thread.as_str()],
        )
    }
}
