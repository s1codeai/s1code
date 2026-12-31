pub mod reading;
use s1_protocol::{
    ErrorCode, RpcError,
    connect::{HostAction, TunnelStatus},
    ops::{
        AccessGet, ConnectHost, Empty, EnvironmentDescribe, PairRevoke, PeerCreate, PeerIssue,
        PeerList,
    },
    peer::{Access, Create, Failure, Issue, MAX_ADDRESSES, Status, Summary},
    remote::{DeviceRef, Scope, ShareState},
};

use super::{
    SessionHandle,
    remote::{RouteNetwork, add_peer_origin, network, peer_origin, plain_lan},
};

pub struct Machine {
    pub session: SessionHandle,
    pub routes: Vec<String>,
}

struct Destination {
    id: String,
    label: String,
    urls: Vec<String>,
    scopes: Vec<Scope>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    Offline,
    Incompatible,
    NoPermission,
    NoAddress,
    AlreadyLinked,
    SameMachine,
    LanConfirmation,
    Unknown,
}

#[derive(Clone, Copy)]
pub struct LinkOptions {
    pub renew: bool,
    pub allow_lan: bool,
}

impl LinkOptions {
    fn check(self, urls: &[String]) -> Result<(), LinkError> {
        if !self.allow_lan && urls.iter().any(|url| plain_lan(url)) {
            return Err(LinkError::Blocked(Blocked::LanConfirmation));
        }
        Ok(())
    }
}

pub fn unavailable(error: RpcError) -> Blocked {
    match error.code {
        ErrorCode::InsufficientScope | ErrorCode::LocalOwnerRequired => Blocked::NoPermission,
        ErrorCode::Disconnected => Blocked::Offline,
        ErrorCode::UnknownOp | ErrorCode::ProtocolMismatch => Blocked::Incompatible,
        _other => Blocked::Unknown,
    }
}

fn push(urls: &mut Vec<String>, raw: &str) {
    if let Some(url) = peer_origin(raw)
        && network(&url) != RouteNetwork::Loopback
    {
        add_peer_origin(urls, url);
    }
}

impl Machine {
    async fn destination(&self) -> Result<Destination, Blocked> {
        let host = self
            .session
            .request::<EnvironmentDescribe>(&Empty {})
            .await
            .map_err(unavailable)?;
        if !host.capabilities.peer_links {
            return Err(Blocked::Incompatible);
        }
        let access = self
            .session
            .request::<AccessGet>(&Empty {})
            .await
            .map_err(unavailable)?;
        let mut urls = Vec::new();
        for route in &self.routes {
            push(&mut urls, route);
        }
        for endpoint in access.endpoints {
            if endpoint.state == ShareState::Ready {
                push(&mut urls, &endpoint.origin);
            }
        }
        if access.scopes.contains(&Scope::RelayRead) {
            let host = self
                .session
                .request::<ConnectHost>(&HostAction::Status)
                .await;
            if let Ok(host) = host
                && host.tunnel == TunnelStatus::Online
                && let Some(url) = host.endpoint
            {
                push(&mut urls, &url);
            }
        }
        Ok(Destination {
            id: host.environment_id,
            label: host.label,
            urls,
            scopes: access.scopes,
        })
    }

    async fn block(
        &self,
        source: &Destination,
        target: &Destination,
        access: Access,
        renew: bool,
    ) -> Option<Blocked> {
        let reason = eligibility(source, target, access);
        if reason.is_some() || renew {
            return reason;
        }
        match self.already_has(&target.id).await {
            Ok(true) => Some(Blocked::AlreadyLinked),
            Ok(false) => None,
            Err(reason) => Some(reason),
        }
    }

    async fn connect(
        &self,
        source: &Destination,
        other: &Self,
        target: &Destination,
        access: Access,
        options: LinkOptions,
    ) -> Result<(), LinkError> {
        if let Some(block) = self.block(source, target, access, options.renew).await {
            return Err(LinkError::Blocked(block));
        }
        let grant = other
            .session
            .request::<PeerIssue>(&Issue {
                access,
                label: source.label.clone(),
            })
            .await
            .map_err(LinkError::Rpc)?;
        let result = self
            .session
            .request::<PeerCreate>(&Create {
                urls: target.urls.clone(),
                pairing_code: grant.code,
                access,
                keep_existing: !options.renew,
                allow_lan: options.allow_lan,
                expected_environment_id: Some(target.id.clone()),
            })
            .await
            .map_err(LinkError::Rpc)
            .and_then(|reply| reply.map_err(LinkError::Peer));
        if result.is_err() {
            let revoked = other
                .session
                .request::<PairRevoke>(&DeviceRef { id: grant.id })
                .await;
            if let Err(error) = revoked
                && error.code != ErrorCode::NotFound
            {
                super::remote::journal::note(
                    &target.id,
                    format_args!("peer invite cleanup failed code={}", error.code),
                );
            }
        }
        result.map(|_| ())
    }

