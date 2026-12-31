use clap::Subcommand;
use s1_client_core::net::remote::account::{self, Config, Storage};
use s1_daemon::{
    remote::enrollment::{self, LocalStatus},
    service::{self, ServiceCommand},
};
use s1_protocol::{
    connect::{HostAction, TunnelStatus, host_request::Status},
    ops::{ConnectHost, ConnectWait},
};
use std::{path::Path, time::Duration};

use s1_protocol::connect::{BUILT_IN_CLERK, BUILT_IN_CLIENT_ID, BUILT_IN_RELAY};

#[derive(clap::Args)]
#[command(args_conflicts_with_subcommands = true, arg_required_else_help = true)]
pub(crate) struct Args {
    #[arg(
        long = "for",
        value_name = "EMAIL",
        help = "Ask a signed-in device on this verified account to add this machine"
    )]
    address: Option<String>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
pub(crate) enum RequestCommand {
    #[command(about = "Show this machine's S1 Connect request")]
    Status,
    #[command(about = "Withdraw this machine's S1 Connect request")]
    Cancel,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(subcommand)]
    Request(RequestCommand),
    Login {
        #[arg(
            long,
            env = "S1CODE_RELAY_URL",
            default_value = BUILT_IN_RELAY
        )]
        relay: String,
        #[arg(long, env = "S1CODE_CLERK_URL", default_value = BUILT_IN_CLERK)]
        clerk: String,
        #[arg(long, env = "S1CODE_CLERK_CLIENT_ID", default_value = BUILT_IN_CLIENT_ID)]
        client_id: String,
        #[arg(long, conflicts_with = "browser")]
        headless: bool,
        #[arg(long)]
        browser: bool,
        #[arg(long, env = "S1CODE_CONNECT_CALLBACK_PORT")]
        callback_port: Option<u16>,
        #[arg(long, env = "S1CODE_CONNECT_HOSTED_APP_URL")]
        hosted_app: Option<String>,
    },
    List,
    Join {
        environment: String,
        #[arg(long)]
        label: Option<String>,
        #[arg(long, help = "Ask to be allowed again after being removed")]
        ask: bool,
    },
    Logout,
    Link,
    Unlink {
        #[arg(long)]
        environment: Option<String>,
    },
    Status,
    Approval {
        #[arg(action=clap::ArgAction::Set)]
        required: bool,
    },
    Approve {
        #[arg(allow_hyphen_values = true)]
        key: String,
    },
    Deny {
        #[arg(allow_hyphen_values = true)]
        key: String,
    },
    Revoke {
        #[arg(allow_hyphen_values = true)]
        key: String,
    },
}

pub(crate) async fn run(home: &Path, socket: &Path, args: Args) -> anyhow::Result<()> {
    if let Some(address) = args.address {
        return join_account(home, socket, &address, args.json).await;
    }
    let cmd = args
        .command
        .ok_or_else(|| anyhow::anyhow!("expected a connect command or --for <email>"))?;
    let storage = Storage::at(home);
    let action = match cmd {
        Command::Request(command) => {
            let record = match command {
                RequestCommand::Status => enrollment::status(home)?,
                RequestCommand::Cancel => enrollment::cancel(home).await?,
            };
            print_request(&record, args.json, None);
            return Ok(());
        }
        Command::Login {
            relay,
            clerk,
            client_id,
            headless,
            browser,
            callback_port,
            hosted_app,
        } => {
            login(
                &storage,
                Config {
                    relay,
                    clerk,
                    client_id,
                },
                headless,
                browser,
                callback_port,
                hosted_app.as_deref(),
            )
            .await?;
            return Ok(());
        }
        Command::List => {
            let primary = s1_client_core::net::remote::local_environment_id()?;
            let mut listing = storage.active().await?.listing().await?;
            listing.adopt_compatible(primary.as_deref()).await?;
            println!("{}", serde_json::to_string(&listing.environments)?);
            return Ok(());
        }
        Command::Join {
            environment,
            label,
            ask,
        } => {
            anyhow::ensure!(
                s1_client_core::net::remote::local_environment_id()?.as_deref()
                    != Some(&environment),
                "This is the local environment"
            );
            let account = storage.active().await?;
            let label = match label {
                Some(label) => label,
                None => s1_daemon::environment_label::resolve().await,
            };
            let saved = account.connect(&environment, label, ask).await?;
            let registered = s1_client_core::net::remote::save_pairing(&saved).await?;
            println!("{}", registered.id);
            return Ok(());
        }
        Command::Logout => {
            let result = disconnect(home, socket, &storage).await;
            let old = storage.read().await?;
            storage.replace(old.as_ref(), None).await?;
            return result;
        }
        Command::Link => storage.active().await?.link(),
        Command::Unlink {
            environment: Some(id),
        } => {
            storage.active().await?.remove_link(&id).await?;
            return Ok(());
        }
        Command::Unlink { environment: None } => return disconnect(home, socket, &storage).await,
        Command::Status => HostAction::Status,
        Command::Approval { required } => HostAction::Policy { required },
        Command::Approve { key } => HostAction::Approve { key },
        Command::Deny { key } => HostAction::Deny { key },
        Command::Revoke { key } => HostAction::Revoke { key },
    };
    let status = super::remote::client(socket)
        .await?
        .request::<ConnectHost>(&action)
        .await?;
    println!("{}", serde_json::to_string(&status)?);
    Ok(())
}

