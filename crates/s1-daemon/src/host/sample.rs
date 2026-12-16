use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use s1_protocol::host::HostPressureLevel;

use super::pressure::{Footprint, Sample, Volume, worst_volume};

const CPU_SAMPLE_MAX_AGE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
struct CpuTicks {
    idle: u64,
    total: u64,
    at: Instant,
}

#[derive(Default)]
pub(crate) struct Reader {
    cpu: Option<CpuTicks>,
}

fn idle_between(before: Option<CpuTicks>, after: Option<CpuTicks>) -> Option<f64> {
    let (before, after) = (before?, after?);
    if after.at.duration_since(before.at) > CPU_SAMPLE_MAX_AGE
        || after.total <= before.total
        || after.idle < before.idle
    {
        return None;
    }
    let idle = (after.idle - before.idle) as f64 / (after.total - before.total) as f64;
    Some(idle.clamp(0.0, 1.0))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn cpu_count() -> f64 {
    std::thread::available_parallelism().map_or(1.0, |count| count.get() as f64)
}

impl Reader {
    pub(crate) fn sample(&mut self, roots: &[PathBuf], disk: HostPressureLevel) -> Sample {
        let ticks = cpu_ticks().map(|(idle, total)| CpuTicks {
            idle,
            total,
            at: Instant::now(),
        });
        let cpu_idle = idle_between(self.cpu, ticks);
        self.cpu = ticks;
        Sample {
            cpu_idle,
            disk: worst_volume(disk, roots.iter().filter_map(|root| volume(root))),
            ..platform_sample()
        }
    }
}

pub(crate) fn free_space(root: &Path) -> Option<u64> {
    volume(root).map(|volume| volume.free)
}

fn volume(root: &Path) -> Option<Volume> {
    let path = root.ancestors().find(|path| path.is_dir())?;
    let (free, total) = filesystem_usage(path)?;
    Some(Volume { free, total })
}

#[cfg(unix)]
fn block_bytes(blocks: impl Into<u64>, size: impl Into<u64>) -> u64 {
    blocks.into().saturating_mul(size.into())
}

#[cfg(unix)]
fn filesystem_usage(path: &Path) -> Option<(u64, u64)> {
    let stats = nix::sys::statvfs::statvfs(path).ok()?;
    Some((
        block_bytes(stats.blocks_available(), stats.fragment_size()),
        block_bytes(stats.blocks(), stats.fragment_size()),
    ))
}

#[cfg(windows)]
fn filesystem_usage(path: &Path) -> Option<(u64, u64)> {
    let stats = fs4::statvfs(path).ok()?;
    Some((stats.available_space(), stats.total_space()))
}

#[cfg(target_os = "linux")]
fn psi(resource: &str, kind: &str, window: &str) -> Option<f64> {
    let text = std::fs::read_to_string(format!("/proc/pressure/{resource}")).ok()?;
    psi_average(&text, kind, window)
}

#[cfg(any(target_os = "linux", test))]
fn psi_average(text: &str, kind: &str, window: &str) -> Option<f64> {
    let line = text
        .lines()
        .find(|line| line.split_whitespace().next() == Some(kind))?;
    line.split_whitespace()
        .find_map(|field| field.strip_prefix(window)?.strip_prefix('='))?
        .parse()
        .ok()
}

#[cfg(any(target_os = "linux", test))]
fn proc_stat_ticks(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find(|line| line.starts_with("cpu "))?;
    let fields: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [user, nice, system, idle, _iowait, irq, ..] = fields.as_slice() else {
        return None;
    };
    Some((*idle, user + nice + system + idle + irq))
}

#[cfg(target_os = "linux")]
fn cpu_ticks() -> Option<(u64, u64)> {
    proc_stat_ticks(&std::fs::read_to_string("/proc/stat").ok()?)
}

#[cfg(target_os = "linux")]
fn platform_sample() -> Sample {
    let cpu_some = psi("cpu", "some", "avg60");
    let load_per_cpu = cpu_some.is_none().then(|| {
        let text = std::fs::read_to_string("/proc/loadavg").ok()?;
        let load: f64 = text.split_whitespace().next()?.parse().ok()?;
        Some(load / cpu_count())
    });
    Sample {
        memory_some: psi("memory", "some", "avg10"),
        memory_full: psi("memory", "full", "avg10"),
        cpu_some,
        io_full: psi("io", "full", "avg10"),
        load_per_cpu: load_per_cpu.flatten(),
        ..Sample::default()
    }
}

#[cfg(target_os = "macos")]
fn cpu_ticks() -> Option<(u64, u64)> {
    super::macos::cpu_ticks()
}

#[cfg(target_os = "macos")]
fn platform_sample() -> Sample {
    Sample {
        darwin: true,
        darwin_memory_level: super::macos::memory_pressure_level(),
        load_per_cpu: super::macos::load_average().map(|load| load / cpu_count()),
        ..Sample::default()
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn cpu_ticks() -> Option<(u64, u64)> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn platform_sample() -> Sample {
    Sample::default()
}

#[cfg(target_os = "macos")]
pub(crate) fn footprint() -> Option<Footprint> {
    super::macos::footprint()
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn footprint() -> Option<Footprint> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const PSI: &str = "some avg10=12.50 avg60=3.00 avg300=0.10 total=123\nfull avg10=2.25 avg60=0.50 avg300=0.00 total=45\n";

    #[test]
    fn reads_psi_averages_by_kind_and_window() {
        assert_eq!(psi_average(PSI, "some", "avg10"), Some(12.5));
        assert_eq!(psi_average(PSI, "some", "avg60"), Some(3.0));
        assert_eq!(psi_average(PSI, "full", "avg10"), Some(2.25));
        assert_eq!(psi_average("some avg10=1.00\n", "full", "avg10"), None);
    }

    #[test]
    fn reads_proc_stat_cpu_totals_like_node() {
        let text = "cpu  100 5 50 800 40 3 7 0 0 0\ncpu0 1 2 3 4 5 6 7 0 0 0\n";
        assert_eq!(proc_stat_ticks(text), Some((800, 958)));
        assert_eq!(proc_stat_ticks("cpu0 1 2 3\n"), None);
    }

    #[test]
    fn idle_share_needs_a_fresh_previous_reading() {
        let at = Instant::now();
        let before = CpuTicks {
            idle: 100,
            total: 1000,
            at,
        };
        let after = CpuTicks {
            idle: 150,
            total: 2000,
            at,
        };
        assert_eq!(idle_between(Some(before), Some(after)), Some(0.05));
        assert_eq!(idle_between(None, Some(after)), None);
        assert_eq!(idle_between(Some(after), Some(before)), None);
    }

    #[test]
    fn samples_the_volume_of_a_missing_directory_from_its_parent() {
        let root = std::env::temp_dir().join("s1-host-pressure-missing/child");
        let sample = Reader::default().sample(&[root], HostPressureLevel::None);
        assert!(
            sample
                .disk
                .is_some_and(|volume| volume.total >= volume.free)
        );
    }
}