    pub async fn link(
        &self,
        target: &Self,
        access: Access,
        back: bool,
        options: LinkOptions,
    ) -> Result<(String, Option<LinkError>), LinkError> {
        let (a, b) = tokio::try_join!(self.destination(), target.destination())
            .map_err(LinkError::Blocked)?;
        options.check(&b.urls)?;
        if back {
            options.check(&a.urls)?;
        }
        self.connect(&a, target, &b, access, options).await?;
        let reverse = if back {
            target
                .connect(
                    &b,
                    self,
                    &a,
                    access,
                    LinkOptions {
                        renew: false,
                        ..options
                    },
                )
                .await
                .err()
        } else {
            None
        };
        Ok((b.id, reverse))
    }
}

fn eligibility(source: &Destination, target: &Destination, access: Access) -> Option<Blocked> {
    if source.id == target.id {
        return Some(Blocked::SameMachine);
    }
    if !source.scopes.contains(&Scope::AccessWrite) || !eligible_issuer(target, access) {
        return Some(Blocked::NoPermission);
    }
    target.urls.is_empty().then_some(Blocked::NoAddress)
}

pub enum LinkError {
    Blocked(Blocked),
    Peer(Failure),
    Rpc(RpcError),
}

pub fn manual_uses_lan(address: &str) -> bool {
    match super::remote::parse(address) {
        Ok((url, _)) => plain_lan(&url),
        Err(_) => peer_origin(address.trim()).is_some_and(|url| plain_lan(&url)),
    }
}

pub async fn manual(
    session: &SessionHandle,
    address: &str,
    code: &str,
    access: Access,
    expected: Option<String>,
    options: LinkOptions,
) -> Result<Summary, LinkError> {
    let (address, pairing_code) = if code.trim().is_empty() {
        super::remote::parse(address).map_err(|_| LinkError::Blocked(Blocked::NoAddress))?
    } else {
        (address.trim().to_owned(), code.trim().to_owned())
    };
    let url = peer_origin(&address).ok_or(LinkError::Blocked(Blocked::NoAddress))?;
    options.check(std::slice::from_ref(&url))?;
    session
        .request::<PeerCreate>(&Create {
            urls: vec![url],
            pairing_code,
            access,
            keep_existing: expected.is_some() && !options.renew,
            allow_lan: options.allow_lan,
            expected_environment_id: expected,
        })
        .await
        .map_err(LinkError::Rpc)?
        .map_err(LinkError::Peer)
}

async fn request_pairing(
    session: &SessionHandle,
    target: &str,
    label: String,
    for_link: Option<Access>,
) -> Result<s1_protocol::peer::Pairing, LinkError> {
    let issued = session
        .request::<s1_protocol::ops::PeerPair>(&s1_protocol::peer::PairClient {
            environment_id: target.into(),
            for_link,
            client_label: label,
        })
        .await
        .map_err(LinkError::Rpc)?
        .map_err(LinkError::Peer)?;
    if issued.environment_id != target || issued.expires_at <= super::remote::now() {
        return Err(LinkError::Peer(Failure::Refused));
    }
    Ok(issued)
}

pub async fn invitation(
    session: &SessionHandle,
    target: &str,
    label: String,
) -> Result<super::remote::Invitation, LinkError> {
    let issued = request_pairing(session, target, label, None).await?;
    let mut error = Failure::NoAddress;
    for url in issued
        .urls
        .iter()
        .take(MAX_ADDRESSES)
        .filter_map(|s| peer_origin(s))
    {
        if network(&url) == RouteNetwork::Loopback {
            continue;
        }
        match super::remote::preview_code(&url, &issued.code).await {
            Ok(invitation) if invitation.descriptor.environment_id == target => {
                return Ok(invitation);
            }
            Ok(_) => error = Failure::WrongEnvironment,
            Err(_) => error = Failure::Unreachable,
        }
    }
    Err(LinkError::Peer(error))
}

