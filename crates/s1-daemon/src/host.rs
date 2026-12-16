#[cfg(target_os = "macos")]
mod macos;
mod pressure;
mod sample;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::host::HostPressure;
use s1_protocol::model::now_ms;

use crate::engine::Engine;
use crate::sync::LockExt;

use pressure::{Footprint, Sample, Tracker};
use sample::Reader;
pub(crate) use sample::free_space;

const INTERVAL: Duration = Duration::from_secs(5);
const SAMPLE_TIMEOUT: Duration = Duration::from_secs(4);
const MAC_FOOTPRINT_LEVEL: i32 = 2;

fn read(
    reader: &Mutex<Reader>,
    roots: &[PathBuf],
    tracker_disk: s1_protocol::host::HostPressureLevel,
) -> Option<(Sample, Option<Footprint>)> {
    let mut reader = reader.try_lock().ok()?;
    let sample = reader.sample(roots, tracker_disk);
    let footprint = sample
        .darwin_memory_level
        .is_some_and(|level| level >= MAC_FOOTPRINT_LEVEL)
        .then(sample::footprint)
        .flatten();
    Some((sample, footprint))
}

#[cfg(all(debug_assertions, feature = "fake-agent"))]
fn fake_pressure() -> Option<HostPressure> {
    use s1_protocol::host::{HostPressureKind, HostPressureLevel};
    std::env::var_os("S1_FAKE_AGENT")?;
    let kinds = std::env::var("S1_FAKE_HOST_PRESSURE").ok()?;
    let mut pressure = HostPressure::default();
    for kind in kinds
        .split(',')
        .filter_map(|kind| HostPressureKind::parse(kind.trim()))
    {
        match kind {
            HostPressureKind::Memory => pressure.memory = HostPressureLevel::Severe,
            HostPressureKind::Disk => {
                pressure.disk = HostPressureLevel::Severe;
                pressure.disk_free_bytes = Some(2 * 1024 * 1024 * 1024);
            }
            HostPressureKind::Cpu => pressure.cpu = HostPressureLevel::Severe,
            HostPressureKind::Io => pressure.io = HostPressureLevel::Severe,
        }
        *pressure.severe_since.slot(kind) = Some(1);
    }
    Some(pressure)
}

#[cfg(not(all(debug_assertions, feature = "fake-agent")))]
fn fake_pressure() -> Option<HostPressure> {
    None
}

impl Engine {
    pub fn start_host_pressure(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            let reader = Arc::new(Mutex::new(Reader::default()));
            let mut tracker = Tracker::default();
            let mut interval = tokio::time::interval(INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let Some(engine) = weak.upgrade() else { break };
                let next = match fake_pressure() {
                    Some(pressure) => pressure,
                    None => engine.sample_host_pressure(&reader, &mut tracker).await,
                };
                engine.publish_host_pressure(next);
            }
        });
    }

    async fn sample_host_pressure(
        &self,
        reader: &Arc<Mutex<Reader>>,
        tracker: &mut Tracker,
    ) -> HostPressure {
        let mut roots: Vec<PathBuf> = self.managed_worktree_roots().into_iter().collect();
        roots.push(self.home());
        let reader = reader.clone();
        let disk = tracker.disk_level();
        let job = tokio::task::spawn_blocking(move || read(&reader, &roots, disk));
        let read = tokio::time::timeout(SAMPLE_TIMEOUT, job)
            .await
            .ok()
            .and_then(Result::ok)
            .flatten();
        let (sample, footprint) = read.unwrap_or_else(|| {
            (
                Sample {
                    darwin: cfg!(target_os = "macos"),
                    ..Sample::default()
                },
                None,
            )
        });
        tracker.observe(&sample, now_ms(), || footprint)
    }

    fn publish_host_pressure(&self, next: HostPressure) {
        {
            let mut current = self.host_pressure.locked();
            if *current == next {
                return;
            }
            *current = next.clone();
        }
        self.hub().publish_env(&EnvEvent::HostPressureChanged {
            pressure: Box::new(next),
        });
    }
}
