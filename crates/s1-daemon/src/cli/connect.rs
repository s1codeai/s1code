use clap::Subcommand;
use s1_client_core::net::remote::account::{self, Config, Storage};
use s1_daemon::{
    remote::enrollment,
    service::{self, ServiceCommand},
};
use s1_protocol::{connect::HostAction, ops::ConnectHost};
use std::path::Path;

const DEFAULT_RELAY: &str = "https://relay.s1code.dev";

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
            default_value = DEFAULT_RELAY
        )]
        relay: String,
        #[arg(long, env = "S1CODE_CLERK_URL")]
        clerk: String,
        #[arg(long, env = "S1CODE_CLERK_CLIENT_ID")]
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
        key: String,
    },
    Deny {
        key: String,
    },
    Revoke {
        key: String,
    },
}

pub(crate) async fn run(home: &Path, socket: &Path, args: Args) -> anyhow::Result<()> {
    if let Some(address) = args.address {
        let relay = std::env::var("S1CODE_RELAY_URL").unwrap_or_else(|_| DEFAULT_RELAY.into());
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
            use std::io::IsTerminal;
            let old = storage.read().await?;
            let config = Config {
                relay,
                clerk,
                client_id,
            };
            let interactive = std::io::stdin().is_terminal()
                && std::env::var_os("SSH_CONNECTION").is_none()
                && std::env::var_os("SSH_TTY").is_none();
            let account = if browser || (!headless && callback_port.is_some() && interactive) {
                browser_login(config, callback_port.unwrap_or(0), hosted_app.as_deref()).await?
            } else {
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
            };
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

async fn browser_login(
    config: Config,
    port: u16,
    hosted: Option<&str>,
) -> anyhow::Result<account::Account> {
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    anyhow::ensure!(port != 8790, "reserved_callback_port");
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let login = account::BrowserLogin::begin(config, listener.local_addr()?.port(), hosted).await?;
    println!(
        "Authorization URL: {}",
        login.authorize.as_str().escape_default()
    );
    let code=tokio::time::timeout(Duration::from_secs(300),async{
        loop{
            let (mut socket,_)=listener.accept().await?;
            let mut line=String::new();
            let read=tokio::time::timeout(Duration::from_secs(2),BufReader::new((&mut socket).take(8192)).read_line(&mut line)).await;
            if !matches!(read,Ok(Ok(1..=8191))){continue;}
            let result=line.strip_prefix("GET ").and_then(|rest|rest.split_once(' ')).map(|(target,_)|login.callback(target));
            let accepted=matches!(result,Some(Ok(_))|Some(Err(s1_client_core::net::remote::Failure::Permission)));
            let response=if accepted{"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\nReturn to S1Code"}else{"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"};
            let _=socket.write_all(response.as_bytes()).await;
            if accepted && let Some(result)=result{return result.map_err(anyhow::Error::from);}
        }
    }).await??;
    Ok(login.finish(&code).await?)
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