struct Polling {
    running: bool,
    detail: String,
}

async fn join_account(home: &Path, socket: &Path, address: &str, json: bool) -> anyhow::Result<()> {
    let created = match ask_to_join(home, socket, address).await {
        Err(error) if !json => anyhow::bail!(explain(&error)),
        created => created?,
    };
    match created {
        Some(record) => {
            let polling = ensure_polling(home, socket).await;
            print_request(&record, json, Some(&polling));
        }
        None if json => println!("{}", serde_json::json!({"status": "already_linked"})),
        None => println!(
            "This machine is already connected to S1 Connect. To use another account, run s1-daemon connect unlink first."
        ),
    }
    Ok(())
}

async fn ask_to_join(
    home: &Path,
    socket: &Path,
    address: &str,
) -> anyhow::Result<Option<enrollment::Record>> {
    let relay = account::configured_relay()?;
    let created = enrollment::create(home, &relay, address).await?;
    if created.is_none() && left_its_account(socket).await {
        return enrollment::create(home, &relay, address).await;
    }
    Ok(created)
}

async fn left_its_account(socket: &Path) -> bool {
    let Ok(client) = super::remote::client(socket).await else {
        return false;
    };
    let leaving = async {
        loop {
            let host = client
                .request::<ConnectHost>(&HostAction::Status)
                .await
                .ok()?;
            match host.tunnel {
                TunnelStatus::Unlinked | TunnelStatus::UnlinkPending => return Some(()),
                TunnelStatus::Starting
                | TunnelStatus::Online
                | TunnelStatus::Recovering
                | TunnelStatus::Unavailable => {
                    if enrollment::reachable(&host.endpoint?).await {
                        return None;
                    }
                }
            }
            client.request::<ConnectWait>(&host.revision).await.ok()?;
        }
    };
    let left = tokio::time::timeout(Duration::from_secs(20), leaving).await;
    left.is_ok_and(|left| left.is_some())
}

fn explain(error: &anyhow::Error) -> String {
    let code = error.to_string();
    match code.as_str() {
        "invalid_address" => {
            "Use the email address of your S1 Connect account, for example you@example.com.".into()
        }
        "host_request_rate_limited" => "Too many tries. Wait a minute, then run this again.".into(),
        _ if error.chain().any(|cause| cause.is::<reqwest::Error>()) => {
            "Could not reach S1 Connect. Check this machine's internet connection, then run this again."
                .into()
        }
        _ => format!("S1 Connect could not take the request ({code}). Try again in a minute."),
    }
}

async fn ensure_polling(home: &Path, socket: &Path) -> Polling {
    if let Ok(client) = super::remote::client(socket).await {
        if let Err(error) = client.request::<ConnectHost>(&HostAction::Status).await {
            tracing::warn!(%error, "could not tell the running daemon about the new host request");
        }
        return Polling {
            running: true,
            detail: "Daemon running.".into(),
        };
    }
    match service::run(ServiceCommand::Install, home, Some(socket)).await {
        Ok(status) if status.running => Polling {
            running: true,
            detail: "Background service running.".into(),
        },
        Ok(_) => Polling {
            running: false,
            detail: "Keep s1-daemon serve running to finish linking.".into(),
        },
        Err(error) => Polling {
            running: false,
            detail: format!(
                "Background service unavailable ({error}). Keep s1-daemon serve running to finish linking."
            ),
        },
    }
}

