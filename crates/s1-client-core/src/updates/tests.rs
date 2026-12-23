use std::cell::RefCell;
use std::future;

use futures::{StreamExt, stream};
use s1_protocol::{
    ErrorCode,
    model::AgentInfo,
    ops::HelloResult,
    update::{
        AgentUpdateState, AgentUpdateStatus, DaemonInstallation, DaemonUpdateAccepted,
        DaemonUpdateParams, DaemonUpdatePhase, DaemonUpdateState, DesktopUpdateCapability,
        DesktopUpdateFailure, DesktopUpdateId, DesktopUpdatePhase, DesktopUpdateState,
        DesktopUpdateStatus, DesktopUpdateTarget, ReleaseChannel, RollbackReason,
        UpdateCapabilities, UpdateOutcome, UpdateOutcomeStatus,
    },
};

use super::*;

fn hello(version: &str) -> HelloResult {
    HelloResult {
        session_access: None,
        daemon_version: version.to_owned(),
        daemon_name: "Host".into(),
        machine_label: None,
        environment_id: None,
        version: s1_protocol::PROTOCOL_VERSION,
        capabilities: Default::default(),
        forge_access: None,
        settings_write: true,
        update: UpdateCapabilities {
            installation: Some(DaemonInstallation::Service),
            self_update: true,
            staging: true,
            agent_update: true,
            channel: Some(ReleaseChannel::Stable),
            ..Default::default()
        },
        update_outcome: None,
    }
}

fn machine<'a>(id: &'a str, hello: &'a HelloResult) -> Machine<'a> {
    Machine {
        id,
        label: id,
        version: None,
        connection: Connection::Connected,
        hello: Some(hello),
        maintenance: None,
        agent_updates: true,
        daemon_updates: true,
        bundled_here: false,
        daemon_update: None,
        desktop_update: None,
        agents: &[],
        running: 2,
    }
}

fn agent(id: &str, command: &str, can_update: bool) -> AgentInfo {
    serde_json::from_value(serde_json::json!({
        "agent_id": id,
        "name": id,
        "available": true,
        "status": "ready",
        "kind": "fake",
        "version_advisory": {
            "status": "behind_latest",
            "current_version": "1.0.0",
            "latest_version": "1.1.0",
            "install_method": "npm",
            "update_command": command,
            "can_update": can_update
        }
    }))
    .unwrap()
}

#[test]
fn updates_plan_ranks_bundle_daemons_and_leaves_providers_out() {
    let old = hello("1.0.0");
    let current = hello("1.2.0");
    let mut bundle = hello("1.3.0");
    bundle.update.installation = Some(DaemonInstallation::AppBundled);
    let outdated = [agent("Fake", "install", true)];
    let mut agents = machine("Agents", &current);
    agents.agents = &outdated;
    let mut off = machine("Disabled", &old);
    off.connection = Connection::TurnedOff;
    let mut local = machine("This app", &bundle);
    local.bundled_here = true;
    let fleet = plan(
        "1.2.0",
        ReleaseChannel::Stable,
        None,
        &[off, agents, machine("Server", &old), local],
    );
    assert_eq!(
        fleet
            .machines
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["This app", "Server", "Agents", "Disabled"]
    );
    assert_eq!(
        fleet.agent_targets(None, None).collect::<Vec<_>>(),
        [("Agents", "Fake")]
    );
    assert_eq!(fleet.agent_targets(Some("Server"), None).count(), 0);
    assert_eq!(fleet.agent_targets(None, Some("Other")).count(), 0);
    assert!(
        fleet
            .update_keys()
            .iter()
            .all(|key| !key.contains("Agents"))
    );
    assert!(!fleet.machines[0].mismatch);
    assert_eq!(
        fleet.machines[0].daemon.as_ref().unwrap().action,
        DaemonAction::RestartBundled
    );
    assert!(fleet.machines[1].mismatch);
    assert_eq!(fleet.machines[3].skip, Some(Skip::TurnedOff));
    assert_eq!(fleet.interrupted(), 4);
    assert_eq!(Run::new(&fleet, 0).machines.len(), 2);
}

#[test]
fn updates_keys_name_each_offered_target_and_skip_manual_ones() {
    let server = hello("1.2.0");
    let mut bundle = hello("1.2.0");
    bundle.update.installation = Some(DaemonInstallation::AppBundled);
    let mut manual = agent("Manual", "brew upgrade manual", false);
    manual.kind = s1_protocol::model::AgentKind::Codex;
    let outdated = [agent("Fake", "install", true), manual];
    let mut remote = machine("Server", &server);
    remote.agents = &outdated;
    let mut local = machine("This app", &bundle);
    local.bundled_here = true;
    let fleet = plan(
        "1.2.0",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("1.4.0")),
        &[local, remote],
    );
    assert_eq!(
        fleet.update_keys(),
        [r#"["app","1.4.0"]"#, r#"["daemon","Server","1.4.0"]"#]
    );
    assert_eq!(
        fleet.agent_targets(None, None).collect::<Vec<_>>(),
        [("Server", "Fake")]
    );
    assert!(fleet.has_updates());

    let mut download = AppUpdate::app("1.4.0");
    download.can_install = false;
    let nothing = plan("1.2.0", ReleaseChannel::Stable, Some(download), &[]);
    assert!(nothing.update_keys().is_empty());
    assert!(!nothing.has_updates());
}

