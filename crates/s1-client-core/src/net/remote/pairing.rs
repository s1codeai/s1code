use super::{Failure, Invitation, Phase, RouteNetwork, Status, network};
use s1_protocol::remote::{
    AccessLevel, ComputerAddress, ComputerClaim, Grants, Scope, ShareEndpoint, ShareState,
};
use std::collections::BTreeMap;

const MAX_ORIGINS: usize = 8;

fn return_origin(raw: &str) -> bool {
    if raw.len() > 2048 || network(raw) == RouteNetwork::Loopback {
        return false;
    }
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    if super::base(&url).as_deref() != Ok(raw) {
        return false;
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => {
            !ip.is_unspecified()
                && !ip.is_link_local()
                && !ip.is_multicast()
                && (url.scheme() == "https" || s1_protocol::remote::private_address(ip.into()))
        }
        Some(url::Host::Ipv6(ip)) => {
            ip.to_ipv4_mapped().is_none()
                && !ip.is_unspecified()
                && !ip.is_unicast_link_local()
                && !ip.is_multicast()
                && (url.scheme() == "https" || s1_protocol::remote::private_address(ip.into()))
        }
        Some(url::Host::Domain(host)) => url.scheme() == "https" && !host.ends_with(".localhost"),
        None => false,
    }
}

pub fn valid_return(address: &ComputerAddress) -> bool {
    uuid::Uuid::parse_str(&address.environment_id).is_ok()
        && address.code.len() == 12
        && address
            .code
            .bytes()
            .all(|b| s1_protocol::connect::PAIRING_ALPHABET.contains(&b))
        && (1..=MAX_ORIGINS).contains(&address.origins.len())
        && address.origins.iter().all(|origin| return_origin(origin))
}

pub fn computer_origins(endpoints: &[ShareEndpoint]) -> Vec<String> {
    let mut origins = Vec::new();
    for endpoint in endpoints {
        if endpoint.state == ShareState::Ready
            && return_origin(&endpoint.origin)
            && !origins.contains(&endpoint.origin)
        {
            origins.push(endpoint.origin.clone());
        }
    }
    origins.sort_by_key(|url| match network(url) {
        RouteNetwork::Tailnet => 0,
        RouteNetwork::Public => 1,
        RouteNetwork::Vpn => 2,
        RouteNetwork::Lan => 3,
        RouteNetwork::Loopback | RouteNetwork::Ssh => 4,
    });
    origins.truncate(MAX_ORIGINS);
    origins
}

pub async fn preview_return(address: ComputerAddress) -> Result<Invitation, Failure> {
    use futures::{StreamExt, stream::FuturesUnordered};
    if !valid_return(&address) {
        return Err(Failure::InvalidLink);
    }
    let mut probes = address
        .origins
        .iter()
        .map(|url| super::preview_code(url, &address.code))
        .collect::<FuturesUnordered<_>>();
    let mut failure = Failure::EndpointUnavailable;
    while let Some(probe) = probes.next().await {
        match probe {
            Ok(invite) if invite.descriptor.environment_id == address.environment_id => {
                return Ok(invite);
            }
            Ok(_) => failure = Failure::IdentityMismatch,
            Err(error) if failure != Failure::IdentityMismatch => failure = error,
            Err(_) => (),
        }
    }
    Err(failure)
}

pub fn connected(status: &Status, id: &str, origins: &[String]) -> bool {
    status.preferences.enabled
        && status.phase == Phase::Connected
        && status.hello.as_ref().is_some_and(|hello| {
            hello.environment_id.as_deref() == Some(id)
                && hello
                    .session_access
                    .is_some_and(|access| access.level == AccessLevel::Standard)
        })
        && status.routes.iter().any(|route| {
            status.active_route.as_ref() == Some(&route.id) && origins.contains(&route.origin)
        })
}

impl Invitation {
    pub fn claim(&self, status: &Status, label: &str) -> Option<ComputerClaim> {
        (self.computer
            && connected(
                status,
                &self.descriptor.environment_id,
                std::slice::from_ref(&self.origin),
            ))
        .then(|| ComputerClaim {
            code: self.code.clone(),
            label: label.to_owned(),
        })
    }
}

pub struct Returns(BTreeMap<String, u64>);

impl Returns {
    pub async fn capture() -> Result<Self, Failure> {
        let report = super::load_report().await?;
        if report.invalid {
            return Err(Failure::Storage);
        }
        Ok(Self(report.removed))
    }

