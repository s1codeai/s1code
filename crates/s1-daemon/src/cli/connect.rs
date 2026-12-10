use clap::Subcommand;
use s1_client_core::net::remote::account::{self, Config, Storage};
use s1_daemon::{
    remote::enrollment,
    service::{self, ServiceCommand},
};
use s1_protocol::{connect::HostAction, ops::ConnectHost};
use std::path::Path;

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
        #[arg(long, default_value = "S1 Connect")]
        label: String,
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
        let relay = account::configured_relay()?;
        if let Some(record) = enrollment::create(home, &relay, &address).await? {
            let service = ensure_polling(home, socket).await;
            print_request(&record, args.json, Some(&service));
            if !args.json {
                println!("Compare this code in S1 Connect on a device signed in to that account.");
            }
        } else if args.json {
            println!("{}", serde_json::json!({"status": "already_linked"}));
        } else {
            println!("This machine is already linked to S1 Connect.");
        }
        return Ok(());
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
        Command::Join { environment, label } => {
            anyhow::ensure!(
                s1_client_core::net::remote::local_environment_id()?.as_deref()
                    != Some(&environment),
                "This is the local environment"
            );
            let account = storage.active().await?;
            let saved = account.connect(&environment, label).await?;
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
            storage.active().await?.remove_link(&id, None).await?;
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

async fn ensure_polling(home: &Path, socket: &Path) -> String {
    if super::remote::client(socket).await.is_ok() {
        return "Daemon running.".into();
    }
    match service::run(ServiceCommand::Install, home, Some(socket)).await {
        Ok(status) if status.running => "Background service running.".into(),
        Ok(_) => "Keep s1-daemon serve running to finish linking.".into(),
        Err(error) => format!(
            "Background service unavailable ({error}). Keep s1-daemon serve running to finish linking."
        ),
    }
}

fn print_request(record: &enrollment::Record, json: bool, service: Option<&str>) {
    if json {
        let mut result = serde_json::json!({
            "requestId": record.request_id, "status": record.status, "for": record.masked_address,
            "code": record.code(), "expiresAt": record.expires_at, "lastError": record.last_error,
        });
        if let Some(service) = service {
            result["service"] = service.into();
        }
        println!("{result}");
    } else {
        println!(
            "S1 Connect request for {}\nStatus: {}\nVerification code: {}\nExpires: {}",
            record.masked_address.escape_default(),
            record.status,
            record.code(),
            record.expires_at.escape_default()
        );
        if let Some(service) = service {
            println!("{}", service.escape_default());
        }
        if let Some(error) = &record.last_error {
            println!("Last error: {}", error.escape_default());
        }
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
