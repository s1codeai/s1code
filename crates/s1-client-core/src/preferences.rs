use s1_protocol::ErrorCode;
use s1_protocol::model::ProjectSummary;
use s1_protocol::ops::{EditReceipt, ProjectUpdateParams};
use s1_protocol::settings::{Settings, SettingsUpdateParams};

pub(crate) trait Patch<T>: Clone {
    fn apply(&self, value: &mut T);
}

impl Patch<Settings> for SettingsUpdateParams {
    fn apply(&self, value: &mut Settings) {
        value.apply_preferences(self.clone());
    }
}

impl Patch<ProjectSummary> for ProjectUpdateParams {
    fn apply(&self, value: &mut ProjectSummary) {
        if let Some(name) = &self.name {
            value.name = name.trim().to_owned();
        }
        if let Some(agent) = &self.default_agent_id {
            value.default_agent_id = (!agent.is_empty()).then(|| agent.clone());
        }
        if let Some(path) = &self.worktree_sparse_patterns_path {
            value.worktree_sparse_patterns_path.clone_from(path);
        }
        if let Some(folders) = &self.tracked_folders {
            value.tracked_folders.clone_from(folders);
        }
    }
}

#[derive(Clone, Debug)]
struct Pending<P> {
    ticket: u64,
    patch: P,
    started: u64,
    until: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Preview<T, P> {
    confirmed: T,
    seq: u64,
    pending: Vec<Pending<P>>,
    preview: Option<Box<T>>,
}

pub(crate) type Preferences = Preview<Settings, SettingsUpdateParams>;
pub(crate) type ProjectPreferences = Preview<ProjectSummary, ProjectUpdateParams>;

impl<T: Clone + PartialEq, P: Patch<T>> Preview<T, P> {
    pub(crate) fn new(confirmed: T, seq: u64) -> Self {
        Self {
            confirmed,
            seq,
            pending: Vec::new(),
            preview: None,
        }
    }

    pub(crate) fn shown(&self) -> &T {
        self.preview.as_deref().unwrap_or(&self.confirmed)
    }

    pub(crate) fn begin(&mut self, ticket: u64, patch: &P) -> Result<bool, ErrorCode> {
        if self.pending.len() >= 32 {
            return Err(ErrorCode::ServerBusy);
        }
        let mut next = self.shown().clone();
        patch.apply(&mut next);
        if &next == self.shown() {
            return Ok(false);
        }
        self.pending.push(Pending {
            ticket,
            patch: patch.clone(),
            started: self.seq,
            until: None,
        });
        self.preview = Some(Box::new(next));
        Ok(true)
    }

    pub(crate) fn abandon(&mut self) {
        self.pending.clear();
        self.preview = None;
    }

    pub(crate) fn received(&mut self, seq: u64, value: T) -> bool {
        self.seq = seq;
        let previous = std::mem::replace(&mut self.confirmed, value);
        self.rebuild(Some(previous))
    }

    pub(crate) fn finish(&mut self, ticket: u64, receipt: Option<EditReceipt<T>>) -> bool {
        let Some(index) = self.pending.iter().position(|edit| edit.ticket == ticket) else {
            return false;
        };
        match receipt {
            Some(EditReceipt::Applied { applied_seq: seq }) => {
                self.pending[index].until = Some(seq);
                if seq > self.seq {
                    return false;
                }
            }
            Some(EditReceipt::Legacy(snapshot)) => {
                if self.pending[index].started == self.seq {
                    self.confirmed = *snapshot;
                }
                self.pending.drain(..=index);
            }
            None => {
                self.pending.remove(index);
            }
        }
        self.rebuild(None)
    }

    fn rebuild(&mut self, previous: Option<T>) -> bool {
        if let Some(index) = self
            .pending
            .iter()
            .rposition(|edit| edit.until.is_some_and(|seq| seq <= self.seq))
        {
            self.pending.drain(..=index);
        }
        let before = self.preview.take().map(|shown| *shown).or(previous);
        if !self.pending.is_empty() {
            let mut next = self.confirmed.clone();
            for edit in &self.pending {
                edit.patch.apply(&mut next);
            }
            self.preview = Some(Box::new(next));
        }
        before.as_ref() != Some(self.shown())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::ops::SettingsReceipt;
    use serde_json::json;

    fn favorite(favorite: bool) -> SettingsUpdateParams {
        serde_json::from_value(json!({"agent_model_patch": {
            "agent_id": "codex", "model_favorite": {"model_id":"fast","favorite":favorite}
        }}))
        .unwrap()
    }

    fn starred(state: &Preferences) -> bool {
        state.shown().agent_or_default("codex").favorite_models == ["fast"]
    }

    #[test]
    fn before_or_after_the_event_only_the_matching_receipt_can_retire_a_preference() {
        for early in [true, false] {
            let mut state = Preferences::default();
            state.begin(1, &favorite(true)).unwrap();
            assert!(starred(&state));
            let reply = || Some(SettingsReceipt::Applied { applied_seq: 2 });
            if early {
                assert!(!state.finish(1, reply()));
            }
            let mut other = Settings {
                ghq_clone_layout: true,
                ..Settings::default()
            };
            assert!(state.received(1, other.clone()));
            assert!(starred(&state));
            assert!(state.shown().ghq_clone_layout);
            other.apply_preferences(favorite(true));
            assert!(!state.received(2, other));
            if !early {
                assert!(!state.finish(1, reply()));
            }
            assert!(state.pending.is_empty());
            assert!(starred(&state));
            assert!(state.received(3, Settings::default()));
            assert!(!starred(&state));
        }
    }

    #[test]
    fn an_older_host_can_reply_in_full_without_overwriting_a_newer_event() {
        let mut state = Preferences::default();
        let mut applied = Settings::default();
        applied.apply_preferences(favorite(true));
        state.begin(1, &favorite(true)).unwrap();
        assert!(!state.finish(1, Some(SettingsReceipt::Legacy(Box::new(applied)))));
        assert!(starred(&state));
        state.begin(2, &favorite(false)).unwrap();
        let mut other = Settings {
            ghq_clone_layout: true,
            ..Settings::default()
        };
        other.apply_preferences(favorite(true));
        state.received(2, other);
        state.finish(2, Some(SettingsReceipt::Legacy(Box::default())));
        assert!(state.shown().ghq_clone_layout);
        assert!(starred(&state));
    }

    #[test]
    fn rapid_previews_survive_reversed_receipts_and_a_refusal_only_reverts_its_own_edit() {
        let mut state = Preferences::default();
        state.begin(1, &favorite(true)).unwrap();
        state.begin(2, &favorite(false)).unwrap();
        assert!(!starred(&state));
        state.finish(2, None);
        assert!(starred(&state));
        state.begin(3, &favorite(false)).unwrap();
        state.finish(3, Some(SettingsReceipt::Applied { applied_seq: 3 }));
        let mut old = Settings::default();
        old.apply_preferences(favorite(true));
        state.received(2, old);
        assert!(!starred(&state));
        state.received(3, Settings::default());
        assert!(!state.finish(1, Some(SettingsReceipt::Applied { applied_seq: 2 })));
        assert!(!starred(&state));
    }
}
