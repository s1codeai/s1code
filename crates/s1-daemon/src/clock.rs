use std::time::{SystemTime, UNIX_EPOCH};

use s1_protocol::model::Timestamp;
use tokio::time::Instant;

#[derive(Clone, Copy, Default)]
pub struct Clock {
    anchor: Option<(SystemTime, Instant)>,
}

impl Clock {
    pub fn fixed(at: SystemTime) -> Self {
        Self {
            anchor: Some((at, Instant::now())),
        }
    }

    pub fn now(self) -> SystemTime {
        match self.anchor {
            Some((base, start)) => base + start.elapsed(),
            None => SystemTime::now(),
        }
    }

    pub fn now_ms(self) -> Timestamp {
        self.now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as Timestamp)
            .unwrap_or_default()
    }
}
