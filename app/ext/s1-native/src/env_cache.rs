use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use s1_client_core::env::EnvChange;
use s1_client_core::env_cache::encode;
use s1_client_core::net::remote::{self, Failure};

use crate::live::{self, remote::perform};
use crate::state::LOCAL;

const SETTLE: Duration = Duration::from_millis(500);
const INTERVAL: Duration = Duration::from_secs(10);

thread_local! {
    static CHANGED: RefCell<HashMap<String, bool>> = RefCell::default();
}

fn lists(change: &EnvChange) -> bool {
    change.projects
        || change.agents
        || change.settings
        || change.thread_list
        || !change.threads.is_empty()
        || !change.removed_threads.is_empty()
}

pub fn after_change(env_id: &str, change: &EnvChange) {
    if env_id == LOCAL || !lists(change) {
        return;
    }
    let waiting = CHANGED.with_borrow_mut(|changed| changed.insert(env_id.to_owned(), true));
    if waiting.is_none() {
        crate::background::run(keep(env_id.to_owned()));
    }
}

async fn keep(env_id: String) {
    pause(SETTLE).await;
    while CHANGED.with_borrow_mut(|changed| changed.insert(env_id.clone(), false)) == Some(true) {
        save(&env_id).await;
        pause(INTERVAL).await;
    }
    CHANGED.with_borrow_mut(|changed| changed.remove(&env_id));
}

async fn pause(time: Duration) {
    let waited: Result<(), Failure> = perform(async move {
        remote::pause(time).await;
        Ok(())
    })
    .await;
    if let Err(error) = waited {
        eprintln!("saving a machine's list could not wait: {error:?}");
    }
}

fn current(env_id: &str) -> Option<String> {
    let snapshot = live::with_live(env_id, |live| {
        (live.remote.is_some() && live.store.env().hydrated()).then(|| live.store.env().lasting())
    })
    .flatten()?;
    encode(env_id, snapshot)
}

#[cfg(not(target_arch = "wasm32"))]
async fn save(env_id: &str) {
    use s1_client_core::thread_cache::{environment_ticket, save_environment};
    let Some((ticket, text)) = environment_ticket(env_id).zip(current(env_id)) else {
        return;
    };
    let saved = perform(async move {
        tokio::task::spawn_blocking(move || save_environment(ticket, &text))
            .await
            .map_err(|_| Failure::Storage)
    })
    .await;
    if let Err(error) = saved {
        eprintln!("list of {env_id} could not be saved: {error:?}");
    }
}

#[cfg(target_arch = "wasm32")]
async fn save(env_id: &str) {
    if let Some(text) = current(env_id) {
        write(env_id, Some(text)).await;
    }
}

#[cfg(target_arch = "wasm32")]
async fn write(env_id: &str, text: Option<String>) {
    use crate::live::browser_host::{self, BrowserOperation};
    let Ok(value) = serde_json::to_string(&text) else {
        return;
    };
    let operation = BrowserOperation::WriteEnvironment;
    if let Err(error) = browser_host::call(operation, env_id.to_owned(), value, None).await {
        eprintln!("list of {env_id} could not be saved: {error:?}");
    }
}

#[cfg(target_arch = "wasm32")]
pub async fn forget(env_id: &str) {
    write(env_id, None).await;
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn forget(_env_id: &str) {}
