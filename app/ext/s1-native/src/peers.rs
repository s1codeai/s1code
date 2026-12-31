pub mod handoff;
pub mod reading;
use crate::{
    actions,
    bridge::Bridge,
    codes::{FailureCode, PeerAccess, PeerStatus},
    live::{self, Session},
    rpc::{self, Fallible},
};
use nsh_core::prelude::*;
use s1_client_core::net::peers::{self, Blocked, LinkError, LinkOptions, Machine};
use s1_protocol::{
    ops::{Empty, PeerList, PeerRemove},
    peer::{Failure, Remove, Summary},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum PeerProblem {
    NoAddress,
    Offline,
    Incompatible,
    NoPermission,
    AlreadyLinked,
    SameMachine,
    WrongEnvironment,
    ThreadMissing,
    LanConfirmation,
    InsecureRoute,
    Refused,
    Storage,
    Unknown,
}

impl From<Blocked> for PeerProblem {
    fn from(value: Blocked) -> Self {
        match value {
            Blocked::NoAddress => Self::NoAddress,
            Blocked::Offline => Self::Offline,
            Blocked::Incompatible => Self::Incompatible,
            Blocked::NoPermission => Self::NoPermission,
            Blocked::AlreadyLinked => Self::AlreadyLinked,
            Blocked::SameMachine => Self::SameMachine,
            Blocked::LanConfirmation => Self::LanConfirmation,
            Blocked::Unknown => Self::Unknown,
        }
    }
}

impl From<Failure> for PeerProblem {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NoAddress => Self::NoAddress,
            Failure::InsecureRoute => Self::InsecureRoute,
            Failure::Unreachable => Self::Offline,
            Failure::WrongEnvironment => Self::WrongEnvironment,
            Failure::ThreadMissing => Self::ThreadMissing,
            Failure::SelfLink => Self::SameMachine,
            Failure::NoPermission => Self::NoPermission,
            Failure::AlreadyLinked => Self::AlreadyLinked,
            Failure::Incompatible => Self::Incompatible,
            Failure::Refused => Self::Refused,
            Failure::Storage => Self::Storage,
        }
    }
}
impl From<LinkError> for PeerProblem {
    fn from(failure: LinkError) -> Self {
        match failure {
            LinkError::Blocked(block) => block.into(),
            LinkError::Peer(peer) => peer.into(),
            LinkError::Rpc(rpc) => peers::unavailable(rpc).into(),
        }
    }
}

#[derive(Clone, JsObject)]
pub struct PeerLinkView {
    pub grant_id: String,
    pub local: bool,
    pub env_id: String,
    pub can_pair: bool,
    pub label: String,
    pub access: PeerAccess,
    pub status: PeerStatus,
    pub urls: Vec<String>,
    pub linked_at: f64,
    pub expires_at: f64,
    pub last_reached_at: Option<f64>,
    pub last_error: Option<PeerProblem>,
}

impl From<Summary> for PeerLinkView {
    fn from(link: Summary) -> Self {
        let local = crate::state::primary_id().map(|id| id.as_ref() == Some(&link.environment_id));
        Self {
            grant_id: link.grant_id,
            local: local == Ok(true),
            can_pair: link.access == s1_protocol::peer::Access::FullAccess
                && link.status == s1_protocol::peer::Status::Reachable
                && link.last_error.is_none()
                && !crate::state::known(&link.environment_id)
                && local == Ok(false),
            env_id: link.environment_id,
            label: link.label,
            access: link.access.into(),
            status: link.status.into(),
            urls: link.urls,
            linked_at: link.linked_at.bridge(),
            expires_at: link.expires_at.bridge(),
            last_reached_at: link.last_reached_at.bridge(),
            last_error: link.last_error.map(Into::into),
        }
    }
}

#[derive(Clone, Default, JsObject)]
pub struct PeerListView {
    pub supported: bool,
    pub links: Vec<PeerLinkView>,
    pub error: Option<FailureCode>,
}

#[derive(Clone, Default, JsObject)]
pub struct PeerPreviewView {
    pub choices: Vec<PeerChoiceView>,
    pub error: Option<PeerProblem>,
}

#[derive(Clone, Default, JsObject)]
pub struct PeerChoiceView {
    pub env_id: String,
    pub label: String,
    pub via: Option<String>,
    pub urls: Vec<String>,
    pub lan: bool,
    pub back_lan: bool,
    pub forward: Option<PeerProblem>,
    pub back: Option<PeerProblem>,
}