#[tokio::test]
async fn update_interruptions_are_rechecked_for_the_prepared_targets_at_activation() {
    let old = hello("1.0.0");
    let mut remote = machine("remote", &old);
    remote.running = 0;
    let planned = plan("1.2.0", ReleaseChannel::Stable, None, &[remote]);
    let mut batch = Batch::new(planned.clone());
    batch.prepare(&Script::new(&planned)).await;
    assert_eq!(batch.interrupted(&planned), 0);
    let live = plan(
        "1.2.0",
        ReleaseChannel::Stable,
        None,
        &[machine("remote", &old), machine("new", &old)],
    );
    assert_eq!(batch.interrupted(&live), 2);
}

#[test]
fn updates_plan_skips_in_availability_order() {
    let old = hello("1.0.0");
    let busy = DaemonUpdateState {
        target_version: "1.2.0".into(),
        phase: DaemonUpdatePhase::Downloading,
        progress_percent: Some(10),
        failure: None,
    };
    for (connection, expected) in [
        (Connection::TurnedOff, Skip::TurnedOff),
        (Connection::ConnectionError, Skip::ConnectionError),
        (Connection::NotConnected, Skip::NotConnected),
        (Connection::Loading, Skip::Loading),
        (Connection::Connected, Skip::NoPermission),
    ] {
        let mut row = machine("Host", &old);
        row.connection = connection;
        row.daemon_updates = false;
        row.daemon_update = Some(&busy);
        let planned = plan("1.2.0", ReleaseChannel::Stable, None, &[row]);
        assert_eq!(planned.machines[0].skip, Some(expected));
        let offline = matches!(expected, Skip::ConnectionError | Skip::NotConnected);
        assert_eq!(planned.machines[0].left_out, offline);
    }
    let mut current = machine("Host", &old);
    current.connection = Connection::NotConnected;
    assert!(!plan("1.0.0", ReleaseChannel::Stable, None, &[current]).machines[0].left_out);
    let mut no_service = old.clone();
    no_service.update.self_update = false;
    let mut wrapped = no_service.clone();
    wrapped.update.installation = Some(DaemonInstallation::AppBundled);
    let mut other_channel = old.clone();
    other_channel.update.channel = Some(ReleaseChannel::Nightly);
    for (hello, state, expected) in [
        (&old, Some(&busy), Skip::AlreadyUpdating),
        (&no_service, None, Skip::ManualUpdate),
        (&wrapped, None, Skip::UpdateOnThatMachine),
        (&other_channel, None, Skip::OtherChannel),
    ] {
        let mut row = machine("Host", hello);
        row.daemon_update = state;
        assert_eq!(
            plan("1.2.0", ReleaseChannel::Stable, None, &[row]).machines[0].skip,
            Some(expected)
        );
    }
}

#[test]
fn updates_never_advance_servers_past_the_installable_desktop_release() {
    let server = hello("1.2.0");
    for (app, target) in [
        (None, "1.2.0"),
        (Some(AppUpdate::app("1.1.0")), "1.2.0"),
        (Some(AppUpdate::app("1.4.0-nightly.1")), "1.2.0"),
        (Some(AppUpdate::app("1.4.0")), "1.4.0"),
    ] {
        let fleet = plan(
            "1.2.0",
            ReleaseChannel::Stable,
            app,
            &[machine("remote", &server)],
        );
        assert_eq!(fleet.target, target);
        assert_eq!(fleet.has_updates(), target != "1.2.0");
    }
}

#[test]
fn updates_offer_only_nightlies_newer_than_the_running_app() {
    for (current, target, newer) in [
        ("0.1.1", "0.1.0-nightly.20261209.4", false),
        ("0.1.1", "0.1.1-nightly.20261212.5", false),
        ("0.1.1", "0.1.2-nightly.20261212.5", true),
        (
            "0.1.0-nightly.20261209.4",
            "0.1.0-nightly.20261209.10",
            true,
        ),
        ("0.1.0-nightly.20261209.4", "0.1.0", true),
        ("0.1.1", "v0.1.1", false),
        ("0.1.1", "not-a-version", false),
    ] {
        assert_eq!(behind(current, target), newer, "{current} -> {target}");
    }
}

#[test]
fn updates_agent_groups_require_the_same_actionable_command() {
    let daemon = hello("1.2.0");
    for (second, allowed) in [
        (agent("Second", "install", true), true),
        (agent("Second", "different install", true), false),
        (agent("Second", "install", false), false),
    ] {
        let agents = [agent("First", "install", true), second];
        let mut host = machine("Agent host", &daemon);
        host.agents = &agents;
        let fleet = plan("1.2.0", ReleaseChannel::Stable, None, &[host]);
        assert!(
            fleet.machines[0]
                .agents
                .iter()
                .all(|agent| agent.one_click == allowed)
        );
    }
}

fn outcome(id: &str, status: UpdateOutcomeStatus) -> UpdateOutcome {
    UpdateOutcome {
        id: id.into(),
        from_version: "1.0.0".into(),
        target_version: "1.2.0".into(),
        status,
        reason: None,
    }
}

fn connection(
    epoch: u64,
    online: bool,
    version: &str,
    outcome: Option<UpdateOutcome>,
) -> Handshake {
    let mut h = hello(version);
    h.update_outcome = outcome;
    Handshake {
        epoch,
        online,
        hello: Some(h),
    }
}

