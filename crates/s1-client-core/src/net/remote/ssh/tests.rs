use s1_provider::testing::install_script;

use super::*;

const ENVIRONMENT: &str = "00000000-0000-4000-a000-000000000001";
const LAUNCHER: &str = "22222222222222222222222222222222";

const SSH: &str = r#"#!/bin/sh
printf '%s\n' "$*" >>"$FAKE_HOME/calls"
while [ "$1" != "--" ]; do
  [ "$1" != "-N" ] || forward=1
  shift
done
shift 2
[ -z "${forward:-}" ] || exec sleep 30
exec env -i HOME="$FAKE_HOME" SHELL=/bin/sh PATH="$FAKE_HOME/bin:/usr/bin:/bin" sh -c "$*"
"#;

const DAEMON: &str = r#"#!/bin/sh
root="$2"
case "$3" in
  service) exit 1 ;;
  devices) [ -f "$root/up" ] || exit 1; [ ! -f "$root/devices" ] || cat "$root/devices" ;;
  connect) [ ! -f "$root/connect" ] || cat "$root/connect" ;;
  environment) printf 'Host\n' ;;
  pair)
    [ -f "$root/up" ] || exit 1
    echo pair >> "$root/grants"
    printf 'Environment: Host\nOrigin: http://192.168.1.9:4100\nPairing URL: http://192.168.1.9:4100/pair#token=ABCD\nToken: ABCD\n'
    ;;
  serve)
    mkdir -p "$root"
    echo 00000000-0000-4000-a000-000000000001 >"$root/environment-id"
    printf '4100\n' >"$root/remote-port"
    echo "$$" >>"$root/starts"
    touch "$root/up"
    trap 'rm -f "$root/up"; exit 0' TERM
    while [ -f "$root/up" ]; do sleep 0.1; done
    ;;
esac
"#;

struct Host {
    dir: tempfile::TempDir,
    ssh: Ssh,
}

impl Host {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_str().unwrap();
        let program = install_script(dir.path(), "ssh", &SSH.replace("$FAKE_HOME", home));
        let ssh = Ssh {
            program,
            releases: format!("file://{home}/releases"),
            applications: format!("{home}/Applications-of-this-test"),
            ..client(&dir)
        };
        Self { dir, ssh }
    }

    async fn release(&self) -> Result<Released, Error> {
        let farewell = Farewell::StopIfUnused;
        self.ssh.release(&target(), ENVIRONMENT, farewell).await
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn install(&self, daemon: &str) {
        std::fs::create_dir_all(self.path("bin")).unwrap();
        install_script(&self.path("bin"), "s1-daemon", daemon);
    }

    fn pid(&self) -> Option<String> {
        std::fs::read_to_string(self.path(".s1code/ssh/pid")).ok()
    }

    async fn reboot(&self) {
        let script = r#"kill "$1" && while [ -f "$2" ]; do sleep 0.05; done"#;
        let stopped = Command::new("sh")
            .args(["-c", script, "sh", self.pid().unwrap().trim()])
            .arg(self.path(".s1code/up"))
            .status()
            .await
            .unwrap();
        assert!(stopped.success());
    }

    async fn attach(&self, purpose: Purpose) -> Result<Attached, Error> {
        self.ssh.attach(&target(), "1.2.3", purpose).await
    }

    fn publish(&self, release: &str, digest: Option<&str>) {
        let os = if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        };
        let asset = format!("s1-daemon-{os}-{arch}.tar.gz");
        let release = self.path("releases").join(release);
        std::fs::create_dir_all(&release).unwrap();
        install_script(&release, "s1-daemon", DAEMON);
        let packed = std::process::Command::new("tar")
            .args(["-czf", &asset, "s1-daemon"])
            .current_dir(&release)
            .status()
            .unwrap();
        assert!(packed.success());
        let digest = digest.map(str::to_owned).unwrap_or_else(|| {
            use sha2::{Digest, Sha256};
            let bytes = std::fs::read(release.join(&asset)).unwrap();
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        });
        std::fs::write(release.join("SHA256SUMS"), format!("{digest}  {asset}\n")).unwrap();
    }
}

fn target() -> Target {
    "dev@host.test:2222".parse().unwrap()
}

fn client(home: &tempfile::TempDir) -> Ssh {
    Ssh::new(LAUNCHER.into(), &home.path().join("this-computer"))
}

#[tokio::test]
async fn attaching_starts_a_daemon_once_and_release_stops_only_that_one() {
    let host = Host::new();
    host.install(DAEMON);
    let home = host.path(".s1code");
    std::fs::create_dir_all(home.join("runtime")).unwrap();
    std::fs::write(home.join(platform::DAEMON_LOCK), "").unwrap();
    std::fs::write(
        home.join("runtime").join(platform::SERVICE_LAUNCHER_LOCK),
        "",
    )
    .unwrap();
    let client = std::fs::File::create(home.join(platform::CLIENT_LAUNCH_LOCK)).unwrap();
    let expected = Attached {
        environment: ENVIRONMENT.into(),
        listener: "192.168.1.9:4100".parse().unwrap(),
        code: Some("ABCD".into()),
        key_saved: false,
    };
    assert_eq!(host.attach(Purpose::Pair).await, Ok(expected.clone()));
    let started = host.pid().unwrap();
    let released = client.try_lock();
    drop(client);
    assert_eq!(host.attach(Purpose::Pair).await, Ok(expected.clone()));
    assert_eq!(host.pid().unwrap(), started);
    host.release().await.unwrap();
    released.unwrap();
    assert_eq!(host.pid(), None);
    assert!(!host.path(".s1code/up").exists());

    std::fs::write(host.path(".s1code/up"), "").unwrap();
    assert_eq!(host.attach(Purpose::Pair).await, Ok(expected));
    assert_eq!(host.pid(), None);
    host.release().await.unwrap();
    assert!(host.path(".s1code/up").exists());
}

#[tokio::test]
async fn reconnect_does_not_mint_or_discard_pairing_grants() {
    let host = Host::new();
    host.install(DAEMON);
    host.attach(Purpose::Open).await.unwrap();
    host.attach(Purpose::Open).await.unwrap();
    let grants = host.path(".s1code/grants").exists();
    host.release().await.unwrap();
    assert!(!grants);
}

#[tokio::test]
async fn simultaneous_launches_share_one_server_in_the_same_home() {
    let host = Host::new();
    host.install(DAEMON);
    let (a, b) = tokio::join!(host.attach(Purpose::Open), host.attach(Purpose::Open));
    let starts = std::fs::read_to_string(host.path(".s1code/starts")).unwrap();
    host.release().await.unwrap();
    assert!(!host.path(".s1code/up").exists());
    assert_eq!(a.unwrap(), b.unwrap());
    assert_eq!(starts.lines().count(), 1);
}

#[tokio::test]
async fn another_desktop_cannot_release_a_borrowed_server() {
    let host = Host::new();
    host.install(DAEMON);
    host.attach(Purpose::Pair).await.unwrap();
    let pid = host.pid().unwrap();
    let borrower = Ssh {
        launcher: "11111111111111111111111111111111".into(),
        ..host.ssh.clone()
    };
    borrower
        .attach(&target(), "1.2.3", Purpose::Open)
        .await
        .unwrap();
    borrower
        .release(&target(), ENVIRONMENT, Farewell::StopIfUnused)
        .await
        .unwrap();
    let kept = host.pid();
    host.release().await.unwrap();
    assert!(!host.path(".s1code/up").exists());
    assert_eq!(kept.as_ref(), Some(&pid));
}

