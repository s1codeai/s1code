use super::*;
use s1_client_core::updates::{DaemonAction, DaemonTarget, MachineRun};

fn machine(id: &str, progress: Progress, daemon: bool) -> MachineRun {
    MachineRun {
        id: id.into(),
        label: id.into(),
        target: daemon.then(|| DaemonTarget {
            action: DaemonAction::Update,
            version: "2.0.0".into(),
            channel: ReleaseChannel::Stable,
            staging: false,
        }),
        started_at: 0,
        progress,
        agents_updated: 0,
        agent_failures: Vec::new(),
        daemon_updated: false,
        daemon_failure: None,
    }
}

fn run(machines: Vec<MachineRun>) -> Run {
    Run {
        phase: RunPhase::Updating,
        restart_at: None,
        machines,
        app_percent: None,
        postponed: false,
        app_failure: None,
    }
}

#[test]
fn detaching_is_refused_when_a_restart_would_cut_a_provider_install() {
    let mut fleet = Fleet::default();
    let providers_only = run(vec![
        machine("local", Progress::Agents, false),
        machine("remote", Progress::Downloading, true),
    ]);
    assert!(detachable(&fleet, &providers_only));

    let restarting = run(vec![machine("remote", Progress::Agents, true)]);
    assert!(!detachable(&fleet, &restarting));

    let finished = run(vec![machine("local", Progress::Done, false)]);
    assert!(!detachable(&fleet, &finished));

    let mut countdown = run(vec![machine("local", Progress::Agents, false)]);
    countdown.phase = RunPhase::Countdown;
    assert!(!detachable(&fleet, &countdown));

    fleet.run_app_target = Some("2.0.0".into());
    assert!(!detachable(&fleet, &providers_only));
}