#[tokio::test]
async fn updates_wait_for_matching_committed_outcome_after_snapshot() {
    let committed = outcome("accepted", UpdateOutcomeStatus::Committed);
    let scripted = stream::iter([
        connection(3, true, "1.0.0", Some(committed.clone())),
        connection(4, false, "1.2.0", Some(committed.clone())),
        connection(
            4,
            true,
            "1.2.0",
            Some(outcome("old", UpdateOutcomeStatus::Committed)),
        ),
        connection(5, true, "1.2.0", Some(committed)),
    ]);
    assert_eq!(
        wait_for_restart(scripted, future::pending(), 3, "1.2.0", Some("accepted")).await,
        Ok(())
    );
}

#[tokio::test]
async fn updates_match_rollback_and_failed_outcomes_and_reject_wrong_versions() {
    for (status, version, failure) in [
        (
            UpdateOutcomeStatus::RolledBack,
            "1.0.0",
            Problem::RolledBack(Some(RollbackReason::PreparedTimeout)),
        ),
        (
            UpdateOutcomeStatus::Failed,
            "1.0.0",
            Problem::OutcomeFailed(Some(RollbackReason::PreparedTimeout)),
        ),
        (
            UpdateOutcomeStatus::Committed,
            "1.0.1",
            Problem::WrongVersion,
        ),
    ] {
        let mut result = outcome("accepted", status);
        result.reason = Some(RollbackReason::PreparedTimeout);
        let scripted = stream::iter([connection(2, true, version, Some(result))]);
        assert_eq!(
            wait_for_restart(scripted, future::pending(), 1, "1.2.0", Some("accepted")).await,
            Err(failure)
        );
    }
}

#[tokio::test]
async fn updates_time_out_the_missing_outcome_without_accepting_the_version_alone() {
    let scripted = stream::iter([connection(2, true, "1.2.0", None)]).chain(stream::pending());
    assert_eq!(
        wait_for_restart(scripted, future::ready(()), 1, "1.2.0", Some("accepted")).await,
        Err(Problem::Timeout)
    );
}

struct Script {
    trace: RefCell<Vec<String>>,
    run: RefCell<Run>,
    desktop_failures: RefCell<std::collections::BTreeMap<String, DesktopUpdateFailure>>,
    desktop_commit_failures: RefCell<std::collections::VecDeque<DesktopUpdateFailure>>,
    #[cfg(feature = "net")]
    recovery: Option<Recovery>,
}

#[cfg(feature = "net")]
struct Recovery {
    maintenance: crate::net::DaemonClient,
    normal: crate::net::DaemonClient,
    protocol: s1_protocol::ProtocolVersion,
}

impl Script {
    fn new(plan: &Plan) -> Self {
        Self {
            trace: RefCell::default(),
            run: RefCell::new(Run::new(plan, 0)),
            desktop_failures: RefCell::default(),
            desktop_commit_failures: RefCell::default(),
            #[cfg(feature = "net")]
            recovery: None,
        }
    }

    async fn execute(&self, plan: Plan) {
        let mut batch = Batch::new(plan);
        self.event(batch.prepare(self).await);
        if self.run.borrow().phase == RunPhase::Ready {
            self.event(Event::Installing);
            self.event(batch.install(self).await);
        }
    }

    fn record(&self, operation: String) {
        self.trace.borrow_mut().push(operation);
    }
}

impl UpdateHost for Script {
    async fn daemon(
        &self,
        env: &str,
        params: DaemonUpdateParams,
    ) -> Result<DaemonUpdateAccepted, Problem> {
        self.record(format!(
            "{} {env}",
            if params.stage_only { "stage" } else { "update" }
        ));
        #[cfg(feature = "net")]
        if let Some(recovery) = &self.recovery {
            return recovery
                .maintenance
                .request::<s1_protocol::ops::DaemonUpdate>(&params)
                .await
                .map_err(Problem::from);
        }
        if env == "failed" && !params.stage_only || env == "unstaged" && params.stage_only {
            return Err(Problem::Rpc(ErrorCode::UpdateFailed));
        }
        Ok(DaemonUpdateAccepted {
            target_version: params.target_version,
            update_id: (!params.stage_only).then(|| env.to_owned()),
            staged_only: params.stage_only,
        })
    }

    async fn prepare_desktop(
        &self,
        env: &str,
        target: DesktopUpdateTarget,
    ) -> Result<DesktopUpdateId, Problem> {
        self.record(format!("prepare desktop {env} {}", target.target_version));
        let id = DesktopUpdateId {
            update_id: env.to_owned(),
        };
        let mut state = desktop_state(env, target, DesktopUpdatePhase::Ready);
        if let Some(failure) = self.desktop_failures.borrow_mut().remove(env) {
            state.phase = DesktopUpdatePhase::Failed;
            state.failure = Some(failure);
        }
        wait_for_desktop_phase(
            stream::iter([(connection(1, true, "1.0.0", None), Some(state))]),
            future::pending(),
            1,
            &id,
            DesktopUpdatePhase::Ready,
        )
        .await?;
        Ok(id)
    }