#[tokio::test]
async fn a_host_without_the_daemon_installs_the_verified_release() {
    let host = Host::new();
    assert_eq!(host.attach(Purpose::Pair).await, Err(Error::Download));
    host.publish("download/v1.2.3", Some(&"0".repeat(64)));
    assert_eq!(host.attach(Purpose::Pair).await, Err(Error::Download));
    let versions = host.path(".s1code/ssh/versions");
    assert_eq!(std::fs::read_dir(&versions).unwrap().count(), 0);

    host.publish("download/v1.2.3", None);
    assert_eq!(
        host.attach(Purpose::Pair).await.unwrap().listener.port(),
        4100
    );
    let kept: Vec<_> = std::fs::read_dir(&versions)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(kept, ["1.2.3"]);
    host.release().await.unwrap();
}

#[tokio::test]
async fn a_linux_machine_ignores_the_mac_app_in_a_shared_applications_folder() {
    let host = Host::new();
    host.install(DAEMON);
    install_script(&host.path("bin"), "uname", "#!/bin/sh\necho Linux\n");
    std::fs::write(host.path(".profile"), "PATH=\"$HOME/bin:$PATH\"\n").unwrap();
    let app = host.path("Applications-of-this-test/s1code.app/Contents/MacOS");
    std::fs::create_dir_all(&app).unwrap();
    install_script(&app, "s1-daemon", "#!/bin/sh\nexit 2\n");
    let attached = host.attach(Purpose::Open).await;
    host.release().await.unwrap();
    assert_eq!(attached.unwrap().listener.port(), 4100);
}

#[tokio::test]
async fn an_unpublished_version_uses_the_installed_daemon_or_the_latest_release() {
    let host = Host::new();
    host.publish("latest/download", None);
    let running = Attached {
        environment: ENVIRONMENT.into(),
        listener: (Ipv4Addr::LOCALHOST, 4100).into(),
        code: None,
        key_saved: false,
    };
    assert_eq!(host.attach(Purpose::Open).await, Ok(running.clone()));
    assert!(host.path(".s1code/ssh/versions/latest/s1-daemon").exists());
    host.reboot().await;
    std::fs::remove_dir_all(host.path("releases")).unwrap();
    assert_eq!(host.attach(Purpose::Open).await, Ok(running));
    host.release().await.unwrap();
    assert!(!host.path(".s1code/up").exists());
    assert!(!host.path(".s1code/ssh/versions").exists());
}

#[tokio::test]
async fn a_daemon_that_exits_at_once_reports_a_failed_start() {
    let host = Host::new();
    host.install("#!/bin/sh\nexit 1\n");
    assert_eq!(host.attach(Purpose::Pair).await, Err(Error::Start));
}

#[tokio::test]
async fn a_forward_is_ready_once_its_port_answers() {
    let host = Host::new();
    let calls_file = host.path("calls");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&calls_file)
            .status()
            .unwrap()
            .success()
    );
    let ssh = host.ssh.clone();
    let opening = tokio::spawn(async move {
        ssh.forward(
            &target(),
            (Ipv4Addr::LOCALHOST, 4100).into(),
            ENVIRONMENT,
            free_port(None).await.unwrap(),
        )
        .await
    });
    let calls = tokio::task::spawn_blocking(move || std::fs::read_to_string(calls_file))
        .await
        .unwrap()
        .unwrap();
    assert!(calls.contains("-p 2222") && calls.contains("-- dev@host.test"));
    let mapping = calls.split_once("-L 127.0.0.1:").unwrap().1;
    assert!(calls.contains("ControlPersist=no"));
    let (local, remote) = mapping.split_once(':').unwrap();
    assert!(remote.starts_with("127.0.0.1:4100 "));

    let _listener = TcpListener::bind((Ipv4Addr::LOCALHOST, local.parse().unwrap()))
        .await
        .unwrap();
    let tunnel = opening.await.unwrap().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(tunnel.origin, format!("http://127.0.0.1:{local}"));
    assert_eq!(tunnel.remote, (Ipv4Addr::LOCALHOST, 4100).into());
}

#[tokio::test]
async fn ssh_failures_are_named() {
    for (stderr, expected) in [
        (
            "dev@host: Permission denied (publickey,password).",
            Error::Authentication,
        ),
        ("Host key verification failed.", Error::HostKeyUnknown),
        (
            "sign_and_send_pubkey: signing failed: agent refused operation\nPermission denied (publickey)",
            Error::AgentSigning,
        ),
        (
            "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.",
            Error::HostKeyChanged,
        ),
        (
            "ssh: connect to host h port 22: Operation timed out",
            Error::Timeout,
        ),
        (
            "ssh: connect to host h port 22: Connection refused",
            Error::Unreachable,
        ),
        ("ssh: Could not resolve hostname nope", Error::Unreachable),
        (
            "first\nsomething else\n",
            Error::Failed("something else".into()),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let program = install_script(
            dir.path(),
            "ssh",
            &format!("#!/bin/sh\ncat >&2 <<'E'\n{stderr}\nE\nexit 255\n"),
        );
        let ssh = Ssh {
            program,
            ..client(&dir)
        };
        assert_eq!(
            ssh.attach(&target(), "1.2.3", Purpose::Open).await,
            Err(expected.clone())
        );
        assert_eq!(
            ssh.forward(
                &target(),
                (Ipv4Addr::LOCALHOST, 1).into(),
                ENVIRONMENT,
                free_port(None).await.unwrap()
            )
            .await
            .err(),
            Some(expected)
        );
    }
    let host = Host::new();
    let missing = Ssh {
        program: "/nonexistent/ssh".into(),
        ..host.ssh.clone()
    };
    assert_eq!(
        missing.attach(&target(), "1.2.3", Purpose::Open).await,
        Err(Error::ClientMissing)
    );
}

#[tokio::test]
async fn a_host_without_a_posix_shell_gets_the_powershell_script() {
    let dir = tempfile::tempdir().unwrap();
    let script = r#"#!/bin/sh
case "$*" in
  *powershell*) printf 's1-attach environment 00000000-0000-4000-a000-000000000001\r\ns1-attach port 4100\r\ns1-attach code ABCD\r\n' ;;
  *) echo "'zsh' is not recognized as an internal or external command," >&2; exit 255 ;;
esac
"#;
    let ssh = Ssh {
        program: install_script(dir.path(), "ssh", script),
        ..client(&dir)
    };
    assert_eq!(
        ssh.attach(&target(), "1.2.3", Purpose::Pair).await,
        Ok(Attached {
            environment: ENVIRONMENT.into(),
            listener: (Ipv4Addr::LOCALHOST, 4100).into(),
            code: Some("ABCD".into()),
            key_saved: false,
        })
    );
    let longest = powershell(
        &ATTACH.windows,
        &[
            &"a".repeat(43),
            "0.1.4-nightly.20261224",
            RELEASES,
            APPLICATIONS,
            "pair",
            &format!("ssh-ed25519 {} s1code", "A".repeat(68)),
        ],
    )
    .unwrap();
    assert!(longest.len() < 8191, "{}", longest.len());
    assert!(!longest.contains(['$', '`', '%']));
}

