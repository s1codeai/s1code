use super::*;
use s1_protocol::item::SecretField;
use s1_protocol::ops::SecretReply;

impl Runtime {
    pub(super) fn show(&mut self, body: ItemBody) -> Result<(), RpcError> {
        let Some(turn) = self.turn.clone() else {
            return Err(RpcError::new(ErrorCode::AgentStopped));
        };
        self.end_stream();
        let item = Item::new(turn, ItemStatus::Completed, body, now_ms());
        self.publish_message(item);
        Ok(())
    }

    pub(super) fn open_secret(&mut self, item_id: ItemId, body: ItemBody) -> Result<(), RpcError> {
        let settled = self
            .shared
            .mcp
            .secrets
            .status(&item_id)
            .is_some_and(|status| status != SecretStatus::Pending);
        if settled || self.secret_cards.contains_key(&item_id) {
            return Ok(());
        }
        let Some(turn) = self.turn.clone() else {
            return Err(RpcError::new(ErrorCode::AgentStopped));
        };
        self.end_stream();
        let at = now_ms();
        let item = Item {
            item_id: item_id.clone(),
            turn_id: turn,
            status: ItemStatus::Pending,
            body,
            created_at: at,
            updated_at: at,
            ordinal: None,
            phase: None,
            omits_steps: false,
        };
        self.emit(ThreadEvent::for_item(item.clone()));
        self.asks_changed();
        self.secret_cards.insert(item_id, item);
        self.set_status(ThreadStatus::WaitingApproval);
        Ok(())
    }

    pub(super) fn answer_secret(
        &mut self,
        item_id: &ItemId,
        answer: SecretReply,
    ) -> Result<(), RpcError> {
        let Some(item) = self.secret_cards.get(item_id) else {
            return Err(match self.shared.mcp.secrets.status(item_id) {
                Some(SecretStatus::Saved | SecretStatus::Declined) => {
                    RpcError::new(ErrorCode::AlreadyResolved)
                }
                Some(SecretStatus::Cancelled) => RpcError::new(ErrorCode::AgentStopped),
                Some(SecretStatus::Pending) | None => {
                    RpcError::not_found("secret_request", item_id)
                }
            });
        };
        let ItemBody::SecretRequest { fields, .. } = &item.body else {
            return Err(RpcError::not_found("secret_request", item_id));
        };
        let status = match answer {
            SecretReply::Decline => SecretStatus::Declined,
            SecretReply::Save { secret, values } => {
                let entries = answer_values(fields.as_deref(), secret, values)
                    .ok_or_else(|| RpcError::invalid_params("fields_mismatch"))?;
                let borrowed: Vec<(Option<&str>, &str)> = entries
                    .iter()
                    .map(|(field, value)| (field.as_deref(), value.as_str()))
                    .collect();
                self.shared
                    .mcp
                    .secrets
                    .save(&self.thread_id, item_id, &borrowed);
                SecretStatus::Saved
            }
        };
        self.settle_secret(item_id, status);
        Ok(())
    }

    pub(super) fn settle_secret(&mut self, item_id: &ItemId, status: SecretStatus) {
        let Some(mut item) = self.secret_cards.remove(item_id) else {
            return;
        };
        if let ItemBody::SecretRequest { secret_status, .. } = &mut item.body {
            *secret_status = status;
        }
        item.status = match status {
            SecretStatus::Pending => ItemStatus::Pending,
            SecretStatus::Saved | SecretStatus::Declined => ItemStatus::Completed,
            SecretStatus::Cancelled => ItemStatus::Cancelled,
        };
        item.updated_at = now_ms();
        if let Some(seq) = self.emit(ThreadEvent::for_item(item))
            && let Err(err) = self
                .store()
                .compact_item_events(&self.thread_id, item_id, seq)
        {
            tracing::error!(thread = %self.thread_id, "item compaction failed: {err}");
        }
        self.asks_changed();
        self.shared.mcp.secrets.settle(item_id, status);
        self.settle_status();
    }

    pub(super) fn cancel_secrets(&mut self) {
        let pending: Vec<ItemId> = self.secret_cards.keys().cloned().collect();
        for item_id in pending {
            self.settle_secret(&item_id, SecretStatus::Cancelled);
        }
    }
}

type Answered = Vec<(Option<String>, String)>;

fn answer_values(
    fields: Option<&[SecretField]>,
    secret: Option<String>,
    values: Option<BTreeMap<String, String>>,
) -> Option<Answered> {
    fn filled(value: &str) -> Option<&str> {
        Some(value.trim()).filter(|value| !value.is_empty())
    }
    let Some(fields) = fields else {
        let secret = secret.filter(|_| values.is_none())?;
        return Some(vec![(None, filled(&secret)?.to_owned())]);
    };
    let values = values.filter(|_| secret.is_none())?;
    let mut entries = Vec::new();
    for field in fields {
        match values.get(&field.name) {
            Some(value) => entries.push((Some(field.name.clone()), filled(value)?.to_owned())),
            None if field.optional == Some(true) => {}
            None => return None,
        }
    }
    (!entries.is_empty() && entries.len() == values.len()).then_some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, optional: bool) -> SecretField {
        SecretField {
            name: name.into(),
            label: name.into(),
            placeholder: None,
            secret: None,
            optional: optional.then_some(true),
        }
    }

    #[test]
    fn answers_must_cover_every_required_field_and_no_unknown_one() {
        let one = |secret: &str| answer_values(None, Some(secret.into()), None);
        assert_eq!(one(" token "), Some(vec![(None, "token".into())]));
        assert_eq!(one("  "), None);
        let fields = [field("email", false), field("otp", true)];
        let values = |pairs: &[(&str, &str)]| {
            Some(
                pairs
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
            )
        };
        assert_eq!(
            answer_values(Some(&fields), None, values(&[("email", "a@b.c")])),
            Some(vec![(Some("email".into()), "a@b.c".into())])
        );
        assert_eq!(
            answer_values(Some(&fields), None, values(&[("otp", "1")])),
            None
        );
        assert_eq!(
            answer_values(
                Some(&fields),
                None,
                values(&[("email", "a@b.c"), ("other", "x")])
            ),
            None
        );
        assert_eq!(answer_values(Some(&fields), Some("x".into()), None), None);
        assert_eq!(answer_values(None, None, values(&[("email", "x")])), None);
    }
}