    async fn commit_desktop(
        &self,
        env: &str,
        update: DesktopUpdateId,
        target: &str,
    ) -> Result<(), Problem> {
        self.record(format!("commit desktop {env}"));
        if let Some(failure) = self.desktop_commit_failures.borrow_mut().pop_front() {
            return Err(Problem::Desktop(failure));
        }
        assert_eq!(update.update_id, env);
        let result = wait_for_desktop_version(
            stream::iter([
                (connection(1, false, "1.0.0", None), None),
                (connection(2, true, target, None), None),
            ]),
            future::pending(),
            future::pending::<()>,
            1,
            &update,
            target,
        )
        .await;
        self.record(format!("reconnect desktop {env}"));
        result
    }

    async fn restart(&self, env: &str) -> Result<(), ErrorCode> {
        self.record(format!("restart {env}"));
        Ok(())
    }

    fn handshake(&self, _env: &str) -> Handshake {
        #[cfg(feature = "net")]
        if self.recovery.is_some() {
            return Handshake {
                epoch: 0,
                online: false,
                hello: None,
            };
        }
        connection(1, true, "1.0.0", None)
    }

    async fn wait(
        &self,
        env: &str,
        epoch: u64,
        target: &str,
        id: Option<&str>,
    ) -> Result<(), Problem> {
        self.record(format!("reconnect {env}"));
        #[cfg(feature = "net")]
        if let Some(recovery) = &self.recovery {
            use s1_protocol::ops::{Hello, HelloParams};
            let hello = recovery
                .normal
                .request::<Hello>(&HelloParams {
                    version: recovery.protocol,
                    client_name: "test".into(),
                    client_version: target.into(),
                    joins_parts: false,
                })
                .await
                .map_err(Problem::from)?;
            recovery
                .protocol
                .negotiate(hello.version)
                .map_err(Problem::from)?;
            let scripted = stream::iter([Handshake {
                epoch: 1,
                online: true,
                hello: Some(hello),
            }]);
            return wait_for_restart(scripted, future::pending(), epoch, target, id).await;
        }
        let scripted = stream::iter([connection(
            2,
            true,
            target,
            id.map(|id| outcome(id, UpdateOutcomeStatus::Committed)),
        )]);
        wait_for_restart(scripted, future::pending(), epoch, target, id).await
    }

    fn event(&self, event: Event<'_>) {
        self.run.borrow_mut().apply(event, 0);
    }

    async fn download_app(&self, _app: &AppUpdate) -> Result<(), Problem> {
        self.record("download app".into());
        Ok(())
    }

    async fn install_app(&self, _app: &AppUpdate) -> Result<(), Problem> {
        self.record("install app".into());
        Ok(())
    }
}