#[derive(Clone, Default, JsObject)]
pub struct PeerOutcome {
    pub environment_id: Option<String>,
    pub error: Option<PeerProblem>,
    pub return_error: Option<PeerProblem>,
}

#[derive(Clone, Default, JsObject)]
pub struct PeerRemoval {
    pub changed: bool,
    pub error: Option<FailureCode>,
    pub ended_there: bool,
}

rpc::fallible!(PeerListView, PeerRemoval);

fn machine(env: &str) -> Result<Machine, Blocked> {
    let session = match rpc::session(env) {
        Ok(Session::Network(handle)) => handle,
        #[cfg(target_arch = "wasm32")]
        Ok(Session::Dev(_)) => return Err(Blocked::NoPermission),
        Err(_) => return Err(Blocked::Offline),
    };
    let routes = live::with_live(env, |live| {
        live.remote.as_ref().map(|entry| {
            entry
                .status
                .routes
                .iter()
                .map(|route| route.origin.clone())
                .collect()
        })
    })
    .flatten()
    .unwrap_or_default();
    Ok(Machine { session, routes })
}

pub async fn list(env: &str) -> PeerListView {
    if !actions::capabilities(env).peer_links {
        return PeerListView::default();
    }
    #[cfg(target_arch = "wasm32")]
    if matches!(rpc::session(env), Ok(Session::Dev(_))) {
        return PeerListView::default();
    }
    match rpc::call::<PeerList>(env, &Empty {}).await {
        Ok(links) => PeerListView {
            supported: true,
            links: links.into_iter().map(Into::into).collect(),
            error: None,
        },
        Err(error) => PeerListView {
            supported: true,
            ..PeerListView::failed(error)
        },
    }
}

pub async fn preview(
    source: &str,
    targets: Vec<String>,
    access: PeerAccess,
    renew: bool,
) -> PeerPreviewView {
    let check = async {
        let from = machine(source)?;
        let others = targets
            .into_iter()
            .filter(|key| key != source)
            .map(|key| {
                let host = machine(&key);
                (key, host)
            })
            .collect();
        from.inspect(others, access.into(), renew).await
    }
    .await;
    match check {
        Ok(choices) => PeerPreviewView {
            choices: choices
                .into_iter()
                .map(|view| PeerChoiceView {
                    env_id: view.id,
                    label: view.label,
                    via: view.via,
                    lan: view
                        .urls
                        .iter()
                        .any(|url| s1_client_core::net::remote::plain_lan(url)),
                    back_lan: view.back_lan,
                    urls: view.urls,
                    forward: view.forward.map(Into::into),
                    back: view.back.map(Into::into),
                })
                .collect(),
            error: None,
        },
        Err(error) => PeerPreviewView {
            error: Some(error.into()),
            ..Default::default()
        },
    }
}

pub async fn link(
    source: &str,
    target: &str,
    access: PeerAccess,
    back: bool,
    via: Option<String>,
    options: LinkOptions,
) -> PeerOutcome {
    let connect = async {
        let from = machine(source)?;
        if let Some(key) = via {
            let middle = machine(&key)?;
            return from
                .via(&middle, target, access.into(), options)
                .await
                .map(|()| (target.to_owned(), None))
                .map_err(PeerProblem::from);
        }
        let to = machine(target)?;
        from.link(&to, access.into(), back, options)
            .await
            .map_err(PeerProblem::from)
    }
    .await;
    match connect {
        Ok((id, back)) => PeerOutcome {
            environment_id: Some(id),
            error: None,
            return_error: back.map(Into::into),
        },
        Err(error) => PeerOutcome {
            environment_id: None,
            error: Some(error),
            return_error: None,
        },
    }
}

pub async fn manual(
    source: &str,
    url: &str,
    code: &str,
    access: PeerAccess,
    expected: Option<String>,
    options: LinkOptions,
) -> PeerOutcome {
    let connect = async {
        let from = machine(source)?;
        let expected = if expected.as_deref() == Some(crate::state::LOCAL) {
            Some(
                crate::state::primary_id()
                    .ok()
                    .flatten()
                    .ok_or(PeerProblem::Incompatible)?,
            )
        } else {
            expected
        };
        peers::manual(&from.session, url, code, access.into(), expected, options)
            .await
            .map_err(PeerProblem::from)
    }
    .await;
    PeerOutcome {
        environment_id: connect
            .as_ref()
            .ok()
            .map(|link| link.environment_id.clone()),
        error: connect.err(),
        return_error: None,
    }
}

