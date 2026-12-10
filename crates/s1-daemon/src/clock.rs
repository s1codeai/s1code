use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use s1_protocol::model::Timestamp;
use tokio::time::Instant;

use crate::sync::LockExt;

#[derive(Clone)]
pub struct ManualClock {
    state: Arc<Mutex<ManualState>>,
}

struct ManualState {
    wall_ms: Timestamp,
    monotonic_ms: u64,
}

impl ManualClock {
    pub fn advance(&self, duration: Duration) {
        let ms = duration.as_millis() as i64;
        let mut state = self.state.locked();
        state.wall_ms = state.wall_ms.saturating_add(ms);
        state.monotonic_ms = state
            .monotonic_ms
            .saturating_add(duration.as_millis() as u64);
    }

    pub fn set(&self, at_ms: Timestamp) {
        self.state.locked().wall_ms = at_ms;
    }

    pub fn now_ms(&self) -> Timestamp {
        self.state.locked().wall_ms
    }
}

#[derive(Clone)]
pub enum Clock {
    System { epoch: Instant },
    Fixed { base: SystemTime, epoch: Instant },
    Manual(ManualClock),
}

impl Default for Clock {
    fn default() -> Self {
        Self::System {
            epoch: Instant::now(),
        }
    }
}

impl Clock {
    pub fn fixed(at: SystemTime) -> Self {
        Self::Fixed {
            base: at,
            epoch: Instant::now(),
        }
    }

    pub fn manual(at_ms: Timestamp) -> (Self, ManualClock) {
        let manual = ManualClock {
            state: Arc::new(Mutex::new(ManualState {
                wall_ms: at_ms,
                monotonic_ms: 0,
            })),
        };
        (Self::Manual(manual.clone()), manual)
    }

    pub fn now(&self) -> SystemTime {
        match self {
            Self::System { .. } => SystemTime::now(),
            Self::Fixed { base, epoch } => *base + epoch.elapsed(),
            Self::Manual(manual) => system_time_from_ms(manual.now_ms()),
        }
    }

    pub fn now_ms(&self) -> Timestamp {
        match self {
            Self::System { .. } | Self::Fixed { .. } => self
                .now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as Timestamp)
                .unwrap_or_default(),
            Self::Manual(manual) => manual.now_ms(),
        }
    }

    pub fn monotonic_ms(&self) -> u64 {
        match self {
            Self::System { epoch } | Self::Fixed { epoch, .. } => {
                epoch.elapsed().as_millis() as u64
            }
            Self::Manual(manual) => manual.state.locked().monotonic_ms,
        }
    }
}

fn system_time_from_ms(ms: Timestamp) -> SystemTime {
    if ms >= 0 {
        UNIX_EPOCH + Duration::from_millis(ms as u64)
    } else {
        UNIX_EPOCH
            .checked_sub(Duration::from_millis(ms.unsigned_abs()))
            .unwrap_or(UNIX_EPOCH)
    }
}