fn next_step(record: &enrollment::Record) -> &'static str {
    match (record.status, &record.last_error) {
        (LocalStatus::Relay(Status::Pending), _) => {
            "One step left: in s1code on your computer, open Settings › Machines and approve this machine."
        }
        (LocalStatus::Relay(Status::Approved), None) => "Approved. Connecting now.",
        (LocalStatus::Relay(Status::Approved), Some(_)) => {
            "Approved, but not connected yet. Trying again."
        }
        (LocalStatus::Relay(Status::Linked), _) => "This machine is connected.",
        (LocalStatus::Relay(Status::Rejected), _) => "The request was rejected in s1code.",
        (LocalStatus::Relay(Status::Cancelled), _) => "The request was withdrawn.",
        (LocalStatus::Relay(Status::Expired), _) => "The request expired. Run connect --for again.",
        (LocalStatus::Failed, _) => "This machine could not connect. Run connect --for again.",
    }
}

fn print_request(record: &enrollment::Record, json: bool, polling: Option<&Polling>) {
    if json {
        let mut result = serde_json::json!({
            "requestId": record.request_id, "status": record.status, "for": record.masked_address,
            "code": record.code(), "expiresAt": record.expires_at, "lastError": record.last_error,
        });
        if let Some(polling) = polling {
            result["service"] = polling.detail.as_str().into();
        }
        println!("{result}");
        return;
    }
    println!("{}", next_step(record));
    if record.status == LocalStatus::Relay(Status::Pending) {
        println!("  Code     {}  (s1code shows the same one)", record.code());
    }
    println!("  Account  {}", super::printable(&record.masked_address));
    if let Some(polling) = polling.filter(|polling| !polling.running) {
        println!("{}", super::printable(&polling.detail));
    }
    if let Some(error) = &record.last_error {
        println!("  Problem  {}", super::printable(error));
    }
}

async fn login(
    storage: &Storage,
    config: Config,
    headless: bool,
    browser: bool,
    callback_port: Option<u16>,
    hosted_app: Option<&str>,
) -> anyhow::Result<()> {
    use std::io::IsTerminal;
    let old = storage.read().await?;
    let interactive = std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && std::env::var_os("SSH_CONNECTION").is_none()
        && std::env::var_os("SSH_TTY").is_none();
    let authorized = if browser || (!headless && interactive) {
        let login =
            account::BrowserLogin::begin(config.clone(), callback_port.unwrap_or(0), hosted_app)
                .await?;
        println!(
            "Authorization URL: {}",
            login.authorize.as_str().escape_default()
        );
        if interactive {
            super::connect_prompt::authorize(login).await?
        } else {
            Some(login.finish().await?)
        }
    } else {
        None
    };
    let account = match authorized {
        Some(account) => account,
        None => {
            let login = account::begin(config).await?;
            println!(
                "Verification URL: {}\nUser code: {}",
                login
                    .prompt
                    .verification_uri_complete
                    .as_ref()
                    .unwrap_or(&login.prompt.verification_uri)
                    .escape_default(),
                login.prompt.user_code.escape_default()
            );
            login.finish().await?
        }
    };
    storage.replace(old.as_ref(), Some(&account)).await?;
    Ok(())
}

async fn disconnect(home: &Path, socket: &Path, storage: &Storage) -> anyhow::Result<()> {
    let action = match storage.active().await {
        Ok(account) => account.unlink(),
        Err(s1_client_core::net::remote::Failure::Storage) => anyhow::bail!("storage"),
        Err(_unavailable) => HostAction::Unlink { account: None },
    };
    if let Ok(client) = super::remote::client(socket).await {
        let status = client.request::<ConnectHost>(&action).await?;
        println!("{}", serde_json::to_string(&status)?);
    } else if let HostAction::Unlink { account } = action {
        let tunnel = s1_daemon::remote::unlink_offline(home, account).await?;
        println!("{}", serde_json::json!({"tunnel":tunnel}));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn device_commands_accept_hyphen_leading_thumbprints() {
        let thumbprint = format!("-0{}", "a".repeat(41));
        for command in ["approve", "deny", "revoke"] {
            let cli =
                crate::Cli::try_parse_from(["s1-daemon", "connect", command, &thumbprint]).unwrap();
            let crate::Cmd::Connect(Args {
                command: Some(action),
                ..
            }) = cli.command
            else {
                panic!("expected a Connect device command")
            };
            let key = match action {
                Command::Approve { key } | Command::Deny { key } | Command::Revoke { key } => key,
                _other => panic!("expected a device key"),
            };
            assert_eq!(key, thumbprint);
        }
    }
}
