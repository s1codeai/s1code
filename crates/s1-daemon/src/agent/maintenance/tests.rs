use std::future::{Future, poll_fn};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use s1_protocol::model::AgentKind;
use s1_protocol::platform::canonicalize;
use s1_protocol::settings::{
    AgentSettings, Maintenance as SettingsMaintenance, Settings, SettingsUpdateParams,
};
use s1_protocol::update::{AgentUpdateFailure, AgentUpdateStatus, InstallMethod, VersionStatus};
use s1_provider::{AgentRegistry, AgentSpec, Env, LaunchCommand};
use tempfile::TempDir;

use super::install::Installation;
use super::latest::{Cache, Endpoints};
use super::{Maintenance, Request, version};
use crate::agent::launcher::Launcher;
use crate::settings::SettingsStore;

fn file(path: &Path, content: &str) {
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    s1_provider::testing::install_script(dir, name, content);
}

fn script(path: &Path, body: &str) {
    file(path, &format!("#!/bin/sh\n{body}\n"));
}

fn link(path: &Path, target: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    symlink(target, path).unwrap();
}

fn env(root: &Path) -> Env {
    [
        ("HOME".into(), root.display().to_string()),
        (
            "PATH".into(),
            format!("{}:/usr/bin:/bin", root.join("bin").display()),
        ),
    ]
    .into()
}

#[tokio::test]
async fn maintenance_install_methods_follow_real_executable_ownership() {
    use AgentKind::{Acp, Agy, Claude, Codex, Dsh, Grok, Opencode, Pi};
    use InstallMethod::{Bun, Homebrew, MacPorts, Mise, Native, Npm, Pnpm, Unknown, Volta, Yarn};

    let cases = [
        (Claude, ".local/share/claude/versions/2.0.0", Native, true),
        (
            Codex,
            ".codex/packages/standalone/1.0.0/bin/codex",
            Native,
            true,
        ),
        (Agy, ".local/bin/agy", Native, true),
        (
            Grok,
            ".grok/downloads/agent-host-2.0.25-macos-aarch64",
            Native,
            true,
        ),
        (
            Grok,
            ".grok/downloads/grok-1.0.116-macos-aarch64",
            Native,
            true,
        ),
        (
            Grok,
            "local/lib/node_modules/@xai-official/grok/bin/grok",
            Npm,
            true,
        ),
        (Grok, "elsewhere/grok", Unknown, true),
        (Opencode, ".opencode/bin/opencode", Native, true),
        (Pi, "standalone/pi", Native, false),
        (
            Dsh,
            "local/lib/node_modules/@deepseek-ai/dsh/bin/dsh",
            Npm,
            true,
        ),
        (Codex, ".bun/bin/codex", Bun, false),
        (Codex, ".local/share/pnpm/codex", Pnpm, false),
        (
            Codex,
            ".config/yarn/global/node_modules/@openai/codex/bin/codex",
            Yarn,
            true,
        ),
        (Codex, ".volta/bin/volta-shim", Volta, true),
        (Codex, ".vite-plus/bin/codex", Npm, false),
        (
            Claude,
            "brew/Caskroom/claude-code/2.0.0/claude",
            Homebrew,
            true,
        ),
        (Claude, "ports/bin/claude", MacPorts, true),
        (Pi, ".local/share/mise/installs/pi/1.0.0/bin/pi", Mise, true),
        (
            Codex,
            "project/node_modules/@openai/codex/bin/codex",
            Unknown,
            true,
        ),
        (
            Acp,
            "local/lib/node_modules/@deepseek-ai/dsh/bin/dsh",
            Unknown,
            true,
        ),
    ];
    for (agent, path, method, custom) in cases {
        let root = tempfile::tempdir().unwrap();
        let root = canonicalize(root.path()).unwrap();
        let real = root.join(path);
        file(&real, "ELF");
        let command = if method == Volta {
            let volta_bin = root.join(".volta/bin");
            std::fs::create_dir_all(root.join(".volta/tools/image/packages/@openai/codex"))
                .unwrap();
            let command = volta_bin.join("codex");
            link(&command, &real);
            command
        } else if method == Mise {
            let command = root.join(".local/share/mise/shims/pi");
            let active = real.ancestors().nth(2).unwrap();
            let mise = root.join("bin/mise");
            script(
                &mise,
                &format!(
                    r#"case "$1" in
which) printf '%s\n' '{}';;
ls) printf '%s\n' '[{{"install_path":"{}","requested_version":"latest","active":true}}]';;
esac"#,
                    real.display(),
                    active.display(),
                ),
            );
            link(&command, &mise);
            command
        } else if method == Native && agent == Agy {
            real.clone()
        } else {
            let link_path = root.join("bin").join(agent.as_str());
            link(&link_path, &real);
            link_path
        };
        for tool in ["npm", "bun", "pnpm", "yarn", "volta", "vp"] {
            script(&root.join("bin").join(tool), "printf '11.0.0\\n'");
        }
        script(
            &root.join("brew/bin/brew"),
            &format!("printf '%s\\n' '{}'", root.join("brew").display()),
        );
        script(
            &root.join("ports/bin/port"),
            "printf 'is provided by: claude-code\\n'",
        );
        let launch = LaunchCommand {
            program: command.display().to_string(),
            env: env(&root),
            ..Default::default()
        };
        let resolved =
            Installation::resolve(agent, &launch, version("1.0.0").as_ref(), custom).await;
        assert_eq!(resolved.method, method, "{agent} {path}");
        assert_eq!(
            resolved.action.is_some(),
            !matches!(method, Unknown | MacPorts),
            "{agent} {path}"
        );
    }
}