#[cfg(feature = "net")]
#[tokio::test(start_paused = true)]
async fn older_daemon_updates_over_maintenance_then_commits_on_normal_hello() {
    use crate::net::{DaemonClient, remote::maintenance::handshake};
    use s1_protocol::ops::{DaemonReleaseGet, DaemonUpdate, Hello};
    use s1_protocol::update::{DaemonReleaseQuery, ProtocolMismatchData};
    use s1_protocol::{Op, ProtocolVersion, Request, Response, ServerMessage};
    use s1_transport::Connection as Transport;

    let older = ProtocolVersion { major: 1, minor: 0 };
    let protocol = ProtocolVersion { major: 2, minor: 0 };
    let (client, old_server) = tokio::io::duplex(4096);
    let (normal, new_server) = tokio::io::duplex(4096);
    let daemon = async {
        let mut old_server = Transport::new(old_server);
        let request: Request = old_server.recv_json().await.unwrap().unwrap();
        assert_eq!(request.op, Hello::NAME);
        let version = request.params::<Hello>().unwrap().version;
        let error = ProtocolMismatchData {
            daemon_version: "1.0.0".into(),
            protocol_version: older,
            update: hello("1.0.0").update,
        }
        .add_to_error(older.negotiate(version).unwrap_err())
        .unwrap();
        old_server
            .send_json(&ServerMessage::Response(Response::failure(
                request.id, error,
            )))
            .await
            .unwrap();
        let request: Request = old_server.recv_json().await.unwrap().unwrap();
        assert_eq!(request.op, DaemonReleaseGet::NAME);
        let release = s1_protocol::update::DaemonRelease {
            version: "3.0.0".into(),
            channel: ReleaseChannel::Stable,
        };
        old_server
            .send_json(&ServerMessage::Response(Response::from_result(
                request.id,
                Ok(Some(release)),
            )))
            .await
            .unwrap();
        for stage in [true, false] {
            let request: Request = old_server.recv_json().await.unwrap().unwrap();
            assert_eq!(request.op, DaemonUpdate::NAME);
            let params = request.params::<DaemonUpdate>().unwrap();
            assert_eq!(params.target_version, "1.2.0");
            assert_eq!(params.stage_only, stage);
            let result = DaemonUpdateAccepted {
                target_version: params.target_version,
                staged_only: stage,
                update_id: (!stage).then(|| "recovery".into()),
            };
            old_server
                .send_json(&ServerMessage::Response(Response::from_result(
                    request.id,
                    Ok(result),
                )))
                .await
                .unwrap();
        }
        drop(old_server);
        let mut new_server = Transport::new(new_server);
        let request: Request = new_server.recv_json().await.unwrap().unwrap();
        assert_eq!(request.op, Hello::NAME);
        let mut ready = hello("1.2.0");
        ready.version = protocol
            .negotiate(request.params::<Hello>().unwrap().version)
            .unwrap();
        ready.update_outcome = Some(outcome("recovery", UpdateOutcomeStatus::Committed));
        new_server
            .send_json(&ServerMessage::Response(Response::from_result(
                request.id,
                Ok(ready),
            )))
            .await
            .unwrap();
    };
    let controller = async {
        let mut client = Transport::new(client);
        let info = handshake(&mut client, "host", protocol).await.unwrap();
        let (maintenance, _events) = DaemonClient::over(client);
        let release = maintenance
            .request::<DaemonReleaseGet>(&DaemonReleaseQuery {
                channel: ReleaseChannel::Stable,
            })
            .await
            .unwrap();
        assert_eq!(release.unwrap().version, "3.0.0");
        let prior = hello("1.0.0");
        let mut old = machine("old", &prior);
        old.connection =
            Connection::incompatible(protocol.major, info.protocol_version.major).unwrap();
        old.hello = None;
        old.maintenance = Some(&info);
        let stale = [agent("fake", "install", true)];
        old.agents = &stale;
        let previous_download = DaemonUpdateState {
            target_version: "1.2.0".into(),
            phase: DaemonUpdatePhase::Downloading,
            progress_percent: Some(10),
            failure: None,
        };
        old.daemon_update = Some(&previous_download);
        let mut newer = machine("newer", &prior);
        newer.connection = Connection::incompatible(protocol.major, 3).unwrap();
        let fleet = plan("1.2.0", ReleaseChannel::Stable, None, &[old, newer]);
        assert_eq!(fleet.machines[0].daemon.as_ref().unwrap().version, "1.2.0");
        assert!(fleet.machines[0].agents.is_empty());
        assert_eq!(fleet.machines[1].skip, Some(Skip::ClientUpdateRequired));
        let (normal, _events) = DaemonClient::over(Transport::new(normal));
        let mut host = Script::new(&fleet);
        host.recovery = Some(Recovery {
            maintenance,
            normal,
            protocol,
        });
        host.execute(fleet).await;
        assert_eq!(
            *host.trace.borrow(),
            ["stage old", "update old", "reconnect old"]
        );
        assert!(host.run.borrow().machines[0].daemon_updated);
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(daemon, controller);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn updates_wait_for_manual_activation_before_remote_changes_and_restart_local_last() {
    let daemon = hello("1.0.0");
    let bundled = bundled_desktop();
    let mut local = machine("local", &bundled);
    local.bundled_here = true;
    let mut remote = machine("remote", &daemon);
    let agents = [agent("fake", "install", true)];
    remote.agents = &agents;
    let plan = plan("1.2.0", ReleaseChannel::Stable, None, &[local, remote]);
    let host = Script::new(&plan);
    let mut batch = Batch::new(plan);
    host.event(batch.prepare(&host).await);
    assert_eq!(host.run.borrow().phase, RunPhase::Ready);
    assert_eq!(*host.trace.borrow(), ["stage remote"]);
    host.event(Event::Installing);
    host.event(batch.install(&host).await);
    assert_eq!(
        *host.trace.borrow(),
        [
            "stage remote",
            "update remote",
            "reconnect remote",
            "restart local",
            "reconnect local",
        ]
    );
    assert_eq!(host.run.borrow().phase, RunPhase::Finished);
}

#[tokio::test]
async fn updates_go_on_with_the_other_machines_when_one_cannot_get_ready() {
    let daemon = hello("1.0.0");
    let fleet = plan(
        "1.1.0",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("1.2.0")),
        &[machine("unstaged", &daemon), machine("good", &daemon)],
    );
    let host = Script::new(&fleet);
    let mut batch = Batch::new(fleet.clone());
    host.event(batch.prepare(&host).await);
    assert_eq!(host.run.borrow().phase, RunPhase::Ready);
    assert!(host.run.borrow().app_ready);
    assert_eq!(batch.restart_ids().collect::<Vec<_>>(), ["good"]);
    assert_eq!(batch.interrupted(&fleet), 2);
    host.trace.borrow_mut().clear();
    host.event(Event::Installing);
    host.event(batch.install(&host).await);
    assert_eq!(
        *host.trace.borrow(),
        ["update good", "reconnect good", "install app"]
    );
    {
        let run = host.run.borrow();
        assert_eq!(run.phase, RunPhase::Finished);
        assert!(run.failed());
        let row = |id: &str| run.machines.iter().find(|row| row.id == id).unwrap();
        assert_eq!(
            row("unstaged").daemon_failure,
            Some(Problem::Rpc(ErrorCode::UpdateFailed))
        );
        assert_eq!(row("good").progress, Progress::Done);
    }
    host.trace.borrow_mut().clear();
    host.run.borrow_mut().resume(1);
    host.event(batch.prepare(&host).await);
    assert_eq!(*host.trace.borrow(), ["stage unstaged"]);
    assert_eq!(host.run.borrow().phase, RunPhase::Finished);
}

#[tokio::test]
async fn updates_install_the_app_and_other_machines_when_one_remote_commit_fails() {
    let daemon = hello("1.0.0");
    let plan = plan(
        "1.1.0",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("1.2.0")),
        &[machine("failed", &daemon), machine("good", &daemon)],
    );
    let host = Script::new(&plan);
    let mut batch = Batch::new(plan);
    host.event(batch.prepare(&host).await);
    host.event(batch.install(&host).await);
    {
        let run = host.run.borrow();
        assert!(run.failed());
        let row = |id: &str| run.machines.iter().find(|row| row.id == id).unwrap();
        assert_eq!(row("failed").progress, Progress::Failed);
        assert_eq!(row("good").progress, Progress::Done);
        assert!(row("good").daemon_updated);
    }
    assert_eq!(host.trace.borrow().last().unwrap(), "install app");
    host.trace.borrow_mut().clear();
    host.run.borrow_mut().resume(1);
    host.event(batch.prepare(&host).await);
    assert_eq!(*host.trace.borrow(), ["stage failed"]);
    assert_eq!(host.run.borrow().phase, RunPhase::Ready);
}