#[test]
#[ignore = "requires pwsh on PATH"]
fn powershell_waits_for_an_external_owner_and_leaves_it_running() {
    for owner in [platform::WINDOWS_DAEMON_LOCK, platform::CLIENT_LAUNCH_LOCK] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::fs::create_dir_all(home.join("run")).unwrap();
        std::fs::write(home.join("environment-id"), ENVIRONMENT).unwrap();
        std::fs::write(home.join("remote-port"), "4100").unwrap();
        install_script(
            home,
            "s1-daemon.exe",
            r#"#!/bin/sh
if [ ! -f "$2/ready" ]; then echo yes >"$2/ready"; exit 1; fi
if [ "$3" = pair ]; then echo 'Token: ABCD'; fi
"#,
        );
        let run = |script: &Script, args: &[&str]| {
            let command = powershell(&script.windows, args).unwrap();
            let (_, body) = command.split_once(" -Command \"").unwrap();
            let body = body.strip_suffix('"').unwrap();
            let result = std::process::Command::new("pwsh")
                .args(["-NoProfile", "-NonInteractive", "-Command"])
                .arg(format!(
                    "$env:PATH = $env:S1_HOME\n$hold = [IO.File]::Open((Join-Path $env:S1_HOME '{owner}'),'OpenOrCreate','ReadWrite','None')\n{body}"
                ))
                .env("POWERSHELL_TELEMETRY_OPTOUT", "1")
                .env("S1_HOME", home)
                .env("HOME", home)
                .env("LOCALAPPDATA", home)
                .env("USERPROFILE", home)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            String::from_utf8(result.stdout).unwrap()
        };
        let result = run(&ATTACH, &[LAUNCHER, "1.2.3", "", "", "pair", ""]);
        assert!(!result.contains("step start"), "{owner}: {result}");
        assert_eq!(
            attached(&result).map(|v| v.code),
            Ok(Some("ABCD".to_owned())),
            "{owner}: {result:?}"
        );
        let release = [LAUNCHER, ENVIRONMENT, "stop", ""];
        assert!(run(&RELEASE, &release).contains("release borrowed"));
    }
}

#[test]
fn targets_accept_what_people_type_and_refuse_options() {
    for (text, shown) in [
        ("box", "box"),
        (" ssh me@box ", "me@box"),
        ("ssh://me@box:2200", "me@box:2200"),
        ("SSH://me%40work@box:2200/", "me@work@box:2200"),
        ("ssh://me@[fe80::1]/", "me@[fe80::1]"),
        ("me@[fe80::1]:2200", "me@[fe80::1]:2200"),
        ("fe80::1", "[fe80::1]"),
    ] {
        let target: Target = text.parse().unwrap();
        assert_eq!(target.to_string(), shown);
        assert_eq!(shown.parse::<Target>().unwrap(), target);
    }
    assert_eq!(
        Target::parse_fields("me@server:1234", "dev", "2222")
            .unwrap()
            .to_string(),
        "dev@server:2222"
    );
    for text in [
        "",
        "-oProxyCommand=x",
        "me@-x",
        "a b",
        "box:0",
        "box:99999",
        "[::1]x",
        "ssh://user:secret@host",
        "ssh://host/path",
        "ssh://user%0a@box",
        "ssh://user%ZZ@box",
        "ssh://host?remote=1",
        "foo;bar",
        "box:22:33",
        "u@box: +22",
        "host:+22",
    ] {
        assert_eq!(text.parse::<Target>(), Err(Error::InvalidTarget), "{text}");
    }
}

#[test]
fn known_machines_and_configured_hosts_are_sorted_and_deduplicated() {
    let home = tempfile::tempdir().unwrap();
    let ssh = home.path().join(".ssh");
    std::fs::create_dir_all(ssh.join("conf.d")).unwrap();
    std::fs::write(
        ssh.join("config"),
        "Include conf.d/*.conf\nHost box \"quoted\" *.wild !not # note\n  HostName 10.0.0.2\nhost=equals\n",
    )
    .unwrap();
    std::fs::write(
        ssh.join("conf.d/a.conf"),
        "Host nested\nInclude ../config\n",
    )
    .unwrap();
    std::fs::write(ssh.join("conf.d/skipped.txt"), "Host skipped\n").unwrap();
    std::fs::write(
        ssh.join("known_hosts"),
        "|1|hashed= ssh-ed25519 A\nbox ssh-ed25519 A\n[other]:2200,10.0.0.9 ssh-ed25519 A\n@revoked bad ssh-ed25519 A\n  @cert-authority ca:22 ssh-ed25519 A\n",
    )
    .unwrap();
    let found: Vec<_> = discover(home.path())
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        found,
        [
            "10.0.0.9",
            "box",
            "ca",
            "equals",
            "nested",
            "other:2200",
            "quoted"
        ]
    );
}

