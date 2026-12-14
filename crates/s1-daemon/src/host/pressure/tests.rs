use super::*;

use HostPressureLevel::{Elevated, None as Calm, Severe};

fn memory(full: f64) -> Sample {
    Sample {
        memory_full: Some(full),
        ..Sample::default()
    }
}

fn load(per_cpu: f64, idle: f64) -> Sample {
    Sample {
        load_per_cpu: Some(per_cpu),
        cpu_idle: Some(idle),
        ..Sample::default()
    }
}

fn volume(free_gib: u64, total_gib: u64) -> Volume {
    Volume {
        free: free_gib * GIB,
        total: total_gib * GIB,
    }
}

fn darwin(level: i32) -> Sample {
    Sample {
        darwin: true,
        darwin_memory_level: Some(level),
        ..Sample::default()
    }
}

#[test]
fn psi_levels_leave_only_well_below_their_entry() {
    let severe = next_levels(Levels::default(), &memory(10.0));
    assert_eq!(severe.memory, Severe);
    assert_eq!(next_levels(severe, &memory(4.1)).memory, Severe);
    let eased = next_levels(severe, &memory(3.9));
    assert_eq!(eased.memory, Elevated);
    assert_eq!(next_levels(eased, &memory(0.9)).memory, Elevated);
    assert_eq!(next_levels(eased, &memory(0.7)).memory, Calm);
    assert_eq!(next_levels(Levels::default(), &memory(1.9)).memory, Calm);
}

#[test]
fn memory_some_alone_never_reaches_severe() {
    let sample = Sample {
        memory_some: Some(99.0),
        ..Sample::default()
    };
    assert_eq!(next_levels(Levels::default(), &sample).memory, Elevated);
}

#[test]
fn waiting_work_is_overload_only_while_the_cpus_are_busy() {
    assert_eq!(next_levels(Levels::default(), &load(3.5, 0.5)).cpu, Calm);
    let severe = next_levels(Levels::default(), &load(3.5, 0.05));
    assert_eq!(severe.cpu, Severe);
    assert_eq!(next_levels(severe, &load(3.5, 0.2)).cpu, Severe);
    assert_eq!(next_levels(severe, &load(3.5, 0.3)).cpu, Calm);
    assert_eq!(
        next_levels(Levels::default(), &load(2.0, 0.05)).cpu,
        Elevated
    );
}

#[test]
fn cpu_psi_wins_over_load_and_keeps_its_own_thresholds() {
    let sample = Sample {
        cpu_some: Some(61.0),
        load_per_cpu: Some(0.1),
        cpu_idle: Some(0.05),
        ..Sample::default()
    };
    assert_eq!(next_levels(Levels::default(), &sample).cpu, Severe);
    let without_idle = Sample {
        cpu_idle: None,
        ..sample
    };
    assert_eq!(next_levels(Levels::default(), &without_idle).cpu, Severe);
}

#[test]
fn unread_kinds_keep_their_level() {
    let previous = Levels {
        memory: Severe,
        cpu: Elevated,
        io: Severe,
        disk: Elevated,
    };
    assert_eq!(next_levels(previous, &Sample::default()), previous);
}

#[test]
fn io_uses_full_stall_thresholds() {
    let sample = |full| Sample {
        io_full: Some(full),
        ..Sample::default()
    };
    assert_eq!(next_levels(Levels::default(), &sample(31.0)).io, Severe);
    assert_eq!(next_levels(Levels::default(), &sample(11.0)).io, Elevated);
    assert_eq!(next_levels(Levels::default(), &sample(9.0)).io, Calm);
}

#[test]
fn disk_uses_the_smaller_limit_and_hysteresis() {
    assert_eq!(disk_level(Calm, volume(4, 200)), Severe);
    assert_eq!(disk_level(Calm, volume(4, 64)), Elevated);
    assert_eq!(disk_level(Calm, volume(5, 200)), Elevated);
    assert_eq!(disk_level(Severe, volume(6, 200)), Severe);
    assert_eq!(disk_level(Severe, volume(7, 200)), Elevated);
    assert_eq!(disk_level(Calm, volume(19, 200)), Elevated);
    assert_eq!(disk_level(Elevated, volume(24, 200)), Elevated);
    assert_eq!(disk_level(Elevated, volume(26, 200)), Calm);
    assert_eq!(disk_level(Calm, volume(25, 100)), Calm);
}

