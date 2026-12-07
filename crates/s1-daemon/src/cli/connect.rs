use clap::Subcommand;
use s1_client_core::net::remote::account::{self, Config, Storage};
use s1_protocol::{connect::HostAction, ops::ConnectHost};
use std::path::Path;

#[derive(Subcommand)]
pub(crate) enum Command {
    Login {
        #[arg(
            long,
            env = "S1CODE_RELAY_URL",
            default_value = "https://relay.s1code.dev"
        )]
        relay: String,
        #[arg(long, env = "S1CODE_CLERK_URL")]
        clerk: String,
        #[arg(long, env = "S1CODE_CLERK_CLIENT_ID")]
        client_id: String,
    },
    List,
    Join {
        environment: String,
        #[arg(long, default_value = "S1 Connect")]
        label: String,
    },
    Logout,
    Link,
    Unlink,
    Status,
    Approval {
        #[arg(action=clap::ArgAction::Set)]
        required: bool,
    },
    Approve {
        key: String,
    },
    Deny {
        key: String,
    },
    Revoke {
        key: String,
    },
}

pub(crate) async fn run(home: &Path, socket: &Path, cmd: Command) -> anyhow::Result<()> {
    let storage = Storage::at(home);
    let action = match cmd {
        Command::Login {
            relay,
            clerk,
            client_id,
        } => {
            let old = storage.read().await?;
            let login = account::begin(Config {
                relay,
                clerk,
                client_id,
            })
            .await?;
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
            let account = login.finish().await?;
            storage.replace(old.as_ref(), Some(&account)).await?;
            return Ok(());
        }
        Command::List => {
            let envs = storage.active().await?.environments().await?;
            println!("{}", serde_json::to_string(&envs)?);
            return Ok(());
        }
        Command::Join { environment, label } => {
            let account = storage.active().await?;
            let saved = account.connect(&environment, label).await?;
            let registered = s1_client_core::net::remote::save_pairing(&saved).await?;
            println!("{}", registered.id);
            return Ok(());
        }
        Command::Logout => {
            let old = storage.read().await?;
            storage.replace(old.as_ref(), None).await?;
            return Ok(());
        }
        Command::Link => storage.active().await?.link(),
        Command::Unlink => match storage.active().await {
            Ok(account) => account.unlink(),
            Err(s1_client_core::net::remote::Failure::Storage) => anyhow::bail!("storage"),
            Err(_unavailable) => HostAction::Unlink { account: None },
        },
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
