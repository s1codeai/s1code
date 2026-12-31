use std::io::ErrorKind;
use std::path::Path;

use clap::Subcommand;
use s1_client_core::net::DaemonClient;
use s1_daemon::settings::SettingsStore;
use s1_protocol::{ops::SettingsUpdate, settings::SettingsUpdateParams};

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(about = "Show the name, or set a new one")]
    Name {
        name: Option<String>,
        #[arg(long, conflicts_with = "name")]
        reset: bool,
    },
}

pub(crate) async fn run(home: &Path, socket: &Path, command: Command) -> anyhow::Result<()> {
    let Command::Name { name, reset } = command;
    anyhow::ensure!(
        name.as_ref().is_none_or(|n| !n.trim().is_empty()),
        "Use --reset to restore the machine name"
    );
    let patch = SettingsUpdateParams {
        environment_name: name.or_else(|| reset.then(String::new)),
        ..Default::default()
    };
    let label = match DaemonClient::connect(socket).await {
        Ok((client, _events)) => {
            let hello = client.hello("s1-daemon-cli").await?;
            if patch.environment_name.is_some() {
                anyhow::ensure!(
                    hello.capabilities.environment_name,
                    "Host does not support environment names"
                );
                let settings = client.request::<SettingsUpdate>(&patch).await?;
                settings
                    .environment_label(hello.machine_label.as_deref().unwrap_or(&hello.daemon_name))
                    .to_owned()
            } else {
                hello.daemon_name
            }
        }
        Err(s1_transport::TransportError::Io(e))
            if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) =>
        {
            let store = SettingsStore::load(&home.join("settings.json"));
            let settings = store.update(patch, |_| false)?.settings;
            settings
                .environment_label(&s1_daemon::environment_label::resolve().await)
                .to_owned()
        }
        Err(error) => return Err(error.into()),
    };
    println!("{label}");
    Ok(())
}
