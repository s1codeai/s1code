use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::{LazyLock, Weak};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use super::*;
use crate::net::remote::{Route, RouteNetwork, Saved, Status, journal};

#[derive(Default)]
pub(super) struct Slot {
    pub(super) tunnel: Weak<Tunnel>,
    pub(super) retained: Option<String>,
    pub(super) login: Option<Arc<auth::Login>>,
    pub(super) offer: Option<auth::Key>,
    pub(super) resolved: Option<auth::Resolved>,
    preferred_port: Option<u16>,
}

impl Slot {
    pub(super) async fn resolve(&mut self, ssh: &Ssh, target: &Target) -> Result<(), Error> {
        let resolved = ssh.resolve(target).await?;
        if self.resolved.as_ref() != Some(&resolved) {
            if let Some(previous) = self.tunnel.upgrade() {
                previous.close().await;
            }
            *self = Self {
                resolved: Some(resolved),
                ..Self::default()
            };
        }
        Ok(())
    }

    pub(super) async fn attach(
        &mut self,
        ssh: &Ssh,
        target: &Target,
        purpose: Purpose,
    ) -> Result<Attached, Error> {
        let attached = ssh
            .authorized(target, self, |cmd, target| async move {
                cmd.attach(&target, VERSION, purpose).await
            })
            .await;
        if let Some(key) = self.offer.take() {
            match &attached {
                Ok(done) if done.key_saved => ssh.keep_key(target, &key)?,
                Ok(_) | Err(_) => key.discard(),
            }
        }
        attached
    }

    pub(super) async fn forward(
        &mut self,
        ssh: &Ssh,
        target: &Target,
        remote: SocketAddr,
        environment: &str,
    ) -> Result<Arc<Tunnel>, Error> {
        let preferred = self.preferred_port;
        let (tunnel, local) = ssh
            .authorized(target, self, |cmd, target| async move {
                let port = free_port(preferred).await?;
                let tunnel = cmd.forward(&target, remote, environment, port).await?;
                Ok((Arc::new(tunnel), port))
            })
            .await?;
        self.preferred_port = Some(local);
        self.tunnel = Arc::downgrade(&tunnel);
        if self.retained.as_deref() != Some(environment) {
            self.retained = None;
        }
        Ok(tunnel)
    }

    pub(super) fn retain(&mut self, tunnel: &Tunnel) {
        self.retained = Some(tunnel.environment.clone());
        let temporary = tunnel
            .pending_login
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if self.login.is_none() {
            self.login = temporary;
        }
    }

    pub(super) async fn close(&mut self, expected: &str) {
        if self.retained.as_deref().is_some_and(|id| id != expected) {
            return;
        }
        if let Some(tunnel) = self.tunnel.upgrade() {
            if tunnel.environment != expected {
                return;
            }
            tunnel.close().await;
        }
        self.tunnel = Weak::new();
        self.preferred_port = None;
        self.retained = None;
    }

    pub(super) async fn leave(
        &mut self,
        ssh: &Ssh,
        target: &Target,
        expected: &str,
        farewell: Farewell,
    ) -> Result<(), Failure> {
        let key = auth::Key::existing(&ssh.keys, target);
        if farewell == Farewell::KeepRunning && key.is_none() {
            return Ok(());
        }
        let resolved = ssh.resolve(target).await?;
        if self
            .resolved
            .as_ref()
            .is_some_and(|original| original != &resolved)
        {
            return Err(Failure::IdentityMismatch);
        }
        let signed_in = Ssh {
            login: self.login.take(),
            ..ssh.clone()
        };
        let released = signed_in.release(target, expected, farewell).await?;
        journal::note(expected, format_args!("ssh release outcome={released:?}"));
        if let Some(key) = key {
            key.discard();
        }
        Ok(())
    }
}

pub(super) struct Lease(OwnedMutexGuard<Slot>);

