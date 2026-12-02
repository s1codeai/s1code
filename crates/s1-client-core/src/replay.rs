use s1_protocol::event::{EnvEvent, ThreadEvent};
use s1_protocol::ids::{ItemId, ProjectId, RequestId, ThreadId};
use s1_protocol::item::Item;
use s1_protocol::model::{AgentInfo, ProjectSummary};
use s1_protocol::ops::EnvSnapshot;
use s1_protocol::rpc::ServerMessage;

use crate::change::FrameChange;
use crate::env::EnvState;
use crate::fixture::{AGENTS, APPROVAL, Fixture, FixtureError};
use crate::store::ClientStore;
use crate::thread::ThreadState;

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

    pub fn approval() -> Result<Self, FixtureError> {
        let mut seed = approval_seed();
        seed.agents = serde_json::from_str::<Vec<AgentInfo>>(AGENTS)
            .map_err(|source| FixtureError::Parse { line: 0, source })?;
        Ok(Self::new(Fixture::parse(APPROVAL)?, seed))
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
        let frame = self.fixture.frames.get(self.cursor)?;
        let ServerMessage::Event(event) = &frame.msg else {
            return None;
        };
        let resolved = match event.thread_event() {
            Some((
                _,
                ThreadEvent::Permission {
                    permission,
                    outcome,
                },
            )) if outcome.is_some() => Some(permission.request_id),
            _ => match event.env_event() {
                Some(EnvEvent::PermissionResolved { request_id, .. }) => Some(request_id),
                _ => None,
            },
        }?;
        self.env()
            .permissions()
            .any(|p| p.request_id == resolved)
            .then_some(resolved)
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

    pub fn advance_through_resolution(&mut self, request: &RequestId) -> Option<FrameChange> {
        if !self.env().permissions().any(|p| &p.request_id == request) {
            return None;
        }
        let mut merged = FrameChange::default();
        while !self.is_finished() && self.next_resolution().as_ref() != Some(request) {
            if let Some(change) = self.step() {
                merged.merge(change);
            }
        }
        if let Some(at) = self.next_t_ms() {
            merged.merge(self.play_until(at));
        }
        Some(merged)
    }
}

pub fn approval_seed() -> EnvSnapshot {
    EnvSnapshot {
        env_seq: 1,
        projects: vec![ProjectSummary {
            project_id: ProjectId::from_raw("prj_01M8NRCKE9EGG93KJ0X0CZDE3R"),
            name: "sandbox".into(),
            workspace_root: "/work/sandbox".into(),
            default_agent_id: Some("fake".into()),
            created_at: 1_796_026_551_750,
            updated_at: 1_796_026_551_750,
        }],
        threads: Vec::new(),
        permissions: Vec::new(),
        agents: Vec::new(),
        settings: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::item::{ItemBody, ItemStatus};

    fn approval() -> Replay {
        Replay::approval().unwrap()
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
        let change = replay.advance_through_resolution(&request).unwrap();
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
        assert!(replay.advance_through_resolution(&request).is_none());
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
