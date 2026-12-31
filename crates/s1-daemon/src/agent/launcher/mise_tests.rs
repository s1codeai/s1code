use std::os::unix::fs::symlink;

use s1_provider::testing::install_script;

use super::*;
use AgentKind::{Acp, Agy, Claude, Codex, Dsh, Grok, Opencode, Pi};

fn fixture(root: &Path) -> Launcher {
    let shims = root.join(".local/share/mise/shims");
    std::fs::create_dir_all(&shims).unwrap();
    let mise = install_script(
        root,
        "mise",
        r#"#!/bin/sh
if [ "${0##*/}" = mise ]; then
    [ "$MISE_OFFLINE" = 1 ] || exit 2
    [ ! -f "$HOME/failed" ] || exit 2
    [ "$1" = which ] && [ -x "$HOME/active/$2" ] || exit 1
    echo "$HOME/active/$2"
    exit 0
fi
if [ -x "$HOME/active/${0##*/}" ]; then
    exec "$HOME/active/${0##*/}" "$@"
fi
echo "mise ERROR No version is set for shim: ${0##*/}" >&2
exit 1
"#,
    );
    let registry = AgentRegistry::builtin().with(AgentSpec::new("custom", "Custom", Acp, "custom"));
    for spec in registry.specs() {
        symlink(&mise, shims.join(&spec.command)).unwrap();
    }
    let env = Env::from([
        (
            "PATH".into(),
            format!("{}:{}", shims.display(), root.join("bin").display()),
        ),
        ("HOME".into(), root.display().to_string()),
    ]);
    let mut settings = Settings::default();
    settings.maintenance.agent_update_checks = Some(false);
    Launcher::new(registry, env)
        .with_settings(Arc::new(SettingsStore::in_memory(settings)))
        .with_provider(Codex, Arc::new(s1_codex::CodexProvider::new()))
        .with_provider(Claude, Arc::new(s1_claude::ClaudeProvider::new()))
        .with_provider(Agy, Arc::new(s1_acp::AcpProvider::agy()))
        .with_provider(Dsh, Arc::new(s1_acp::AcpProvider::dsh()))
        .with_provider(Grok, Arc::new(s1_acp::AcpProvider::grok()))
        .with_provider(Pi, Arc::new(s1_pi::PiProvider::new()))
        .with_provider(Opencode, Arc::new(s1_opencode::OpencodeProvider::new()))
        .with_provider(Acp, Arc::new(s1_acp::AcpProvider::generic()))
}

#[tokio::test]
async fn inactive_mise_shims_without_a_cli_do_not_offer_sign_in() {
    let root = tempfile::tempdir().unwrap();
    let launcher = fixture(root.path());
    launcher.refresh().await;
    for agent in launcher.agents() {
        assert_eq!(
            agent.status,
            AgentStatus::NotInstalled,
            "{}",
            agent.agent_id
        );
        assert!(!agent.available);
        let health = agent.health.unwrap();
        assert!(!health.installed);
        assert_eq!(
            health.message,
            Some(s1_protocol::model::ProviderStatusMessage::CliMissing)
        );
    }
}

#[tokio::test]
async fn probes_and_login_can_reach_the_cli_behind_an_inactive_shim() {
    let root = tempfile::tempdir().unwrap();
    let launcher = fixture(root.path());
    let bin = root.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    for spec in launcher.registry().specs() {
        install_script(
            &bin,
            &spec.command,
            "#!/bin/sh\n[ \"$1\" = --version ] && echo 1.0.0\n",
        );
    }
    launcher.refresh().await;
    for agent in launcher.agents() {
        let health = agent.health.unwrap();
        assert_eq!(
            health.executable.as_deref(),
            bin.join(&agent.agent_id).to_str()
        );
        assert!(health.installed, "{}", agent.agent_id);
        if matches!(agent.kind, Claude | Codex | Agy | Grok | Opencode | Pi) {
            let login = launcher.login(&agent.agent_id).await.unwrap();
            assert_eq!(
                s1_provider::cli_version(&login).await.as_deref(),
                Some("1.0.0")
            );
        }
    }
}

#[tokio::test]
async fn a_new_local_install_recovers_the_account_models_and_session_on_recheck() {
    let root = tempfile::tempdir().unwrap();
    let launcher = fixture(root.path());
    let check = || launcher.refresh_only(Some(vec!["codex".into()]));
    let codex = || {
        launcher
            .agents()
            .into_iter()
            .find(|agent| agent.kind == Codex)
            .unwrap()
    };
    check().await;
    assert!(!codex().available);
    assert!(launcher.login("codex").await.is_err());

    let bin = root.path().join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let python =
        crate::agent::path::find_executable("python3", std::env::var("PATH").ok().as_deref())
            .unwrap();
    symlink(python, bin.join("python3")).unwrap();
    let program = install_script(
        &bin,
        "codex",
        include_str!("../../../../s1-codex/tests/support/fake_app_server.py"),
    );
    check().await;
    let agent = codex();
    assert!(agent.available);
    let health = agent.health.unwrap();
    assert_eq!(health.executable.as_deref(), program.to_str());
    assert_eq!(health.auth.status, ProviderAuthStatus::Authenticated);
    assert!(
        agent
            .models
            .iter()
            .any(|model| model.model_id == "gpt-6-luna")
    );
    let target = launcher.maintenance_target("codex").await.unwrap();
    let login = launcher.login("codex").await.unwrap();
    assert_eq!(login.program, program.to_str().unwrap());
    assert_eq!(login.args, ["login"]);
    assert_eq!(target.command.program, login.program);
    assert!(!login.env.contains_key("MISE_OFFLINE"));
    let config = SessionConfig::new("test", root.path(), "codex");
    let handle = launcher.start("codex", config).unwrap().await.unwrap();
    handle.send(s1_provider::DriverCommand::Shutdown);
    launcher.shutdown().await;
    std::fs::remove_file(program).unwrap();
    check().await;
    assert!(!codex().available);
    assert!(codex().limits.is_none());
}

#[tokio::test]
async fn active_shims_and_explicit_paths_keep_precedence() {
    let root = tempfile::tempdir().unwrap();
    let launcher = fixture(root.path());
    for name in ["active", "bin"] {
        let dir = root.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        install_script(&dir, "codex", &format!("#!/bin/sh\necho {name}\n"));
    }
    let login = launcher.login("codex").await.unwrap();
    assert_eq!(
        s1_provider::cli_version(&login).await.as_deref(),
        Some("active")
    );
    std::fs::write(root.path().join("failed"), "").unwrap();
    assert!(launcher.login("codex").await.is_err());

    let explicit = root.path().join("bin/codex");
    let mut settings = Settings::default();
    let mut agent = AgentSettings::new("codex");
    agent.binary_path = Some(explicit.display().to_string());
    settings.upsert(agent);
    let launcher = launcher.with_settings(Arc::new(SettingsStore::in_memory(settings)));
    let login = launcher.login("codex").await.unwrap();
    assert_eq!(login.program, explicit.display().to_string());
    assert_eq!(
        s1_provider::cli_version(&login).await.as_deref(),
        Some("bin")
    );
}
