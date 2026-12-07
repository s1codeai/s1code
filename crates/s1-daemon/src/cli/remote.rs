use clap::Subcommand;
use qrcode::{QrCode, render::unicode};
use s1_client_core::net::DaemonClient;
use s1_protocol::ops::{DeviceRevoke, DevicesList, Empty, PairIssue};
use s1_protocol::remote::DeviceRef;
use std::path::Path;
use url::Url;

#[derive(Subcommand)]
pub(crate) enum Devices {
    List,
    Revoke { id: String },
}

async fn client(socket: &Path) -> anyhow::Result<DaemonClient> {
    let (client, _events) = DaemonClient::connect(socket).await?;
    client.hello("s1-daemon-cli").await?;
    Ok(client)
}

pub(crate) async fn pair(
    socket: &Path,
    options: s1_protocol::remote::PairOptions,
) -> anyhow::Result<()> {
    let grant = client(socket)
        .await?
        .request::<PairIssue>(&options)
        .await
        .map_err(
            |error| match error.params.get("reason").and_then(|v| v.as_str()) {
                Some(reason) => anyhow::anyhow!("{} ({reason})", error.code),
                None => anyhow::Error::new(error),
            },
        )?;
    if grant.https_pending {
        eprintln!("Waiting for the Tailscale HTTPS endpoint to serve this environment.");
    }
    let mut url = Url::parse(&grant.origin)?.join(s1_protocol::remote::PAIR)?;
    if url.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    }) {
        eprintln!(
            "This URL connects on this host. For other devices, use a private network listener or pair --tailscale."
        );
    }
    url.set_fragment(Some(&format!("token={}", grant.code)));
    let mut app = Url::parse("s1code://pair")?;
    app.query_pairs_mut()
        .append_pair("pairingUrl", url.as_str());
    let qr = QrCode::new(url.as_str())?
        .render::<unicode::Dense1x2>()
        .build();
    let expires = time::OffsetDateTime::from_unix_timestamp(grant.expires_at / 1000)?
        .format(&time::format_description::well_known::Rfc3339)?;
    println!(
        "{qr}\n\nPairing URL: {url}\nApp link: {app}\nToken: {}\nExpires: {expires}",
        grant.code
    );
    Ok(())
}

pub(crate) async fn devices(socket: &Path, action: Devices) -> anyhow::Result<()> {
    let client = client(socket).await?;
    match action {
        Devices::List => {
            for device in client.request::<DevicesList>(&Empty {}).await? {
                println!(
                    "{}\t{}\t{}",
                    device.id,
                    if device.revoked_at.is_some() {
                        "revoked"
                    } else {
                        "paired"
                    },
                    device.label.escape_default()
                );
            }
        }
        Devices::Revoke { id } => {
            client.request::<DeviceRevoke>(&DeviceRef { id }).await?;
        }
    }
    Ok(())
}