impl Machine {
    pub async fn via(
        &self,
        middle: &Self,
        id: &str,
        access: Access,
        options: LinkOptions,
    ) -> Result<(), LinkError> {
        let source = self.destination().await.map_err(LinkError::Blocked)?;
        if source.id == id {
            return Err(LinkError::Blocked(Blocked::SameMachine));
        }
        let links = self.links().await.map_err(LinkError::Blocked)?;
        if !options.renew && linked(&links, id) {
            return Err(LinkError::Blocked(Blocked::AlreadyLinked));
        }
        let pairing = request_pairing(&middle.session, id, source.label, Some(access)).await?;
        let mut urls = Vec::new();
        for url in link_addresses(&links, id, &pairing.urls) {
            push(&mut urls, url);
        }
        if urls.is_empty() {
            return Err(LinkError::Blocked(Blocked::NoAddress));
        }
        options.check(&urls)?;
        self.session
            .request::<PeerCreate>(&Create {
                urls,
                pairing_code: pairing.code,
                access,
                expected_environment_id: Some(id.into()),
                keep_existing: !options.renew,
                allow_lan: options.allow_lan,
            })
            .await
            .map_err(LinkError::Rpc)?
            .map_err(LinkError::Peer)?;
        Ok(())
    }

    async fn links(&self) -> Result<Vec<Summary>, Blocked> {
        self.session
            .request::<PeerList>(&Empty {})
            .await
            .map_err(unavailable)
    }

    async fn already_has(&self, id: &str) -> Result<bool, Blocked> {
        Ok(linked(&self.links().await?, id))
    }

    pub async fn inspect(
        &self,
        others: Vec<(String, Result<Self, Blocked>)>,
        access: Access,
        renew: bool,
    ) -> Result<Vec<Choice>, Blocked> {
        use futures::stream::{self, StreamExt};
        let (source, links) = tokio::try_join!(self.destination(), self.links())?;
        let mut surveyed = stream::iter(others)
            .map(|(key, machine)| async move {
                let result = async {
                    let machine = machine?;
                    let host = machine.destination().await?;
                    let outgoing = machine.links().await;
                    Ok((host, outgoing))
                }
                .await;
                (key, result)
            })
            .buffered(4);
        let mut choices = Vec::new();
        let mut indirect = Vec::new();
        while let Some((key, result)) = surveyed.next().await {
            let (host, outgoing) = match result {
                Ok(result) => result,
                Err(reason) => {
                    choices.push(Choice::blocked(key, reason));
                    continue;
                }
            };
            let forward = if renew {
                eligibility(&source, &host, access)
            } else {
                block(&source, &host, Ok(&links), access)
            };
            let back = block(&host, &source, outgoing.as_ref().map_err(|e| *e), access);
            if eligible_issuer(&host, access)
                && let Ok(candidates) = outgoing
            {
                for link in candidates {
                    if link.access == Access::FullAccess
                        && link.status == Status::Reachable
                        && link.environment_id != source.id
                        && link.last_error.is_none()
                        && (renew || !linked(&links, &link.environment_id))
                    {
                        let mut urls = Vec::new();
                        for url in link_addresses(&links, &link.environment_id, &link.urls) {
                            push(&mut urls, url);
                        }
                        if !urls.is_empty() {
                            indirect.push(Choice {
                                id: link.environment_id,
                                label: link.label,
                                via: Some(key.clone()),
                                back_lan: false,
                                urls,
                                forward: None,
                                back: None,
                            });
                        }
                    }
                }
            }
            choices.push(Choice {
                id: key,
                label: host.label,
                via: None,
                back_lan: source.urls.iter().any(|url| plain_lan(url)),
                urls: host.urls,
                forward,
                back,
            });
        }
        for route in indirect {
            match choices.iter_mut().find(|choice| choice.id == route.id) {
                None => choices.push(route),
                Some(known)
                    if matches!(
                        known.forward,
                        Some(Blocked::Offline | Blocked::NoPermission | Blocked::NoAddress)
                    ) =>
                {
                    *known = route
                }
                Some(_) => (),
            }
        }
        Ok(choices)
    }
}

fn link_addresses<'a>(links: &'a [Summary], id: &str, offered: &'a [String]) -> &'a [String] {
    links
        .iter()
        .find(|link| link.environment_id == id)
        .map_or(offered, |link| &link.urls)
}

