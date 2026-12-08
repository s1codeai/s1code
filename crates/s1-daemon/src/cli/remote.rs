use clap::Subcommand;
use qrcode::{QrCode, render::unicode};
use s1_client_core::net::DaemonClient;
use s1_protocol::ops::{DeviceRevoke, DevicesList, Empty, PairIssue};
use s1_protocol::remote::DeviceRef;
use std::path::Path;

#[derive(Subcommand)]
pub(crate) enum Devices {
    List,
    Revoke { id: String },
}

pub(crate) fn ttl(raw: &str) -> Result<u32, String> {
    let raw = raw.trim();
    let n = raw.find(|c: char| !c.is_ascii_digit()).unwrap_or(raw.len());
    let multiplier = match raw[n..].trim() {
        "" | "s" | "second" | "seconds" => 1,
        "m" | "minute" | "minutes" => 60,
        "h" | "hour" | "hours" => 3600,
        "d" | "day" | "days" => 86400,
        _unit => return Err("expected a duration in seconds, minutes, hours, or days".into()),
    };
    raw[..n]
        .parse::<u32>()
        .ok()
        .and_then(|v| v.checked_mul(multiplier))
        .filter(|v| *v > 0)
        .ok_or_else(|| "expected a positive duration".into())
}

pub(super) async fn client(socket: &Path) -> anyhow::Result<DaemonClient> {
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
                Some(reason) => {
                    use s1_protocol::remote::TailnetFailure as F;
                    let explanation = match F::parse(reason) {
                        Some(F::UnsupportedTarget) => {
                            "Tailscale Serve on this host requires a loopback target."
                        }
                        Some(F::HttpsDisabled) => {
                            "Enable HTTPS certificates in the Tailscale admin console."
                        }
                        Some(F::OperatorRequired) => {
                            "Configure this account as the Tailscale operator."
                        }
                        Some(F::PortOccupied) => {
                            "Another service owns the root mapping on this HTTPS port."
                        }
                        Some(F::MagicDnsMissing) => "Enable MagicDNS for this Tailscale machine.",
                        Some(F::NotRunning) => "Start Tailscale and sign in.",
                        Some(F::NotInstalled) => "Install Tailscale on this host.",
                        Some(F::Timeout) => "The Tailscale command timed out.",
                        Some(F::Persistence) => {
                            "Could not save the Tailscale publication configuration."
                        }
                        Some(F::InvalidStatus) => "Tailscale returned an invalid status.",
                        Some(F::CommandFailed) | None => "The Tailscale command failed.",
                    };
                    anyhow::anyhow!("{explanation} ({reason})")
                }
                None => anyhow::Error::new(error),
            },
        )?;
    if options.tailscale {
        eprintln!(
            "Tailscale Serve keeps this HTTPS mapping after exit. To remove it, run: tailscale serve --https={} --set-path=/ off",
            options.serve_port.unwrap_or(443)
        );
    }
    if grant.https_pending {
        eprintln!("Waiting for the Tailscale HTTPS endpoint to serve this environment.");
    }
    println!(
        "Environment: {}\nOrigin: {}",
        grant.host_label.escape_default(),
        grant.origin
    );
    let (url, app) = s1_client_core::net::remote::pairing_links(&grant.origin, &grant.code)?;
    if url.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    }) {
        eprintln!(
            "This URL connects on this host. For other devices, use a private network listener or pair --tailscale."
        );
    }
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
                    } else if device.active == Some(false) {
                        "inactive"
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
