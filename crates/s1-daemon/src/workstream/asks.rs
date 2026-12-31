use s1_protocol::event::ThreadEvent;
use s1_protocol::ids::ThreadId;
use s1_protocol::model::now_ms;

use crate::rpc::hub::Hub;
use crate::store::{Store, StoreResult};

pub(crate) fn publish(
    hub: &Hub,
    project: &ThreadId,
    changes: impl IntoIterator<Item = (u64, ThreadEvent)>,
) {
    for (seq, event) in changes {
        hub.publish_thread(project, seq, &event);
    }
}

pub(crate) fn chat_changed(store: &Store, hub: &Hub, chat: &ThreadId) {
    let refresh = || -> StoreResult<()> {
        if let Some(project) = store.workstream_root(chat)? {
            let chats = std::slice::from_ref(chat);
            publish(
                hub,
                &project,
                store.refresh_asks(&project, chats, now_ms())?,
            );
        }
        Ok(())
    };
    if let Err(error) = refresh() {
        tracing::error!(thread = %chat, %error, "showing what a chat asks failed");
    }
}

pub(crate) fn read_again(store: &Store, hub: &Hub, thread: &ThreadId) -> StoreResult<()> {
    if let Some(project) = store.workstream_root(thread)? {
        let chats = store.project_chats(&project)?;
        publish(
            hub,
            &project,
            store.refresh_asks(&project, &chats, now_ms())?,
        );
    }
    Ok(())
}
