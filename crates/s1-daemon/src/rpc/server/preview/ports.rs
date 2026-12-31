use std::collections::BTreeSet;
use std::io;
use std::time::Duration;

use s1_protocol::{EventFrame, StreamId};
use tokio::sync::mpsc;

use super::StreamPacket;

pub(super) async fn watch(out: mpsc::Sender<StreamPacket>) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = None;
    let mut seq = 0;
    loop {
        tokio::select! {
            _ = out.closed() => break,
            _ = tick.tick() => {}
        }
        let ports = match listening().await {
            Ok(ports) => ports,
            Err(error) => {
                tracing::warn!(%error, "cannot list development ports");
                BTreeSet::new()
            }
        };
        if last.as_ref() != Some(&ports) {
            seq += 1;
            let frame = EventFrame {
                stream: StreamId::ForwardPorts,
                seq,
                event: serde_json::json!(ports),
            };
            if out.send(StreamPacket::Event(frame)).await.is_err() {
                break;
            }
            last = Some(ports);
        }
    }
}

#[cfg(target_os = "linux")]
async fn listening() -> io::Result<BTreeSet<u16>> {
    let mut ports = BTreeSet::new();
    for path in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let rows = match tokio::fs::read_to_string(path).await {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        ports.extend(rows.lines().filter_map(proc_port));
    }
    Ok(ports)
}

#[cfg(any(target_os = "linux", test))]
fn proc_port(row: &str) -> Option<u16> {
    let mut fields = row.split_ascii_whitespace();
    let (host, port) = fields.nth(1)?.rsplit_once(':')?;
    if fields.nth(1)? != "0A"
        || !matches!(
            host,
            "0100007F"
                | "00000000"
                | "00000000000000000000000001000000"
                | "00000000000000000000000000000000"
        )
    {
        return None;
    }
    u16::from_str_radix(port, 16).ok().filter(|port| *port != 0)
}

#[cfg(not(target_os = "linux"))]
async fn listening() -> io::Result<BTreeSet<u16>> {
    #[cfg(windows)]
    let mut command = {
        let mut command = tokio::process::Command::new("netstat.exe");
        command.args(["-an", "-p", "tcp"]);
        crate::process::configure_no_window(&mut command);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = tokio::process::Command::new("/usr/sbin/lsof");
        command.args(["-nP", "-iTCP", "-sTCP:LISTEN", "-Fn"]);
        command
    };
    let output =
        tokio::time::timeout(Duration::from_secs(4), command.kill_on_drop(true).output()).await??;
    if !output.status.success() && output.status.code() != Some(1) {
        return Err(io::Error::other(output.status.to_string()));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(endpoint)
        .collect())
}

#[cfg(any(not(target_os = "linux"), test))]
fn endpoint(row: &str) -> Option<u16> {
    let address = if let Some(name) = row.strip_prefix('n') {
        name
    } else {
        let mut fields = row.split_ascii_whitespace();
        if fields.next()? != "TCP" {
            return None;
        }
        let local = fields.next()?;
        if !matches!(fields.next()?, "0.0.0.0:0" | "[::]:0") || fields.next()? != "LISTENING" {
            return None;
        }
        local
    };
    let (host, port) = address.rsplit_once(':')?;
    if !matches!(host, "*" | "0.0.0.0" | "127.0.0.1" | "[::1]" | "[::]") {
        return None;
    }
    port.parse().ok().filter(|port| *port != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_tcp_listeners_reachable_on_loopback() {
        assert_eq!(proc_port("0: 0100007F:0BB8 00000000:0000 0A"), Some(3000));
        assert_eq!(
            proc_port("1: 00000000000000000000000001000000:1F90 00:00 0A"),
            Some(8080)
        );
        assert_eq!(proc_port("0: 0100007F:0BB8 00000000:0000 01"), None);
        assert_eq!(proc_port("0: 0101A8C0:0BB8 00000000:0000 0A"), None);
        for row in [
            "n127.0.0.1:3000",
            "n*:3000",
            "n[::1]:3000",
            " TCP  0.0.0.0:3000  0.0.0.0:0 LISTENING",
        ] {
            assert_eq!(endpoint(row), Some(3000), "{row}");
        }
        for row in [
            "n192.168.1.1:3000",
            "n*:0",
            "n[::1]:123->127.0.0.1:80",
            "TCP 127.0.0.1:9000 127.0.0.1:123 ESTABLISHED",
        ] {
            assert_eq!(endpoint(row), None, "{row}");
        }
    }
}
