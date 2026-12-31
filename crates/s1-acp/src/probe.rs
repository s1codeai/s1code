use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use s1_protocol::platform::canonicalize;
use s1_provider::process::{agent_command, kill_child};
use s1_provider::{LaunchCommand, ProviderAccount, ProviderStatus, cli_version, spawn_piped};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::process::Command;

use crate::peer::{Framing, Peer, Retention};
use crate::profile::{AcpProfile, ProbeHistory, ProbeStrategy, VersionSource};
use crate::protocol::{error_message, initialize, is_v2, parse_session_meta, session_capability};

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const DELETE_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(unix)]
const DSH_EXECUTABLES: &[&str] = &["dsh", "dsh.cmd", "dsh.exe"];
#[cfg(windows)]
const DSH_EXECUTABLES: &[&str] = &["dsh", "dsh.cmd", "dsh.exe", "dsh.bat", "dsh.ps1"];
const AUTH_WORDS: [&str; 8] = [
    "authenticate",
    "authenticated",
    "authenticates",
    "authenticating",
    "authentication",
    "credential",
    "credentials",
    "login",
];

pub async fn probe(profile: &AcpProfile, command: LaunchCommand) -> ProviderStatus {
    match &profile.probe {
        ProbeStrategy::ModelsCommand { args } => crate::agy::probe::check(command, args).await,
        ProbeStrategy::AcpHandshake { history, version } => {
            probe_acp_handshake(profile, command, *history, *version, false).await
        }
        ProbeStrategy::GrokInitialize => crate::grok::probe::check(profile, command).await,
    }
}

pub fn write_dsh_temp_patch(root: &Path) -> io::Result<PathBuf> {
    let patch_path = root.join("probe.json");
    let body = json!([
        {"id": "session-persistence-jsonl", "config": {"root": root.join("sessions")}},
        {"id": "session-projection-cache", "disabled": true}
    ]);
    std::fs::write(&patch_path, serde_json::to_vec(&body)?)?;
    Ok(patch_path)
}

pub(crate) async fn probe_acp_handshake(
    profile: &AcpProfile,
    command: LaunchCommand,
    history: ProbeHistory,
    source: VersionSource,
    verify_login: bool,
) -> ProviderStatus {
    let Ok(dir) = tempfile::tempdir() else {
        return ProviderStatus::default();
    };
    let work = dir.path().join("work");
    if std::fs::create_dir_all(&work).is_err() {
        return ProviderStatus::default();
    }
    let version = cli_version(&command).await;
    let Ok(mut cmd) = handshake_command(profile, &command, dir.path(), history) else {
        return ProviderStatus::default();
    };
    cmd.env_clear().envs(&command.env).current_dir(&work);
    let Ok((mut child, io)) = spawn_piped(&mut cmd) else {
        return ProviderStatus::default();
    };
    let mut peer =
        Peer::new(io, None, Framing::Lenient).retain(Retention::Latest(advertises_options));
    let result = tokio::time::timeout(
        PROBE_TIMEOUT,
        discover(&mut peer, &work, version.clone(), source, verify_login),
    )
    .await;
    kill_child(&mut child).await;
    match result {
        Ok(Some(status)) => status,
        _ => ProviderStatus {
            installed: version.is_some(),
            version,
            ..ProviderStatus::default()
        },
    }
}

fn handshake_command(
    profile: &AcpProfile,
    command: &LaunchCommand,
    root: &Path,
    history: ProbeHistory,
) -> io::Result<Command> {
    let mut cmd = agent_command(&command.program, &command.env);
    let args: Vec<_> = profile.subcommand.iter().chain(&command.args).collect();
    let separator = args
        .iter()
        .position(|arg| arg.as_str() == "--")
        .unwrap_or(args.len());
    let launcher = &args[..separator];
    cmd.args(launcher);
    if history == ProbeHistory::Redirected || launches_dsh_acp(&command.program, launcher) {
        cmd.arg("--patch").arg(write_dsh_temp_patch(root)?);
    }
    cmd.args(&args[separator..]);
    Ok(cmd)
}

fn launches_dsh_acp(program: &str, launcher: &[&String]) -> bool {
    let executable = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    DSH_EXECUTABLES.contains(&executable.as_str())
        && (launcher.first().is_some_and(|arg| arg.as_str() == "acp")
            || launcher.iter().any(|arg| arg.as_str() == "--profile=acp")
            || launcher
                .windows(2)
                .any(|pair| pair[0] == "--profile" && pair[1] == "acp"))
}

