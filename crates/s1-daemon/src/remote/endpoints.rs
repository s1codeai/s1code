use nix::ifaddrs::getifaddrs;
use s1_protocol::remote::{DirectEndpoint, Network};
use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;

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

fn hardware(path: &Path, depth: u8) -> bool {
    if path.join("device").exists() {
        return true;
    }
    depth > 0
        && std::fs::read_dir(path).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.file_name().to_string_lossy().starts_with("lower_")
                    && hardware(&entry.path(), depth - 1)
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
            && (["ve-", "vb-", "vz-"].iter().any(|p| name.starts_with(p)) || isolated_bridge(name))
}

fn isolated_bridge(name: &str) -> bool {
    let path = Path::new("/sys/class/net").join(name);
    path.join("bridge").exists()
        && !std::fs::read_dir(path.join("brif"))
            .is_ok_and(|entries| entries.flatten().any(|entry| hardware(&entry.path(), 3)))
}

pub(super) fn advertised(bind: SocketAddr) -> std::io::Result<Vec<DirectEndpoint>> {
    if bind.ip().is_loopback() {
        return Ok(Vec::new());
    }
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
    let mut seen = BTreeSet::new();
    Ok(interfaces
        .into_iter()
        .filter_map(|(name, ip)| {
            if ip.is_loopback()
                || !private(ip)
                || (bind.ip() != ip
                    && !(bind.ip().is_unspecified() && ip.is_ipv4() && !virtual_interface(&name)))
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