#[tokio::test]
async fn a_shim_does_not_make_homebrew_mise_the_agent_to_upgrade() {
    let root = tempfile::tempdir().unwrap();
    let home = canonicalize(root.path()).unwrap();
    let mise = home.join("brew/Cellar/mise/2026.9.4/bin/mise");
    script(&mise, "exit 1");
    script(
        &home.join("brew/bin/brew"),
        &format!("echo '{}'", home.join("brew").display()),
    );
    for kind in [AgentKind::Dsh, AgentKind::Agy] {
        let shim = home.join("mise/shims").join(kind.as_str());
        link(&shim, &mise);
        let command = LaunchCommand {
            program: shim.display().to_string(),
            env: env(&home),
            ..LaunchCommand::default()
        };
        let installation = Installation::resolve(kind, &command, None, false).await;
        assert_eq!(installation.method, InstallMethod::Mise, "{kind}");
        assert!(installation.action.is_none(), "{kind}");
    }
}

#[tokio::test]
async fn maintenance_unproven_paths_and_package_generation_stay_manual() {
    let root = tempfile::tempdir().unwrap();
    let command = root.path().join("custom/pi");
    script(&command, "exit 1");
    let launch = LaunchCommand {
        program: command.display().to_string(),
        env: env(root.path()),
        ..Default::default()
    };
    let pi = Installation::resolve(AgentKind::Pi, &launch, None, true).await;
    assert_eq!(pi.method, InstallMethod::Unknown);
    assert!(pi.action.is_none());

    let program = root.path().join(".local/bin/agy");
    script(&program, "exit 1");
    let launch = LaunchCommand {
        program: program.display().to_string(),
        ..launch
    };
    let agy = Installation::resolve(AgentKind::Agy, &launch, None, true).await;
    assert_eq!(agy.method, InstallMethod::Unknown);
    assert!(agy.action.is_none());

    let tool = root.path().join("bin/npm");
    script(&tool, "exit 0");
    let opencode = root
        .path()
        .join("lib/node_modules/@opencode/cli/bin/opencode");
    file(&opencode, "ELF");
    let launch = LaunchCommand {
        program: opencode.display().to_string(),
        ..launch
    };
    let v1 = Installation::resolve(
        AgentKind::Opencode,
        &launch,
        version("1.1.0").as_ref(),
        true,
    )
    .await;
    let v2 = Installation::resolve(
        AgentKind::Opencode,
        &launch,
        version("2.1.0").as_ref(),
        true,
    )
    .await;
    assert!(v1.action.is_none());
    assert_eq!(v2.method, InstallMethod::Npm);
    assert!(
        v2.action
            .unwrap()
            .args
            .iter()
            .any(|arg| arg == "@opencode/cli@latest")
    );
}

