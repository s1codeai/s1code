use std::collections::HashMap;
use std::sync::{LazyLock, Weak};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use super::*;
use crate::net::remote::{Route, RouteNetwork, Saved, Status, journal};

#[derive(Default)]
pub(super) struct Slot {
    pub(super) tunnel: Weak<Tunnel>,
    pub(super) retained: bool,
    pub(super) login: Option<Arc<auth::Login>>,
    resolved: Option<auth::Resolved>,
}

impl Slot {
    pub(super) async fn resolve(&mut self, ssh: &Ssh, target: &Target) -> Result<(), Error> {
        let resolved = ssh.resolve(target).await?;
        if self.resolved.as_ref() != Some(&resolved) {
            *self = Self {
                resolved: Some(resolved),
                ..Self::default()
            };
        }
        Ok(())
    }
}

type Key = (String, Target);
type Slots = HashMap<Key, Arc<AsyncMutex<Slot>>>;

static SLOTS: LazyLock<Mutex<Slots>> = LazyLock::new(Mutex::default);

pub(super) async fn acquire(ssh: &Ssh, target: &Target) -> OwnedMutexGuard<Slot> {
    let slot = {
        let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        slots.retain(|_, slot| {
            Arc::strong_count(slot) > 1
                || slot
                    .try_lock()
                    .is_ok_and(|s| s.tunnel.strong_count() > 0 || (s.retained && s.login.is_some()))
        });
        slots
            .entry((ssh.launcher.clone(), target.clone()))
            .or_default()
            .clone()
    };
    slot.lock_owned().await
}

fn ssh_routes(routes: &[Route]) -> impl Iterator<Item = &str> {
    routes
        .iter()
        .filter(|route| route.network == RouteNetwork::Ssh && !route.learned)
        .map(|route| route.origin.as_str())
}

pub fn retiring(previous: &Status, next: Option<&Saved>) -> Vec<String> {
    if !previous.preferences.enabled
        || next.is_some_and(|saved| {
            saved.preferences.enabled && ssh_routes(&saved.routes).next().is_some()
        })
    {
        return Vec::new();
    }
    ssh_routes(&previous.routes).map(str::to_owned).collect()
}

pub async fn retire(id: &str, origins: Vec<String>) {
    for origin in origins {
        if let Err(error) = stop(&origin, id, false).await {
            journal::note(id, format_args!("ssh disconnect failed failure={error}"));
        }
    }
}

pub(super) async fn stop(origin: &str, expected: &str, quitting: bool) -> Result<(), Failure> {
    let target = origin.parse()?;
    let ssh = Ssh::client().await?;
    let mut slot = acquire(&ssh, &target).await;
    if !quitting
        && super::super::load_report()
            .await?
            .entries
            .iter()
            .any(|entry| {
                entry.id == expected
                    && entry.preferences.enabled
                    && ssh_routes(&entry.routes).next().is_some()
            })
    {
        return Ok(());
    }
    if let Some(tunnel) = slot.tunnel.upgrade() {
        if tunnel.environment != expected {
            return Ok(());
        }
        tunnel.close().await;
    }
    slot.resolve(&ssh, &target).await?;
    let ssh = Ssh {
        login: slot.login.take(),
        ..ssh
    };
    slot.tunnel = Weak::new();
    slot.retained = false;
    ssh.release(&target, expected).await?;
    Ok(())
}

pub async fn close_all() {
    let active = {
        let slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        slots
            .iter()
            .filter_map(|((_, target), slot)| {
                let slot = slot.try_lock().ok()?;
                let tunnel = slot.tunnel.upgrade()?;
                Some((target.to_string(), tunnel, slot.retained))
            })
            .collect::<Vec<_>>()
    };
    futures::future::join_all(
        active
            .into_iter()
            .map(|(origin, tunnel, retained)| async move {
                tunnel.close().await;
                if !retained {
                    return;
                }
                let id = tunnel.environment.clone();
                match tokio::time::timeout(Duration::from_secs(10), stop(&origin, &id, true)).await
                {
                    Ok(Ok(())) => (),
                    Ok(Err(error)) => {
                        journal::note(&id, format_args!("ssh close failed failure={error}"))
                    }
                    Err(_) => journal::note(&id, format_args!("ssh close timed out")),
                }
            }),
    )
    .await;
}