impl Deref for Lease {
    type Target = Slot;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl DerefMut for Lease {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if self.retained.is_none() {
            self.login = None;
        }
    }
}

type Key = (String, Target);
type Slots = HashMap<Key, Arc<AsyncMutex<Slot>>>;

static SLOTS: LazyLock<Mutex<Slots>> = LazyLock::new(Mutex::default);

async fn lock(key: Key) -> Lease {
    let slot = {
        let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        let keep_idle = slots.len() < 64;
        slots.retain(|name, slot| {
            Arc::strong_count(slot) > 1
                || slot.try_lock().is_ok_and(|s| {
                    s.tunnel.strong_count() > 0
                        || s.retained.is_some()
                        || (s.preferred_port.is_some() && (keep_idle || name == &key))
                })
        });
        slots.entry(key).or_default().clone()
    };
    let mut lease = Lease(slot.lock_owned().await);
    if lease.login.is_none()
        && let Some(tunnel) = lease.tunnel.upgrade()
    {
        lease.login = tunnel
            .pending_login
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
    }
    lease
}

pub(super) async fn acquire(ssh: &Ssh, target: &Target) -> Lease {
    lock((ssh.launcher.clone(), target.clone())).await
}

pub(in crate::net::remote) async fn retain(tunnel: &Arc<Tunnel>) {
    let mut slot = lock(tunnel.key.clone()).await;
    if slot.tunnel.ptr_eq(&Arc::downgrade(tunnel)) {
        slot.retain(tunnel);
    }
}

fn ssh_routes(routes: &[Route]) -> impl Iterator<Item = &str> {
    routes
        .iter()
        .filter(|route| route.network == RouteNetwork::Ssh && !route.learned)
        .map(|route| route.origin.as_str())
}

pub fn retiring(previous: &Status, next: Option<&Saved>) -> Vec<String> {
    ssh_routes(&previous.routes)
        .filter(|origin| {
            !next.is_some_and(|saved| {
                saved.preferences.enabled && ssh_routes(&saved.routes).any(|url| url == *origin)
            })
        })
        .map(str::to_owned)
        .collect()
}

pub async fn retire(id: &str, origins: Vec<String>) -> Result<(), Failure> {
    let mut result = Ok(());
    for origin in origins {
        if let Err(error) = stop(&origin, id).await {
            journal::note(id, format_args!("ssh disconnect failed failure={error}"));
            result = Err(error);
        }
    }
    result
}

async fn stop(origin: &str, expected: &str) -> Result<(), Failure> {
    let target = origin.parse()?;
    let ssh = Ssh::client().await?;
    let mut slot = acquire(&ssh, &target).await;
    let report = super::super::load_report().await?;
    let saved = report.entries.iter().find(|entry| entry.id == expected);
    let known = saved.is_some_and(|entry| ssh_routes(&entry.routes).any(|url| url == origin));
    if known && saved.is_some_and(|entry| entry.preferences.enabled) {
        return Ok(());
    }
    slot.close(expected).await;
    if known {
        return Ok(());
    }
    let farewell = if saved.is_some() {
        Farewell::KeepRunning
    } else {
        Farewell::StopIfUnused
    };
    slot.leave(&ssh, &target, expected, farewell).await
}

async fn close(slot: Arc<AsyncMutex<Slot>>) {
    let mut slot = Lease(slot.lock_owned().await);
    if let Some(id) = slot.retained.clone() {
        slot.close(&id).await;
    } else if let Some(tunnel) = slot.tunnel.upgrade() {
        tunnel.close().await;
    }
}

pub async fn close_all() {
    let active: Vec<_> = SLOTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .cloned()
        .collect();
    let closing = futures::future::join_all(active.into_iter().map(close));
    if tokio::time::timeout(Duration::from_secs(5), closing)
        .await
        .is_err()
    {
        journal::note("ssh", format_args!("ssh close timed out"));
    }
}
