use crate::bridge::{Bridge, view_from};
use crate::codes::{
    AgentKind, AuthPhase, FailureCode, FirstRunDecision, InstallPhase, SetupFailure,
};
use crate::rpc::{self, fallible};
use nsh_core::prelude::*;
use s1_protocol::{onboarding as wire, ops};

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct FirstRunView {
    pub decision: FirstRunDecision,
    pub persist_completion: bool,
}

pub fn first_run(ready: bool, started: bool) -> FirstRunView {
    crate::state::STATE.with_borrow(|s| {
        let local = s
            .slots
            .get(crate::state::LOCAL)
            .map(|l| (l.store.env(), &l.link));
        let others = s
            .slots
            .iter()
            .filter(|(id, l)| {
                id.as_str() != crate::state::LOCAL
                    && l.remote
                        .as_ref()
                        .is_some_and(|r| r.status.preferences.enabled)
            })
            .map(|(_, l)| {
                (
                    l.store.env(),
                    &l.link,
                    l.remote.as_ref().is_some_and(|r| {
                        r.status.phase == s1_client_core::net::remote::Phase::Backoff
                            && r.status.attempt <= 2
                    }),
                )
            });
        let (decision, persist_completion) = s1_client_core::onboarding::first_run(
            ready,
            crate::live::local_environment_enabled(),
            started,
            local,
            others,
        );
        FirstRunView {
            decision: decision.into(),
            persist_completion,
        }
    })
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct InstallView {
    pub failure: Option<SetupFailure>,
    pub revision: u32,
    pub operation_id: Option<String>,
    pub driver: Option<AgentKind>,
    pub phase: Option<InstallPhase>,
    pub version: Option<String>,
    pub executable_path: Option<String>,
    pub install_command: Option<String>,
    pub error: Option<FailureCode>,
}
impl From<wire::InstallState> for InstallView {
    fn from(s: wire::InstallState) -> Self {
        Self {
            revision: s.revision,
            failure: s.failure.bridge(),
            operation_id: s.operation_id,
            driver: Some(s.driver.into()),
            phase: Some(s.phase.into()),
            version: s.version,
            executable_path: s.executable_path,
            install_command: s.install_command,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum AuthInteractionKind {
    Browser,
    DeviceCode,
    Credentials,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AuthInteractionView {
    pub kind: AuthInteractionKind,
    pub id: String,
    pub url: Option<String>,
    pub user_code: Option<String>,
    pub accepts_callback: bool,
    pub field: Option<String>,
    pub secret: bool,
}

impl From<wire::Interaction> for AuthInteractionView {
    fn from(i: wire::Interaction) -> Self {
        let (kind, id, url, user_code, accepts_callback, field, secret) = match i {
            wire::Interaction::Browser {
                id,
                url,
                accepts_callback,
            } => (
                AuthInteractionKind::Browser,
                id,
                Some(url),
                None,
                accepts_callback,
                None,
                false,
            ),
            wire::Interaction::DeviceCode { id, url, user_code } => (
                AuthInteractionKind::DeviceCode,
                id,
                Some(url),
                Some(user_code),
                false,
                None,
                false,
            ),
            wire::Interaction::Credentials { id, field, secret } => (
                AuthInteractionKind::Credentials,
                id,
                None,
                None,
                false,
                Some(field),
                secret,
            ),
        };
        Self {
            kind,
            id,
            url,
            user_code,
            accepts_callback,
            field,
            secret,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct AuthView {
    pub failure: Option<SetupFailure>,
    pub revision: u32,
    pub instance_id: String,
    pub flow_id: Option<String>,
    pub phase: Option<AuthPhase>,
    pub methods: Vec<String>,
    pub interaction: Option<AuthInteractionView>,
    pub authorization_url: Option<String>,
    pub expires_at: Option<f64>,
    pub error: Option<FailureCode>,
}

impl From<wire::AuthState> for AuthView {
    fn from(s: wire::AuthState) -> Self {
        Self {
            revision: s.revision,
            failure: s.failure.bridge(),
            instance_id: s.instance_id,
            flow_id: s.flow_id,
            phase: Some(s.phase.into()),
            methods: s.methods,
            interaction: s.interaction.map(Into::into),
            authorization_url: s.authorization_url,
            expires_at: s.expires_at.bridge(),
            error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectGitView {
    pub remote_key: Option<String>,
    pub repository: Option<String>,
}
view_from!(wire::ProjectGit => ProjectGitView {remote_key,repository});

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProjectCandidateView {
    pub git: Option<ProjectGitView>,
    pub path: String,
    pub title: String,
    pub project_id: Option<String>,
    pub sources: Vec<AgentKind>,
    pub already_imported: bool,
    pub thread_count: u32,
    pub recent_thread_count: Option<u32>,
    pub last_active_at: f64,
}
impl From<wire::ProjectCandidate> for ProjectCandidateView {
    fn from(s: wire::ProjectCandidate) -> Self {
        Self {
            path: s.path,
            git: s.git.bridge(),
            title: s.title,
            already_imported: s.project_id.is_some(),
            project_id: s.project_id.bridge(),
            sources: s.sources.bridge(),
            thread_count: s.thread_count as u32,
            recent_thread_count: s.recent_thread_count.map(|count| count as u32),
            last_active_at: s.last_active_at.bridge(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct SessionScanView {
    pub candidates: Vec<ProjectCandidateView>,
    pub scanned_at: f64,
    pub truncated: bool,
    pub error: Option<FailureCode>,
}
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct SessionImportView {
    pub imported_count: u32,
    pub skipped_count: u32,
    pub error: Option<FailureCode>,
}
view_from!(wire::ImportResult => SessionImportView { imported_count,skipped_count,..Default::default() });
fallible!(InstallView, AuthView, SessionScanView, SessionImportView);

pub async fn scan(env: &str) -> SessionScanView {
    use crate::rpc::Fallible;
    match rpc::call::<ops::AgentCatalog>(
        env,
        &wire::CatalogQuery::History {
            catalog: wire::HistoryCatalog::AgentSessions,
        },
    )
    .await
    {
        Ok(wire::CatalogResult::History(scan)) => SessionScanView {
            candidates: scan.candidates.into_iter().map(Into::into).collect(),
            scanned_at: scan.scanned_at.bridge(),
            truncated: scan.truncated,
            error: None,
        },
        Ok(wire::CatalogResult::Workspace(_)) => {
            SessionScanView::failed(FailureCode::Internal.into())
        }
        Err(e) => SessionScanView::failed(e),
    }
}
