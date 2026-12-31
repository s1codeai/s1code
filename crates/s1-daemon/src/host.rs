#[cfg(target_os = "macos")]
mod macos;
mod pressure;
mod sample;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use s1_protocol::event::EnvEvent;
use s1_protocol::host::{HostCpuLoad, HostLoad, HostPressure, HostSpace};
use s1_protocol::model::now_ms;

use crate::engine::Engine;
use crate::sync::LockExt;

use pressure::{Footprint, Sample, Tracker, Volume};
use sample::Reader;
pub(crate) use sample::free_space;

const INTERVAL: Duration = Duration::from_secs(5);
const SAMPLE_TIMEOUT: Duration = Duration::from_secs(4);
const MAC_FOOTPRINT_LEVEL: i32 = 2;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Reading {
    cpu_idle: Option<f64>,
    disk: Option<Volume>,
}

fn load(reading: Reading, memory: Option<Volume>, pressure: &HostPressure) -> HostLoad {
    let space = |volume: Volume, level| HostSpace {
        free_bytes: volume.free.min(volume.total),
        total_bytes: volume.total,
        level,
    };
    HostLoad {
        cpu: reading.cpu_idle.map(|idle| HostCpuLoad {
            percent: ((1.0 - idle) * 100.0).round().clamp(0.0, 100.0) as u8,
            level: pressure.cpu,
        }),
        memory: memory.map(|volume| space(volume, pressure.memory)),
        disk: reading.disk.map(|volume| space(volume, pressure.disk)),
    }
}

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
                let sampled = engine.sample_host_pressure(&reader, &mut tracker).await;
                engine.publish_host_pressure(fake_pressure().unwrap_or(sampled));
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
        *self.host_reading.locked() = Reading {
            cpu_idle: sample.cpu_idle,
            disk: sample.disk,
        };
        tracker.observe(&sample, now_ms(), || footprint)
    }

    pub(crate) async fn host_load(&self) -> HostLoad {
        let reading = *self.host_reading.locked();
        let cpu = async {
            match reading.cpu_idle {
                Some(idle) => Some(idle),
                None => sample::quick_cpu_idle().await,
            }
        };
        let (memory, cpu_idle) = tokio::join!(sample::memory(), cpu);
        let reading = Reading {
            cpu_idle,
            ..reading
        };
        load(reading, memory, &self.host_pressure.locked())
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

#[cfg(test)]
mod tests {
    use super::*;
    use s1_protocol::host::HostPressureLevel;
    use s1_provider::{AgentRegistry, Env};

    #[tokio::test]
    async fn the_first_load_after_a_start_already_has_the_cpu_where_it_can_be_read() {
        let store = Arc::new(crate::store::Store::open_in_memory().unwrap());
        let launcher = crate::agent::launcher::Launcher::new(AgentRegistry::empty(), Env::new());
        let engine = Engine::new(store, Arc::new(launcher), "test");
        assert_eq!(
            engine.host_load().await.cpu.is_some(),
            cfg!(any(target_os = "linux", target_os = "macos"))
        );
    }

    #[test]
    fn load_reports_each_known_part_with_its_pressure_level() {
        let pressure = HostPressure {
            memory: HostPressureLevel::Elevated,
            disk: HostPressureLevel::Severe,
            ..HostPressure::default()
        };
        let reading = Reading {
            cpu_idle: Some(0.624),
            disk: Some(Volume {
                free: 6,
                total: 500,
            }),
        };
        let memory = Some(Volume {
            free: 40,
            total: 32,
        });
        assert_eq!(
            load(reading, memory, &pressure),
            HostLoad {
                cpu: Some(HostCpuLoad {
                    percent: 38,
                    level: HostPressureLevel::None,
                }),
                memory: Some(HostSpace {
                    free_bytes: 32,
                    total_bytes: 32,
                    level: HostPressureLevel::Elevated,
                }),
                disk: Some(HostSpace {
                    free_bytes: 6,
                    total_bytes: 500,
                    level: HostPressureLevel::Severe,
                }),
            }
        );
        assert_eq!(
            load(Reading::default(), None, &pressure),
            HostLoad::default()
        );
    }
}