    pub async fn save(self, mut entry: super::Saved) -> Result<Option<super::Saved>, Failure> {
        let expected = self.0.get(&entry.id).copied();
        if super::catalog::save(expected, &mut entry, None).await? {
            Ok(Some(entry))
        } else {
            Ok(None)
        }
    }
}

pub struct Choices {
    pub available: Vec<Scope>,
    pub standard: Vec<Scope>,
    pub read_only: Vec<Scope>,
    pub limited: bool,
}

pub fn choices(held: &[Scope]) -> Choices {
    let available: Vec<_> = held
        .iter()
        .copied()
        .filter(|scope| {
            held.contains(&Scope::Read)
                && (*scope != Scope::TerminalOperate || held.contains(&Scope::TerminalRead))
        })
        .collect();
    let granted = Grants::from_scopes(&available);
    let preset = |options: &Grants| {
        granted
            .intersect(options)
            .map_or_else(Vec::new, |scopes| scopes.scopes().to_vec())
    };
    let standard = preset(&Grants::standard());
    Choices {
        available,
        limited: standard != Grants::standard().scopes(),
        standard,
        read_only: preset(&Grants::read_only()),
    }
}

pub fn toggle(held: &[Scope], selected: &[Scope], scope: Scope, on: bool) -> Vec<Scope> {
    let allowed = choices(held).available;
    let changes = allowed.contains(&scope);
    allowed
        .into_iter()
        .filter(|item| {
            if *item == Scope::Read {
                return true;
            }
            if changes {
                if *item == scope {
                    return on;
                }
                if scope == Scope::TerminalOperate && *item == Scope::TerminalRead && on {
                    return true;
                }
                if scope == Scope::TerminalRead && *item == Scope::TerminalOperate && !on {
                    return false;
                }
            }
            selected.contains(item)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computer_addresses_are_private_or_https_and_never_local_or_urls_with_secrets() {
        for origin in [
            "http://100.64.0.2:4444",
            "http://192.168.0.3",
            "https://studio.example.org",
        ] {
            assert!(return_origin(origin), "{origin}");
        }
        for origin in [
            "http://127.0.0.1",
            "https://localhost",
            "http://[::1]",
            "https://[::ffff:7f00:1]",
            "http://169.254.169.254",
            "http://10.0.0.5/path",
            "https://example.org?secret=1",
            "https://a:b@host.example.org",
            "http://example.org",
            "ssh://me@studio",
            "https://0.0.0.0",
        ] {
            assert!(!return_origin(origin), "{origin}");
        }
    }

    #[test]
    fn a_preset_only_offers_scopes_the_issuer_can_delegate() {
        let full = Grants::standard();
        let all = choices(full.scopes());
        assert!(!all.limited);
        assert_eq!(all.standard, full.scopes());
        assert_eq!(all.read_only, Grants::read_only().scopes());
        assert!(!all.available.contains(&Scope::RelayConfigure));
        let held = [
            Scope::Read,
            Scope::Settings,
            Scope::AccessRead,
            Scope::AccessWrite,
        ];
        let limited = choices(&held);
        assert!(limited.limited);
        assert_eq!(limited.standard, held);
        assert_eq!(limited.read_only, [Scope::Read]);
        assert_eq!(
            toggle(&held, &limited.read_only, Scope::Providers, true),
            [Scope::Read]
        );
        assert_eq!(
            toggle(&held, &limited.read_only, Scope::Read, false),
            [Scope::Read]
        );
        assert!(choices(&[Scope::Settings]).available.is_empty());
        assert!(
            !choices(Scope::ALL)
                .standard
                .contains(&Scope::RelayConfigure)
        );
    }

    #[test]
    fn a_terminal_can_only_be_controlled_when_its_output_is_visible() {
        let held = [Scope::Read, Scope::TerminalRead, Scope::TerminalOperate];
        let control = toggle(&held, &[Scope::Read], Scope::TerminalOperate, true);
        assert_eq!(control, held);
        assert_eq!(
            toggle(&held, &control, Scope::TerminalRead, false),
            [Scope::Read]
        );
        assert_eq!(
            toggle(&held, &control, Scope::TerminalOperate, false),
            held[..2]
        );
        let partial = choices(&[Scope::Read, Scope::TerminalOperate]);
        assert_eq!(partial.available, [Scope::Read]);
        assert_eq!(partial.standard, [Scope::Read]);
    }
}
