use std::collections::BTreeSet;

use s1_protocol::event::{EnvEvent, PermissionOutcome, ThreadEvent};
use s1_protocol::ids::{ItemId, RequestId, ThreadId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::model::{AgentInfo, ProjectSummary};
use s1_protocol::ops::EnvSnapshot;
use s1_protocol::permission::Decision;
use s1_protocol::rpc::ServerMessage;

use crate::change::FrameChange;
use crate::env::EnvState;
use crate::fixture::{self, AGENTS, Fixture, FixtureError, FixtureFrame};
use crate::store::ClientStore;
use crate::thread::ThreadState;

const BOOKMARKS: &[(&str, &str)] = &[
    ("delegate-running", "delegate"),
    ("delegate-done", "delegate"),
    ("inbox-pending", "inbox"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayDecisionError {
    NotPending,
    ReadOnly,
    EarlierDecision,
    Mismatch(PermissionOutcome),
}

#[derive(Clone, Debug)]
pub struct Replay {
    fixture: Fixture,
    seed: EnvSnapshot,
    cursor: usize,
    store: ClientStore,
}

impl Replay {
    pub fn new(fixture: Fixture, seed: EnvSnapshot) -> Self {
        Self {
            store: ClientStore::new(seed.clone()),
            fixture,
            seed,
            cursor: 0,
        }
    }

    pub fn names() -> impl Iterator<Item = &'static str> {
        fixture::names().chain(BOOKMARKS.iter().map(|(name, _)| *name))
    }

    pub fn named(name: &str) -> Result<Option<Self>, FixtureError> {
        let source = BOOKMARKS
            .iter()
            .find_map(|(bookmark, source)| (*bookmark == name).then_some(*source))
            .unwrap_or(name);
        let Some(text) = fixture::named(source) else {
            return Ok(None);
        };
        let mut fixture = Fixture::parse(text)?;
        let mut seed = empty_seed();
        seed.agents = serde_json::from_str::<Vec<AgentInfo>>(AGENTS)
            .map_err(|source| FixtureError::Parse { line: 0, source })?;
        if name == "approval" {
            seed = approval_seed_for(&fixture, seed);
        } else {
            let mut initial_frames = 0;
            for frame in &fixture.frames {
                let ServerMessage::Event(event) = &frame.msg else {
                    break;
                };
                match event.env_event() {
                    Some(EnvEvent::ProjectUpserted { project }) => seed.projects.push(project),
                    Some(EnvEvent::ThreadUpserted { thread }) if thread.last_seq == 0 => {
                        seed.threads.push(thread);
                    }
                    _ => break,
                }
                seed.env_seq = event.seq;
                initial_frames += 1;
            }
            fixture.frames.drain(..initial_frames);
        }
        if matches!(name, "delegate-running" | "inbox-pending") {
            let mut store = ClientStore::new(seed.clone());
            let last = fixture
                .frames
                .iter()
                .position(|frame| {
                    let ServerMessage::Event(event) = &frame.msg else {
                        return false;
                    };
                    store.apply_frame(event);
                    reaches_bookmark(name, &store)
                })
                .ok_or_else(|| FixtureError::MissingBookmark(name.into()))?;
            fixture.frames.truncate(last + 1);
        }
        Ok(Some(Self::new(fixture, seed)))
    }

    pub fn approval() -> Result<Self, FixtureError> {
        Self::named("approval")?.ok_or_else(|| FixtureError::UnknownScene("approval".into()))
    }

    pub fn restart(&mut self) {
        self.cursor = 0;
        self.store = ClientStore::new(self.seed.clone());
    }

    pub fn store(&self) -> &ClientStore {
        &self.store
    }

    pub fn env(&self) -> &EnvState {
        self.store.env()
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&ThreadState> {
        self.store.thread(id)
    }

    pub fn thread_ids(&self) -> impl Iterator<Item = &ThreadId> {
        self.store.thread_ids()
    }

    pub fn find_item(&self, id: &ItemId) -> Option<(&ThreadId, &Item)> {
        self.store.find_item(id)
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn len(&self) -> usize {
        self.fixture.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fixture.frames.is_empty()
    }

    pub fn is_finished(&self) -> bool {
        self.cursor >= self.fixture.frames.len()
    }

    pub fn duration_ms(&self) -> u64 {
        self.fixture.duration_ms()
    }

    pub fn position_ms(&self) -> u64 {
        self.cursor
            .checked_sub(1)
            .and_then(|i| self.fixture.frames.get(i))
            .map_or(0, |f| f.t_ms)
    }

    pub fn next_t_ms(&self) -> Option<u64> {
        self.fixture.frames.get(self.cursor).map(|f| f.t_ms)
    }

    pub fn next_resolution(&self) -> Option<RequestId> {
        let (id, outcome, environment) =
            recorded_resolution(self.fixture.frames.get(self.cursor)?)?;
        decision_for(outcome)?;
        let pending = self
            .env()
            .permissions()
            .any(|pending| pending.request_id == id);
        let can_finish = environment
            || self.fixture.frames[self.cursor + 1..].iter().any(|frame| {
                recorded_resolution(frame).is_some_and(|(related, result, environment)| {
                    related == id && result == outcome && environment
                })
            });
        (pending && can_finish).then_some(id)
    }

    pub fn step(&mut self) -> Option<FrameChange> {
        let frame = self.fixture.frames.get(self.cursor)?;
        let t_ms = frame.t_ms;
        let mut change = match &frame.msg {
            ServerMessage::Event(event) => self.store.apply_frame(event),
            _ => FrameChange {
                frames: 1,
                ..FrameChange::default()
            },
        };
        self.cursor += 1;
        change.t_ms = t_ms;
        Some(change)
    }

    pub fn play_until(&mut self, t_ms: u64) -> FrameChange {
        let mut merged = FrameChange::default();
        while self.next_t_ms().is_some_and(|t| t <= t_ms) {
            if let Some(change) = self.step() {
                merged.merge(change);
            }
        }
        merged
    }

    pub fn play_to_end(&mut self) -> FrameChange {
        self.play_until(u64::MAX)
    }

    pub fn advance_through_resolution(
        &mut self,
        request: &RequestId,
        decision: Decision,
    ) -> Result<FrameChange, ReplayDecisionError> {
        if !self
            .env()
            .permissions()
            .any(|pending| &pending.request_id == request)
        {
            return Err(ReplayDecisionError::NotPending);
        }

        let remaining = &self.fixture.frames[self.cursor..];
        let (last, outcome) = remaining
            .iter()
            .enumerate()
            .find_map(|(index, frame)| {
                let (id, outcome, environment) = recorded_resolution(frame)?;
                (environment && &id == request).then_some((index, outcome))
            })
            .ok_or(ReplayDecisionError::ReadOnly)?;
        let recorded = decision_for(outcome).ok_or(ReplayDecisionError::ReadOnly)?;
        if decision != recorded {
            return Err(ReplayDecisionError::Mismatch(outcome));
        }
        if remaining[..last].iter().any(|frame| {
            recorded_resolution(frame)
                .is_some_and(|(id, outcome, _)| &id != request && decision_for(outcome).is_some())
        }) {
            return Err(ReplayDecisionError::EarlierDecision);
        }

        let mut merged = FrameChange::default();
        for _ in 0..=last {
            merged.merge(self.step().unwrap());
        }
        let at = self.position_ms();
        while self.next_t_ms() == Some(at) && self.next_resolution().is_none() {
            merged.merge(self.step().unwrap());
        }
        Ok(merged)
    }
}

fn recorded_resolution(frame: &FixtureFrame) -> Option<(RequestId, PermissionOutcome, bool)> {
    let ServerMessage::Event(event) = &frame.msg else {
        return None;
    };
    match event.event["type"].as_str() {
        Some("permission") => match event.thread_event()?.1 {
            ThreadEvent::Permission {
                permission,
                outcome: Some(outcome),
            } => Some((permission.request_id, outcome, false)),
            _ => None,
        },
        Some("permission_resolved") => match event.env_event()? {
            EnvEvent::PermissionResolved {
                request_id,
                outcome,
                ..
            } => Some((request_id, outcome, true)),
            _ => None,
        },
        _ => None,
    }
}

fn decision_for(outcome: PermissionOutcome) -> Option<Decision> {
    match outcome {
        PermissionOutcome::ApprovedOnce => Some(Decision::AllowOnce),
        PermissionOutcome::ApprovedSession => Some(Decision::AllowSession),
        PermissionOutcome::Denied => Some(Decision::Deny),
        PermissionOutcome::Cancelled | PermissionOutcome::Expired => None,
    }
}

fn reaches_bookmark(name: &str, store: &ClientStore) -> bool {
    if name == "delegate-running" {
        return store
            .env()
            .threads()
            .filter(|thread| thread.parent_thread_id.is_some() && store.status(thread).is_busy())
            .count()
            == 2;
    }
    let approval_threads = store
        .env()
        .permissions()
        .map(|permission| &permission.thread_id);
    let question_threads = store.thread_ids().filter(|id| {
        store.thread(id).is_some_and(|thread| {
            thread.items().any(|item| {
                item.status == ItemStatus::Pending && matches!(item.body, ItemBody::Question { .. })
            })
        })
    });
    approval_threads
        .chain(question_threads)
        .collect::<BTreeSet<_>>()
        .len()
        == 3
}

fn empty_seed() -> EnvSnapshot {
    EnvSnapshot {
        env_seq: 0,
        projects: Vec::new(),
        threads: Vec::new(),
        permissions: Vec::new(),
        agents: Vec::new(),
        settings: Default::default(),
    }
}

fn approval_seed_for(fixture: &Fixture, mut seed: EnvSnapshot) -> EnvSnapshot {
    seed.env_seq = 1;
    let project = fixture.frames.iter().find_map(|frame| {
        let ServerMessage::Event(event) = &frame.msg else {
            return None;
        };
        let EnvEvent::ThreadUpserted { thread } = event.env_event()? else {
            return None;
        };
        Some(ProjectSummary {
            project_id: thread.project_id,
            name: "sandbox".into(),
            workspace_root: "/work/sandbox".into(),
            default_agent_id: Some("fake".into()),
            created_at: 1_796_026_551_750,
            updated_at: 1_796_026_551_750,
        })
    });
    seed.projects = project.into_iter().collect();
    seed
}

pub fn approval_seed() -> EnvSnapshot {
    let seed = empty_seed();
    match fixture::named("approval").and_then(|text| Fixture::parse(text).ok()) {
        Some(fixture) => approval_seed_for(&fixture, seed),
        None => seed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approval() -> Replay {
        Replay::approval().unwrap()
    }

    #[test]
    fn bookmarks_resume_the_recorded_child_and_inbox_states() {
        for name in ["delegate-running", "inbox-pending"] {
            let mut replay = Replay::named(name).unwrap().unwrap();
            replay.play_to_end();
            assert!(reaches_bookmark(name, replay.store()));
            replay.restart();
            assert!(!reaches_bookmark(name, replay.store()));
        }

        let mut replay = Replay::named("delegate-done").unwrap().unwrap();
        replay.play_to_end();
        assert_eq!(replay.thread_ids().count(), 3);
        assert!(
            replay
                .thread_ids()
                .all(|id| replay.thread(id).unwrap().settled_status().is_some())
        );
    }

    #[test]
    fn withdrawal_does_not_pause_manual_playback() {
        let mut replay = Replay::named("withdraw").unwrap().unwrap();
        let mut saw_pending = false;
        while !replay.is_finished() {
            saw_pending |= replay.env().permissions().count() > 0;
            assert!(replay.next_resolution().is_none());
            replay.step();
        }
        assert!(saw_pending);
        assert_eq!(replay.env().permissions().count(), 0);
    }

    #[test]
    fn pending_bookmark_cannot_advance_to_a_nonexistent_decision() {
        let mut replay = Replay::named("inbox-pending").unwrap().unwrap();
        replay.play_to_end();
        let request = replay
            .env()
            .permissions()
            .next()
            .unwrap()
            .request_id
            .clone();
        assert_eq!(
            replay
                .advance_through_resolution(&request, Decision::AllowOnce)
                .unwrap_err(),
            ReplayDecisionError::ReadOnly
        );
    }

    #[test]
    fn incomplete_decision_does_not_block_playback() {
        let mut replay = approval();
        let cut = replay
            .fixture
            .frames
            .iter()
            .position(|frame| {
                recorded_resolution(frame).is_some_and(|(_, _, environment)| environment)
            })
            .unwrap();
        replay.fixture.frames.truncate(cut);
        while !replay.is_finished() {
            assert!(replay.next_resolution().is_none());
            replay.step();
        }
        let request = replay
            .env()
            .permissions()
            .next()
            .unwrap()
            .request_id
            .clone();
        assert_eq!(
            replay
                .advance_through_resolution(&request, Decision::AllowOnce)
                .unwrap_err(),
            ReplayDecisionError::ReadOnly
        );
    }

    #[test]
    fn manual_replay_requires_the_recorded_denial() {
        let mut replay = Replay::named("approvals").unwrap().unwrap();
        while !replay.is_finished() {
            let Some(request) = replay.next_resolution() else {
                replay.step();
                continue;
            };
            let cursor = replay.cursor();
            match replay.advance_through_resolution(&request, Decision::AllowOnce) {
                Ok(_) => continue,
                Err(ReplayDecisionError::Mismatch(PermissionOutcome::Denied)) => {
                    assert_eq!(replay.cursor(), cursor);
                    replay
                        .advance_through_resolution(&request, Decision::Deny)
                        .unwrap();
                    assert!(
                        !replay
                            .env()
                            .permissions()
                            .any(|pending| pending.request_id == request)
                    );
                    return;
                }
                Err(error) => panic!("unexpected manual decision {error:?}"),
            }
        }
        panic!("recording did not contain a denial");
    }

    #[test]
    fn recorded_session_approval_requires_session_decision() {
        let mut replay = approval();
        for frame in &mut replay.fixture.frames {
            if let ServerMessage::Event(event) = &mut frame.msg
                && event.event["outcome"].as_str() == Some("approved_once")
            {
                event.event["outcome"] = serde_json::json!("approved_session");
            }
        }
        let request = loop {
            if let Some(request) = replay.next_resolution() {
                break request;
            }
            replay.step().expect("recording with session approval");
        };
        let cursor = replay.cursor();
        assert_eq!(
            replay
                .advance_through_resolution(&request, Decision::AllowOnce)
                .unwrap_err(),
            ReplayDecisionError::Mismatch(PermissionOutcome::ApprovedSession)
        );
        assert_eq!(replay.cursor(), cursor);
        replay
            .advance_through_resolution(&request, Decision::AllowSession)
            .unwrap();
        assert_eq!(replay.env().permissions().count(), 0);
    }

    #[test]
    fn resolving_one_pending_request_cannot_skip_another_recorded_decision() {
        let mut replay = Replay::named("inbox").unwrap().unwrap();
        let first = loop {
            if let Some(request) = replay.next_resolution() {
                break request;
            }
            replay
                .step()
                .expect("inbox recording with an approval decision");
        };
        let other = replay
            .env()
            .permissions()
            .find(|pending| pending.request_id != first)
            .expect("second pending request")
            .request_id
            .clone();
        let cursor = replay.cursor();
        assert_eq!(
            replay
                .advance_through_resolution(&other, Decision::AllowOnce)
                .unwrap_err(),
            ReplayDecisionError::EarlierDecision
        );
        assert_eq!(replay.cursor(), cursor);
        replay
            .advance_through_resolution(&first, Decision::AllowOnce)
            .unwrap();
        assert!(
            replay
                .env()
                .permissions()
                .any(|pending| pending.request_id == other)
        );
        replay
            .advance_through_resolution(&other, Decision::AllowOnce)
            .unwrap();
        assert_eq!(replay.env().permissions().count(), 0);
    }

    #[test]
    fn scene_lists_the_recorded_agents() {
        let replay = approval();
        let agents = replay.env().agents();
        let ids: Vec<&str> = agents.iter().map(|a| a.agent_id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "claude",
                "codex",
                "fake",
                "fake-claude",
                "fake-codex",
                "fake-acp",
                "fake-agy",
                "fake-dsh",
                "fake-pi",
                "fake-opencode"
            ]
        );
        assert_eq!(agents[0].models[0].name, "Claude Opus 5.5");
        assert!(agents[1].models.iter().any(|m| m.is_default));
    }

    #[test]
    fn seed_project_owns_the_recorded_thread() {
        let mut replay = approval();
        assert_eq!(replay.env().projects().count(), 1);
        replay.play_until(1);
        let project = replay.env().projects().next().unwrap().project_id.clone();
        let threads = replay.env().threads_in(&project);
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].title, "fix parser");
    }

    #[test]
    fn steps_report_one_frame_each_and_finish() {
        let mut replay = approval();
        let total = replay.len();
        let mut steps = 0;
        let mut last = 0;
        while let Some(change) = replay.step() {
            assert_eq!(change.frames, 1);
            assert!(change.t_ms >= last);
            last = change.t_ms;
            steps += 1;
        }
        assert_eq!(steps, total);
        assert!(replay.is_finished());
        assert_eq!(replay.position_ms(), replay.duration_ms());
        assert!(replay.step().is_none());
    }

    #[test]
    fn first_delta_creates_the_item_and_later_deltas_append() {
        let mut replay = approval();
        let mut created = None;
        let mut appended = Vec::new();
        while let Some(change) = replay.step() {
            for (_, thread) in &change.threads {
                for id in &thread.items {
                    let Some((_, item)) = replay.find_item(id) else {
                        continue;
                    };
                    if !matches!(item.body, ItemBody::AgentMsg { .. }) {
                        continue;
                    }
                    if thread.list_changed && created.is_none() {
                        created = Some(id.clone());
                        assert!(change.delta(id).is_none());
                    } else if let Some(text) = change.delta(id) {
                        appended.push(text.to_owned());
                    }
                }
            }
        }
        assert!(created.is_some());
        assert_eq!(
            appended.first().unwrap(),
            "but `parse_line` returns them raw. "
        );
    }

    #[test]
    fn pauses_can_be_found_before_the_recorded_approval() {
        let mut replay = approval();
        let mut held = None;
        while !replay.is_finished() {
            if let Some(request) = replay.next_resolution() {
                held = Some(request);
                break;
            }
            replay.step();
        }
        let request = held.expect("approval frame");
        assert_eq!(replay.env().permissions().count(), 1);
        let thread = replay.thread_ids().next().unwrap().clone();
        assert_eq!(
            replay.thread(&thread).unwrap().pending_permissions()[0].request_id,
            request
        );
        let change = replay.step().unwrap();
        assert!(change.thread(&thread).unwrap().permissions_changed);
        assert!(replay.next_resolution().is_none());
        replay.play_to_end();
        assert_eq!(replay.env().permissions().count(), 0);
    }

    #[test]
    fn fast_forward_merges_changes_without_deltas() {
        let mut replay = approval();
        let merged = replay.play_to_end();
        assert_eq!(merged.frames, replay.len());
        assert!(merged.deltas.is_empty());
        assert!(merged.env.thread_list);
        assert!(merged.env.permissions);
        let (thread, change) = &merged.threads[0];
        assert!(change.list_changed && change.turns_changed && change.permissions_changed);
        let state = replay.thread(thread).unwrap();
        assert_eq!(change.items.len(), state.item_ids().len());
        assert!(state.running_turn().is_none());
        assert!(state.items().all(|i| i.status.is_terminal()));
        assert_eq!(
            state
                .items()
                .filter(|i| i.status == ItemStatus::Failed)
                .count(),
            1
        );
    }

    #[test]
    fn answering_the_approval_applies_every_frame_at_its_timestamp() {
        let mut replay = approval();
        let mut request = None;
        while !replay.is_finished() && request.is_none() {
            replay.step();
            request = replay
                .env()
                .permissions()
                .next()
                .map(|p| p.request_id.clone());
        }
        let request = request.expect("pending approval");
        let change = replay
            .advance_through_resolution(&request, Decision::AllowOnce)
            .unwrap();
        assert!(change.env.permissions);
        assert_eq!(replay.env().permissions().count(), 0);
        assert!(replay.next_resolution().is_none());
        let thread = replay.thread_ids().next().unwrap().clone();
        assert!(
            replay
                .thread(&thread)
                .unwrap()
                .pending_permissions()
                .is_empty()
        );
        assert!(replay.next_t_ms().unwrap() > replay.position_ms());
        assert_eq!(
            replay
                .advance_through_resolution(&request, Decision::AllowOnce)
                .unwrap_err(),
            ReplayDecisionError::NotPending
        );
    }

    #[test]
    fn restart_returns_to_the_seed() {
        let mut replay = approval();
        replay.play_to_end();
        replay.restart();
        assert_eq!(replay.cursor(), 0);
        assert_eq!(replay.thread_ids().count(), 0);
        assert_eq!(replay.env().projects().count(), 1);
        assert!(replay.play_to_end().frames > 0);
    }
}
