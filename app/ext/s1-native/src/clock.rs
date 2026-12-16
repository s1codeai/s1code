use std::time::Duration;

use nsh_core::time::{self, Instant};

thread_local! {
    static ORIGIN: Instant = time::now();
}

pub fn elapsed() -> Duration {
    ORIGIN.with(|origin| time::now().saturating_duration_since(*origin))
}
