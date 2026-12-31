use super::*;
use crate::view::item::{self, ItemView};
use s1_protocol::ids::ThreadId;
use std::cell::RefCell;
use std::collections::HashMap;
use tokio::sync::mpsc;

thread_local! {
    static NEXT:std::cell::Cell<u64>=const {std::cell::Cell::new(0)};
    static READERS:RefCell<HashMap<String,mpsc::Sender<()>>>=RefCell::new(HashMap::new());
}

#[derive(Clone, Default, JsObject)]
pub struct LinkedThreadView {
    pub key: String,
    pub title: String,
    pub label: String,
    pub status: Option<crate::codes::ThreadStatus>,
    pub items: Vec<ItemView>,
    pub earlier: bool,
    pub error: Option<PeerProblem>,
}

pub fn watch(
    source: &str,
    environment: String,
    thread: String,
    listener: Callback<LinkedThreadView>,
) -> Stop {
    let host = match machine(source) {
        Ok(host) => host,
        Err(error) => {
            listener.post(LinkedThreadView {
                error: Some(error.into()),
                ..Default::default()
            });
            return Stop::new(|| {});
        }
    };
    let (tx, rx) = mpsc::channel(1);
    let key = NEXT.with(|next| {
        let id = next.get() + 1;
        next.set(id);
        id.to_string()
    });
    READERS.with_borrow_mut(|readers| readers.insert(key.clone(), tx));
    let reader = key.clone();
    let owner = environment.clone();
    crate::background::run(async move {
        let result = peers::reading::watch(
            host.session,
            environment,
            ThreadId::from_raw(thread),
            rx,
            |page| {
                listener.post(LinkedThreadView {
                    key: reader.clone(),
                    title: page.title.clone(),
                    label: page.label.clone(),
                    status: Some(page.status.into()),
                    items: page
                        .timeline
                        .items()
                        .map(|shown| item::item(&owner, shown))
                        .collect(),
                    earlier: page.timeline.has_more_before,
                    error: None,
                });
            },
        )
        .await;
        if let Err(error) = result {
            listener.post(LinkedThreadView {
                key: reader.clone(),
                error: Some(error.into()),
                ..Default::default()
            });
        }
        READERS.with_borrow_mut(|readers| readers.remove(&reader));
    });
    Stop::new(move || {
        READERS.with_borrow_mut(|readers| readers.remove(&key));
    })
}

pub fn earlier(key: &str) -> bool {
    READERS.with_borrow(|readers| {
        readers
            .get(key)
            .is_some_and(|reader| reader.try_send(()).is_ok())
    })
}
