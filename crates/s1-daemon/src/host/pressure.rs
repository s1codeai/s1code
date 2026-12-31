use s1_protocol::host::{
    HostPressure, HostPressureKind, HostPressureLevel, MacMemoryPressure, MacMemoryWarning,
    SevereSince,
};
use s1_protocol::model::Timestamp;

const EXIT_RATIO: f64 = 0.4;
const SATURATED_CPU_IDLE: f64 = 0.1;
const GIB: u64 = 1024 * 1024 * 1024;
const MAC_MEMORY_WARNING_BYTES: u64 = 8 * GIB;
const EPISODE_GAP_MS: Timestamp = 30_000;
const MAX_UNREAD_SAMPLES: u8 = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sample {
    pub darwin: bool,
    pub memory_some: Option<f64>,
    pub memory_full: Option<f64>,
    pub darwin_memory_level: Option<i32>,
    pub cpu_some: Option<f64>,
    pub io_full: Option<f64>,
    pub load_per_cpu: Option<f64>,
    pub cpu_idle: Option<f64>,
    pub disk: Option<Volume>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Volume {
    pub free: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Footprint {
    pub total: u64,
    pub agents: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Levels {
    pub memory: HostPressureLevel,
    pub cpu: HostPressureLevel,
    pub io: HostPressureLevel,
    pub disk: HostPressureLevel,
}

impl Levels {
    fn get(&self, kind: HostPressureKind) -> HostPressureLevel {
        match kind {
            HostPressureKind::Memory => self.memory,
            HostPressureKind::Disk => self.disk,
            HostPressureKind::Cpu => self.cpu,
            HostPressureKind::Io => self.io,
        }
    }
}

fn rank(level: HostPressureLevel) -> u8 {
    match level {
        HostPressureLevel::None => 0,
        HostPressureLevel::Elevated => 1,
        HostPressureLevel::Severe => 2,
    }
}

fn worst(levels: impl IntoIterator<Item = HostPressureLevel>) -> HostPressureLevel {
    levels
        .into_iter()
        .max_by_key(|level| rank(*level))
        .unwrap_or_default()
}

fn grade(
    previous: HostPressureLevel,
    value: Option<f64>,
    elevated: f64,
    severe: f64,
) -> HostPressureLevel {
    let Some(value) = value else {
        return HostPressureLevel::None;
    };
    let holds = |level: HostPressureLevel, threshold: f64| {
        value
            >= if rank(previous) >= rank(level) {
                threshold * EXIT_RATIO
            } else {
                threshold
            }
    };
    if holds(HostPressureLevel::Severe, severe) {
        HostPressureLevel::Severe
    } else if holds(HostPressureLevel::Elevated, elevated) {
        HostPressureLevel::Elevated
    } else {
        HostPressureLevel::None
    }
}

fn cpu_psi_level(previous: HostPressureLevel, cpu_some: f64) -> HostPressureLevel {
    grade(previous, Some(cpu_some), 25.0, 60.0)
}

fn while_cpus_busy(
    previous: HostPressureLevel,
    level: HostPressureLevel,
    idle: f64,
) -> HostPressureLevel {
    let busy = |at: HostPressureLevel| {
        idle < if rank(previous) >= rank(at) {
            SATURATED_CPU_IDLE / EXIT_RATIO
        } else {
            SATURATED_CPU_IDLE
        }
    };
    if level == HostPressureLevel::Severe && busy(HostPressureLevel::Severe) {
        HostPressureLevel::Severe
    } else if level != HostPressureLevel::None && busy(HostPressureLevel::Elevated) {
        HostPressureLevel::Elevated
    } else {
        HostPressureLevel::None
    }
}

pub(crate) fn disk_level(previous: HostPressureLevel, volume: Volume) -> HostPressureLevel {
    let below = |level: HostPressureLevel, limit: u64| {
        let threshold = if rank(previous) >= rank(level) {
            limit.saturating_mul(5) / 4
        } else {
            limit
        };
        volume.free < threshold
    };
    if below(HostPressureLevel::Severe, (5 * GIB).min(volume.total / 20)) {
        HostPressureLevel::Severe
    } else if below(
        HostPressureLevel::Elevated,
        (20 * GIB).min(volume.total * 3 / 20),
    ) {
        HostPressureLevel::Elevated
    } else {
        HostPressureLevel::None
    }
}

pub(crate) fn worst_volume(
    previous: HostPressureLevel,
    volumes: impl IntoIterator<Item = Volume>,
) -> Option<Volume> {
    volumes
        .into_iter()
        .fold(None, |chosen: Option<Volume>, volume| {
            let Some(current) = chosen else {
                return Some(volume);
            };
            let (next, kept) = (
                rank(disk_level(previous, volume)),
                rank(disk_level(previous, current)),
            );
            Some(
                if next > kept || (next == kept && volume.free < current.free) {
                    volume
                } else {
                    current
                },
            )
        })
}

fn darwin_memory(level: Option<i32>) -> HostPressureLevel {
    match level {
        Some(level) if level >= 4 => HostPressureLevel::Severe,
        Some(level) if level >= 2 => HostPressureLevel::Elevated,
        Some(_) | None => HostPressureLevel::None,
    }
}

pub(crate) fn next_levels(previous: Levels, sample: &Sample) -> Levels {
    let memory_read = sample.memory_some.is_some()
        || sample.memory_full.is_some()
        || sample.darwin_memory_level.is_some();
    let memory = if memory_read {
        worst([
            grade(previous.memory, sample.memory_some, 10.0, f64::INFINITY),
            grade(previous.memory, sample.memory_full, 2.0, 10.0),
            darwin_memory(sample.darwin_memory_level),
        ])
    } else {
        previous.memory
    };
    let cpu = match (sample.cpu_some, sample.load_per_cpu, sample.cpu_idle) {
        (Some(some), _, None) => cpu_psi_level(previous.cpu, some),
        (Some(some), _, Some(idle)) => {
            while_cpus_busy(previous.cpu, cpu_psi_level(previous.cpu, some), idle)
        }
        (None, Some(load), Some(idle)) => while_cpus_busy(
            previous.cpu,
            grade(previous.cpu, Some(load), 1.5, 3.0),
            idle,
        ),
        (None, _, _) => previous.cpu,
    };
    let io = match sample.io_full {
        Some(full) => grade(previous.io, Some(full), 10.0, 30.0),
        None => previous.io,
    };
    let disk = match sample.disk {
        Some(volume) => disk_level(previous.disk, volume),
        None => previous.disk,
    };
    Levels {
        memory,
        cpu,
        io,
        disk,
    }
}

fn round_coarsely(bytes: u64) -> u64 {
    if bytes == 0 {
        return 0;
    }
    let step = 1_u64 << 20_u32.max(bytes.ilog2().saturating_sub(3));
    bytes.div_ceil(step).saturating_mul(step)
}

#[derive(Clone, Copy, Debug)]
struct MacWarning {
    since: Timestamp,
    last_seen: Timestamp,
    critical: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Tracker {
    levels: Levels,
    unread: [u8; 4],
    last_sampled: Option<Timestamp>,
    severe_since: SevereSince,
    mac_warning: Option<MacWarning>,
}

fn kind_index(kind: HostPressureKind) -> usize {
    match kind {
        HostPressureKind::Memory => 0,
        HostPressureKind::Disk => 1,
        HostPressureKind::Cpu => 2,
        HostPressureKind::Io => 3,
    }
}

fn unread(sample: &Sample, kind: HostPressureKind) -> bool {
    match kind {
        HostPressureKind::Memory => {
            sample.memory_some.is_none()
                && sample.memory_full.is_none()
                && sample.darwin_memory_level.is_none()
        }
        HostPressureKind::Disk => sample.disk.is_none(),
        HostPressureKind::Cpu => {
            sample.cpu_some.is_none()
                && (sample.load_per_cpu.is_none() || sample.cpu_idle.is_none())
        }
        HostPressureKind::Io => sample.io_full.is_none(),
    }
}

impl Tracker {
    pub(crate) fn disk_level(&self) -> HostPressureLevel {
        self.levels.disk
    }

    pub(crate) fn observe(
        &mut self,
        sample: &Sample,
        now: Timestamp,
        footprint: impl FnOnce() -> Option<Footprint>,
    ) -> HostPressure {
        let previous = self.levels;
        let graded = next_levels(previous, sample);
        let mut next = graded;
        for kind in HostPressureKind::ALL.iter().copied() {
            let count = &mut self.unread[kind_index(kind)];
            *count = if unread(sample, kind) {
                count.saturating_add(1)
            } else {
                0
            };
            if *count >= MAX_UNREAD_SAMPLES {
                match kind {
                    HostPressureKind::Memory => next.memory = HostPressureLevel::None,
                    HostPressureKind::Disk => next.disk = HostPressureLevel::None,
                    HostPressureKind::Cpu => next.cpu = HostPressureLevel::None,
                    HostPressureKind::Io => next.io = HostPressureLevel::None,
                }
            }
        }
        self.levels = next;
        let unwatched = self
            .last_sampled
            .replace(now)
            .is_none_or(|before| now - before > EPISODE_GAP_MS);
        for kind in HostPressureKind::ALL.iter().copied() {
            let slot = self.severe_since.slot(kind);
            *slot = (next.get(kind) == HostPressureLevel::Severe)
                .then(|| slot.filter(|_| !unwatched).unwrap_or(now));
        }
        let mac_memory = (sample.darwin && next.memory != HostPressureLevel::None)
            .then(|| self.mac_memory(next, now, footprint()));
        if sample.darwin
            && previous.memory == HostPressureLevel::None
            && next.memory == HostPressureLevel::None
        {
            self.mac_warning = None;
        }
        HostPressure {
            memory: next.memory,
            cpu: next.cpu,
            io: next.io,
            disk: next.disk,
            disk_free_bytes: sample
                .disk
                .filter(|_| next.disk != HostPressureLevel::None)
                .map(|volume| round_coarsely(volume.free)),
            mac_memory,
            severe_since: self.severe_since.clone(),
        }
    }

    fn mac_memory(
        &mut self,
        next: Levels,
        now: Timestamp,
        footprint: Option<Footprint>,
    ) -> MacMemoryPressure {
        let Some(footprint) = footprint.filter(|usage| usage.total > MAC_MEMORY_WARNING_BYTES)
        else {
            return MacMemoryPressure { warning: None };
        };
        let critical = next.memory == HostPressureLevel::Severe;
        let since = match self.mac_warning {
            Some(last)
                if now - last.last_seen <= EPISODE_GAP_MS && (!critical || last.critical) =>
            {
                last.since
            }
            Some(_) | None => now,
        };
        self.mac_warning = Some(MacWarning {
            since,
            last_seen: now,
            critical,
        });
        MacMemoryPressure {
            warning: Some(MacMemoryWarning {
                since,
                agent_bytes: footprint.agents.map(round_coarsely),
            }),
        }
    }
}

#[cfg(test)]
mod tests;
