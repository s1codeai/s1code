use std::path::Path;

use s1_protocol::rpc::ServerMessage;
use serde::{Deserialize, Serialize};

use crate::env::EnvState;
use crate::thread::ThreadState;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixtureFrame {
    pub t_ms: u64,
    pub msg: ServerMessage,
}

#[derive(Debug, thiserror::Error)]
pub enum FixtureError {
    #[error("line {line}: {source}")]
    Parse {
        line: usize,
        source: serde_json::Error,
    },
    #[error("unknown fixture scene: {0}")]
    UnknownScene(String),
    #[error("fixture has no matching state for bookmark {0}")]
    MissingBookmark(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug, Default)]
pub struct Fixture {
    pub frames: Vec<FixtureFrame>,
}

impl Fixture {
    pub fn parse(text: &str) -> Result<Self, FixtureError> {
        let frames = text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| {
                serde_json::from_str(l).map_err(|source| FixtureError::Parse {
                    line: i + 1,
                    source,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { frames })
    }

    pub fn load(path: &Path) -> Result<Self, FixtureError> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    pub fn to_jsonl(&self) -> String {
        self.frames
            .iter()
            .filter_map(|f| serde_json::to_string(f).ok())
            .map(|l| l + "\n")
            .collect()
    }

    pub fn duration_ms(&self) -> u64 {
        self.frames.last().map(|f| f.t_ms).unwrap_or(0)
    }

    pub fn play_until(&self, t_ms: u64, env: &mut EnvState, thread: &mut ThreadState) -> usize {
        let mut applied = 0;
        for frame in self.frames.iter().filter(|f| f.t_ms <= t_ms) {
            if let ServerMessage::Event(event) = &frame.msg {
                if let Some(e) = event.env_event() {
                    env.apply(event.seq, e);
                } else if let Some((id, e)) = event.thread_event()
                    && thread.thread_id.as_ref().is_none_or(|t| *t == id)
                {
                    thread.apply(event.seq, e);
                }
                applied += 1;
            }
        }
        applied
    }
}

const SCENES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/fixtures.rs"));

pub fn names() -> impl Iterator<Item = &'static str> {
    SCENES.iter().map(|(name, _)| *name)
}

pub fn named(name: &str) -> Option<&'static str> {
    SCENES
        .iter()
        .find_map(|(key, fixture)| (*key == name).then_some(*fixture))
}

pub const AGENTS: &str = include_str!("../fixtures/agents.json");

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::event::{ThreadEvent, TurnTrigger};
    use s1_protocol::ids::{ThreadId, TurnId};
    use s1_protocol::rpc::EventFrame;

    #[test]
    fn roundtrips_and_plays_by_time() {
        let thread_id = ThreadId::from_raw("thr_1");
        let fixture = Fixture {
            frames: vec![
                FixtureFrame {
                    t_ms: 0,
                    msg: ServerMessage::Event(EventFrame::thread(
                        thread_id.clone(),
                        1,
                        &ThreadEvent::TurnStarted {
                            turn_id: TurnId::from_raw("trn_1"),
                            trigger: TurnTrigger::User,
                            at: 0,
                        },
                    )),
                },
                FixtureFrame {
                    t_ms: 500,
                    msg: ServerMessage::Event(EventFrame::thread(
                        thread_id.clone(),
                        2,
                        &ThreadEvent::TurnEnded {
                            turn_id: TurnId::from_raw("trn_1"),
                            stop_reason: s1_protocol::event::StopReason::EndTurn,
                            at: 500,
                            usage: Default::default(),
                        },
                    )),
                },
            ],
        };
        let parsed = Fixture::parse(&fixture.to_jsonl()).unwrap();
        assert_eq!(parsed.frames, fixture.frames);
        let mut env = EnvState::default();
        let mut thread = ThreadState::new(thread_id);
        assert_eq!(parsed.play_until(100, &mut env, &mut thread), 1);
        assert!(thread.running_turn().is_some());
        parsed.play_until(1_000, &mut env, &mut thread);
        assert!(thread.running_turn().is_none());
        assert_eq!(parsed.duration_ms(), 500);
    }

    #[test]
    fn recorded_approval_fixture_folds_to_a_finished_turn() {
        let approval = named("approval").unwrap();
        let fixture = Fixture::parse(approval).unwrap();
        let mut env = EnvState::default();
        let mut thread = ThreadState::default();
        let halfway = fixture
            .frames
            .iter()
            .find(|f| matches!(&f.msg, ServerMessage::Event(e) if e.event.get("type").and_then(|t| t.as_str()) == Some("permission")))
            .map(|f| f.t_ms)
            .unwrap();
        fixture.play_until(halfway, &mut env, &mut thread);
        assert_eq!(thread.pending_permissions().len(), 1);
        assert_eq!(env.permissions().count(), 1);
        fixture.play_until(fixture.duration_ms(), &mut env, &mut thread);
        assert!(thread.pending_permissions().is_empty());
        assert!(thread.running_turn().is_none());
        let kinds: Vec<String> = thread.items().map(|i| i.kind()).collect();
        for kind in [
            "user_msg",
            "thought",
            "plan",
            "read_search",
            "edit_diff",
            "exec_command",
            "agent_msg",
        ] {
            assert!(
                kinds.iter().any(|k| k == kind),
                "{kind} missing from {kinds:?}"
            );
        }
        assert!(!approval.contains("/var/") && !approval.contains("/Users/"));
    }
}
