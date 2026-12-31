use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use nsh_core::prelude::*;
use s1_client_core::net::forward::Forwarding;
use s1_protocol::ops::{Empty, ForwardSubscribe, ForwardUnsubscribe};
use tokio::sync::Mutex;

use super::{BrowserMapping, BrowserPorts};
use crate::codes::FailureCode;
use crate::{background, live, rpc};

#[derive(Default)]
struct Routes {
    listeners: crate::topics::Keyed<String, BrowserPorts>,
    leases: HashMap<String, BTreeMap<u64, u16>>,
    active: HashMap<String, Active>,
}

struct Active {
    table: Arc<Mutex<Forwarding>>,
    advertised: Option<Vec<u16>>,
    request: Option<background::Running>,
}

impl Drop for Active {
    fn drop(&mut self) {
        if let Some(task) = self.request.take() {
            task.cancel();
        }
    }
}

thread_local! {
    static ROUTES: RefCell<Routes> = RefCell::default();
}

fn deliver(env: &String, result: Result<BTreeMap<u16, u16>, FailureCode>) {
    ROUTES.with_borrow(|routes| {
        routes.listeners.post(env, || match result {
            Ok(map) => BrowserPorts {
                mappings: map
                    .into_iter()
                    .map(|(remote, local)| BrowserMapping {
                        local: local.into(),
                        remote: remote.into(),
                    })
                    .collect(),
                error: None,
            },
            Err(error) => BrowserPorts {
                mappings: Vec::new(),
                error: Some(error),
            },
        });
    });
}

fn refresh(env: &String) {
    ROUTES.with_borrow_mut(|routes| {
        let Some(active) = routes.active.get_mut(env) else {
            return;
        };
        let Some(ports) = active.advertised.clone() else {
            return;
        };
        let Some(leases) = routes.leases.get(env) else {
            return;
        };
        let requested: BTreeSet<_> = leases.values().copied().collect();
        let table = active.table.clone();
        if let Some(task) = active.request.take() {
            task.cancel();
        }
        let env = env.clone();
        active.request = Some(background::run(async move {
            let mapped = live::remote::offload_abortable(async move {
                table.lock().await.sync(&requested, &ports).await
            })
            .await;
            let result = match mapped {
                Some(Ok(map)) => Ok(map),
                Some(Err(error)) => {
                    eprintln!("could not forward ports for {env}: {error}");
                    Err(FailureCode::BrowserFailed)
                }
                None => Err(FailureCode::Disconnected),
            };
            deliver(&env, result);
        }));
    });
}

pub(super) fn update(env: String, ports: Vec<u16>) {
    ROUTES.with_borrow_mut(|routes| {
        if let Some(active) = routes.active.get_mut(&env) {
            active.advertised = Some(ports);
        }
    });
    refresh(&env);
}

pub(super) fn resume(env: &str) {
    let env = env.to_owned();
    if !ROUTES.with_borrow(|routes| routes.listeners.has(&env)) {
        return;
    }
    let session = match rpc::session(&env) {
        Ok(live::Session::Network(session)) => session,
        Err(failure) => return deliver(&env, Err(failure.code)),
    };
    let table = Arc::new(Mutex::new(Forwarding::new(session.clone())));
    ROUTES.with_borrow_mut(|routes| {
        routes.active.insert(
            env.clone(),
            Active {
                table: table.clone(),
                advertised: None,
                request: None,
            },
        );
    });
    background::run(async move {
        if !current(&env, &table) {
            return;
        }
        if let Err(error) = session.request::<ForwardSubscribe>(&Empty {}).await
            && current(&env, &table)
        {
            deliver(&env, Err(error.code.into()));
        }
    });
}

fn current(env: &str, table: &Arc<Mutex<Forwarding>>) -> bool {
    ROUTES.with_borrow(|routes| {
        routes
            .active
            .get(env)
            .is_some_and(|active| Arc::ptr_eq(table, &active.table))
    })
}

pub(super) fn disconnect(env: &str) {
    if ROUTES.with_borrow_mut(|routes| routes.active.remove(env).is_some()) {
        deliver(&env.to_owned(), Err(FailureCode::Disconnected));
    }
}

pub(super) fn subscribe(env: String, port: u16, listener: Callback<BrowserPorts>) -> Stop {
    let (id, start) = ROUTES.with_borrow_mut(|routes| {
        let id = routes.listeners.add(env.clone(), listener);
        routes
            .leases
            .entry(env.clone())
            .or_default()
            .insert(id, port);
        (id, !routes.active.contains_key(&env))
    });
    if start {
        resume(&env);
    } else {
        refresh(&env);
    }
    Stop::new(move || {
        let last = ROUTES.with_borrow_mut(|routes| {
            routes.listeners.remove(&env, id);
            if let Some(leases) = routes.leases.get_mut(&env) {
                leases.remove(&id);
            }
            if routes.listeners.has(&env) {
                return false;
            }
            routes.leases.remove(&env);
            routes.active.remove(&env);
            true
        });
        if !last {
            return refresh(&env);
        }
        if let Some(session) = live::session(&env) {
            background::run(async move {
                if ROUTES.with_borrow(|routes| routes.listeners.has(&env)) {
                    return;
                }
                if let Err(error) = session.request::<ForwardUnsubscribe>(&Empty {}).await
                    && error.code != s1_protocol::ErrorCode::Disconnected
                {
                    eprintln!(
                        "could not unsubscribe from forwarded ports for {env}: {}",
                        error.code
                    );
                }
            });
        }
    })
}