#[tokio::test]
#[ignore = "needs S1_SSH_TARGET, S1_SSH_TEST_HOME, and a machine that accepts key sign-in from the ssh on PATH"]
async fn a_real_machine_is_set_up_released_and_set_up_again() {
    use crate::net::remote;
    let target = std::env::var("S1_SSH_TARGET").unwrap();
    let home = tempfile::tempdir().unwrap();
    let host: Target = target.parse().unwrap();
    crate::net::with_application_home(home.path().into(), async {
        let ssh = Ssh::client().await.unwrap();
        let started = std::time::Instant::now();
        let took = |step: &str| println!("{step}: {} ms", started.elapsed().as_millis());
        let discarded = remote::preview_ssh(&target).await.unwrap().link.unwrap();
        let previous = discarded.origin.clone();
        discarded.close().await;
        drop(discarded);
        let invitation = remote::preview_ssh(&target).await.unwrap();
        took("prepared");
        assert_eq!(invitation.link.as_ref().unwrap().origin, previous);
        let mut saved = signed_in(invitation).await;
        took("paired");
        let original = saved.routes[0].link.clone().unwrap();
        let lease = connected(&mut saved).await;
        assert!(Arc::ptr_eq(lease.route.link.as_ref().unwrap(), &original));
        took("connected");
        let uploaded = through_forward(lease, &mut saved, upload).await;
        assert_eq!(uploaded, Some(true), "file chunks must use the SSH forward");
        took("uploaded");
        let lease = connected(&mut saved).await;
        assert!(Arc::ptr_eq(lease.route.link.as_ref().unwrap(), &original));
        took("connected again");

        let release = || ssh.release(&host, &saved.id, Farewell::StopIfUnused);
        assert_eq!(release().await.unwrap(), Released::Borrowed);
        let mut leaving = saved.clone();
        through_forward(lease, &mut leaving, leave).await;
        assert_eq!(release().await.unwrap(), Released::Stopped);
        took("left and stopped");
        assert_eq!(release().await.unwrap(), Released::Borrowed);
        let environment = saved.id.clone();
        saved = signed_in(remote::preview_ssh(&target).await.unwrap()).await;
        assert_eq!(saved.id, environment);
        drop(connected(&mut saved).await);
        took("set up again and connected");

        let saved = remote::save_pairing(&saved).await.unwrap();
        let disabled = remote::edit(&saved.id, remote::CatalogEdit::Enabled(false), false)
            .await
            .unwrap();
        let closing = retiring(&saved.status(), Some(&disabled));
        assert_eq!(closing, [format!("ssh://{target}")]);
        retire(&saved.id, closing).await.unwrap();
        assert!(!saved.routes[0].link.as_ref().unwrap().running());
        let enabled = remote::edit(&saved.id, remote::CatalogEdit::Enabled(true), false)
            .await
            .unwrap();
        let reopened = open(&enabled.routes[0].origin, &enabled.id).await.unwrap();
        let only_forward = Arc::downgrade(&reopened);
        drop(reopened);
        assert!(only_forward.upgrade().is_none());
        close_all().await;
        took("application quit after losing the last forward");
        let reattached = open(&enabled.routes[0].origin, &enabled.id).await.unwrap();
        took("reattached to the daemon that kept running");
        drop(reattached);
        let mut leaving = enabled.clone();
        let lease = connected(&mut leaving).await;
        through_forward(lease, &mut leaving, leave).await;
        remote::remove(&enabled.id).await.unwrap();
        retire(&enabled.id, retiring(&enabled.status(), None))
            .await
            .unwrap();
        took("removed");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs S1_SSH_TARGET, S1_SSH_TEST_HOME, and a machine that accepts key sign-in from the ssh on PATH"]
async fn a_real_machine_moves_to_ssh_once_it_is_put_first() {
    use crate::net::{Update, remote};
    use s1_protocol::ops::PairIssue;
    let target = std::env::var("S1_SSH_TARGET").unwrap();
    let home = tempfile::tempdir().unwrap();
    let host: Target = target.parse().unwrap();
    crate::net::with_application_home(home.path().into(), async {
        let invitation = remote::preview_ssh(&target).await.unwrap();
        let signed = invitation.link.clone().unwrap();
        let mut saved = signed_in(invitation).await;
        let lease = connected(&mut saved).await;
        let issue = async |handle: crate::net::SessionHandle| {
            let blank = Default::default();
            handle.request::<PairIssue>(&blank).await.unwrap().code
        };
        let code = through_forward(lease, &mut saved, issue).await.unwrap();
        let id = remote::save_pairing(&saved).await.unwrap().id;
        let ssh = Ssh::client().await.unwrap();
        let port = free_port(None).await.unwrap();
        let direct = ssh.forward(&host, signed.remote, &id, port);
        let direct = direct.await.unwrap_or_else(|error| panic!("{error:?}"));
        let link = format!("{}/pair#token={code}", direct.origin);
        let paired = signed_in(remote::preview(&link).await.unwrap()).await;
        assert_eq!(remote::save_pairing(&paired).await.unwrap().routes.len(), 2);
        drop((saved, signed));
        close_all().await;

        let own = format!("ssh://{target}");
        let order = async |ways: [&str; 2], live: bool| {
            let order = remote::CatalogEdit::Order(ways.map(str::to_owned).to_vec());
            let saved = remote::edit(&id, order, live).await;
            saved.unwrap_or_else(|_| panic!("the order was refused"))
        };
        let entry = order([&direct.origin, &own], false).await;
        let (handle, inbox) = crate::net::remote_channel();
        let (updates, mut seen) = tokio::sync::mpsc::channel(128);
        let (wake, signal) = tokio::sync::watch::channel(remote::Wake::default());
        let mut reached = async |way: &str, online: bool| {
            let mut switching = false;
            loop {
                let Update::Remote(status) = seen.recv().await.unwrap() else {
                    continue;
                };
                assert!(!online || status.phase == remote::Phase::Connected);
                switching |= status.switching.as_deref() == Some(way);
                if status.active_route.as_deref() == Some(way) {
                    return switching;
                }
            }
        };
        let moved = async {
            reached(&direct.origin, false).await;
            order([&own, &direct.origin], true).await;
            let started = std::time::Instant::now();
            wake.send_modify(remote::Wake::reread);
            assert!(reached(&own, true).await);
            println!("moved to SSH: {} ms", started.elapsed().as_millis());
            drop(handle);
        };
        tokio::select! {
            () = moved => (),
            _ = remote::supervise(entry, inbox, updates, signal) => panic!("the connection ended"),
        }
        let left = remote::load().await.unwrap().remove(0);
        remote::remove(&id).await.unwrap();
        retire(&id, retiring(&left.status(), None)).await.unwrap();
    })
    .await;
}

async fn signed_in(invitation: crate::net::remote::Invitation) -> crate::net::remote::Saved {
    let label = "SSH test".into();
    let saved = crate::net::remote::confirm(invitation, label)
        .await
        .unwrap();
    saved.validate().unwrap();
    saved
}

async fn connected(saved: &mut crate::net::remote::Saved) -> crate::net::remote::Lease {
    use crate::net::remote;
    let base = Default::default();
    let approach = remote::Approach {
        recovering: false,
        eager: true,
        catchup: remote::Catchup {
            base: &base,
            threads: Vec::new(),
        },
    };
    let mut status = saved.status();
    let lease = remote::open(saved, &mut status, &mut None, &approach)
        .await
        .unwrap_or_else(|failure| panic!("{failure} {status:?}"));
    assert_eq!(lease.route.network, remote::RouteNetwork::Ssh);
    remote::learn(saved, &lease.descriptor, &lease.route);
    assert!(saved.routes[0].link.is_some());
    assert!(status.routes[0].link.is_none());
    assert!(!serde_json::to_string(saved).unwrap().contains("127.0.0.1"));
    lease
}

async fn through_forward<T>(
    lease: crate::net::remote::Lease,
    saved: &mut crate::net::remote::Saved,
    work: impl AsyncFnOnce(crate::net::SessionHandle) -> T,
) -> Option<T> {
    use crate::net::{Update, remote};
    let (handle, mut inbox) = crate::net::remote_channel();
    let (tx, mut updates) = tokio::sync::mpsc::channel(128);
    let (mut wire, _route) = lease.start(saved, &inbox, &mut saved.status());
    let mut watched = remote::Watched::new();
    let done = async {
        loop {
            if let Update::Remote(state) = updates.recv().await.unwrap()
                && state.phase == remote::Phase::Connected
            {
                assert!(state.active_route.unwrap().starts_with("ssh://"));
                break;
            }
        }
        work(handle).await
    };
    tokio::select! {
        result = done => Some(result),
        _ = wire.serve(&mut inbox, &tx, &mut watched) => None,
    }
}

async fn leave(handle: crate::net::SessionHandle) {
    use s1_protocol::ops::{DeviceLeave, Empty};
    handle.request::<DeviceLeave>(&Empty {}).await.unwrap();
}

async fn upload(handle: crate::net::SessionHandle) -> bool {
    use s1_protocol::attachment::{Attachment, AttachmentKind};
    let source = crate::source::Source::from(vec![42; 1024 * 1024]);
    let sending = crate::net::remote::Sending {
        file: Attachment {
            kind: AttachmentKind::File,
            id: "local-upload".into(),
            name: "ssh-test.bin".into(),
            mime_type: "application/octet-stream".into(),
            size_bytes: source.size(),
            source: None,
        },
        source,
        partial: None,
        urgent: Arc::default(),
    };
    let mut transferred = false;
    let stored = handle
        .upload(sending, |progress| {
            transferred |= progress.covered.received() > 0;
        })
        .await
        .unwrap();
    handle
        .request::<s1_protocol::ops::AttachmentDiscard>(
            &s1_protocol::ops::AttachmentDiscardParams {
                attachment_ids: vec![stored.id],
            },
        )
        .await
        .unwrap();
    transferred
}

fn reply(value: &str, keep: bool) -> Option<Answer> {
    let value = value.into();
    Some(Answer { value, keep })
}

fn asking(prompt: Option<&Arc<Prompt>>, target: &Target) -> Option<Question> {
    prompt
        .filter(|prompt| prompt.destination == target.to_string())
        .map(|prompt| prompt.question.clone())
}

async fn asked(target: &Target, expected: impl Fn(Question) -> bool) -> Arc<Prompt> {
    let mut prompts = prompts();
    let ours = |p: &Option<Arc<Prompt>>| asking(p.as_ref(), target).is_some_and(&expected);
    let shown = tokio::time::timeout(Duration::from_secs(20), prompts.wait_for(ours)).await;
    shown.expect("nothing was asked").unwrap().clone().unwrap()
}

#[tokio::test]
async fn passwords_are_prompted_twice_at_most_and_never_appear_in_helper_or_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let script = r#"#!/bin/sh
case "$*" in
  *correct*|*wrong*) exit 3 ;;
esac
if [ "${SSH_ASKPASS_REQUIRE:-}" = force ] &&
  ! grep -q correct "$SSH_ASKPASS" &&
  [ "$("$SSH_ASKPASS" password)" = correct ]; then
  echo accepted
  exit 0
fi
echo 'Permission denied (publickey,password).' >&2
exit 255
"#;
    let ssh = Ssh {
        program: install_script(dir.path(), "ssh", script),
        ..client(&dir)
    };
    let _window = prompts();
    let target: Target = "dev@prompted.test".parse().unwrap();
    let mut slot = manager::Slot::default();
    let quiet = || asking(prompts().borrow().as_ref(), &target).is_none();
    let sign_in = |cmd: Ssh, target: Target| async move {
        cmd.say(&target, "check", "", COMMAND_TIMEOUT).await
    };
    let respond = async {
        for (attempt, value) in [(1, "wrong"), (2, "correct")] {
            let prompt = asked(&target, |q| q == Question::Password { attempt }).await;
            answer("obsolete", None);
            answer(&prompt.id, reply(value, false));
        }
    };
    let (result, ()) = tokio::join!(ssh.authorized(&target, &mut slot, sign_in), respond);
    assert_eq!(result.unwrap().stdout.trim(), "accepted");
    assert!(quiet());
    assert!(
        ssh.authorized(&target, &mut slot, sign_in)
            .await
            .unwrap()
            .ok
    );
    slot.login = None;
    let cancel = async {
        answer(&asked(&target, |_| true).await.id, None);
    };
    let (result, ()) = tokio::join!(ssh.authorized(&target, &mut slot, sign_in), cancel);
    assert!(matches!(result, Err(Error::Authentication)));
    assert!(quiet());
}

#[tokio::test]
#[ignore = "needs S1_SSH_TARGET, S1_SSH_TEST_HOME, and a disposable encrypted key selected by ssh on PATH"]
async fn an_interactive_machine_reuses_the_response_until_it_is_switched_off() {
    use crate::net::remote;
    let target = std::env::var("S1_SSH_TARGET").unwrap();
    let home = tempfile::tempdir().unwrap();
    crate::net::with_application_home(home.path().into(), async {
        let mut prompts = prompts();
        let verify = async {
            let preview = remote::preview_ssh(&target).await.unwrap();
            let saved = remote::confirm(preview, "SSH authentication test".into())
                .await
                .unwrap();
            let saved = remote::save_pairing(&saved).await.unwrap();
            let reloaded = remote::load().await.unwrap().pop().unwrap();
            let forward = open(&reloaded.routes[0].origin, &reloaded.id)
                .await
                .unwrap();
            assert!(Arc::ptr_eq(
                &forward,
                saved.routes[0].link.as_ref().unwrap()
            ));
            remote::remove(&saved.id).await.unwrap();
            retire(&saved.id, retiring(&saved.status(), None))
                .await
                .unwrap();
            assert!(!forward.running());
        };
        let mut attempts = 0;
        let respond = async {
            loop {
                let prompt = prompts
                    .wait_for(Option::is_some)
                    .await
                    .unwrap()
                    .clone()
                    .unwrap();
                attempts += 1;
                assert_eq!(prompt.question, Question::Password { attempt: 1 });
                let password = std::env::var("S1_SSH_TEST_ANSWER").unwrap();
                answer(&prompt.id, reply(&password, false));
                prompts.wait_for(Option::is_none).await.unwrap();
            }
        };
        tokio::select! {
            () = verify => (),
            () = respond => unreachable!(),
        }
        assert_eq!(attempts, 1);
    })
    .await;
}

fn isolated_home() -> String {
    let name = std::env::var("S1_SSH_TEST_HOME")
        .expect("S1_SSH_TEST_HOME must name a disposable s1t-* directory");
    assert!(
        name.starts_with("s1t-")
            && name.len() > 7
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    name
}

pub(super) fn isolated_scripts(script: &Script, target: &Target) -> (String, String) {
    if std::env::var("S1_SSH_TARGET")
        .ok()
        .and_then(|v| v.parse::<Target>().ok())
        .as_ref()
        != Some(target)
    {
        return (script.posix.clone(), script.windows.clone());
    }
    let name = isolated_home();
    let (param, tail) = script.windows.split_once('\n').unwrap();
    assert!(param.starts_with("param("));
    (
        format!("export S1_HOME=/tmp/{name}\n{}", script.posix),
        format!("{param}\n$env:S1_HOME=Join-Path $env:USERPROFILE '{name}'\n{tail}"),
    )
}

#[tokio::test]
#[ignore = "needs S1_SSH_TARGET and S1_SSH_TEST_HOME with a private, running test service"]
async fn a_running_private_listener_is_reused_without_taking_ownership() {
    use crate::net::remote;
    let target = std::env::var("S1_SSH_TARGET").unwrap();
    let home = tempfile::tempdir().unwrap();
    crate::net::with_application_home(home.path().into(), async {
        let invitation = remote::preview_ssh(&target).await.unwrap();
        let signed = remote::confirm(invitation, "Isolated SSH test".into())
            .await
            .unwrap();
        let saved = remote::save_pairing(&signed).await.unwrap();
        drop(signed);
        drop(saved);
        let restored = remote::load().await.unwrap().pop().unwrap();
        let route = restored
            .routes
            .iter()
            .find(|route| route.network == remote::RouteNetwork::Ssh)
            .unwrap();
        for _ in 0..2 {
            let forward = open(&route.origin, &restored.id).await.unwrap();
            let host = remote::descriptor(&remote::http().unwrap(), &forward.origin)
                .await
                .unwrap();
            assert_eq!(host.environment_id, restored.id);
            forward.close().await;
        }
        remote::remove(&restored.id).await.unwrap();
        retire(&restored.id, retiring(&restored.status(), None))
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn explicit_listeners_override_stale_default_ports_and_legacy_origins() {
    let host = Host::new();
    host.install(DAEMON);
    let legacy = host.attach(Purpose::Pair).await.unwrap();
    assert_eq!(legacy.listener, "192.168.1.9:4100".parse().unwrap());
    assert_eq!(
        host.attach(Purpose::Open).await.unwrap().listener,
        legacy.listener
    );
    let record = host.path(".s1code/remote-listener");
    for address in [
        "100.99.17.1:31111",
        "[fd7a:115c:a1e0::1]:32565",
        "[::1]:8521",
    ] {
        std::fs::write(&record, address).unwrap();
        assert_eq!(
            host.attach(Purpose::Open).await.unwrap().listener,
            address.parse().unwrap()
        );
    }
    for address in [
        "example.com:22",
        "127.0.0.1:0",
        "8.8.8.8:1234",
        "169.254.169.254:80",
        "[::]:8",
    ] {
        std::fs::write(&record, address).unwrap();
        assert_eq!(host.attach(Purpose::Open).await, Err(Error::Start));
    }
    host.release().await.unwrap();
}

#[test]
fn ssh_discovery_respects_includes_and_filters_destinations_covered_by_aliases() {
    let home = tempfile::tempdir().unwrap();
    let ssh = home.path().join(".ssh");
    std::fs::create_dir_all(ssh.join("dev keys/first")).unwrap();
    std::fs::write(
        ssh.join("config"),
        r#"Include dev\ keys/*/*.conf
Host ci
    HostName ci.private
    Port 2222
Host !qa q*
    HostName %h.local
Host qa
    HostName quality.internal
"#,
    )
    .unwrap();
    std::fs::write(
        ssh.join("dev keys/first/team.conf"),
        "Host 'work'\n HostName WORK.private\n Include config\n",
    )
    .unwrap();
    std::fs::write(ssh.join("dev keys/first/.hidden.conf"), "Host hidden\n").unwrap();
    std::fs::write(ssh.join("known_hosts"),"@cert-authority\twork.private,qa.local,quality.internal ssh-ed25519 A\n[ci.private]:2222,[ci.private]:2200,ci.private ssh-ed25519 A\n").unwrap();
    let discovered: Vec<_> = discover(home.path())
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(discovered.iter().any(|s| s == "work"), "{discovered:?}");
    for absent in [
        "hidden",
        "ci.private:2222",
        "ci.private",
        "work.private",
        "quality.internal",
    ] {
        assert!(!discovered.iter().any(|s| s == absent), "{discovered:?}");
    }
    for present in ["ci", "qa", "qa.local", "ci.private:2200"] {
        assert!(discovered.iter().any(|s| s == present), "{discovered:?}");
    }
}

#[tokio::test]
async fn disconnect_must_receive_a_completion_record_from_the_remote_shell() {
    let host = Host::new();
    let ssh = Ssh {
        program: install_script(
            host.dir.path(),
            "quiet-ssh",
            "#!/bin/sh\ncat >/dev/null\nexit 0\n",
        ),
        ..host.ssh.clone()
    };
    let farewell = Farewell::StopIfUnused;
    assert!(ssh.release(&target(), ENVIRONMENT, farewell).await.is_err());
}

#[tokio::test]
async fn refusing_to_stop_an_unverified_process_keeps_its_ownership_record() {
    let host = Host::new();
    host.install(DAEMON);
    host.attach(Purpose::Open).await.unwrap();
    let record = host.path(".s1code/ssh/identity");
    let saved = std::fs::read(&record).unwrap();
    let pid = host.pid().unwrap();
    std::fs::write(&record, "mismatch").unwrap();
    let refused = host.release().await;
    let kept = host.pid();
    let running = host.path(".s1code/up").exists();
    std::fs::write(record, &saved).unwrap();
    std::fs::write(host.path(".s1code/ssh/pid"), &pid).unwrap();
    std::fs::write(host.path(".s1code/ssh/launcher"), LAUNCHER).unwrap();
    host.release().await.unwrap();
    assert!(refused.is_err());
    assert_eq!(kept, Some(pid));
    assert!(running);
}

#[tokio::test]
async fn a_single_missed_ready_check_must_not_spawn_another_copy() {
    let host = Host::new();
    host.install(&DAEMON.replace("devices)","devices) if [ -f \"$root/miss\" ]; then rm \"$root/miss\"; exit 1; fi;")
        .replace("serve)","serve) if [ -f \"$root/starts\" ]; then echo repeated >\"$root/duplicate\"; exit 2; fi;"));
    host.attach(Purpose::Open).await.unwrap();
    std::fs::write(host.path(".s1code/miss"), "").unwrap();
    let second = host.attach(Purpose::Open).await;
    host.release().await.unwrap();
    assert!(second.is_ok(), "{second:?}");
    assert!(!host.path(".s1code/duplicate").exists());
}

#[tokio::test]
async fn an_external_owner_can_finish_starting_without_an_ssh_launch() {
    for file in [
        platform::DAEMON_LOCK,
        &format!("runtime/{}", platform::SERVICE_LAUNCHER_LOCK),
        platform::CLIENT_LAUNCH_LOCK,
    ] {
        let host = Host::new();
        host.install(
            &DAEMON
                .replace(
                    "devices)",
                    "devices) if [ ! -e \"$root/up\" ]; then touch \"$root/up\"; exit 1; fi;",
                )
                .replace(
                    "serve)",
                    "serve) echo duplicate >\"$root/duplicate\"; exit 1;",
                ),
        );
        let home = host.path(".s1code");
        std::fs::create_dir_all(home.join("runtime")).unwrap();
        std::fs::write(home.join("environment-id"), ENVIRONMENT).unwrap();
        std::fs::write(home.join("remote-port"), "4100").unwrap();
        let guard = std::fs::File::create(home.join(file)).unwrap();
        guard.try_lock().unwrap();
        let opened = host.attach(Purpose::Open).await;
        assert!(opened.is_ok(), "{file}: {opened:?}");
        assert!(!home.join("ssh/daemon.log").exists(), "{file}");
        assert!(!home.join("duplicate").exists(), "{file}");
        assert!(host.pid().is_none());
        host.release().await.unwrap();
        assert!(home.join("up").exists());
    }
}

#[tokio::test]
async fn only_exact_archive_versions_may_select_a_remote_installation_directory() {
    let host = Host::new();
    host.install(DAEMON);
    std::fs::create_dir_all(host.path(".s1code")).unwrap();
    std::fs::write(host.path(".s1code/up"), "").unwrap();
    std::fs::write(host.path(".s1code/environment-id"), ENVIRONMENT).unwrap();
    std::fs::write(host.path(".s1code/remote-port"), "4100").unwrap();
    for bad in [
        "latest",
        "1.0",
        "../other",
        "v1.2.3",
        "1.2.3/next",
        "1.2.3-rc.1/..",
    ] {
        assert!(
            matches!(
                host.ssh.attach(&target(), bad, Purpose::Open).await,
                Err(Error::InvalidTarget)
            ),
            "{bad}"
        );
    }
    for good in ["1.2.3", "1.2.3-rc.1"] {
        host.ssh
            .attach(&target(), good, Purpose::Open)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn cancelling_an_unretained_ssh_attempt_drops_the_cached_answer_immediately() {
    let home = tempfile::tempdir().unwrap();
    let ssh = Ssh::new("discard-temporary-password".into(), home.path());
    let target: Target = "unused.test".parse().unwrap();
    let login = Arc::new(auth::Login::new(Some("temporary".into()), None, false).unwrap());
    let weak = Arc::downgrade(&login);
    let mut slot = manager::acquire(&ssh, &target).await;
    slot.login = Some(login);
    drop(slot);
    assert!(weak.upgrade().is_none());
}

#[tokio::test]
async fn a_changed_alias_never_receives_a_cached_answer_or_a_stop() {
    let host = Host::new();
    host.install(DAEMON);
    host.attach(Purpose::Open).await.unwrap();
    let alias = host.path("current");
    let script = format!("#!/bin/sh\ncat '{}'\n", alias.display());
    let reader = Ssh {
        program: install_script(host.dir.path(), "resolve", &script),
        ..host.ssh.clone()
    };
    let mut slot = manager::Slot::default();
    std::fs::write(&alias, "hostname one.test\nuser dev\nport 22\n").unwrap();
    slot.resolve(&reader, &target()).await.unwrap();
    slot.login = Some(Arc::new(
        auth::Login::new(Some("temporary".into()), None, false).unwrap(),
    ));
    slot.retained = Some(ENVIRONMENT.to_owned());
    std::fs::write(&alias, "hostname two.test\nuser dev\nport 22\n").unwrap();
    let farewell = Farewell::StopIfUnused;
    let stopped = slot.leave(&reader, &target(), ENVIRONMENT, farewell).await;
    let running = host.path(".s1code/up").exists();
    slot.resolve(&reader, &target()).await.unwrap();
    host.release().await.unwrap();
    assert_eq!(stopped, Err(Failure::IdentityMismatch));
    assert!(running && slot.login.is_none() && slot.retained.is_none());
}

#[tokio::test]
async fn a_retained_remote_is_still_owned_when_the_last_forward_was_already_lost() {
    let host = Host::new();
    host.install(DAEMON);
    let remote: Target = "new-session.test".parse().unwrap();
    host.attach(Purpose::Open).await.unwrap();
    let mut slot = manager::acquire(&host.ssh, &remote).await;
    slot.resolve(&host.ssh, &remote).await.unwrap();
    slot.retained = Some(ENVIRONMENT.to_owned());
    drop(slot);
    let mut slot = manager::acquire(&host.ssh, &remote).await;
    let saved = slot.retained.clone();
    slot.close(ENVIRONMENT).await;
    let farewell = Farewell::StopIfUnused;
    let result = slot.leave(&host.ssh, &remote, ENVIRONMENT, farewell).await;
    if result.is_err() {
        host.release().await.unwrap();
    }
    assert_eq!(saved.as_deref(), Some(ENVIRONMENT));
    assert_eq!(result, Ok(()));
    assert!(!host.path(".s1code/up").exists());
    assert!(slot.retained.is_none());
}

fn invitation_with_forward(origin: String, child: Child) -> crate::net::remote::Invitation {
    use crate::net::remote::Invitation;
    let tunnel = Tunnel {
        key: (LAUNCHER.into(), target()),
        pending_login: Mutex::default(),
        borrowed: Mutex::default(),
        child: Mutex::new(child),
        environment: ENVIRONMENT.into(),
        remote: (Ipv4Addr::LOCALHOST, 4100).into(),
        origin,
    };
    Invitation {
        computer: false,
        descriptor: serde_json::from_value(serde_json::json!({
            "environmentId":ENVIRONMENT, "label":"Test",
            "protocolVersion":s1_protocol::PROTOCOL_VERSION,"directEndpoints":[]
        }))
        .unwrap(),
        origin: format!("ssh://{}", target()),
        code: "test".into(),
        link: Some(Arc::new(tunnel)),
    }
}

#[tokio::test]
async fn a_closed_forward_is_never_probed_when_confirming_a_pending_invitation() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let mut child = Command::new("true").spawn().unwrap();
    child.wait().await.unwrap();
    let invitation =
        invitation_with_forward(format!("http://{}", listener.local_addr().unwrap()), child);
    tokio::select! {
        biased;
        _=listener.accept()=>panic!("a dead forward was probed"),
        result=crate::net::remote::confirm(invitation,"test".into())=>assert_eq!(result.err(),Some(Failure::EndpointUnavailable))
    }
}

fn waiting_child() -> Child {
    Command::new("cat")
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

#[tokio::test]
async fn closing_a_forward_leaves_no_process_behind() {
    let invitation = invitation_with_forward("http://127.0.0.1:1".into(), waiting_child());
    let tunnel = invitation.link.unwrap();
    assert!(tunnel.running());
    tunnel.close().await;
    assert!(!tunnel.running());
    tunnel.close().await;
}

#[tokio::test]
async fn a_live_forward_recovers_a_truncated_descriptor_but_rejects_a_changed_identity() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_ne!(free_port(Some(port)).await.unwrap(), port);
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let tunnel = invitation_with_forward(origin, waiting_child())
        .link
        .unwrap();
    let monitor = Forward::watch(&tunnel);
    let serve = async {
        for id in [
            None,
            Some(ENVIRONMENT),
            Some("00000000-0000-4000-a000-000000000002"),
        ] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut input = vec![0; 4096];
            assert!(socket.read(&mut input).await.unwrap() > 0);
            let data = serde_json::json!({
                "environmentId": id.unwrap_or(ENVIRONMENT),"label":"working",
                "protocolVersion":s1_protocol::PROTOCOL_VERSION, "directEndpoints":[]
            })
            .to_string();
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            );
            socket.write_all(header.as_bytes()).await.unwrap();
            socket
                .write_all(if id.is_none() { b"{" } else { data.as_bytes() })
                .await
                .unwrap();
            socket.shutdown().await.unwrap();
        }
    };
    let probe = async {
        let http = crate::net::remote::http().unwrap();
        assert_eq!(
            tunnel.describe(&http).await.unwrap().environment_id,
            ENVIRONMENT
        );
        assert!(monitor.live());
        assert_eq!(
            tunnel.describe(&http).await.err(),
            Some(Failure::IdentityMismatch)
        );
    };
    tokio::join!(serve, probe);
    drop(tunnel);
    assert!(!monitor.live());
}

#[tokio::test]
async fn a_new_host_is_trusted_only_by_the_fingerprint_a_person_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let known = dir.path().join("known_hosts");
    let script = r#"#!/bin/sh
known='@known@'
case "$*" in
  *" -G "*) printf 'hostname first.test\nuser dev\nport 2222\nuserknownhostsfile %s /none\n' "$known"; exit 0 ;;
esac
checking=""
for word in "$@"; do
  case "$word" in StrictHostKeyChecking=*) checking="${checking:-${word#*=}}" ;; esac
done
if [ "$checking" = ask ]; then
  question="The authenticity of host 'host.test' can't be established.
ED25519 key fingerprint is SHA256:new+/9.
Are you sure you want to continue connecting (yes/no/[fingerprint])? "
  reply="$("$SSH_ASKPASS" "$question")"
  if [ "$reply" = SHA256:new+/9 ] && ! grep -q '^\[first.test\]:2222' "$known"; then echo accepted; exit 0; fi
fi
if grep -q '^\[first.test\]:2222' "$known"; then echo 'REMOTE HOST IDENTIFICATION HAS CHANGED!' >&2; fi
echo 'Host key verification failed.' >&2
exit 255
"#;
    let script = script.replace("@known@", known.to_str().unwrap());
    let ssh = Ssh {
        program: install_script(dir.path(), "ssh", &script),
        ..client(&dir)
    };
    let adding = Ssh {
        adding: true,
        ..ssh.clone()
    };
    let _window = prompts();
    let target: Target = "dev@first.test:2222".parse().unwrap();
    let enter = |cmd: Ssh, target: Target| async move {
        cmd.say(&target, "check", "", COMMAND_TIMEOUT).await
    };
    let old = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    for (kept, changed, accepted) in [("", false, true), ("", false, false), (old, true, true)] {
        let line = if changed {
            format!("[first.test]:2222 {kept}\nother.test {kept}\n")
        } else {
            String::new()
        };
        std::fs::write(&known, line).unwrap();
        let mut slot = manager::Slot::default();
        slot.resolve(&ssh, &target).await.unwrap();
        let refused = ssh.authorized(&target, &mut slot, enter).await;
        assert!(matches!(
            refused,
            Err(Error::HostKeyUnknown | Error::HostKeyChanged)
        ));
        let person = async {
            let prompt = asked(&target, |_| true).await;
            let fingerprint = "SHA256:new+/9".into();
            assert_eq!(
                prompt.question,
                Question::Identity {
                    fingerprint,
                    changed
                }
            );
            answer(&prompt.id, reply("", false).filter(|_| accepted));
        };
        let (entered, ()) = tokio::join!(adding.authorized(&target, &mut slot, enter), person);
        assert_eq!(entered.is_ok(), accepted, "{changed}");
        let rest = std::fs::read_to_string(&known).unwrap();
        assert_eq!(rest.lines().count(), usize::from(changed));
    }
}

#[tokio::test]
async fn a_remembered_login_signs_in_by_key_until_the_machine_is_removed() {
    let host = Host::new();
    host.install(DAEMON);
    let home = host.dir.path().to_str().unwrap();
    let guarded = format!(
        r#"#!/bin/sh
for word in "$@"; do
  if [ "$last" = -i ] && grep -qF "$(cat "$word.pub")" '{home}/.ssh/authorized_keys'; then in=yes; fi
  last="$word"
done
if [ -n "${{S1_SSH_ANSWER:-}}" ] || [ -n "${{in:-}}" ]; then exec '{home}/ssh' "$@"; fi
echo 'Permission denied (publickey,password).' >&2
exit 255
"#
    );
    std::fs::create_dir_all(host.path(".ssh")).unwrap();
    std::fs::write(host.path(".ssh/authorized_keys"), "ssh-rsa mine me@laptop").unwrap();
    let ssh = Ssh {
        program: install_script(host.dir.path(), "guarded-ssh", &guarded),
        ..host.ssh.clone()
    };
    let _window = prompts();
    let target: Target = "dev@remembered.test".parse().unwrap();
    let mut slot = manager::Slot::default();
    let person = async {
        answer(&asked(&target, |_| true).await.id, reply("secret", true));
    };
    let (attached, ()) = tokio::join!(slot.attach(&ssh, &target, Purpose::Open), person);
    assert!(attached.unwrap().key_saved);
    let mut later = manager::Slot::default();
    let again = later.attach(&ssh, &target, Purpose::Open).await.unwrap();
    assert!(!again.key_saved && later.login.is_none());
    let accepted = || std::fs::read_to_string(host.path(".ssh/authorized_keys")).unwrap();
    assert_eq!(accepted().lines().count(), 2);
    for (farewell, running) in [
        (Farewell::KeepRunning, true),
        (Farewell::StopIfUnused, false),
    ] {
        if !running {
            let (kept, ()) = tokio::join!(slot.attach(&ssh, &target, Purpose::Open), async {
                answer(&asked(&target, |_| true).await.id, reply("secret", true));
            });
            assert!(kept.unwrap().key_saved);
        }
        slot.login = None;
        slot.leave(&ssh, &target, ENVIRONMENT, farewell)
            .await
            .unwrap();
        assert_eq!(accepted(), "ssh-rsa mine me@laptop\n");
        assert_eq!(std::fs::read_dir(&ssh.keys).unwrap().count(), 0);
        assert_eq!(host.path(".s1code/up").exists(), running);
    }
}

#[tokio::test]
async fn a_managed_service_outlives_the_app_and_goes_with_its_last_device() {
    let host = Host::new();
    let managed = DAEMON.replace(
        "service) exit 1 ;;",
        r#"service)
    echo "$4" >>"$root/service"
    if [ "$4" = install ]; then
      mkdir -p "$root/runtime"
      cp "$0" "$root/runtime/s1-launcher"
      "$0" --home "$root" serve >/dev/null 2>&1 &
    else
      kill "$(tail -n 1 "$root/starts")"
      while [ -f "$root/up" ]; do sleep 0.05; done
    fi
    ;;"#,
    );
    host.install(&managed);
    let attached = host.attach(Purpose::Pair).await.unwrap();
    assert_eq!(attached.code.as_deref(), Some("ABCD"));
    assert_eq!(host.pid().unwrap().trim(), "service");
    let devices = host.path(".s1code/devices");
    std::fs::write(&devices, "a\trevoked\tMac\nb\tpaired\tPhone\n").unwrap();
    host.release().await.unwrap();
    assert!(host.path(".s1code/up").exists());
    std::fs::write(&devices, "a\trevoked\tMac\nb\trevoked\tPhone\n").unwrap();
    let account = host.path(".s1code/connect");
    std::fs::write(&account, r#"{"revision":"1","tunnel":"online"}"#).unwrap();
    host.release().await.unwrap();
    assert!(host.path(".s1code/up").exists());
    std::fs::write(&account, r#"{"revision":"2","tunnel":"unlink_pending"}"#).unwrap();
    host.release().await.unwrap();
    assert!(!host.path(".s1code/up").exists());
    assert!(!host.path(".s1code/runtime").exists());
    let commands = std::fs::read_to_string(host.path(".s1code/service")).unwrap();
    assert_eq!(commands, "install\nuninstall\n");
}

#[tokio::test]
async fn setup_steps_are_heard_while_the_remote_script_is_still_running() {
    let (mut script, output) = tokio::io::duplex(64);
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
    let hearing = tokio::spawn(collect(Some(output), move |line| {
        let _ = tell.send(Stage::heard(line));
    }));
    for (line, stage) in [
        ("s1-attach step check\r\n", Some(Stage::Checking)),
        ("banner\n", None),
        ("s1-attach step install\n", Some(Stage::Installing)),
        ("s1-attach step start\n", Some(Stage::Starting)),
    ] {
        script.write_all(line.as_bytes()).await.unwrap();
        assert_eq!(told.recv().await.unwrap(), stage);
    }
    drop(script);
    assert!(hearing.await.unwrap().contains("banner"));
}
