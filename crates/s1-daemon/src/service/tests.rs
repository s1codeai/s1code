use std::time::Duration;

use s1_provider::testing::install_script;
use tempfile::TempDir;

use super::*;
use crate::process::{self, ProcessError};

const FAKE: &str = r#"#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ "$1" = "--user" ]; then
    [ "$2" = "--no-ask-password" ] && [ "$3" = "--no-pager" ]
    shift 3
fi
printf '%s\n' "$1" >> calls
if [ -f fail ] && [ "$(cat fail)" = "$1" ]; then
    echo 'manager refused request' >&2
    exit 17
fi
unit=$(cat unit-path)
case "$1" in
    show)
        [ "$4" = "s1-daemon.service" ]
        if ! [ -f "$unit" ]; then
            printf 'LoadState=not-found\nActiveState=inactive\n'
            exit 4
        fi
        echo 'LoadState=loaded'
        echo 'NeedDaemonReload=no'
        echo "FragmentPath=$unit"
        if [ -f enabled ]; then echo 'UnitFileState=enabled'; else echo 'UnitFileState=disabled'; fi
        if [ -f started ]; then
            printf 'ActiveState=active\nSubState=running\n'
        elif [ -f failed ]; then
            printf 'ActiveState=failed\nSubState=failed\n'
        else
            printf 'ActiveState=inactive\nSubState=dead\n'
        fi
        ;;
    print)
        [ "$2" = "gui/123/ai.s1code.daemon.service" ]
        if ! [ -f registered ]; then
            echo 'Bad request. Could not find service in domain' >&2
            exit 113
        fi
        printf 'gui/123/ai.s1code.daemon.service = {\n\tpath = %s\n' "$unit"
        if [ -f started ]; then printf '\tstate = running\n'; else printf '\tstate = waiting\n'; fi
        printf '\tproperties = {\n\t\tstate = running\n\t}\n}\n'
        ;;
    bootstrap)
        [ "$2" = "gui/123" ] && [ "$3" = "$unit" ] && [ -f "$unit" ] && [ ! -f registered ] || exit 5
        touch registered started
        ;;
    bootout)
        [ "$2" = "--wait" ] && [ "$3" = "gui/123/ai.s1code.daemon.service" ] && [ -f registered ] || exit 5
        rm -f registered started
        ;;
    daemon-reload|show-environment) ;;
    show-user) if [ -f no-linger ]; then echo no; else echo yes; fi ;;
    enable-linger) rm -f no-linger ;;
    enable) touch enabled ;;
    restart) [ -f enabled ] && [ ! -f failed ] && touch started ;;
    reset-failed) rm -f failed ;;
    disable) [ "$2" = "--now" ] && rm -f enabled started ;;
    stop) rm -f started ;;
    *) exit 99 ;;
esac
"#;

fn fixture(kind: Manager) -> (TempDir, Service) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("units").join(kind.filename());
    let manager = Controller {
        loginctl: dir.join("fake-manager"),
        kind,
        program: install_script(dir, "fake-manager", FAKE),
        path: path.clone(),
    };
    fs::write(dir.join("unit-path"), path.to_str().unwrap()).unwrap();
    let source = install_script(dir, "initial-daemon", "#!/bin/sh\nexit 0\n");
    let unit = Unit {
        remote_bind: None,
        launch: DaemonLaunch::new(source, dir.join("data & <test> 50%")),
        socket: Some(dir.join("a \"quoted\" ${path} %s.sock")),
        user_home: dir.to_owned(),
        path_env: "/bin:/path & tools".into(),
    };
    (tmp, Service { manager, unit })
}

fn launchd() -> Manager {
    Manager::Launchd {
        domain: "gui/123".into(),
    }
}

