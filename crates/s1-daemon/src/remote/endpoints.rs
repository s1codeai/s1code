#[cfg(unix)]
use nix::ifaddrs::getifaddrs;
use s1_protocol::remote::{DirectEndpoint, Network};
use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;

pub(crate) fn loopback(bind: SocketAddr) -> SocketAddr {
    SocketAddr::new(
        if bind.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        },
        bind.port(),
    )
}

pub(super) fn private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

fn hardware(root: &Path, name: &std::ffi::OsStr, depth: u8) -> bool {
    let path = root.join(name);
    if path.join("device").exists() {
        return true;
    }
    depth > 0
        && std::fs::read_dir(path).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .and_then(|s| s.strip_prefix("lower_"))
                    .is_some_and(|name| hardware(root, name.as_ref(), depth - 1))
            })
        })
}

fn virtual_interface(name: &str) -> bool {
    [
        "docker",
        "br-",
        "veth",
        "virbr",
        "vmnet",
        "vboxnet",
        "vEthernet",
        "podman",
        "cni",
        "flannel",
        "cali",
        "lxcbr",
        "lxdbr",
    ]
    .iter()
    .any(|p| name.starts_with(p))
        || name.strip_prefix("bridge").is_some_and(|n| {
            n.len() >= 3
                && n.as_bytes()[0] != b'0'
                && n.as_bytes()[..3].iter().all(u8::is_ascii_digit)
        })
        || cfg!(target_os = "linux")
            && (["ve-", "vb-", "vz-"].iter().any(|p| name.starts_with(p))
                || isolated_bridge_in(Path::new("/sys/class/net"), name))
}

fn isolated_bridge_in(root: &Path, name: &str) -> bool {
    let path = root.join(name);
    path.join("bridge").exists()
        && !std::fs::read_dir(path.join("brif")).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| hardware(root, &entry.file_name(), 3))
        })
}

type HostInterfaces = (Vec<(String, IpAddr)>, BTreeSet<String>);

#[cfg(unix)]
fn host_interfaces() -> std::io::Result<HostInterfaces> {
    let mut interfaces = Vec::new();
    let mut tailscale = BTreeSet::new();
    for entry in getifaddrs()? {
        let Some(addr) = entry.address else { continue };
        if entry.interface_name.to_lowercase().starts_with("tailscale")
            || addr
                .as_sockaddr_in6()
                .is_some_and(|a| a.ip().segments()[..3] == [0xfd7a, 0x115c, 0xa1e0])
        {
            tailscale.insert(entry.interface_name.clone());
        }
        if let Some(ip) = addr
            .as_sockaddr_in()
            .map(|a| IpAddr::V4(a.ip()))
            .or_else(|| addr.as_sockaddr_in6().map(|a| IpAddr::V6(a.ip())))
        {
            interfaces.push((entry.interface_name, ip));
        }
    }
    Ok((interfaces, tailscale))
}

#[cfg(not(unix))]
fn host_interfaces() -> std::io::Result<HostInterfaces> {
    let mut interfaces = Vec::new();
    for remote in ["8.8.8.8:80", "[2001:4860:4860::8888]:80"] {
        let bind = if remote.starts_with('[') {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        if let Ok(socket) = std::net::UdpSocket::bind(bind)
            && socket.connect(remote).is_ok()
            && let Ok(local) = socket.local_addr()
        {
            interfaces.push(("default".to_owned(), local.ip()));
        }
    }
    Ok((interfaces, BTreeSet::new()))
}

pub(super) fn advertised(
    bind: SocketAddr,
    dual_stack: bool,
    cloud: bool,
) -> std::io::Result<Vec<DirectEndpoint>> {
    if bind.ip().is_loopback() {
        return Ok(Vec::new());
    }
    let (mut interfaces, tailscale) = host_interfaces()?;
    if !bind.ip().is_unspecified() && !interfaces.iter().any(|(_, ip)| *ip == bind.ip()) {
        interfaces.push(("bind".to_owned(), bind.ip()));
    }
    let mut seen = BTreeSet::new();
    Ok(interfaces
        .into_iter()
        .filter_map(|(name, ip)| {
            if ip.is_loopback()
                || !private(ip)
                || (bind.ip() != ip
                    && !(bind.ip().is_unspecified()
                        && (bind.is_ipv4() == ip.is_ipv4() || dual_stack)
                        && !virtual_interface(&name)
                        && (!cloud || tailscale.contains(&name))))
                || !seen.insert(ip)
            {
                return None;
            }
            Some(DirectEndpoint {
                kind: if tailscale.contains(&name) {
                    Network::Tailnet
                } else {
                    Network::Lan
                },
                http_base_url: format!("http://{}/", SocketAddr::new(ip, bind.port())),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linux_bridge_follows_port_names_into_the_class_directory() {
        let tmp = tempfile::tempdir().unwrap();
        for path in [
            "br0/bridge",
            "br0/brif/bond0",
            "bond0/lower_eth0",
            "eth0/device",
            "docker0/bridge",
            "docker0/brif/veth0",
            "veth0",
        ] {
            std::fs::create_dir_all(tmp.path().join(path)).unwrap();
        }
        assert!(!isolated_bridge_in(tmp.path(), "br0"));
        assert!(isolated_bridge_in(tmp.path(), "docker0"));
    }
}
