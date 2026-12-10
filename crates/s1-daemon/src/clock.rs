use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use s1_protocol::model::Timestamp;
use tokio::time::Instant;

#[derive(Clone, Default)]
pub struct Clock {
    mode: Mode,
}

#[derive(Clone, Default)]
enum Mode {
    #[default]
    System,
    Fixed(SystemTime, Instant),
    Manual(Arc<AtomicI64>),
}

impl Clock {
    pub fn fixed(at: SystemTime) -> Self {
        Self {
            mode: Mode::Fixed(at, Instant::now()),
        }
    }

    pub fn manual(at: Timestamp) -> Self {
        Self {
            mode: Mode::Manual(Arc::new(AtomicI64::new(at))),
        }
    }

    pub fn advance_ms(&self, delta_ms: i64) {
        if let Mode::Manual(ms) = &self.mode {
            ms.fetch_add(delta_ms, Ordering::SeqCst);
        }
    }

    pub fn set_ms(&self, at: Timestamp) {
        if let Mode::Manual(ms) = &self.mode {
            ms.store(at, Ordering::SeqCst);
        }
    }

    pub fn now(&self) -> SystemTime {
        match &self.mode {
            Mode::System => SystemTime::now(),
            Mode::Fixed(base, start) => *base + start.elapsed(),
            Mode::Manual(ms) => {
                let raw = ms.load(Ordering::SeqCst);
                if raw >= 0 {
                    UNIX_EPOCH + Duration::from_millis(raw as u64)
                } else {
                    UNIX_EPOCH
                        .checked_sub(Duration::from_millis(raw.unsigned_abs()))
                        .unwrap_or(UNIX_EPOCH)
                }
            }
        }
    }

    pub fn now_ms(&self) -> Timestamp {
        match &self.mode {
            Mode::Manual(ms) => ms.load(Ordering::SeqCst),
            Mode::System | Mode::Fixed(..) => self
                .now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as Timestamp)
                .unwrap_or_default(),
        }
    }
}