async fn discover<W, R>(
    peer: &mut Peer<W, R>,
    work: &Path,
    version: Option<String>,
    source: VersionSource,
    verify_login: bool,
) -> Option<ProviderStatus>
where
    W: AsyncWrite + Unpin + Send,
    R: AsyncBufRead + Unpin + Send,
{
    let hello = peer
        .exchange(
            "initialize",
            initialize("s1code-provider-test", env!("CARGO_PKG_VERSION")),
        )
        .await
        .ok()?
        .ok()?;
    let info = if is_v2(&hello) {
        &hello["info"]
    } else {
        &hello["agentInfo"]
    };
    let version = match source {
        VersionSource::Handshake => info["version"].as_str().map(str::to_owned).or(version),
        VersionSource::Executable => version,
    };
    let cwd = canonicalize(work).unwrap_or_else(|_| work.to_owned());
    let session = peer
        .exchange("session/new", json!({"cwd": cwd, "mcpServers": []}))
        .await;
    let (authenticated, account, models) = match session {
        Ok(Ok(mut session)) => {
            let sid = session["sessionId"].as_str().map(str::to_owned);
            if session_capability(&hello, "delete")
                && let Some(sid) = &sid
            {
                let delete = peer.exchange("session/delete", json!({"sessionId": sid}));
                let _ = tokio::time::timeout(DELETE_TIMEOUT, delete).await;
            }
            if let Some(options) = advertised_options(peer, sid.as_deref()) {
                session["configOptions"] = options;
            }
            (
                (verify_login && sid.is_some()).then_some(true),
                ProviderAccount::default(),
                parse_session_meta(&session).models,
            )
        }
        Ok(Err(error)) if auth_required(&error) => {
            (Some(false), advertised_account(&hello), Vec::new())
        }
        _ => (None, ProviderAccount::default(), Vec::new()),
    };
    Some(ProviderStatus {
        account,
        authenticated,
        models,
        ..ProviderStatus::installed(version)
    })
}

fn advertises_options(frame: &Value) -> bool {
    let update = &frame["params"]["update"];
    frame["method"] == "session/update"
        && update["sessionUpdate"] == "config_option_update"
        && update["configOptions"].is_array()
        && frame["params"]["sessionId"].is_string()
}

fn advertised_options<W, R>(peer: &Peer<W, R>, session: Option<&str>) -> Option<Value> {
    let frame = peer
        .notifications
        .iter()
        .rev()
        .find(|frame| advertises_options(frame))?;
    (frame["params"]["sessionId"].as_str() == session)
        .then(|| frame["params"]["update"]["configOptions"].clone())
}

fn auth_required(error: &Value) -> bool {
    error["code"] == -32000
        || error_message(error).is_some_and(|message| {
            message
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| AUTH_WORDS.contains(&word.to_ascii_lowercase().as_str()))
                || ["log in", "log-in"]
                    .iter()
                    .any(|text| message.to_ascii_lowercase().contains(text))
        })
}

