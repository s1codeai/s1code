use s1_protocol::model::{AgentKind, now_ms};
use s1_protocol::update::{AgentUpdateFailure, AgentUpdateState, AgentUpdateStatus, InstallMethod};
use s1_provider::LaunchCommand;
use semver::Version;

use super::install::{Binary, Installation, Source};
use super::{Inspection, Maintenance, version};
use crate::agent::launcher::Launcher;
use crate::sync::LockExt;

pub(crate) struct Target {
    pub kind: AgentKind,
    pub command: LaunchCommand,
    pub custom: bool,
}

pub(crate) struct Request {
    pub(super) previous: Installation,
    kind: AgentKind,
    version: Option<Version>,
}

impl Inspection {
    pub(crate) fn request(&self, kind: AgentKind) -> Option<Request> {
        self.installation.action.as_ref()?;
        Some(Request {
            previous: self.installation.clone(),
            kind,
            version: self.advisory.current_version.as_deref().and_then(version),
        })
    }
}

impl Maintenance {
    pub(crate) fn queue(&self, id: &str) {
        self.states.locked().insert(
            id.into(),
            AgentUpdateState {
                status: AgentUpdateStatus::Queued,
                started_at: None,
                finished_at: None,
                failure: None,
                progress: None,
                output: None,
            },
        );
    }

    pub(crate) fn finish(&self, id: &str, result: Result<AgentUpdateStatus, AgentUpdateFailure>) {
        if let Some(state) = self.states.locked().get_mut(id) {
            match result {
                Ok(status) => state.status = status,
                Err(failure) => {
                    state.status = AgentUpdateStatus::Failed;
                    state.failure = Some(failure);
                }
            }
            state.finished_at = Some(now_ms());
        }
    }

    async fn installed_version(&self, id: &str, target: &Target) -> Option<Version> {
        if let Some(fake) = self.fake_version(id, target.kind) {
            return Some(fake);
        }
        let mut command = target.command.clone();
        command.program = Binary::find(&command)?.resolved.to_str()?.to_owned();
        version(&s1_provider::cli_version(&command).await?)
    }

    async fn execute(
        &self,
        id: &str,
        launch: &LaunchCommand,
        publish: impl Fn(),
    ) -> std::io::Result<std::process::ExitStatus> {
        if let Some(state) = self.states.locked().get_mut(id) {
            state.status = AgentUpdateStatus::Running;
            state.started_at = Some(now_ms());
        }
        publish();
        super::process::run(launch, |progress, output| {
            let changed = if let Some(state) = self.states.locked().get_mut(id) {
                let progress = progress.or_else(|| state.progress.clone());
                let changed = state.progress != progress || state.output != output;
                state.progress = progress;
                state.output = output;
                changed
            } else {
                false
            };
            if changed {
                publish();
            }
        })
        .await
    }

    async fn coordinate(
        &self,
        kind: AgentKind,
        key: &str,
    ) -> Result<(tokio::sync::OwnedMutexGuard<()>, Option<std::fs::File>), AgentUpdateFailure> {
        let coordinator = self
            .locks
            .locked()
            .entry(key.to_owned())
            .or_default()
            .clone();
        let local = coordinator.lock_owned().await;
        let machine = if kind == AgentKind::Fake {
            None
        } else {
            let file = super::process::lock_file(key).map_err(lock_error)?;
            Some(
                super::process::machine_lock(file)
                    .await
                    .map_err(lock_error)?,
            )
        };

        Ok((local, machine))
    }

    async fn verify_relinked(
        &self,
        id: &str,
        selected: &Target,
        request: Request,
        binary: Option<Binary>,
    ) -> Result<AgentUpdateStatus, AgentUpdateFailure> {
        let mut expected = request.previous;
        if !binary
            .as_ref()
            .zip(expected.binary.as_ref())
            .is_some_and(|(now, previous)| now.resolved == previous.resolved)
        {
            return Err(AgentUpdateFailure::InstallationChanged);
        }
        expected.binary = binary;
        let owner = self
            .detect(
                id,
                selected.kind,
                &selected.command,
                request.version.as_ref(),
                selected.custom,
            )
            .await;
        if owner != expected {
            return Err(AgentUpdateFailure::InstallationChanged);
        }
        let current = self.installed_version(id, selected).await;
        let latest = self.latest(selected.kind, &owner, true).await;
        if super::status(current.as_ref(), latest.version.as_ref())
            == s1_protocol::update::VersionStatus::Current
        {
            Ok(AgentUpdateStatus::Unchanged)
        } else {
            Err(AgentUpdateFailure::InstallationChanged)
        }
    }