#[test]
fn the_volume_under_most_pressure_decides() {
    let severe = volume(3, 100);
    let tight = volume(2, 30);
    assert_eq!(disk_level(Calm, tight), Elevated);
    assert_eq!(worst_volume(Calm, [tight, severe]), Some(severe));
    assert_eq!(
        worst_volume(Calm, [volume(50, 100), volume(40, 100)]),
        Some(volume(40, 100))
    );
    assert_eq!(worst_volume(Calm, []), None);
}

#[test]
fn a_kind_unread_six_times_clears() {
    let mut tracker = Tracker::default();
    assert_eq!(tracker.observe(&memory(20.0), 0, || None).memory, Severe);
    for at in 1..6 {
        assert_eq!(
            tracker.observe(&Sample::default(), at, || None).memory,
            Severe
        );
    }
    assert_eq!(tracker.observe(&Sample::default(), 6, || None).memory, Calm);
}

#[test]
fn an_episode_keeps_its_start_until_a_gap_nobody_watched() {
    let mut tracker = Tracker::default();
    let first = tracker.observe(&memory(20.0), 1_000, || None);
    assert_eq!(first.severe_since.memory, Some(1_000));
    let later = tracker.observe(&memory(20.0), 6_000, || None);
    assert_eq!(later.severe_since.memory, Some(1_000));
    let resumed = tracker.observe(&memory(20.0), 60_000, || None);
    assert_eq!(resumed.severe_since.memory, Some(60_000));
    let cleared = tracker.observe(&memory(1.0), 65_000, || None);
    assert_eq!(cleared.memory, Elevated);
    assert_eq!(cleared.severe_since.memory, None);
}

#[test]
fn free_space_is_reported_coarsely_and_only_under_pressure() {
    let mut tracker = Tracker::default();
    let sample = |free| Sample {
        disk: Some(Volume {
            free,
            total: 500 * GIB,
        }),
        ..Sample::default()
    };
    let low = tracker.observe(&sample(3 * GIB + 7), 0, || None);
    assert_eq!(low.disk, Severe);
    assert_eq!(low.disk_free_bytes, Some(3 * GIB + 256 * 1024 * 1024));
    assert_eq!(
        round_coarsely(3 * GIB + 7),
        round_coarsely(3 * GIB + 100 * 1024 * 1024)
    );
    let calm = tracker.observe(&sample(200 * GIB), 5_000, || None);
    assert_eq!(calm.disk_free_bytes, None);
}

#[test]
fn mac_memory_warns_only_above_the_footprint_limit() {
    let mut tracker = Tracker::default();
    let quiet = tracker.observe(&darwin(4), 0, || {
        Some(Footprint {
            total: 4 * GIB,
            agents: Some(3 * GIB),
        })
    });
    assert_eq!(quiet.mac_memory, Some(MacMemoryPressure { warning: None }));
    assert!(quiet.warnings().is_empty());

    let heavy = || {
        Some(Footprint {
            total: 9 * GIB,
            agents: Some(8 * GIB + 1),
        })
    };
    let elevated = tracker.observe(&darwin(2), 5_000, heavy);
    let warning = elevated.mac_memory.and_then(|memory| memory.warning);
    assert_eq!(
        warning,
        Some(MacMemoryWarning {
            since: 5_000,
            agent_bytes: Some(9 * GIB),
        })
    );
    let still = tracker.observe(&darwin(2), 10_000, heavy);
    assert_eq!(still.episode(HostPressureKind::Memory), Some(5_000));
    let critical = tracker.observe(&darwin(4), 15_000, heavy);
    assert_eq!(critical.episode(HostPressureKind::Memory), Some(15_000));
}

#[test]
fn mac_memory_skips_the_footprint_while_calm() {
    let mut tracker = Tracker::default();
    let calm = tracker.observe(&darwin(1), 0, || unreachable!());
    assert_eq!(calm.mac_memory, None);
    let linux = tracker.observe(&memory(20.0), 5_000, || unreachable!());
    assert_eq!(linux.mac_memory, None);
}