pub async fn remove(source: &str, id: String, grant_id: String) -> PeerRemoval {
    match rpc::call::<PeerRemove>(
        source,
        &Remove {
            environment_id: id,
            expected_grant_id: Some(grant_id),
        },
    )
    .await
    {
        Ok(reply) => PeerRemoval {
            changed: reply.changed,
            ended_there: reply.ended_there || !reply.removed,
            error: None,
        },
        Err(error) => PeerRemoval::failed(error),
    }
}

pub async fn pair(source: String, target: String, label: String) -> live::remote::PairingPreview {
    use live::remote::PairingPreview;
    let Ok(from) = machine(&source) else {
        return PairingPreview {
            code: Some(FailureCode::Disconnected),
            ..Default::default()
        };
    };
    let expected = target.clone();
    let invitation = live::remote::perform(async move {
        use s1_client_core::net::remote::Failure as Remote;
        peers::invitation(&from.session, &target, label)
            .await
            .map_err(|failure| match PeerProblem::from(failure) {
                PeerProblem::WrongEnvironment | PeerProblem::SameMachine => {
                    Remote::IdentityMismatch
                }
                PeerProblem::Incompatible => Remote::DaemonUpdateRequired,
                PeerProblem::NoPermission
                | PeerProblem::Refused
                | PeerProblem::LanConfirmation
                | PeerProblem::InsecureRoute => Remote::Permission,
                PeerProblem::Offline
                | PeerProblem::ThreadMissing
                | PeerProblem::Unknown
                | PeerProblem::NoAddress => Remote::EndpointUnavailable,
                PeerProblem::Storage => Remote::Storage,
                PeerProblem::AlreadyLinked => Remote::InvalidLink,
            })
    })
    .await;
    live::remote::previewed(invitation, Some(expected))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PropEnum)]
pub enum LinkDecision {
    Pending,
    Linked,
    Declined,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct LinkRequestView {
    pub hint: Option<String>,
    pub reason: Option<String>,
    pub environment_id: Option<String>,
    pub address: Option<String>,
    pub access: Option<PeerAccess>,
    pub label: Option<String>,
    pub decision: LinkDecision,
    pub failure: Option<PeerProblem>,
}

impl From<&s1_protocol::peer::LinkRequest> for LinkRequestView {
    fn from(item: &s1_protocol::peer::LinkRequest) -> Self {
        use s1_protocol::peer::Outcome;
        let mut view = Self {
            hint: item.hint.clone(),
            reason: item.reason.clone(),
            environment_id: item.environment_id.clone(),
            address: item.url.clone(),
            access: item.requested_access.map(Into::into),
            label: None,
            decision: LinkDecision::Pending,
            failure: None,
        };
        view.decision = match &item.outcome {
            Outcome::Pending => LinkDecision::Pending,
            Outcome::Declined => LinkDecision::Declined,
            Outcome::Cancelled => LinkDecision::Cancelled,
            Outcome::Linked {
                environment_id,
                label,
                access,
            } => {
                view.environment_id = Some(environment_id.clone());
                view.label = Some(label.clone());
                view.access = Some((*access).into());
                LinkDecision::Linked
            }
            Outcome::Failed { failure } => {
                view.failure = Some((*failure).into());
                LinkDecision::Failed
            }
        };
        view
    }
}

#[derive(Clone, JsObject)]
pub struct MachineNameView {
    pub env_id: String,
    pub label: String,
}

#[derive(Clone, Default, JsObject)]
pub struct MachineNamesView {
    pub supported: bool,
    pub local_id: Option<String>,
    pub links: Vec<MachineNameView>,
}

pub async fn names(source: &str) -> MachineNamesView {
    if !actions::capabilities(source).peer_links || machine(source).is_err() {
        return MachineNamesView::default();
    }
    let links = match rpc::call::<s1_protocol::ops::PeerNames>(source, &Empty {}).await {
        Ok(links) => links,
        Err(_) => return MachineNamesView::default(),
    };
    MachineNamesView {
        supported: true,
        local_id: crate::state::primary_id().ok().flatten(),
        links: links
            .into_iter()
            .map(|name| MachineNameView {
                env_id: name.environment_id,
                label: name.label,
            })
            .collect(),
    }
}