fn linked(links: &[Summary], id: &str) -> bool {
    links
        .iter()
        .any(|link| link.environment_id == id && link.status != Status::Expired)
}

fn eligible_issuer(target: &Destination, access: Access) -> bool {
    target.scopes.contains(&Scope::AccessWrite)
        && access
            .grants()
            .scopes()
            .iter()
            .all(|scope| target.scopes.contains(scope))
}

fn block(
    source: &Destination,
    target: &Destination,
    links: Result<&Vec<Summary>, Blocked>,
    access: Access,
) -> Option<Blocked> {
    match links {
        Err(reason) => Some(reason),
        Ok(current) if linked(current, &target.id) => Some(Blocked::AlreadyLinked),
        Ok(_) => eligibility(source, target, access),
    }
}

pub struct Choice {
    pub id: String,
    pub label: String,
    pub via: Option<String>,
    pub back_lan: bool,
    pub urls: Vec<String>,
    pub forward: Option<Blocked>,
    pub back: Option<Blocked>,
}

impl Choice {
    fn blocked(id: String, reason: Blocked) -> Self {
        Self {
            id,
            label: String::new(),
            via: None,
            back_lan: false,
            urls: Vec::new(),
            forward: Some(reason),
            back: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_lan_consent_covers_both_manual_links_and_the_route_chosen_at_submit() {
        let lan = "http://10.1.2.3:1234";
        let (invite, app) = super::super::remote::pairing_links(lan, "example").unwrap();
        for raw in [lan, invite.as_str(), app.as_str()] {
            assert!(manual_uses_lan(raw));
        }
        let options = LinkOptions {
            renew: false,
            allow_lan: false,
        };
        assert!(matches!(
            options.check(&[lan.into()]),
            Err(LinkError::Blocked(Blocked::LanConfirmation))
        ));
        assert!(options.check(&["https://10.1.2.3".into()]).is_ok());
        assert!(!manual_uses_lan("https://10.1.2.3"));
        assert!(
            LinkOptions {
                allow_lan: true,
                ..options
            }
            .check(&[lan.into()])
            .is_ok()
        );
    }

    #[test]
    fn a_forward_link_and_the_return_link_have_independent_reachability_and_scope() {
        let mut a = Destination {
            id: "a".into(),
            label: "A".into(),
            urls: vec![],
            scopes: vec![Scope::AccessWrite, Scope::Read],
        };
        let b = Destination {
            id: "b".into(),
            label: "B".into(),
            urls: vec!["https://b.invalid".into()],
            scopes: vec![Scope::AccessWrite, Scope::Read, Scope::Operate],
        };
        assert_eq!(eligibility(&a, &b, Access::ApprovalRequired), None);
        assert_eq!(
            eligibility(&b, &a, Access::ReadOnly),
            Some(Blocked::NoAddress)
        );
        assert_eq!(
            eligibility(&b, &a, Access::ApprovalRequired),
            Some(Blocked::NoPermission)
        );
        assert_eq!(
            eligibility(&a, &a, Access::ReadOnly),
            Some(Blocked::SameMachine)
        );
        for raw in [
            "ssh://me@someplace",
            "http://127.0.0.1",
            "http://[::1]",
            "http://169.254.5.3",
            "http://printer.local",
            "http://172.32.0.1",
            "http://[::ffff:192.168.5.3]",
            "http://[fd12::42]",
            "https://user:pass@bad.invalid",
            "https://bad.invalid/pair#token=hidden",
            "https://bad.invalid/path",
        ] {
            push(&mut a.urls, raw);
        }
        assert!(a.urls.is_empty());
        for address in ["http://192.168.5.3", "http://172.16.0.7", "http://10.1.2.3"] {
            push(&mut a.urls, address);
        }
        assert_eq!(
            a.urls,
            ["http://192.168.5.3", "http://172.16.0.7", "http://10.1.2.3"]
        );
        assert_eq!(eligibility(&b, &a, Access::ReadOnly), None);
        for raw in [
            "https://a.invalid",
            "https://a.invalid/",
            "http://100.95.0.80:1234",
            "http://10.1.2.3",
        ] {
            push(&mut a.urls, raw);
        }
        assert_eq!(a.urls, ["https://a.invalid", "http://100.95.0.80:1234"]);
        assert_eq!(eligibility(&b, &a, Access::ReadOnly), None);
        assert_eq!(
            eligibility(&a, &b, Access::FullAccess),
            Some(Blocked::NoPermission)
        );
    }
}