#[tokio::test]
async fn grok_updates_its_own_home_and_reports_its_own_channel() {
    let root = tempfile::tempdir().unwrap();
    let root = canonicalize(root.path()).unwrap();
    let real = root.join("custom/downloads/agent-host-2.0.25-macos-aarch64");
    file(&real, "ELF");
    let command = root.join(".local/bin/grok");
    link(&command, &real);
    let mut env = env(&root);
    env.insert("GROK_DISABLE_AUTOUPDATER".into(), "1".into());
    let launch = LaunchCommand {
        program: command.display().to_string(),
        env,
        ..LaunchCommand::default()
    };
    let mut installation = Installation::resolve(AgentKind::Grok, &launch, None, false).await;
    let action = installation.action.as_mut().unwrap();
    assert_eq!(action.args, ["update"]);
    assert_eq!(
        action.env.get("GROK_HOME").map(String::as_str),
        root.join("custom").to_str()
    );
    assert!(!action.env.contains_key("GROK_DISABLE_AUTOUPDATER"));

    let report = root.join("bin/grok-report");
    script(
        &report,
        r#"[ "$*" = "update --check --json" ] || exit 1
printf '%s\n' '{"currentVersion":"2.0.25","latestVersion":"2.1.0","updateAvailable":true}'"#,
    );
    action.executable = report;
    let latest = Endpoints::fixture(None, "http://127.0.0.1:9")
        .latest(&installation)
        .await;
    assert_eq!(latest, version("2.1.0"));
}

#[tokio::test(start_paused = true)]
async fn maintenance_cache_expires_misses_first_and_retains_last_known_after_refresh() {
    let cache = Cache::default();
    let key = || "codex".to_owned();
    assert!(
        cache
            .get(key(), false, async { None })
            .await
            .version
            .is_none()
    );
    assert!(
        cache
            .get(key(), false, async { panic!("cached missing version") })
            .await
            .version
            .is_none()
    );
    tokio::time::advance(Duration::from_secs(60)).await;

    let first = cache.get(key(), false, async { version("1.0.0") }).await;
    tokio::time::advance(Duration::from_secs(59 * 60)).await;
    let cached = cache
        .get(key(), false, async { panic!("cached release") })
        .await;
    assert_eq!(first.version, cached.version);

    cache.clear();
    let retained = cache.get(key(), false, async { None }).await;
    assert_eq!(retained.version, first.version);
    assert_eq!(retained.checked_at, first.checked_at);
    assert!(
        cache
            .get(key(), true, async { None })
            .await
            .version
            .is_none()
    );
    tokio::time::advance(Duration::from_secs(60)).await;
    assert_eq!(
        cache
            .get(key(), false, async { version("2.0.0") })
            .await
            .version,
        version("2.0.0")
    );
}

struct Fixture {
    root: TempDir,
    launcher: Launcher,
    maintenance: Maintenance,
}

impl Fixture {
    fn new(installer: &str, checks: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let real = root.path().join("lib/node_modules/@openai/codex/bin/codex");
        script(
            &real,
            r#"read -r version < "$HOME/version"; printf 'codex-cli %s\n' "$version""#,
        );
        link(&root.path().join("bin/codex"), &real);
        script(
            &root.path().join("bin/npm"),
            &format!(
                r#"
case "$1" in
outdated)
    printf 'lookup\n' >> "$HOME/lookups"
    printf '%s\n' '{{"@openai/codex":{{"latest":"2.0.0"}}}}'
    exit 1;;
install)
    printf 'update\n' >> "$HOME/installs"
    {installer};;
*) exit 9;;
esac"#
            ),
        );
        let mut registry = AgentRegistry::empty();
        registry.upsert(AgentSpec::builtin(AgentKind::Codex));
        let mut settings = Settings::default();
        settings.maintenance.agent_update_checks = Some(checks);
        let launcher = Launcher::new(registry, env(root.path()))
            .with_settings(Arc::new(SettingsStore::in_memory(settings)));
        let maintenance = Maintenance {
            endpoints: Endpoints::fixture(None, "fixture"),
            ..Maintenance::default()
        };
        let fixture = Self {
            root,
            launcher,
            maintenance,
        };
        fixture.set_version("1.0.0");
        fixture
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn set_version(&self, version: &str) {
        std::fs::write(self.path("version"), format!("{version}\n")).unwrap();
    }

    async fn request(&self) -> Request {
        let target = self.launcher.maintenance_target("codex").await.unwrap();
        let current = std::fs::read_to_string(self.path("version")).unwrap();
        let inspection = self
            .maintenance
            .inspect(
                "codex",
                target.kind,
                &target.command,
                Some(&current),
                target.custom,
                self.launcher
                    .settings()
                    .get()
                    .maintenance
                    .agent_update_checks(),
            )
            .await;
        self.maintenance.queue("codex");
        inspection.request(target.kind).unwrap()
    }

    async fn run(&self, request: Request) -> Result<AgentUpdateStatus, AgentUpdateFailure> {
        let result = self
            .maintenance
            .run("codex", request, &self.launcher, || {})
            .await;
        self.maintenance.finish("codex", result.clone());
        result
    }
}

