use s1_protocol::ErrorCode;
use s1_protocol::model::ProjectSummary;
use s1_protocol::ops::{EditReceipt, ProjectUpdateParams};
use s1_protocol::settings::{Settings, SettingsUpdateParams};

pub(crate) trait Patch<T>: Clone {
    fn on(&self, value: &T) -> Option<T>;
}

impl Patch<Settings> for SettingsUpdateParams {
    fn on(&self, value: &Settings) -> Option<Settings> {
        let mut next = value.clone();
        next.apply(self.clone()).is_ok().then_some(next)
    }
}

impl Patch<ProjectSummary> for ProjectUpdateParams {
    fn on(&self, value: &ProjectSummary) -> Option<ProjectSummary> {
        let mut value = value.clone();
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
        Some(value)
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

    pub(crate) fn confirmed(&self) -> &T {
        &self.confirmed
    }

    pub(crate) fn shown(&self) -> &T {
        self.preview.as_deref().unwrap_or(&self.confirmed)
    }

    pub(crate) fn begin(&mut self, ticket: u64, patch: &P) -> Result<bool, ErrorCode> {
        if self.pending.len() >= 32 {
            return Err(ErrorCode::ServerBusy);
        }
        let Some(next) = patch.on(self.shown()).filter(|next| next != self.shown()) else {
            return Ok(false);
        };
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

    pub(crate) fn onto(mut self, fresh: Self) -> Self {
        self.pending.retain(|edit| edit.until.is_none());
        for edit in &mut self.pending {
            edit.started = fresh.seq;
        }
        self.received(fresh.seq, fresh.confirmed);
        self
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
                next = edit.patch.on(&next).unwrap_or(next);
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
            other.apply(favorite(true)).unwrap();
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
        applied.apply(favorite(true)).unwrap();
        state.begin(1, &favorite(true)).unwrap();
        assert!(!state.finish(1, Some(SettingsReceipt::Legacy(Box::new(applied)))));
        assert!(starred(&state));
        state.begin(2, &favorite(false)).unwrap();
        let mut other = Settings {
            ghq_clone_layout: true,
            ..Settings::default()
        };
        other.apply(favorite(true)).unwrap();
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
        old.apply(favorite(true)).unwrap();
        state.received(2, old);
        assert!(!starred(&state));
        state.received(3, Settings::default());
        assert!(!state.finish(1, Some(SettingsReceipt::Applied { applied_seq: 2 })));
        assert!(!starred(&state));
    }

    #[test]
    fn every_setting_shows_at_once_and_returns_when_it_is_refused() {
        let confirmed: Settings = serde_json::from_value(json!({
            "browser": {"profiles": [{"id": "work", "name": "Work"}], "source": "automatic"},
            "provider_instances": {
                "codex-work": {"driver": "codex", "display_name": "Work"},
                "claude": {"driver": "claude", "environment": {"KEY": "old"}}
            },
            "worktrees_directory": "/old"
        }))
        .unwrap();
        let provider = |patch: serde_json::Value| {
            json!({"provider_instance_mutation": {
                "operation": "patch", "instance_id": "codex-work", "driver": "codex", "patch": patch
            }})
        };
        for (patch, field, shown) in [
            (
                json!({"browser": {"kind": "zoom", "zoom": 125}}),
                "/browser/zoom",
                json!(125),
            ),
            (
                json!({"browser": {"kind": "remove_profile", "id": "work"}}),
                "/browser/profiles",
                json!(null),
            ),
            (
                json!({"environment_name": " Studio "}),
                "/environment_name",
                json!("Studio"),
            ),
            (
                json!({"usage_price_overrides": {" fast ": {"input": 1, "output": 2}}}),
                "/usage_price_overrides/fast/input",
                json!(1),
            ),
            (
                provider(json!({"enabled": false})),
                "/provider_instances/codex-work/enabled",
                json!(false),
            ),
            (
                provider(json!({"config": {"binary_path": " /opt/codex "}})),
                "/provider_instances/codex-work/config/binary_path",
                json!("/opt/codex"),
            ),
            (
                json!({"provider_instance_mutation": {"operation": "patch", "instance_id": "claude",
                    "driver": "claude", "patch": {"environment": {"KEY": "new"}}}}),
                "/provider_instances/claude/environment/KEY",
                json!("new"),
            ),
            (
                json!({"provider_instance_mutation": {"operation": "patch", "instance_id": "codex",
                    "driver": "codex", "patch": {"enabled": false}}}),
                "/provider_instances/codex/enabled",
                json!(false),
            ),
            (
                json!({"provider_instance_mutation": {"operation": "remove", "instance_id": "codex-work"}}),
                "/provider_instances/codex-work",
                json!(null),
            ),
            (
                json!({"add_project_base_directory": " ~/code "}),
                "/add_project_base_directory",
                json!("~/code"),
            ),
            (
                json!({"branch_naming": {"mode": "custom", "prefix": " me "}}),
                "/branch_name_prefix",
                json!("me"),
            ),
            (
                json!({"worktrees_directory": "/new"}),
                "/worktrees_directory",
                json!("/new"),
            ),
            (
                json!({"worktree_cleanup": {"auto": false, "cache_after_days": 3}}),
                "/worktree_cleanup/cache_after_days",
                json!(3),
            ),
        ] {
            let patch: SettingsUpdateParams = serde_json::from_value(patch).unwrap();
            let mut state = Preferences::new(confirmed.clone(), 1);
            let read = |state: &Preferences| {
                let value = serde_json::to_value(state.shown()).unwrap();
                value.pointer(field).cloned().unwrap_or_default()
            };
            let before = read(&state);
            assert_ne!(before, shown, "{field}");
            assert!(state.begin(1, &patch).unwrap(), "{field}");
            assert_eq!(read(&state), shown, "{field}");
            assert!(state.finish(1, None), "{field}");
            assert_eq!(read(&state), before, "{field}");
        }
    }

    #[test]
    fn a_setting_the_host_would_refuse_is_not_shown_first() {
        for patch in [
            json!({"browser": {"kind": "zoom", "zoom": 7}}),
            json!({"browser": {"kind": "add_profile", "name": "Work"}}),
            json!({"environment_name": "n".repeat(65)}),
            json!({"add_project_base_directory": "a\0b"}),
            json!({"worktree_cleanup": {"cache_after_days": 0}}),
            json!({"provider_instance_mutation": {"operation": "remove", "instance_id": "nobody"}}),
        ] {
            let patch: SettingsUpdateParams = serde_json::from_value(patch).unwrap();
            let mut state = Preferences::default();
            assert_eq!(state.begin(1, &patch), Ok(false));
            assert_eq!(state.shown(), &Settings::default());
        }
    }

    #[test]
    fn two_quick_cleanup_edits_keep_each_other() {
        let mut state = Preferences::default();
        let edit = |rules| SettingsUpdateParams {
            worktree_cleanup: Some(rules),
            ..Default::default()
        };
        let mut rules = state.shown().worktree_cleanup.clone();
        rules.auto = false;
        state.begin(1, &edit(rules)).unwrap();
        let mut rules = state.shown().worktree_cleanup.clone();
        rules.storage_budget_gb = Some(40);
        state.begin(2, &edit(rules)).unwrap();
        let shown = &state.shown().worktree_cleanup;
        assert_eq!((shown.auto, shown.storage_budget_gb), (false, Some(40)));
    }

    #[test]
    fn an_edit_on_its_way_survives_a_fresh_copy_and_an_accepted_one_does_not_outlive_it() {
        let mut state = Preferences::new(Settings::default(), 8);
        state.begin(1, &favorite(true)).unwrap();
        state.finish(1, Some(SettingsReceipt::Applied { applied_seq: 9 }));
        let naming = SettingsUpdateParams {
            ghq_clone_layout: Some(true),
            ..Default::default()
        };
        state.begin(2, &naming).unwrap();
        let mut state = state.onto(Preferences::new(Settings::default(), 2));
        assert!(!starred(&state));
        assert!(state.shown().ghq_clone_layout);
        state.finish(2, Some(SettingsReceipt::Applied { applied_seq: 3 }));
        let kept = Settings {
            ghq_clone_layout: true,
            ..Settings::default()
        };
        assert!(!state.received(3, kept));
        assert!(state.pending.is_empty());
    }
}
