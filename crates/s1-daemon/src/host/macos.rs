#![expect(
    unsafe_code,
    reason = "macOS exposes memory pressure, CPU ticks and process footprints only through libc calls; the owner approved this module on 2026-12-14"
)]

use std::collections::VecDeque;
use std::mem::{MaybeUninit, size_of};
use std::sync::OnceLock;

use nix::libc;

use super::pressure::Footprint;

const PROC_PPID_ONLY: u32 = 6;
const MAX_CHILDREN: usize = 1024;
const MAX_PROCESSES: usize = 8192;

pub(super) fn memory_pressure_level() -> Option<i32> {
    let mut level: libc::c_int = 0;
    let mut size = size_of::<libc::c_int>();
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0 && size == size_of::<libc::c_int>()).then_some(level)
}

pub(super) fn load_average() -> Option<f64> {
    let mut loads = [0.0_f64; 3];
    let count = unsafe { libc::getloadavg(loads.as_mut_ptr(), 3) };
    (count >= 1).then_some(loads[0])
}

fn host_port() -> libc::host_t {
    static HOST: OnceLock<libc::host_t> = OnceLock::new();
    *HOST.get_or_init(|| {
        #[expect(
            deprecated,
            reason = "libc points to the mach2 crate; one cached host port does not justify a new dependency"
        )]
        let host = unsafe { libc::mach_host_self() };
        host
    })
}

pub(super) fn cpu_ticks() -> Option<(u64, u64)> {
    let mut info = libc::host_cpu_load_info {
        cpu_ticks: [0; libc::CPU_STATE_MAX as usize],
    };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    let status = unsafe {
        libc::host_statistics(
            host_port(),
            libc::HOST_CPU_LOAD_INFO,
            (&raw mut info).cast(),
            &raw mut count,
        )
    };
    if status != libc::KERN_SUCCESS {
        return None;
    }
    let ticks = info.cpu_ticks.map(u64::from);
    Some((ticks[libc::CPU_STATE_IDLE as usize], ticks.iter().sum()))
}

fn children(pid: libc::pid_t) -> Vec<libc::pid_t> {
    let mut buffer = vec![0 as libc::pid_t; MAX_CHILDREN];
    let capacity = libc::c_int::try_from(buffer.len() * size_of::<libc::pid_t>()).unwrap_or(0);
    let Ok(parent) = u32::try_from(pid) else {
        return Vec::new();
    };
    let bytes = unsafe {
        libc::proc_listpids(PROC_PPID_ONLY, parent, buffer.as_mut_ptr().cast(), capacity)
    };
    let count = usize::try_from(bytes).unwrap_or(0) / size_of::<libc::pid_t>();
    buffer.truncate(count.min(MAX_CHILDREN));
    buffer.retain(|child| *child > 0 && *child != pid);
    buffer
}

fn phys_footprint(pid: libc::pid_t) -> Option<u64> {
    let mut info = MaybeUninit::<libc::rusage_info_v4>::zeroed();
    let status =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, info.as_mut_ptr().cast()) };
    (status == 0).then(|| unsafe { info.assume_init() }.ri_phys_footprint)
}

pub(super) fn footprint() -> Option<Footprint> {
    let own = libc::pid_t::try_from(std::process::id()).ok()?;
    let total = phys_footprint(own)?;
    let mut queue = VecDeque::from(children(own));
    let mut seen = 0_usize;
    let mut agents: Option<u64> = None;
    while let Some(pid) = queue.pop_front() {
        seen += 1;
        if seen > MAX_PROCESSES {
            break;
        }
        if let Some(bytes) = phys_footprint(pid) {
            agents = Some(agents.unwrap_or(0).saturating_add(bytes));
        }
        queue.extend(children(pid));
    }
    Some(Footprint {
        total: total.saturating_add(agents.unwrap_or(0)),
        agents,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_live_system_values() {
        assert!(memory_pressure_level().is_some_and(|level| level >= 1));
        assert!(load_average().is_some_and(|load| load >= 0.0));
        let (idle, total) = cpu_ticks().unwrap_or_default();
        assert!(total > 0 && idle <= total);
        let usage = footprint().unwrap_or(Footprint {
            total: 0,
            agents: None,
        });
        assert!(usage.total > 0);
    }

    #[test]
    fn counts_child_processes() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("5")
            .spawn()
            .unwrap_or_else(|error| panic!("spawn sleep: {error}"));
        let usage = footprint();
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            usage
                .and_then(|usage| usage.agents)
                .is_some_and(|bytes| bytes > 0)
        );
    }
}
