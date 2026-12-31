use std::collections::BTreeSet;

use s1_protocol::attachment::Attachment;
use s1_protocol::ids::{ClientMsgId, ItemId, TurnId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::ops::{MessageDispatchParams, MessageSendParams};
use s1_protocol::{ErrorCode, RpcError, ThreadId};

use crate::draft::Draft;
use crate::thread::{ThreadChange, TimelineEdit};
use crate::upload::Held;

pub(crate) const MAX_PENDING: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Waiting,
    Uploading,
    UploadFailed,
    Sending,
    Accepted,
    Unconfirmed,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Waiting,
    Sending,
    Accepted,
    Unconfirmed,
    Rejected,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Basis {
    pub(crate) configuration: u64,
    pub(crate) change: u64,
}

#[derive(Clone, Debug)]
struct Submission {
    request: MessageDispatchParams,
    change: u64,
    original: Draft,
    preview: Item,
    stage: Stage,
    failure: Option<RpcError>,
    landed: bool,
    may_have_arrived: bool,
}

impl Submission {
    fn attachments(&self) -> &[Attachment] {
        match &self.preview.body {
            ItemBody::UserMsg { attachments, .. } => attachments,
            _ => &[],
        }
    }

    fn is_ours(&self) -> bool {
        !self.may_have_arrived && matches!(self.stage, Stage::Waiting | Stage::Rejected)
    }

    fn lost(&mut self) {
        self.stage = Stage::Unconfirmed;
        self.may_have_arrived = true;
    }

    fn again(&mut self) -> ThreadChange {
        self.request
            .message
            .replace_attachments(self.attachments().to_vec());
        self.stage = Stage::Waiting;
        self.failure = None;
        changed(&self.preview)
    }

    fn delivery(&self, held: impl Fn(&Attachment) -> Held) -> Delivery {
        match self.stage {
            Stage::Sending => Delivery::Sending,
            Stage::Accepted => Delivery::Accepted,
            Stage::Unconfirmed => Delivery::Unconfirmed,
            Stage::Rejected => Delivery::Rejected,
            Stage::Waiting if self.may_have_arrived => Delivery::Unconfirmed,
            Stage::Waiting => {
                let mut moving = false;
                for file in &self.request.message.attachments {
                    match held(file) {
                        Held::Ready(_) => {}
                        Held::Moving => moving = true,
                        Held::Failed(_) => return Delivery::UploadFailed,
                    }
                }
                if moving {
                    Delivery::Uploading
                } else {
                    Delivery::Waiting
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct Withdrawn {
    pub draft: Draft,
    pub fresh_context: bool,
}

pub struct Pending<'a> {
    pub item: &'a Item,
    pub attachments: &'a [Attachment],
    pub delivery: Delivery,
    pub failure: Option<&'a RpcError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claimed {
    pub local: String,
    pub stored: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Echo {
    pub(crate) claimed: Vec<Claimed>,
    pub(crate) freed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Outbox {
    pending: Vec<Submission>,
    active: Option<ClientMsgId>,
    own: BTreeSet<u64>,
}

fn changed(item: &Item) -> ThreadChange {
    ThreadChange {
        items: vec![item.item_id.clone()],
        ..ThreadChange::default()
    }
}

impl Outbox {
    pub fn stage(
        &mut self,
        message: MessageSendParams,
        basis: Basis,
        transition: Option<s1_protocol::ops::ModelTransition>,
        original: Draft,
        at: i64,
    ) -> Result<ThreadChange, ErrorCode> {
        if self.pending.len() >= MAX_PENDING {
            return Err(ErrorCode::ServerBusy);
        }
        let key = &message.client_msg_id;
        let preview = Item {
            item_id: ItemId::from_raw(format!("local/{key}")),
            turn_id: TurnId::from_raw(format!("local/{key}")),
            status: ItemStatus::Pending,
            created_at: at,
            updated_at: at,
            body: ItemBody::UserMsg {
                text: message.text.clone(),
                client_msg_id: Some(key.clone()),
                delegated_from: None,
                moved_from: None,
                attachments: message.attachments.clone(),
                context: message.context.clone(),
                selection: transition
                    .as_ref()
                    .map(|change| Box::new(change.selection.clone())),
            },
            ordinal: None,
            phase: None,
            omits_steps: false,
        };
        let change = ThreadChange {
            list_changed: true,
            edit: Some(TimelineEdit::Outbox),
            ..changed(&preview)
        };
        self.pending.push(Submission {
            request: MessageDispatchParams {
                configuration: basis.configuration,
                transition,
                message,
            },
            change: basis.change,
            original,
            preview,
            stage: Stage::Waiting,
            failure: None,
            landed: false,
            may_have_arrived: false,
        });
        Ok(change)
    }

    pub fn initial(&mut self, message: MessageSendParams, at: i64) -> ThreadChange {
        if self
            .pending
            .iter()
            .any(|e| e.request.message.client_msg_id == message.client_msg_id)
        {
            return ThreadChange::default();
        }
        let Ok(change) = self.stage(message, Basis::default(), None, Draft::default(), at) else {
            return ThreadChange::default();
        };
        if let Some(entry) = self.pending.last_mut() {
            entry.stage = Stage::Accepted;
        }
        change
    }

    pub(crate) fn take_back(&mut self, key: &ClientMsgId) -> Option<ThreadChange> {
        let at = self
            .pending
            .iter()
            .position(|e| e.stage == Stage::Accepted && e.request.message.client_msg_id == *key)?;
        let entry = self.pending.remove(at);
        Some(ThreadChange {
            list_changed: true,
            edit: Some(TimelineEdit::Outbox),
            ..changed(&entry.preview)
        })
    }

    pub fn ids(&self) -> impl Iterator<Item = &ItemId> {
        self.pending.iter().map(|e| &e.preview.item_id)
    }

    pub fn attachments(&self) -> impl Iterator<Item = &Attachment> {
        self.pending.iter().flat_map(Submission::attachments)
    }

    pub fn unsent(&self) -> impl Iterator<Item = &Draft> {
        self.pending
            .iter()
            .filter(|entry| entry.stage != Stage::Accepted)
            .map(|entry| &entry.original)
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn has_unsent(&self) -> bool {
        self.unsent().next().is_some()
    }

    pub fn holding(&self, file: &str) -> Vec<ItemId> {
        self.pending
            .iter()
            .filter(|entry| entry.attachments().iter().any(|item| item.id == file))
            .map(|entry| entry.preview.item_id.clone())
            .collect()
    }

    pub fn item(&self, id: &ItemId, held: impl Fn(&Attachment) -> Held) -> Option<Pending<'_>> {
        self.pending
            .iter()
            .find(|e| e.preview.item_id == *id)
            .map(|entry| Pending {
                item: &entry.preview,
                attachments: entry.attachments(),
                delivery: entry.delivery(held),
                failure: entry.failure.as_ref(),
            })
    }

    pub fn begin(
        &mut self,
        held: impl Fn(&Attachment) -> Held,
    ) -> Option<(MessageDispatchParams, ThreadChange)> {
        if self.active.is_some() {
            return None;
        }
        let entry = self
            .pending
            .iter_mut()
            .find(|e| e.stage != Stage::Accepted)?;
        if entry.stage != Stage::Waiting {
            return None;
        }
        let stored = entry
            .request
            .message
            .attachments
            .iter()
            .map(|file| match held(file) {
                Held::Ready(stored) => Some(stored),
                Held::Moving | Held::Failed(_) => None,
            })
            .collect::<Option<Vec<_>>>()?;
        entry.request.message.replace_attachments(stored);
        entry.stage = Stage::Sending;
        self.active = Some(entry.request.message.client_msg_id.clone());
        Some((entry.request.clone(), changed(&entry.preview)))
    }

    pub fn settle(
        &mut self,
        key: &ClientMsgId,
        result: Result<(), &RpcError>,
    ) -> Option<ThreadChange> {
        self.active.take_if(|active| active == key)?;
        let entry = self
            .pending
            .iter_mut()
            .find(|e| e.request.message.client_msg_id == *key)?;
        match result {
            Ok(()) => entry.stage = Stage::Accepted,
            Err(error) if error.settles(entry.may_have_arrived) => {
                entry.may_have_arrived = false;
                entry.stage = Stage::Rejected;
                entry.failure = Some(error.clone());
            }
            Err(_) => entry.lost(),
        }
        Some(changed(&entry.preview))
    }

    pub(crate) fn configured(&mut self, change: u64, configuration: u64) {
        self.own.insert(configuration);
        for entry in self.pending.iter_mut().filter(|entry| entry.is_ours()) {
            let seen = &mut entry.request.configuration;
            if entry.change >= change {
                *seen = configuration.min(*seen);
            }
            while self.own.contains(&(*seen + 1)) {
                *seen += 1;
            }
        }
    }

    pub(crate) fn settings_settled(&mut self) {
        self.own.clear();
    }

    pub(crate) fn keep_back(&mut self, failed: u64) -> ThreadChange {
        let mut change = ThreadChange::default();
        for entry in &mut self.pending {
            if entry.stage == Stage::Waiting && entry.is_ours() && entry.change >= failed {
                let reason = RpcError::new(ErrorCode::ThreadChanged).with("reason", "settings");
                entry.failure = Some(reason);
                entry.stage = Stage::Rejected;
                change.items.push(entry.preview.item_id.clone());
            }
        }
        change
    }

    pub fn requeue(&mut self, key: &ClientMsgId) -> ThreadChange {
        self.pending
            .iter_mut()
            .find(|e| e.request.message.client_msg_id == *key && e.stage == Stage::Rejected)
            .map(Submission::again)
            .unwrap_or_default()
    }

    pub(crate) fn suspend(&mut self) {
        self.settings_settled();
        if let Some(key) = self.active.take()
            && let Some(entry) = self
                .pending
                .iter_mut()
                .find(|e| e.request.message.client_msg_id == key)
        {
            entry.lost();
        }
    }

    pub fn resume(&mut self) -> ThreadChange {
        let mut change = ThreadChange::default();
        for entry in &mut self.pending {
            if entry.stage == Stage::Unconfirmed {
                entry.stage = Stage::Waiting;
                change.items.push(entry.preview.item_id.clone());
            }
        }
        change
    }

    pub(crate) fn retry(&mut self, id: &ItemId, basis: Option<Basis>) -> Option<ThreadChange> {
        let entry = self.pending.iter_mut().find(|e| e.preview.item_id == *id)?;
        if let Some(basis) = basis.filter(|_| entry.is_ours()) {
            entry.request.configuration = basis.configuration;
            entry.change = basis.change;
        }
        match entry.stage {
            Stage::Waiting => Some(changed(&entry.preview)),
            Stage::Unconfirmed => {
                entry.stage = Stage::Waiting;
                Some(changed(&entry.preview))
            }
            Stage::Rejected => Some(entry.again()),
            Stage::Sending | Stage::Accepted => None,
        }
    }

    pub fn withdraw(&mut self, id: &ItemId) -> Option<Withdrawn> {
        let i = self
            .pending
            .iter()
            .position(|e| e.preview.item_id == *id && e.is_ours())?;
        let entry = self.pending.remove(i);
        Some(Withdrawn {
            draft: entry.original,
            fresh_context: entry.request.message.fresh_context,
        })
    }

    pub(crate) fn reconcile(&mut self, item: &Item) -> Option<Echo> {
        let ItemBody::UserMsg {
            client_msg_id: Some(id),
            attachments,
            ..
        } = &item.body
        else {
            return None;
        };
        let at = self
            .pending
            .iter()
            .position(|e| e.request.message.client_msg_id == *id)?;
        let entry = self.pending.remove(at);
        self.active.take_if(|active| active == id);
        let sent = entry.attachments();
        let claimed = if sent.len() == attachments.len() {
            sent.iter()
                .zip(attachments)
                .filter(|(local, stored)| {
                    local.id != stored.id
                        && local.name == stored.name
                        && local.size_bytes == stored.size_bytes
                })
                .map(|(local, stored)| Claimed {
                    local: local.id.clone(),
                    stored: stored.id.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        Some(Echo {
            claimed,
            freed: entry.stage != Stage::Accepted,
        })
    }

    pub fn expect_snapshot(&mut self) {
        for entry in &mut self.pending {
            entry.landed = entry.stage == Stage::Accepted;
        }
    }

    pub(crate) fn drop_landed(&mut self) {
        self.pending.retain(|entry| !entry.landed);
    }
}

pub fn draft_message(
    thread_id: ThreadId,
    client_msg_id: ClientMsgId,
    draft: &Draft,
    text: String,
) -> MessageSendParams {
    let (text, context) = draft.message(text);
    MessageSendParams {
        thread_id,
        client_msg_id,
        context,
        text,
        attachments: draft.attachments().to_vec(),
        follow_up: None,
        title_seed: None,
        fresh_context: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upload::Fault;
    use s1_protocol::attachment::{AttachmentKind, AttachmentRejection};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    fn ready(file: &Attachment) -> Held {
        Held::Ready(file.clone())
    }

    fn image(id: &str) -> Attachment {
        Attachment {
            kind: AttachmentKind::Image,
            id: id.into(),
            name: "shot.png".into(),
            mime_type: "image/png".into(),
            size_bytes: 8,
            source: None,
        }
    }

    fn stage_with(outbox: &mut Outbox, key: &str, files: &[&str]) {
        let mut draft = Draft::from_message("same".into(), None);
        for id in files {
            draft.add_attachment(image(id)).unwrap();
        }
        let message = draft_message("t".into(), key.into(), &draft, "same".into());
        let basis = Basis {
            configuration: 1,
            ..Basis::default()
        };
        outbox.stage(message, basis, None, draft, 0).unwrap();
    }

    fn stage(outbox: &mut Outbox, key: &str) {
        stage_with(outbox, key, &[]);
    }

    fn delivery(outbox: &Outbox, key: &str, held: impl Fn(&Attachment) -> Held) -> Delivery {
        let id = format!("local/{key}");
        outbox.item(&id.as_str().into(), held).unwrap().delivery
    }

    fn fail(code: ErrorCode) -> RpcError {
        RpcError::new(code)
    }

    #[test]
    fn an_echo_outranks_a_missing_receipt_and_never_matches_by_text() {
        let mut outbox = Outbox::default();
        stage(&mut outbox, "1");
        stage(&mut outbox, "2");
        let (one, _) = outbox.begin(ready).unwrap();
        let echo = outbox.pending[0].preview.clone();
        assert!(outbox.reconcile(&echo).unwrap().freed);
        assert_eq!(outbox.ids().count(), 1);
        let (two, _) = outbox.begin(ready).unwrap();
        assert_eq!(two.message.client_msg_id.as_str(), "2");
        let lost = fail(ErrorCode::Disconnected);
        let late = outbox.settle(&one.message.client_msg_id, Err(&lost));
        assert!(late.is_none());
        assert_eq!(delivery(&outbox, "2", ready), Delivery::Sending);
        assert!(outbox.settle(&two.message.client_msg_id, Ok(())).is_some());
        assert!(outbox.reconcile(&echo).is_none());
        let second = outbox.pending[0].preview.clone();
        assert!(!outbox.reconcile(&second).unwrap().freed);
        assert_eq!(outbox.ids().count(), 0);
    }

    #[test]
    fn ambiguous_delivery_blocks_followups_and_preserves_identity() {
        let mut outbox = Outbox::default();
        stage(&mut outbox, "first");
        stage(&mut outbox, "second");
        let (first, _) = outbox.begin(ready).unwrap();
        let lost = fail(ErrorCode::Disconnected);
        outbox.settle(&first.message.client_msg_id, Err(&lost));
        assert!(outbox.begin(ready).is_none());
        assert!(outbox.withdraw(&"local/first".into()).is_none());
        assert!(outbox.retry(&"local/first".into(), None).is_some());
        assert_eq!(outbox.begin(ready).unwrap().0, first);
        outbox.suspend();
        assert_eq!(delivery(&outbox, "first", ready), Delivery::Unconfirmed);
        assert_eq!(outbox.resume().items, ["local/first".into()]);
        assert!(outbox.resume().is_empty());
        assert_eq!(outbox.begin(ready).unwrap().0, first);
        let second = outbox.withdraw(&"local/second".into()).unwrap();
        assert_eq!((second.draft.text(), second.fresh_context), ("same", false));
    }

    #[test]
    fn a_message_that_may_have_arrived_is_not_given_back_before_the_host_answers() {
        let mut outbox = Outbox::default();
        stage(&mut outbox, "1");
        let id: ItemId = "local/1".into();
        let answer = |outbox: &mut Outbox, code| {
            let (sent, _) = outbox.begin(ready).unwrap();
            outbox.settle(&sent.message.client_msg_id, Err(&fail(code)));
            (
                delivery(outbox, "1", ready),
                outbox.clone().withdraw(&id).is_some(),
            )
        };
        assert_eq!(
            answer(&mut outbox, ErrorCode::ServerBusy),
            (Delivery::Rejected, true)
        );
        outbox.retry(&id, None).unwrap();
        assert_eq!(
            answer(&mut outbox, ErrorCode::Disconnected),
            (Delivery::Unconfirmed, false)
        );
        outbox.retry(&id, None).unwrap();
        assert_eq!(delivery(&outbox, "1", ready), Delivery::Unconfirmed);
        assert!(outbox.withdraw(&id).is_none());
        assert_eq!(
            answer(&mut outbox, ErrorCode::ServerBusy),
            (Delivery::Unconfirmed, false)
        );
        outbox.retry(&id, None).unwrap();
        assert_eq!(
            answer(&mut outbox, ErrorCode::ThreadBusy),
            (Delivery::Rejected, true)
        );
    }

    #[test]
    fn a_message_never_leaves_before_every_file_has_a_stored_copy() {
        let uploads = RefCell::new(BTreeMap::from([
            ("local-a".to_owned(), Held::Moving),
            ("local-b".to_owned(), Held::Moving),
        ]));
        let held = |file: &Attachment| uploads.borrow()[&file.id].clone();
        let mut outbox = Outbox::default();
        stage_with(&mut outbox, "1", &["local-a", "local-b"]);
        stage(&mut outbox, "2");
        assert_eq!(delivery(&outbox, "1", held), Delivery::Uploading);
        assert_eq!(delivery(&outbox, "2", held), Delivery::Waiting);
        assert!(outbox.begin(held).is_none());
        let settle = |id: &str, to: Held| {
            uploads.borrow_mut().insert(id.into(), to);
        };
        settle("local-a", Held::Ready(image("pending-a")));
        assert!(outbox.begin(held).is_none());
        let fault = Fault::Rejected(AttachmentRejection::PersistFailed);
        settle("local-b", Held::Failed(fault));
        assert_eq!(delivery(&outbox, "1", held), Delivery::UploadFailed);
        assert!(outbox.begin(held).is_none());
        assert_eq!(outbox.unsent().count(), 2);
        settle("local-b", Held::Ready(image("pending-b")));
        let (sent, _) = outbox.begin(held).unwrap();
        let ids: Vec<_> = sent
            .message
            .attachments
            .iter()
            .map(|file| file.id.as_str())
            .collect();
        assert_eq!(ids, ["pending-a", "pending-b"]);
        let lost = fail(ErrorCode::Disconnected);
        outbox.settle(&sent.message.client_msg_id, Err(&lost));
        assert!(outbox.retry(&"local/1".into(), None).is_some());
        settle("local-a", Held::Ready(image("pending-c")));
        uploads.borrow_mut().extend(
            [("pending-a", ()), ("pending-b", ())]
                .map(|(id, ())| (id.to_owned(), Held::Ready(image(id)))),
        );
        assert_eq!(outbox.begin(held).unwrap().0, sent);
    }

    #[test]
    fn taking_a_message_back_returns_its_own_files_and_frees_the_next() {
        let held = |file: &Attachment| match file.id.as_str() {
            "local-a" => Held::Moving,
            _ => Held::Ready(file.clone()),
        };
        let mut outbox = Outbox::default();
        stage_with(&mut outbox, "1", &["local-a"]);
        stage_with(&mut outbox, "2", &["local-b"]);
        assert_eq!(outbox.holding("local-a"), ["local/1".into()]);
        assert!(outbox.begin(held).is_none());
        outbox.pending[0].request.message.fresh_context = true;
        let first = outbox.withdraw(&"local/1".into()).unwrap();
        assert_eq!(first.draft.attachments()[0].id, "local-a");
        assert!(first.fresh_context);
        let (second, _) = outbox.begin(held).unwrap();
        assert_eq!(second.message.client_msg_id.as_str(), "2");
        let refused = fail(ErrorCode::ServerBusy);
        outbox.settle(&second.message.client_msg_id, Err(&refused));
        let shown = outbox.item(&"local/2".into(), held).unwrap();
        assert_eq!(shown.delivery, Delivery::Rejected);
        assert_eq!(shown.failure.unwrap().code, ErrorCode::ServerBusy);
        assert!(outbox.retry(&"local/2".into(), None).is_some());
        let shown = outbox.item(&"local/2".into(), held).unwrap();
        assert!(shown.delivery == Delivery::Waiting && shown.failure.is_none());
        let (again, _) = outbox.begin(held).unwrap();
        assert_eq!(again, second);
        assert!(outbox.retry(&"local/2".into(), None).is_none());
    }

    #[test]
    fn a_message_whose_stored_file_expired_waits_for_a_new_copy_under_its_own_identity() {
        let copy = RefCell::new("pending-old");
        let held = |_: &Attachment| Held::Ready(image(&copy.borrow()));
        let mut outbox = Outbox::default();
        let mut drafts = crate::draft::DraftStore::default();
        drafts.edit("t".into(), |draft| {
            draft.set_text("See".into());
            draft.add_attachment(image("local-a")).unwrap();
        });
        drafts.edit_attachments("t".into(), &[("local-a".into(), 3)], &[]);
        let draft = drafts.get("t").unwrap().clone();
        let message = draft_message("t".into(), "1".into(), &draft, draft.text().into());
        assert_eq!(
            message.context.as_ref().unwrap().records[0].attachment_id(),
            Some("local-a")
        );
        outbox
            .stage(message, Basis::default(), None, draft, 0)
            .unwrap();
        let (first, _) = outbox.begin(held).unwrap();
        assert_eq!(
            first.message.context.as_ref().unwrap().records[0].attachment_id(),
            Some("pending-old")
        );
        let key = &first.message.client_msg_id;
        assert!(outbox.requeue(key).is_empty());
        let gone = fail(ErrorCode::AttachmentRejected);
        outbox.settle(key, Err(&gone));
        assert!(!outbox.requeue(key).is_empty());
        let moving = |_: &Attachment| Held::Moving;
        assert_eq!(delivery(&outbox, "1", moving), Delivery::Uploading);
        assert!(outbox.begin(moving).is_none());
        *copy.borrow_mut() = "pending-new";
        let (second, _) = outbox.begin(held).unwrap();
        assert_eq!(second.message.client_msg_id, *key);
        assert_eq!(second.message.attachments[0].id, "pending-new");
        assert_eq!(
            second.message.context.unwrap().records[0].attachment_id(),
            Some("pending-new")
        );
        assert_eq!(first.message.text, second.message.text);
    }

    #[test]
    fn the_echo_names_the_stored_copy_of_each_local_file() {
        let mut outbox = Outbox::default();
        stage_with(&mut outbox, "1", &["local-a", "local-b"]);
        let mut echo = outbox.pending[0].preview.clone();
        let ItemBody::UserMsg { attachments, .. } = &mut echo.body else {
            unreachable!()
        };
        attachments[0].id = "thr_1-a".into();
        attachments[1].id = "thr_1-b".into();
        attachments[1].size_bytes = 9;
        let echo = outbox.reconcile(&echo).unwrap();
        assert_eq!(
            echo.claimed,
            [Claimed {
                local: "local-a".into(),
                stored: "thr_1-a".into()
            }]
        );
    }

    #[test]
    fn a_snapshot_replaces_messages_accepted_before_it_was_requested() {
        let mut outbox = Outbox::default();
        stage(&mut outbox, "old");
        let (old, _) = outbox.begin(ready).unwrap();
        outbox.settle(&old.message.client_msg_id, Ok(()));
        stage(&mut outbox, "new");
        outbox.expect_snapshot();
        let (new, _) = outbox.begin(ready).unwrap();
        outbox.settle(&new.message.client_msg_id, Ok(()));
        outbox.drop_landed();
        let left: Vec<_> = outbox.ids().map(ToString::to_string).collect();
        assert_eq!(left, ["local/new"]);
    }
}
