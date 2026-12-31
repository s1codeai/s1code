use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use super::{Account, Failure};

#[derive(Clone)]
pub(super) struct Grant {
    pub origin: String,
    pub code: String,
}

#[derive(Default)]
struct Request {
    ask: bool,
    grant: Option<(String, Grant)>,
}

static REQUESTS: Mutex<Option<HashMap<String, Request>>> = Mutex::new(None);

fn requests() -> MutexGuard<'static, Option<HashMap<String, Request>>> {
    REQUESTS.lock().unwrap_or_else(|error| error.into_inner())
}

pub(super) fn ask(id: &str, ask: bool) {
    let mut requests = requests();
    let request = requests
        .get_or_insert_default()
        .entry(id.to_owned())
        .or_default();
    request.ask |= ask;
}

pub(in crate::net::remote) fn asking(id: &str) -> bool {
    requests()
        .as_ref()
        .and_then(|requests| requests.get(id))
        .is_some_and(|request| request.ask)
}

pub(super) fn held(account: &Account, id: &str) -> Option<Grant> {
    let requests = requests();
    let (generation, grant) = requests.as_ref()?.get(id)?.grant.as_ref()?;
    (*generation == account.generation).then(|| grant.clone())
}

pub(super) fn settle(account: &Account, id: &str, grant: &Grant, failure: Option<Failure>) {
    let mut requests = requests();
    let known = requests.get_or_insert_default();
    let Some(failure) = failure else {
        known.remove(id);
        return;
    };
    let request = known.entry(id.to_owned()).or_default();
    match failure {
        Failure::ApprovalPending => {
            request.ask = false;
            request.grant = Some((account.generation.clone(), grant.clone()));
        }
        Failure::DeviceRemoved
        | Failure::RequestDenied
        | Failure::Authentication
        | Failure::Permission => request.grant = None,
        _unreached => (),
    }
}