#[test]
fn updates_preserve_typed_daemon_rpc_failures() {
    let failure = s1_protocol::update::DaemonUpdateFailure::InsufficientDisk;
    let err = s1_protocol::RpcError::new(ErrorCode::UpdateFailed)
        .with("failure", serde_json::to_value(&failure).unwrap());
    assert_eq!(Problem::from(err), Problem::Daemon(failure));
    assert_eq!(
        Problem::from(s1_protocol::RpcError::new(ErrorCode::InsufficientScope)),
        Problem::Rpc(ErrorCode::InsufficientScope)
    );
}

#[test]
fn updates_show_live_daemon_progress_after_a_previous_run_finishes() {
    let daemon = hello("1.0.0");
    let plan = plan(
        "1.2.0",
        ReleaseChannel::Stable,
        None,
        &[machine("host", &daemon)],
    );
    let mut run = Run::new(&plan, 0);
    let update = DaemonUpdateState {
        target_version: "1.3.0".into(),
        phase: DaemonUpdatePhase::Downloading,
        progress_percent: None,
        failure: None,
    };
    assert_eq!(run.machines[0].daemon_progress(Some(&update)), None);
    run.apply(Event::DaemonFinished("host", Ok(true)), 1);
    run.apply(Event::Finished(None), 2);
    assert_eq!(
        run.machines[0].daemon_progress(Some(&update)),
        Some(Progress::Downloading)
    );
}

#[test]
fn updates_support_forward_channel_switch_and_ota_packages() {
    let nightly_app = AppUpdate::app("0.1.1-nightly.20261210.1");
    let switched = plan(
        "0.1.0",
        ReleaseChannel::Nightly,
        Some(nightly_app.clone()),
        &[],
    );
    assert_eq!(switched.channel, ReleaseChannel::Nightly);
    assert_eq!(switched.app.as_ref(), Some(&nightly_app));
    assert_eq!(switched.target, "0.1.1-nightly.20261210.1");

    let graduated = plan(
        "0.1.1-nightly.20261210.1",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("0.1.1")),
        &[],
    );
    assert_eq!(graduated.channel, ReleaseChannel::Stable);
    assert_eq!(
        graduated.app.as_ref().map(|a| a.version.as_str()),
        Some("0.1.1")
    );

    let downgrade = plan(
        "0.1.1-nightly.20261210.1",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("0.1.0")),
        &[],
    );
    assert!(downgrade.app.is_none());

    let mut manual = AppUpdate::app("0.2.0");
    manual.can_install = false;
    manual.url = "https://github.com/s1codeai/s1code/releases/tag/v0.2.0".into();
    let manual_plan = plan("0.1.0", ReleaseChannel::Stable, Some(manual), &[]);
    assert!(manual_plan.app.is_some());
    assert!(!manual_plan.has_updates());

    let ota = AppUpdate {
        version: "0.1.1".into(),
        kind: AppUpdateKind::Package,
        build: Some(10),
        notes: Some("UI fix".into()),
        url: String::new(),
        can_install: true,
        shell: false,
    };
    let mut bundle = hello("0.1.0");
    bundle.update.installation = Some(DaemonInstallation::AppBundled);
    let mut local = machine("local", &bundle);
    local.bundled_here = true;
    let ota_plan = plan("0.1.1", ReleaseChannel::Stable, Some(ota), &[local]);
    assert!(ota_plan.has_updates());
    assert!(
        ota_plan
            .update_keys()
            .contains(&r#"["package","0.1.1",10]"#.to_owned())
    );
    assert_eq!(
        ota_plan.machines[0]
            .daemon
            .as_ref()
            .map(|target| target.action),
        Some(DaemonAction::RestartBundled)
    );
}

#[test]
fn auto_restart_bundled_policy_respects_upgrade_marker_and_busy_turns() {
    assert!(should_auto_restart_bundled(
        "0.2.0",
        "0.1.0",
        Some(DaemonInstallation::AppBundled),
        Connection::Connected,
        0,
        None,
    ));
    assert!(!should_auto_restart_bundled(
        "0.2.0",
        "0.1.0",
        Some(DaemonInstallation::AppBundled),
        Connection::Connected,
        2,
        None,
    ));
    assert!(should_auto_restart_bundled(
        "0.2.0",
        "0.1.0",
        Some(DaemonInstallation::AppBundled),
        Connection::Connected,
        2,
        Some("0.2.0"),
    ));
    assert!(should_auto_restart_bundled(
        "0.2.0",
        "0.1.0",
        Some(DaemonInstallation::AppBundled),
        Connection::DaemonUpdateRequired,
        3,
        None,
    ));
    assert!(!should_auto_restart_bundled(
        "0.2.0",
        "0.2.0",
        Some(DaemonInstallation::AppBundled),
        Connection::Connected,
        0,
        Some("0.2.0"),
    ));
    assert!(!should_auto_restart_bundled(
        "0.2.0",
        "0.1.0",
        Some(DaemonInstallation::Service),
        Connection::Connected,
        0,
        Some("0.2.0"),
    ));
}

