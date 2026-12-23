use super::*;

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
        left_out: false,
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
