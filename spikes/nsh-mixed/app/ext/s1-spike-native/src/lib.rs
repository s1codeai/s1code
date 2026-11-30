mod fixtures;
mod listeners;
mod probe;
mod stream;
mod timeline;

use nsh_core::prelude::*;

pub use fixtures::{DiffPair, Fixtures};
pub use probe::Probe;
pub use stream::{Stream, StreamEvent, StreamStats};
pub use timeline::{Timeline, TimelineRow, TimelineState};

#[native_module("s1-spike-native")]
fn native(registry: &mut Registry) {
    registry
        .module::<Stream>()
        .module::<Timeline>()
        .module::<Probe>()
        .module::<Fixtures>();
}