    pub(crate) async fn run(
        &self,
        id: &str,
        request: Request,
        launcher: &Launcher,
        publish: impl Fn(),
    ) -> Result<AgentUpdateStatus, AgentUpdateFailure> {
        use AgentUpdateFailure::{CommandFailed, InstallationChanged, NotUpdatable, StillOutdated};

        let original = request.previous.action.as_ref().ok_or(NotUpdatable)?;
        let _coordinator = self.coordinate(request.kind, &original.lock).await?;
        let sharing = sharing_installation(launcher, &request);
        let mut installation = self
            .exclusive(
                id,
                request.previous.binary.as_ref(),
                sharing.iter().cloned(),
            )
            .await;
        let selected = launcher
            .maintenance_target(id)
            .filter(|target| target.kind == request.kind)
            .ok_or(InstallationChanged)?;
        let binary = Binary::find(&selected.command);
        if binary != request.previous.binary {
            if !launcher.settings().get().maintenance.agent_update_checks() {
                return Err(InstallationChanged);
            }
            return self.verify_relinked(id, &selected, request, binary).await;
        }

        let before = self.installed_version(id, &selected).await;
        let fresh = self
            .detect(
                id,
                selected.kind,
                &selected.command,
                before.as_ref().or(request.version.as_ref()),
                selected.custom,
            )
            .await;
        if fresh != request.previous {
            return Err(InstallationChanged);
        }
        let found = if launcher.settings().get().maintenance.agent_update_checks() {
            self.latest(selected.kind, &fresh, true).await.version
        } else {
            None
        };
        if fresh.source == Source::Agy && found.is_none() {
            return Err(NotUpdatable);
        }
        if before
            .as_ref()
            .zip(found.as_ref())
            .is_some_and(|(current, latest)| !current.cmp_precedence(latest).is_lt())
        {
            return Ok(AgentUpdateStatus::Unchanged);
        }

        confirm_target(launcher, id, &selected, &fresh)?;
        let launch = update_command(&fresh, found.as_ref()).ok_or(NotUpdatable)?;
        let revision = self
            .revision
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        for gate in &mut installation {
            **gate = revision;
        }
        let result = self.execute(id, &launch, publish).await;
        launcher.recycle_providers(
            std::iter::once(id).chain(sharing.iter().map(String::as_str)),
            selected.kind,
        );
        let exit = result.map_err(|error| {
            tracing::warn!(agent_id = id, %error, "agent update process failed");
            CommandFailed { exit_code: None }
        })?;
        if !exit.success() {
            return Err(CommandFailed {
                exit_code: exit.code(),
            });
        }

        #[cfg(any(test, feature = "fake-agent"))]
        if selected.kind == AgentKind::Fake {
            self.fake_updated.locked().insert(id.into());
        }
        let after = self
            .installed_version(id, &selected)
            .await
            .ok_or(StillOutdated)?;
        verified_status(before.as_ref(), &after, found.as_ref())
    }
}

fn update_command(fresh: &Installation, latest: Option<&Version>) -> Option<LaunchCommand> {
    let mut launch = fresh.action.as_ref()?.launch();
    if fresh.method == InstallMethod::Pnpm
        && let (Some(package), Some(latest)) = (fresh.package, latest)
        && latest.pre.is_empty()
        && latest.build.is_empty()
        && let Some(package_arg) = launch
            .args
            .iter_mut()
            .find(|arg| **arg == format!("{package}@latest"))
    {
        *package_arg = format!("{package}@{latest}");
    }
    Some(launch)
}

fn verified_status(
    before: Option<&Version>,
    after: &Version,
    latest: Option<&Version>,
) -> Result<AgentUpdateStatus, AgentUpdateFailure> {
    use AgentUpdateFailure::StillOutdated;
    if latest.is_some_and(|latest| after.cmp_precedence(latest).is_lt()) {
        return Err(StillOutdated);
    }
    if let Some(before) = before {
        match after.cmp_precedence(before) {
            std::cmp::Ordering::Less => Err(StillOutdated),
            std::cmp::Ordering::Equal => Ok(AgentUpdateStatus::Unchanged),
            std::cmp::Ordering::Greater => Ok(AgentUpdateStatus::Succeeded),
        }
    } else {
        Ok(AgentUpdateStatus::Succeeded)
    }
}

fn lock_error(error: std::io::Error) -> AgentUpdateFailure {
    tracing::warn!(%error, "agent update lock failed");
    AgentUpdateFailure::CommandFailed { exit_code: None }
}

fn sharing_installation(launcher: &Launcher, request: &Request) -> Vec<String> {
    launcher
        .maintenance_siblings(request.kind)
        .into_iter()
        .filter_map(|(sibling, command)| {
            let binary = Binary::find(&command)?;
            request
                .previous
                .binary
                .as_ref()?
                .shares_installation(&binary)
                .then_some(sibling)
        })
        .collect()
}

fn confirm_target(
    launcher: &Launcher,
    id: &str,
    selected: &Target,
    fresh: &Installation,
) -> Result<(), AgentUpdateFailure> {
    let confirmed = launcher
        .maintenance_target(id)
        .filter(|target| target.kind == selected.kind)
        .ok_or(AgentUpdateFailure::InstallationChanged)?;
    if confirmed.command.program != selected.command.program
        || confirmed.command.env != selected.command.env
        || confirmed.custom != selected.custom
        || Binary::find(&confirmed.command) != fresh.binary
    {
        return Err(AgentUpdateFailure::InstallationChanged);
    }
    Ok(())
}