#[test]
fn provider_targets_follow_the_chosen_machine_and_stay_out_of_the_run() {
    let old = hello("1.0.0");
    let outdated = [agent("fake", "install", true)];
    let mut local = machine("local", &old);
    let mut remote = machine("remote", &old);
    local.agents = &outdated;
    remote.agents = &outdated;
    let fleet = plan(
        "1.1.0",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("1.2.0")),
        &[local, remote],
    );
    assert_eq!(
        fleet.agent_targets(None, None).collect::<Vec<_>>(),
        [("local", "fake"), ("remote", "fake")]
    );
    assert_eq!(
        fleet
            .agent_targets(Some("remote"), Some("fake"))
            .collect::<Vec<_>>(),
        [("remote", "fake")]
    );
    assert_eq!(fleet.agent_targets(Some("missing"), None).count(), 0);
    assert_eq!(fleet.agent_targets(None, Some("other")).count(), 0);
    assert!(fleet.update_keys().iter().all(|key| !key.contains("agent")));
}

#[test]
fn a_machine_installing_a_provider_waits_before_its_daemon_restarts() {
    let old = hello("1.0.0");
    let mut installing = agent("fake", "install", true);
    installing.update = Some(AgentUpdateState {
        status: AgentUpdateStatus::Running,
        started_at: None,
        finished_at: None,
        failure: None,
        progress: None,
        output: None,
    });
    let agents = [installing];
    let mut remote = machine("remote", &old);
    remote.agents = &agents;
    let fleet = plan("1.1.0", ReleaseChannel::Stable, None, &[remote]);
    assert_eq!(fleet.machines[0].skip, Some(Skip::AlreadyUpdating));
    assert!(fleet.update_keys().is_empty());
    assert_eq!(fleet.agent_targets(None, None).count(), 0);
}