#[test]
fn systemd_unit_preserves_paths_and_limits_crash_restarts() {
    let (_tmp, service) = fixture(Manager::Systemd);
    let unit = service.unit.render(&service.manager.kind, "").unwrap();
    assert!(unit.contains("Environment=\"S1_HOME="));
    assert!(unit.contains("data & <test> 50%%\"\n"));
    assert!(!unit.contains("S1_REMOTE_BIND"));
    assert!(unit.contains("ExecStart=\":/"));
    assert!(unit.contains("50%%/runtime/s1-launcher\" --socket \""));
    assert!(unit.contains(r#"a \"quoted\" ${path} %%s.sock" service-launcher"#));
    for line in [
        "Restart=always",
        "RestartSec=5",
        "StartLimitBurst=5",
        "StartLimitIntervalSec=300",
        "WantedBy=default.target",
    ] {
        assert!(unit.lines().any(|s| s == line));
    }
    assert!(!unit.contains("ManagedOOMPreference"));
    assert!(unit.contains("50%%/logs/daemon.log"));
}

#[test]
fn launchd_unit_has_a_throttled_login_job_and_xml_escaped_arguments() {
    let (_tmp, service) = fixture(launchd());
    let unit = service.unit.render(&service.manager.kind, "").unwrap();
    assert!(unit.contains("data &amp; &lt;test&gt; 50%</string>"));
    assert!(unit.contains("<string>/bin:/path &amp; tools</string>"));
    assert!(unit.contains("a \"quoted\" ${path} %s.sock</string>"));
    assert!(unit.contains("<string>service-launcher</string>"));
    for value in [
        "<key>RunAtLoad</key><true/>",
        "<key>KeepAlive</key><true/>",
        "<key>ThrottleInterval</key><integer>5</integer>",
    ] {
        assert!(unit.contains(value));
    }
    #[cfg(target_os = "macos")]
    {
        let plist = _tmp.path().join("example.plist");
        fs::write(&plist, unit).unwrap();
        assert!(
            std::process::Command::new("/usr/bin/plutil")
                .args(["-lint", "-s"])
                .arg(plist)
                .status()
                .unwrap()
                .success()
        );
    }
}

#[tokio::test]
async fn systemd_uses_the_managers_unit_path_or_an_absolute_xdg_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let missing = home.join("missing-bus-tool");
    for xdg in [None, Some("relative".into()), Some("".into())] {
        assert_eq!(
            manager::systemd_dir(home, xdg, &missing).await,
            home.join(".config/systemd/user")
        );
    }
    let config = home.join("shell config");
    assert_eq!(
        manager::systemd_dir(home, Some(config.clone()), &missing).await,
        config.join("systemd/user")
    );
    let control = home.join("manager config/systemd/user.control");
    let units = control.with_file_name("user");
    let reply = serde_json::json!({"type": "as", "data": [control, units]});
    fs::write(home.join("reply"), reply.to_string()).unwrap();
    let bus = install_script(home, "bus", "#!/bin/sh\ncat \"$(dirname \"$0\")/reply\"\n");
    assert_eq!(manager::systemd_dir(home, Some(config), &bus).await, units);
}

#[tokio::test]
async fn both_managers_reconcile_install_repair_status_and_uninstall() {
    for (kind, start) in [(launchd(), "bootstrap"), (Manager::Systemd, "restart")] {
        let (tmp, service) = fixture(kind);
        let run = |cmd| service.apply(cmd);
        let status = run(ServiceCommand::Status).await.unwrap();
        assert!(!status.installed && !status.loaded && !status.running);
        for _ in 0..2 {
            let status = run(ServiceCommand::Install).await.unwrap();
            assert!(status.installed && status.loaded && status.running);
            assert_eq!(status.path, service.manager.path);
        }
        let calls = fs::read_to_string(tmp.path().join("calls")).unwrap();
        assert_eq!(calls.lines().filter(|line| *line == start).count(), 1);
        fs::remove_file(tmp.path().join("started")).unwrap();
        fs::write(tmp.path().join("failed"), "").unwrap();
        let stopped = run(ServiceCommand::Status).await.unwrap();
        assert!(stopped.installed && stopped.loaded && !stopped.running);
        assert!(run(ServiceCommand::Install).await.unwrap().running);
        for _ in 0..2 {
            let status = run(ServiceCommand::Uninstall).await.unwrap();
            assert!(!status.installed && !status.loaded && !status.running);
        }
        assert!(service.unit.launch.home.is_dir());
    }
}

#[tokio::test]
async fn manager_failures_preserve_ownership_and_allow_retry() {
    for (kind, start, stop) in [
        (launchd(), "bootstrap", "bootout"),
        (Manager::Systemd, "restart", "disable"),
    ] {
        let (tmp, mut service) = fixture(kind);
        let fail = tmp.path().join("fail");
        fs::write(&fail, start).unwrap();
        let error = service.apply(ServiceCommand::Install).await.err().unwrap();
        assert!(
            matches!(error.downcast_ref::<ProcessError>(), Some(ProcessError::Exit { code: 17, stderr }) if stderr == "manager refused request")
        );
        fs::remove_file(&fail).unwrap();
        assert!(
            service
                .apply(ServiceCommand::Install)
                .await
                .unwrap()
                .running
        );
        fs::write(&fail, stop).unwrap();
        assert!(service.apply(ServiceCommand::Uninstall).await.is_err());
        assert!(service.manager.path.is_file());
        fs::remove_file(&fail).unwrap();

        let owner = service.unit.launch.home.clone();
        let before = fs::read(&service.manager.path).unwrap();
        service.unit.launch.home = tmp.path().join("other");
        for action in [
            ServiceCommand::Install,
            ServiceCommand::Uninstall,
            ServiceCommand::Status,
        ] {
            assert!(
                service
                    .apply(action)
                    .await
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("another data home")
            );
        }
        assert_eq!(fs::read(&service.manager.path).unwrap(), before);
        service.unit.launch.home = owner;
        service.apply(ServiceCommand::Uninstall).await.unwrap();
    }
}

#[tokio::test]
async fn status_propagates_missing_manager_and_unreachable_login_session() {
    for (kind, probe) in [(launchd(), "print"), (Manager::Systemd, "show")] {
        let (tmp, service) = fixture(kind);
        fs::write(tmp.path().join("fail"), probe).unwrap();
        let error = service.status().await.err().unwrap();
        assert!(matches!(
            error.downcast_ref::<ProcessError>(),
            Some(ProcessError::Exit { code: 17, .. })
        ));
        fs::remove_file(&service.manager.program).unwrap();
        let error = service.status().await.err().unwrap();
        assert!(matches!(
            error.downcast_ref::<ProcessError>(),
            Some(ProcessError::NotInstalled)
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn subprocess_deadline_stops_a_stuck_manager() {
    let tmp = tempfile::tempdir().unwrap();
    let program = install_script(tmp.path(), "hang", "#!/bin/sh\nwhile :; do :; done\n");
    assert!(matches!(
        process::run(&program, &[], Duration::from_secs(5)).await,
        Err(ProcessError::Timeout(_))
    ));
}

#[tokio::test]
async fn subprocess_drains_both_pipes_with_bounded_memory() {
    let tmp = tempfile::tempdir().unwrap();
    let program = install_script(
        tmp.path(),
        "verbose",
        "#!/bin/sh\nhead -c 100000 /dev/zero\nhead -c 100000 /dev/zero >&2\n",
    );
    assert!(matches!(
        process::run(&program, &[], Duration::from_secs(10)).await,
        Err(ProcessError::OutputLimit)
    ));
}

#[tokio::test]
async fn an_installer_updates_its_own_unit_under_an_exclusive_lock() {
    for kind in [launchd(), Manager::Systemd] {
        let (tmp, mut service) = fixture(kind);
        service.apply(ServiceCommand::Install).await.unwrap();
        let path = &service.manager.path;
        let installed = fs::read(path).unwrap();
        let dir = File::open(parent_directory(path)).unwrap();
        let lock = Flock::lock(dir, FlockArg::LockExclusiveNonblock).unwrap();
        service.unit.launch.program = tmp.path().join("updated-daemon");
        for action in [ServiceCommand::Install, ServiceCommand::Uninstall] {
            let error = service.apply(action).await.err().unwrap();
            assert!(error.to_string().contains("could not lock"));
            assert_eq!(fs::read(path).unwrap(), installed);
        }
        drop(lock);
        assert!(
            service
                .apply(ServiceCommand::Install)
                .await
                .unwrap()
                .running
        );
        assert_eq!(fs::read(path).unwrap(), installed);
        service.apply(ServiceCommand::Uninstall).await.unwrap();
    }
}

#[tokio::test]
async fn durable_bind_and_linger_survive_service_reinstall() {
    for kind in [Manager::Systemd, launchd()] {
        let (tmp, mut service) = fixture(kind);
        fs::write(tmp.path().join("no-linger"), "").unwrap();
        assert!(
            !service
                .unit
                .render(&service.manager.kind, "")
                .unwrap()
                .contains("S1_REMOTE_BIND")
        );
        service.unit.remote_bind = Some("0.0.0.0:0".parse().unwrap());
        service.apply(ServiceCommand::Install).await.unwrap();
        service.unit.remote_bind = None;
        let status = service.apply(ServiceCommand::Install).await.unwrap();
        assert_eq!(status.bind, Some("0.0.0.0:0".parse().unwrap()));
        if matches!(service.manager.kind, Manager::Systemd) {
            assert_eq!(status.linger, Some(true));
            assert!(!tmp.path().join("no-linger").exists())
        }
    }
}

#[tokio::test]
async fn service_install_migrates_legacy_units_to_the_stable_launcher() {
    for kind in [launchd(), Manager::Systemd] {
        let (tmp, service) = fixture(kind);
        let renderer = &service.manager.kind;
        let desired = service.unit.render(renderer, "").unwrap();
        let legacy = match renderer {
            Manager::Systemd => desired.replace(" service-launcher", " serve --supervised"),
            Manager::Launchd { .. } => desired.replace(
                "<string>service-launcher</string>",
                "<string>serve</string>\n    <string>--supervised</string>",
            ),
        };
        fs::create_dir_all(parent_directory(&service.manager.path)).unwrap();
        fs::write(&service.manager.path, legacy).unwrap();
        for state in ["started", "registered", "enabled"] {
            fs::write(tmp.path().join(state), []).unwrap();
        }
        assert!(
            service
                .apply(ServiceCommand::Install)
                .await
                .unwrap()
                .running
        );
        assert_eq!(fs::read_to_string(&service.manager.path).unwrap(), desired);
        assert!(update::launcher_path(&service.unit.launch.home).is_file());
        let calls = fs::read_to_string(tmp.path().join("calls")).unwrap();
        let (stop, start) = match renderer {
            Manager::Systemd => ("stop", "restart"),
            Manager::Launchd { .. } => ("bootout", "bootstrap"),
        };
        assert!(calls.find(stop).unwrap() < calls.find(start).unwrap());
    }
}