fn advertised_account(hello: &Value) -> ProviderAccount {
    let Some((method, id)) = hello["authMethods"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|method| {
            let id = method["id"]
                .as_str()
                .or_else(|| method["methodId"].as_str())?;
            let id = id.trim();
            (!id.is_empty()).then_some((method, id))
        })
    else {
        return ProviderAccount::default();
    };
    ProviderAccount {
        kind: Some(method["type"].as_str().unwrap_or("agent").to_owned()),
        label: Some(
            method["name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or(id)
                .to_owned(),
        ),
        email: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_options(model: &str) -> Value {
        json!([{
            "id": "model",
            "category": "model",
            "type": "select",
            "currentValue": model,
            "options": [{"value": model, "name": model}],
        }])
    }

    fn session_update(update: Value) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}})
    }

    async fn scripted_agent(io: tokio::io::DuplexStream, hello: Value) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        let (read, mut write) = tokio::io::split(io);
        let mut lines = tokio::io::BufReader::new(read).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let request: Value = serde_json::from_str(&line).unwrap();
            let mut frames = Vec::new();
            let result = match request["method"].as_str() {
                Some("initialize") => hello.clone(),
                Some("session/new") => {
                    frames.push(session_update(json!({
                        "sessionUpdate": "config_option_update",
                        "configOptions": model_options("old"),
                    })));
                    frames.extend((0..64).map(|n| {
                        session_update(json!({
                            "sessionUpdate": "agent_message_chunk",
                            "content": {"type": "text", "text": n.to_string()},
                        }))
                    }));
                    frames.push(session_update(json!({
                        "sessionUpdate": "config_option_update",
                        "configOptions": model_options("new"),
                    })));
                    frames.push(session_update(
                        json!({"sessionUpdate": "available_commands_update"}),
                    ));
                    json!({"sessionId": "s1"})
                }
                _ => json!({}),
            };
            frames.push(json!({"jsonrpc": "2.0", "id": request["id"], "result": result}));
            for frame in frames {
                write
                    .write_all(format!("{frame}\n").as_bytes())
                    .await
                    .unwrap();
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn provider_account_uses_login_status_independently_of_models_and_quota() {
        let dir = tempfile::tempdir().unwrap();
        let program = s1_provider::testing::install_script(
            dir.path(),
            "agy",
            include_str!("../tests/fixtures/agy-account.sh"),
        );
        for (state, expected) in [
            ("", Some(true)),
            ("out", Some(false)),
            ("old", None),
            ("quota", Some(true)),
            ("offline", Some(true)),
        ] {
            let status = probe(
                &AcpProfile::agy(),
                LaunchCommand {
                    program: program.display().to_string(),
                    args: vec![],
                    env: [("STATE".into(), state.into())].into(),
                },
            )
            .await;
            assert!(status.installed);
            assert_eq!(status.authenticated, expected, "{state}");
            if state.is_empty() || state == "quota" {
                assert_eq!(
                    status.account.email.as_deref(),
                    state.is_empty().then_some("test@example.invalid")
                );
                let limits = status.limits.unwrap();
                assert_eq!(limits.windows.len(), 4);
                assert!(
                    limits
                        .windows
                        .iter()
                        .any(|w| w.used_percent == 20 && w.resets_at.is_some())
                );
                assert!(
                    limits
                        .windows
                        .iter()
                        .any(|w| w.used_percent == 0 && w.resets_at.is_none())
                );
            } else {
                assert!(status.limits.is_none());
            }
        }
    }

    #[tokio::test]
    async fn discovery_keeps_only_the_latest_advertised_options() {
        let (client, agent) = tokio::io::duplex(1 << 20);
        let hello = json!({"protocolVersion": 1, "agentInfo": {"version": "1.0"}});
        let agent = tokio::spawn(scripted_agent(agent, hello));
        let (read, write) = tokio::io::split(client);
        let io = s1_provider::JsonLines::new(write, tokio::io::BufReader::new(read));
        let mut peer =
            Peer::new(io, None, Framing::Lenient).retain(Retention::Latest(advertises_options));
        let work = tempfile::tempdir().unwrap();
        let status = discover(
            &mut peer,
            work.path(),
            None,
            VersionSource::Handshake,
            false,
        )
        .await
        .unwrap();
        let models: Vec<_> = status.models.iter().map(|m| m.model_id.as_str()).collect();
        assert_eq!(models, ["new"]);
        assert_eq!(peer.notifications.len(), 1);
        drop(peer);
        agent.await.unwrap();
    }

    async fn discovered_version(profile: AcpProfile, executable: Option<&str>) -> Option<String> {
        let ProbeStrategy::AcpHandshake { version, .. } = profile.probe else {
            panic!("{profile:?} does not probe with an ACP handshake");
        };
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/dsh-discovery.json")).unwrap();
        let (client, agent) = tokio::io::duplex(1 << 20);
        let agent = tokio::spawn(scripted_agent(agent, fixture["initialize"].clone()));
        let (read, write) = tokio::io::split(client);
        let io = s1_provider::JsonLines::new(write, tokio::io::BufReader::new(read));
        let mut peer =
            Peer::new(io, None, Framing::Lenient).retain(Retention::Latest(advertises_options));
        let work = tempfile::tempdir().unwrap();
        let status = discover(
            &mut peer,
            work.path(),
            executable.map(str::to_owned),
            version,
            false,
        )
        .await
        .unwrap();
        drop(peer);
        agent.await.unwrap();
        status.version
    }

    #[tokio::test]
    async fn dsh_reports_its_package_version_instead_of_the_acp_adapter_placeholder() {
        assert_eq!(
            discovered_version(AcpProfile::dsh(), Some("0.2.2-rc.5"))
                .await
                .as_deref(),
            Some("0.2.2-rc.5")
        );
        assert_eq!(discovered_version(AcpProfile::dsh(), None).await, None);
        assert_eq!(
            discovered_version(AcpProfile::generic(), Some("11.6.2"))
                .await
                .as_deref(),
            Some("0.0.1")
        );
    }

    #[test]
    fn only_authentication_failure_uses_the_advertised_auth_method() {
        assert!(!auth_required(
            &json!({"code": -32603, "message": "Could not create session"})
        ));
        assert!(auth_required(
            &json!({"code": -32000, "message": "Setup needed"})
        ));
        assert!(auth_required(
            &json!({"code": -32603, "message": "Missing credentials"})
        ));
        let account = advertised_account(&json!({"authMethods": [
            {"methodId": "auth", "type": "env_var", "name": "Access token", "vars": [{"name": "KEY"}]}
        ]}));
        assert_eq!(account.kind.as_deref(), Some("env_var"));
        assert_eq!(account.label.as_deref(), Some("Access token"));
        assert_eq!(account.email, None);
    }

    #[cfg(windows)]
    #[test]
    fn recognizes_explicit_dsh_shims_for_generic_acp_probes() {
        let subcommand = "acp".to_owned();
        for program in [
            r"C:\Program Files\dsh\DSH.EXE",
            r"C:
pm\dsh.cmd",
            "dsh.bat",
            "dsh.ps1",
        ] {
            assert!(launches_dsh_acp(program, &[&subcommand]));
        }
    }

    #[test]
    fn dsh_patch_disables_projection_cache_and_redirects_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_dsh_temp_patch(dir.path()).unwrap();
        let patch: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(
            patch,
            json!([
                {"id": "session-persistence-jsonl", "config": {"root": dir.path().join("sessions")}},
                {"id": "session-projection-cache", "disabled": true}
            ])
        );
    }
}
