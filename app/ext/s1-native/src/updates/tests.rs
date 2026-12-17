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
        machines,
        app_percent: None,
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

    let mut ready = run(vec![machine("local", Progress::Agents, false)]);
    ready.phase = RunPhase::Ready;
    assert!(!detachable(&fleet, &ready));

    fleet.run_app_target = Some("2.0.0".into());
    assert!(!detachable(&fleet, &providers_only));
}

#[test]
fn ready_batch_accepts_only_one_click_for_the_displayed_run_and_interruption_count() {
    let mut plan = core::plan(
        VERSION,
        ReleaseChannel::Stable,
        Some(core::AppUpdate::app("9.0.0")),
        &[],
    );
    plan.machines.push(core::MachinePlan {
        id: LOCAL.into(),
        label: "Local".into(),
        current: Some(VERSION.into()),
        daemon: None,
        skip: None,
        channel: Some(ReleaseChannel::Stable),
        agents: vec![],
        running: 0,
        mismatch: false,
        update_available: false,
        restarts_with_app: true,
    });
    let mut fleet = Fleet {
        run_id: 7,
        run: Some(Run::new(&plan, 0)),
        pending: Some(core::Batch::new(plan.clone())),
        ..Fleet::default()
    };
    assert!(take_pending(&mut fleet, &plan, 7, Some(0)).is_err());
    fleet.run.as_mut().unwrap().apply(Event::Ready, 1);
    assert!(take_pending(&mut fleet, &plan, 6, Some(0)).is_err());
    assert!(take_pending(&mut fleet, &plan, 7, None).is_err());
    plan.machines[0].running = 1;
    assert!(take_pending(&mut fleet, &plan, 7, Some(0)).is_err());
    assert_eq!(fleet.run.as_ref().unwrap().phase, RunPhase::Ready);
    assert!(take_pending(&mut fleet, &plan, 7, Some(1)).is_ok());
    assert_eq!(fleet.run.as_ref().unwrap().phase, RunPhase::Installing);
    assert!(take_pending(&mut fleet, &plan, 7, Some(1)).is_err());
}