#[test]
fn full_app_update_accounts_for_bundled_restart_without_a_second_daemon_job() {
    let mut bundled = hello("1.0.0");
    bundled.update.installation = Some(DaemonInstallation::AppBundled);
    let mut local = machine("local", &bundled);
    local.bundled_here = true;
    let fleet = plan(
        "1.0.0",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("1.2.0")),
        &[local],
    );
    assert_eq!(fleet.interrupted(), 2);
    assert!(
        fleet
            .machines
            .iter()
            .all(|machine| machine.daemon.is_none())
    );
    assert_eq!(fleet.update_keys(), [r#"["app","1.2.0"]"#]);
    assert!(!fleet.machines[0].update_available);
}

#[test]
fn package_notice_does_not_share_the_full_app_dismissal() {
    let mut offer = AppUpdate::app("1.2.0");
    offer.kind = AppUpdateKind::Package;
    let fleet = plan("1.2.0", ReleaseChannel::Stable, Some(offer), &[]);
    assert_eq!(fleet.update_keys(), [r#"["package","1.2.0"]"#]);
}

fn desktop_state(
    id: &str,
    target: DesktopUpdateTarget,
    phase: DesktopUpdatePhase,
) -> DesktopUpdateState {
    DesktopUpdateState {
        update_id: id.to_owned(),
        target,
        phase,
        progress_percent: None,
        failure: None,
    }
}

fn bundled_desktop() -> HelloResult {
    let mut bundled = hello("1.0.0");
    bundled.update.installation = Some(DaemonInstallation::AppBundled);
    bundled.update.desktop_update = Some(DesktopUpdateCapability::Available);
    bundled
}

#[test]
fn updates_plan_remote_desktop_using_current_registration_and_count_running_chats() {
    let bundled = bundled_desktop();
    let app = AppUpdate::app("1.2.0");
    let observed = |capability| DesktopUpdateStatus {
        capability,
        update: None,
    };
    for (capability, skip) in [
        (None, Some(Skip::UpdateOnThatMachine)),
        (
            Some(DesktopUpdateCapability::Disabled),
            Some(Skip::DesktopUpdatesDisabled),
        ),
        (Some(DesktopUpdateCapability::Available), None),
    ] {
        let status = observed(capability);
        let mut machine = machine("studio", &bundled);
        machine.desktop_update = Some(&status);
        let fleet = plan(
            "1.1.0",
            ReleaseChannel::Stable,
            Some(app.clone()),
            &[machine],
        );
        let row = &fleet.machines[0];
        assert_eq!(row.skip, skip);
        if skip.is_none() {
            let target = row.daemon.as_ref().unwrap();
            assert_eq!(target.action, DaemonAction::UpdateDesktop);
            assert_eq!(target.version, "1.2.0");
            assert_eq!(fleet.interrupted(), 2);
            assert!(
                fleet
                    .update_keys()
                    .contains(&r#"["desktop","studio","1.2.0"]"#.to_owned())
            );
        } else {
            assert_eq!(fleet.interrupted(), 0);
        }
    }
    let mut remote = machine("studio", &bundled);
    remote.daemon_updates = false;
    let fleet = plan("1.1.0", ReleaseChannel::Stable, Some(app), &[remote]);
    assert_eq!(fleet.machines[0].skip, Some(Skip::NoPermission));
}

#[tokio::test]
async fn updates_prepare_remote_desktops_and_reconnect_before_installing_locally() {
    let bundled = bundled_desktop();
    let mut studio = machine("studio", &bundled);
    let providers = [agent("fake", "install", true)];
    studio.agents = &providers;
    let plan = plan(
        "1.1.0",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("1.2.0")),
        &[studio, machine("broken", &bundled)],
    );
    let host = Script::new(&plan);
    host.desktop_failures
        .borrow_mut()
        .insert("broken".to_owned(), DesktopUpdateFailure::Interrupted);
    let mut batch = Batch::new(plan);
    host.event(batch.prepare(&host).await);
    assert_eq!(
        *host.trace.borrow(),
        [
            "prepare desktop broken 1.2.0",
            "prepare desktop studio 1.2.0",
            "download app"
        ]
    );
    assert!(host.run.borrow().failed());
    host.run.borrow_mut().resume(10);
    host.trace.borrow_mut().clear();
    host.event(batch.prepare(&host).await);
    assert_eq!(*host.trace.borrow(), ["prepare desktop broken 1.2.0"]);
    assert_eq!(host.run.borrow().phase, RunPhase::Ready);
    host.event(batch.install(&host).await);
    assert_eq!(
        *host.trace.borrow(),
        [
            "prepare desktop broken 1.2.0",
            "commit desktop broken",
            "reconnect desktop broken",
            "commit desktop studio",
            "reconnect desktop studio",
            "install app"
        ]
    );
    assert!(!host.run.borrow().failed());
}

#[tokio::test]
async fn updates_refresh_a_desktop_preparation_that_expired_during_other_machine_work() {
    let bundled = bundled_desktop();
    let service = hello("1.0.0");
    let mut build = machine("build", &service);
    let providers = [agent("fake", "install", true)];
    build.agents = &providers;
    let plan = plan(
        "1.1.0",
        ReleaseChannel::Stable,
        Some(AppUpdate::app("1.2.0")),
        &[machine("studio", &bundled), build],
    );
    let host = Script::new(&plan);
    host.desktop_commit_failures
        .borrow_mut()
        .push_back(DesktopUpdateFailure::PreparationExpired);
    host.execute(plan).await;
    assert_eq!(
        *host.trace.borrow(),
        [
            "stage build",
            "prepare desktop studio 1.2.0",
            "download app",
            "update build",
            "reconnect build",
            "commit desktop studio",
            "prepare desktop studio 1.2.0",
            "commit desktop studio",
            "reconnect desktop studio",
            "install app",
        ]
    );
    assert!(!host.run.borrow().failed());
}

#[tokio::test]
async fn updates_never_retry_a_desktop_install_timeout_or_reprepare_twice() {
    let bundled = bundled_desktop();
    let plan = plan(
        "1.1.0",
        ReleaseChannel::Stable,
        None,
        &[machine("studio", &bundled)],
    );
    for (failures, expected_attempts) in [
        (vec![DesktopUpdateFailure::Timeout], 1),
        (vec![DesktopUpdateFailure::PreparationExpired; 2], 2),
    ] {
        let host = Script::new(&plan);
        host.desktop_commit_failures
            .borrow_mut()
            .extend(failures.iter().copied());
        host.execute(plan.clone()).await;
        assert_eq!(
            host.trace
                .borrow()
                .iter()
                .filter(|op| *op == "commit desktop studio")
                .count(),
            expected_attempts
        );
        assert_eq!(
            host.run.borrow().machines[0].daemon_failure,
            failures.last().copied().map(Problem::Desktop)
        );
    }
}

#[tokio::test]
async fn updates_desktop_wait_matches_the_token_and_outlasts_a_restart_on_the_old_version() {
    let id = DesktopUpdateId {
        update_id: "prepared".into(),
    };
    let target = DesktopUpdateTarget {
        target_version: "1.2.0".into(),
        channel: ReleaseChannel::Stable,
    };
    let state = desktop_state("unrelated", target, DesktopUpdatePhase::Ready);
    let timed_out = wait_for_desktop_phase(
        stream::iter([(connection(1, true, "1.0.0", None), Some(state))]).chain(stream::pending()),
        future::ready(()),
        1,
        &id,
        DesktopUpdatePhase::Ready,
    )
    .await;
    assert_eq!(
        timed_out,
        Err(Problem::Desktop(DesktopUpdateFailure::Timeout))
    );
    let restarted_twice = wait_for_desktop_version(
        stream::iter([
            (connection(1, false, "1.0.0", None), None),
            (connection(2, true, "1.0.0", None), None),
            (connection(2, false, "1.0.0", None), None),
            (connection(3, true, "1.2.0", None), None),
        ]),
        future::pending(),
        future::pending::<()>,
        1,
        &id,
        "1.2.0",
    )
    .await;
    assert_eq!(restarted_twice, Ok(()));
    let never_updated = wait_for_desktop_version(
        stream::iter([(connection(2, true, "1.0.0", None), None)]).chain(stream::pending()),
        future::pending(),
        || future::ready(()),
        1,
        &id,
        "1.2.0",
    )
    .await;
    assert_eq!(never_updated, Err(Problem::WrongVersion));
    let lost = wait_for_desktop_phase(
        stream::iter([(connection(2, true, "1.0.0", None), None)]),
        future::pending(),
        1,
        &id,
        DesktopUpdatePhase::Ready,
    )
    .await;
    assert_eq!(
        lost,
        Err(Problem::Desktop(DesktopUpdateFailure::Interrupted))
    );
}
