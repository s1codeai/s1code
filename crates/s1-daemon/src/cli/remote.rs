use clap::Subcommand;
use qrcode::{QrCode, render::unicode};
use s1_client_core::net::DaemonClient;
use s1_protocol::ops::{DeviceRevoke, DevicesList, Empty, PairIssue, SharingConfigure};
use s1_protocol::remote::{DeviceRef, PairOptions, Scope, SharingOptions};
use std::path::Path;

#[derive(clap::Args)]
pub(crate) struct Pair {
    #[arg(long, help = "Name shown in the list of devices")]
    label: Option<String>,
    #[arg(
        long = "ttl",
        value_name = "DURATION",
        value_parser = ttl,
        help = "How long the link works, such as 10m or 1h"
    )]
    ttl_seconds: Option<u32>,
    #[arg(long = "scope", help = "Limit what the paired device may do")]
    scopes: Vec<Scope>,
    #[arg(long, help = "Also reach this machine through Tailscale")]
    tailscale: bool,
    #[arg(
        long,
        requires = "tailscale",
        value_parser = clap::value_parser!(u16).range(1..),
        help = "HTTPS port to use on the tailnet"
    )]
    tailscale_serve_port: Option<u16>,
}

impl From<Pair> for PairOptions {
    fn from(args: Pair) -> Self {
        Self {
            owner: args.scopes.is_empty(),
            scopes: args.scopes,
            label: args.label,
            ttl_seconds: args.ttl_seconds,
            read_only: false,
            tailscale: args.tailscale,
            serve_port: args.tailscale_serve_port,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum Devices {
    #[command(about = "List the devices that can use this machine")]
    List,
    #[command(about = "Remove one device by its ID")]
    Revoke { id: String },
    #[command(about = "Let the listed devices use this machine")]
    Open,
    #[command(about = "Keep every other device out and keep the list")]
    Close,
}

fn ttl(raw: &str) -> Result<u32, String> {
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

pub(crate) async fn pair(socket: &Path, options: PairOptions) -> anyhow::Result<()> {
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
        super::printable(&grant.host_label),
        grant.origin
    );
    let (url, app) = s1_client_core::net::remote::pairing_links(&grant.origin, &grant.code)?;
    let qr = QrCode::new(url.as_str())?
        .render::<unicode::Dense1x2>()
        .build();
    let expires = time::OffsetDateTime::from_unix_timestamp(grant.expires_at / 1000)?
        .format(&time::format_description::well_known::Rfc3339)?;
    println!(
        "{qr}\n\nPairing URL: {url}\nApp link: {app}\nToken: {}\nExpires: {expires}",
        grant.code
    );
    eprintln!("\n{}", next_step(&url));
    Ok(())
}

fn next_step(url: &url::Url) -> &'static str {
    let only_here = url.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    });
    if only_here {
        "This link only works on this machine. To add it from another computer, open s1code there, choose Add machine, then:\n  \
         SSH         enter this machine's address and your login\n  \
         S1 Connect  run here: s1-daemon connect --for you@example.com\n  \
         Tailscale   run here: s1-daemon pair --tailscale, then paste its link"
    } else {
        "On the other device, open s1code, choose Add machine, then Link, and paste the pairing URL. It works once."
    }
}

async fn share(client: &DaemonClient, enabled: bool) -> anyhow::Result<()> {
    let options = SharingOptions {
        enabled: Some(enabled),
        agents: None,
    };
    client.request::<SharingConfigure>(&options).await?;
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
                    super::printable(&device.label)
                );
            }
        }
        Devices::Revoke { id } => {
            client.request::<DeviceRevoke>(&DeviceRef { id }).await?;
        }
        Devices::Open => share(&client, true).await?,
        Devices::Close => share(&client, false).await?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::next_step;

    #[test]
    fn a_link_that_only_works_here_names_the_other_ways() {
        let step = |link: &str| next_step(&link.parse().unwrap());
        for here in ["http://127.0.0.1:4100/pair", "http://[::1]:4100/pair"] {
            assert!(step(here).contains("s1-daemon connect --for"));
        }
        assert!(step("http://192.168.1.9:4100/pair").contains("paste the pairing URL"));
    }
}