#[tokio::test]
async fn maintenance_already_current_skips_the_installer() {
    let fixture = Fixture::new("exit 3", true);
    fixture.set_version("2.0.0");
    let request = fixture.request().await;
    assert_eq!(fixture.run(request).await, Ok(AgentUpdateStatus::Unchanged));
    assert!(!fixture.path("installs").exists());
}

#[tokio::test]
async fn maintenance_skips_a_shared_installation_already_relinked_by_an_update() {
    let fixture = Fixture::new("exit 3", true);
    let queued = fixture.request().await;
    let stale = fixture.request().await;
    let link_path = fixture.path("bin/codex");
    let old = canonicalize(&link_path).unwrap();
    let new = old.with_file_name("codex-v2");
    std::fs::copy(old, &new).unwrap();
    std::fs::remove_file(&link_path).unwrap();
    link(&link_path, &new);
    assert_eq!(
        fixture.run(stale).await,
        Err(AgentUpdateFailure::InstallationChanged)
    );
    fixture.set_version("2.0.0");
    assert_eq!(fixture.run(queued).await, Ok(AgentUpdateStatus::Unchanged));
    assert!(!fixture.path("installs").exists());
}

#[tokio::test]
async fn maintenance_reprobes_after_success_and_reports_still_outdated_as_unchanged() {
    let fixture = Fixture::new(r#"printf '2.0.0\n' > "$HOME/version""#, true);
    let request = fixture.request().await;
    assert_eq!(fixture.run(request).await, Ok(AgentUpdateStatus::Succeeded));

    let fixture = Fixture::new("exit 0", true);
    let request = fixture.request().await;
    assert_eq!(fixture.run(request).await, Ok(AgentUpdateStatus::Unchanged));

    let fixture = Fixture::new(r#"rm -f "$HOME/version""#, true);
    let request = fixture.request().await;
    assert_eq!(fixture.run(request).await, Ok(AgentUpdateStatus::Unchanged));
}

#[tokio::test]
async fn maintenance_failure_reports_exit_code_and_bounded_output() {
    let fixture = Fixture::new(
        r#"printf 'start%10010s\n' x >&2; printf '%0250d end\n' 0 >&2; exit 7"#,
        true,
    );
    let request = fixture.request().await;
    assert_eq!(
        fixture.run(request).await,
        Err(AgentUpdateFailure::CommandFailed { exit_code: Some(7) })
    );
    let state = fixture.maintenance.state("codex").unwrap();
    let output = state.output.unwrap();
    assert!(output.len() <= 10_000);
    assert!(output.contains("end"));
    assert!(!output.contains("start"));
    assert!(state.progress.unwrap().chars().count() <= 200);
}

#[tokio::test]
async fn maintenance_aborts_when_the_configured_installation_changes() {
    let fixture = Fixture::new("exit 3", true);
    let request = fixture.request().await;
    let other = fixture.path("other-codex");
    script(&other, "exit 3");
    let mut agent = AgentSettings::new("codex");
    agent.binary_path = Some(other.display().to_string());
    fixture
        .launcher
        .settings()
        .update(
            SettingsUpdateParams {
                agents: vec![agent],
                ..Default::default()
            },
            |id| id == "codex",
        )
        .unwrap();
    assert_eq!(
        fixture.run(request).await,
        Err(AgentUpdateFailure::InstallationChanged)
    );
    assert!(!fixture.path("installs").exists());
}

async fn pending<T>(mut future: Pin<&mut impl Future<Output = T>>) {
    poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
}

#[tokio::test]
async fn maintenance_queues_behind_machine_lock() {
    let fixture = Fixture::new(r#"printf '2.0.0\n' > "$HOME/version""#, true);
    let request = fixture.request().await;
    let lock = super::process::lock_file(&request.previous.action.as_ref().unwrap().lock).unwrap();
    lock.lock().unwrap();
    tokio::time::pause();
    let update = fixture.run(request);
    tokio::pin!(update);
    pending(update.as_mut()).await;
    assert_eq!(
        fixture.maintenance.state("codex").unwrap().status,
        AgentUpdateStatus::Queued
    );
    assert!(!fixture.path("installs").exists());
    drop(lock);
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::time::resume();
    assert_eq!(update.await, Ok(AgentUpdateStatus::Succeeded));
}

#[tokio::test]
async fn maintenance_waits_for_work_from_an_alias_and_queues_new_work() {
    let fixture = Fixture::new(r#"printf '2.0.0\n' > "$HOME/version""#, true);
    let request = fixture.request().await;
    let target = fixture.launcher.maintenance_target("codex").await.unwrap();
    let alias = fixture.path("bin/codex-alias");
    link(&alias, &fixture.path("bin/codex"));
    let alias = LaunchCommand {
        program: alias.display().to_string(),
        ..target.command
    };
    let existing = fixture.maintenance.work("work-codex", Some(&alias)).await;
    let held_revision = existing.revision();
    let update = fixture.run(request);
    tokio::pin!(update);
    pending(update.as_mut()).await;
    assert_eq!(
        fixture.maintenance.state("codex").unwrap().status,
        AgentUpdateStatus::Queued
    );
    let new_work = fixture.maintenance.work("work-codex", Some(&alias));
    tokio::pin!(new_work);
    pending(new_work.as_mut()).await;
    assert!(!fixture.path("installs").exists());
    drop(existing);
    assert_eq!(update.await, Ok(AgentUpdateStatus::Succeeded));
    assert_ne!(new_work.await.revision(), held_revision);
}

#[tokio::test]
async fn maintenance_gives_up_as_busy_when_work_outlasts_the_drain() {
    let fixture = Fixture::new(r#"printf '2.0.0\n' > "$HOME/version""#, true);
    let request = fixture.request().await;
    let target = fixture.launcher.maintenance_target("codex").await.unwrap();
    let turn = fixture
        .maintenance
        .work("codex", Some(&target.command))
        .await;
    tokio::time::pause();
    let update = fixture.run(request);
    tokio::pin!(update);
    pending(update.as_mut()).await;
    let probe = fixture.maintenance.work("codex", Some(&target.command));
    tokio::pin!(probe);
    pending(probe.as_mut()).await;
    tokio::time::advance(super::UPDATE_DRAIN_TIMEOUT).await;
    assert_eq!(update.await, Err(AgentUpdateFailure::Busy));
    tokio::time::resume();
    assert_eq!(probe.await.revision(), turn.revision());
    assert!(!fixture.path("installs").exists());
    let state = fixture.maintenance.state("codex").unwrap();
    assert_eq!(state.status, AgentUpdateStatus::Failed);
    assert_eq!(state.failure, Some(AgentUpdateFailure::Busy));
}

#[tokio::test]
async fn maintenance_setting_off_skips_latest_lookups_even_during_update() {
    let fixture = Fixture::new(r#"printf '2.0.0\n' > "$HOME/version""#, true);
    fixture
        .launcher
        .settings()
        .update(
            SettingsUpdateParams {
                maintenance: Some(SettingsMaintenance {
                    agent_update_checks: Some(false),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_| true,
        )
        .unwrap();
    let before = fixture.request().await;
    assert_eq!(fixture.run(before).await, Ok(AgentUpdateStatus::Succeeded));
    assert!(!fixture.path("lookups").exists());
}

#[tokio::test]
async fn maintenance_fake_agent_publishes_behind_then_current() {
    let mut registry = AgentRegistry::empty();
    registry.upsert(AgentSpec::builtin(AgentKind::Fake));
    let launcher = Launcher::new(registry, Env::new()).with_provider(
        AgentKind::Fake,
        Arc::new(s1_provider::fake::FakeProvider::default()),
    );
    launcher.refresh().await;
    let before = launcher.agents().pop().unwrap();
    assert_eq!(
        before.version_advisory.unwrap().status,
        VersionStatus::BehindLatest
    );
    let request = launcher
        .maintenance_request("fake", AgentKind::Fake)
        .unwrap();
    launcher.maintenance.queue("fake");
    let result = launcher
        .maintenance
        .run("fake", request, &launcher, || {})
        .await;
    assert_eq!(result, Ok(AgentUpdateStatus::Succeeded));
    launcher.maintenance.finish("fake", result);
    launcher.refresh().await;
    let after = launcher.agents().pop().unwrap();
    assert_eq!(
        after.version_advisory.unwrap().status,
        VersionStatus::Current
    );
    assert_eq!(after.update.unwrap().status, AgentUpdateStatus::Succeeded);
}
