use std::collections::VecDeque;

use s1_protocol::ids::{ClientMsgId, ItemId, ThreadId};
use s1_protocol::item::{Item, ItemBody};
use s1_protocol::ops::{MessageSendParams, QueueAction, QueueUpdateParams};

const KEPT_REMOVALS: usize = 8;

#[derive(Clone, Debug)]
enum Change {
    Leave,
    Text(String),
    Return { index: usize, item: Box<Item> },
}

#[derive(Clone, Debug)]
struct Edit {
    ticket: u64,
    item_id: ItemId,
    change: Change,
    accepted: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Queue {
    messages: Vec<Item>,
    edits: Vec<Edit>,
    removed: VecDeque<(usize, Item)>,
    ticket: u64,
}

pub(crate) fn client_msg_id(item: &Item) -> Option<&ClientMsgId> {
    match &item.body {
        ItemBody::UserMsg { client_msg_id, .. } => client_msg_id.as_ref(),
        _ => None,
    }
}

pub(crate) fn sent_message(thread_id: &ThreadId, item: &Item) -> Option<MessageSendParams> {
    let ItemBody::UserMsg {
        text,
        client_msg_id: Some(client_msg_id),
        attachments,
        context,
        ..
    } = &item.body
    else {
        return None;
    };
    Some(MessageSendParams {
        thread_id: thread_id.clone(),
        client_msg_id: client_msg_id.clone(),
        context: context.clone(),
        text: text.clone(),
        attachments: attachments.clone(),
        follow_up: None,
        title_seed: None,
        fresh_context: false,
    })
}

fn says(item: &Item, expected: &str) -> bool {
    matches!(&item.body, ItemBody::UserMsg { text, .. } if text == expected)
}

impl Queue {
    pub(crate) fn restore(&mut self, messages: Vec<Item>) {
        self.messages = messages;
        self.edits.retain(|edit| !edit.accepted);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    pub(crate) fn message(&self, id: &ItemId) -> Option<&Item> {
        self.messages.iter().find(|item| item.item_id == *id)
    }

    pub(crate) fn shown(&self) -> Vec<Item> {
        let mut shown = self.messages.clone();
        for edit in &self.edits {
            let at = shown.iter().position(|item| item.item_id == edit.item_id);
            match (&edit.change, at) {
                (Change::Leave, Some(at)) => {
                    shown.remove(at);
                }
                (Change::Text(next), Some(at)) => {
                    if let ItemBody::UserMsg { text, .. } = &mut shown[at].body {
                        text.clone_from(next);
                    }
                }
                (Change::Return { index, item }, None) => {
                    shown.insert((*index).min(shown.len()), Item::clone(item));
                }
                (Change::Leave | Change::Text(_), None) | (Change::Return { .. }, Some(_)) => {}
            }
        }
        shown
    }

    pub(crate) fn begin(&mut self, update: &QueueUpdateParams) -> Option<u64> {
        let id = &update.item_id;
        let at = self.messages.iter().position(|item| item.item_id == *id);
        let change = match update.action {
            QueueAction::Send | QueueAction::Steer => at.map(|_| Change::Leave)?,
            QueueAction::Remove => {
                let index = at?;
                self.removed.truncate(KEPT_REMOVALS - 1);
                self.removed
                    .push_front((index, self.messages[index].clone()));
                Change::Leave
            }
            QueueAction::Edit => {
                at?;
                Change::Text(update.text.clone()?)
            }
            QueueAction::Restore => {
                let (index, item) = self.removed.iter().find(|(_, item)| item.item_id == *id)?;
                Change::Return {
                    index: *index,
                    item: Box::new(item.clone()),
                }
            }
        };
        self.ticket += 1;
        self.edits.push(Edit {
            ticket: self.ticket,
            item_id: id.clone(),
            change,
            accepted: false,
        });
        Some(self.ticket)
    }

    pub(crate) fn finish(&mut self, ticket: u64, accepted: bool) -> Option<ItemId> {
        let index = self.edits.iter().position(|edit| edit.ticket == ticket)?;
        if !accepted {
            return Some(self.edits.remove(index).item_id);
        }
        self.edits[index].accepted = true;
        let edit = &self.edits[index];
        let known = self.message(&edit.item_id);
        let landed = match &edit.change {
            Change::Leave => known.is_none(),
            Change::Return { .. } => known.is_some(),
            Change::Text(text) => known.is_none_or(|item| says(item, text)),
        };
        if landed {
            self.edits.remove(index);
        }
        None
    }

    pub(crate) fn is_leaving(&self, id: &ItemId) -> bool {
        self.edits.iter().any(|edit| {
            edit.item_id == *id && !edit.accepted && matches!(edit.change, Change::Leave)
        })
    }

    fn landed(&mut self, id: &ItemId) {
        self.edits
            .retain(|edit| !edit.accepted || edit.item_id != *id);
    }

    pub(crate) fn put(&mut self, item: Item) {
        self.landed(&item.item_id);
        match self
            .messages
            .iter_mut()
            .find(|known| known.item_id == item.item_id)
        {
            Some(known) => *known = item,
            None => self.messages.push(item),
        }
    }

    pub(crate) fn remove(&mut self, id: &ItemId) -> bool {
        self.landed(id);
        let len = self.messages.len();
        self.messages.retain(|item| item.item_id != *id);
        len != self.messages.len()
    }
}
