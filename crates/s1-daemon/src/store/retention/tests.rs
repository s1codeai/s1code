use s1_protocol::ids::ClientMsgId;
use s1_protocol::item::DelegationStatus;

use super::*;

fn chat(store: &Store, parent: Option<&ThreadSummary>, source: CreationSource) -> ThreadSummary {
    let project = match parent {
        Some(parent) => parent.project_id.clone(),
        None => {
            let root = format!("/{}", ThreadId::new());
            store
                .create_project(&root, "w", None, 1)
                .unwrap()
                .project_id
        }
    };
    let thread = NewThread {
        parent_thread_id: parent.map(|parent| parent.thread_id.clone()),
        creation_source: source,
        ..fixtures::new_thread(project)
    };
    store.create_thread(thread, 1).unwrap()
}

fn say(store: &Store, id: &ThreadId, text: &str, at: Timestamp) -> u64 {
    let turn = TurnId::new();
    store.start_turn(id, &turn, TurnTrigger::User, at).unwrap();
    let body = ItemBody::AgentMsg { text: text.into() };
    let mut item = Item::new(turn.clone(), ItemStatus::Running, body, at);
    let running = ThreadEvent::for_item(item.clone());
    store.append(id, &running, at).unwrap();
    item.status = ItemStatus::Completed;
    let seq = store.append(id, &ThreadEvent::for_item(item), at).unwrap();
    store
        .end_turn(&turn, StopReason::EndTurn, Usage::default(), at)
        .unwrap();
    seq
}

fn finish(store: &Store, id: &ThreadId, at: Timestamp) {
    let mut organization = store.thread(id).unwrap().organization;
    organization.mark_done(at);
    store
        .set_organization(id, &organization, UpdatedAt::Keep, at)
        .unwrap();
}

fn restore(store: &Store, id: &ThreadId) {
    let patch = ThreadUpdateParams {
        archived: Some(false),
        ..ThreadUpdateParams::new(id.clone())
    };
    store.update_thread(&patch, None, 90).unwrap();
}

fn prune(store: &Store) {
    for id in store.unpruned().unwrap() {
        while store.prune_events(&id).unwrap() {}
    }
}

fn events(store: &Store, id: &ThreadId) -> usize {
    store.events_after(id, 0, 1_000).unwrap().len()
}

#[test]
fn a_done_chat_is_archived_with_its_side_chats_once_it_has_been_quiet_long_enough() {
    let store = Store::open_in_memory().unwrap();
    let root = chat(&store, None, CreationSource::Web);
    let side = chat(&store, Some(&root), CreationSource::SideChat);
    let subagent = chat(&store, Some(&root), CreationSource::Mcp);
    let (id, child) = (&root.thread_id, &subagent.thread_id);
    say(&store, id, "hi", 5);
    assert!(store.done_since(100).unwrap().is_empty());
    finish(&store, id, 10);
    finish(&store, child, 10);
    assert!(store.done_since(9).unwrap().is_empty());
    assert_eq!(store.done_since(10).unwrap(), std::slice::from_ref(id));
    assert!(store.archive_done(id, 9, 50).unwrap().is_empty());

    say(&store, child, "still going", 40);
    assert!(store.archive_done(id, 30, 50).unwrap().is_empty());
    let touched = store.thread(id).unwrap().updated_at;
    let archived = store.archive_done(id, 40, 50).unwrap();
    let ids: Vec<_> = archived.iter().map(|thread| &thread.thread_id).collect();
    assert!(ids.contains(&id) && ids.contains(&&side.thread_id) && ids.len() == 2);
    assert!(archived.iter().all(|row| row.archived_at == Some(50)));
    assert_eq!(store.thread(id).unwrap().updated_at, touched);
    assert!(store.done_since(100).unwrap().is_empty());
}

#[test]
fn a_chat_that_came_back_or_waits_for_something_is_never_archived() {
    let store = Store::open_in_memory().unwrap();
    let root = chat(&store, None, CreationSource::Web);
    let id = &root.thread_id;
    finish(&store, id, 10);
    let message = NewMessage::text("one more thing".to_owned());
    store.enqueue(id, &ClientMsgId::new(), message, 20).unwrap();
    assert!(store.archive_done(id, 100, 200).unwrap().is_empty());
    finish(&store, id, 30);
    assert!(store.archive_done(id, 100, 200).unwrap().is_empty());
    assert!(!store.thread(id).unwrap().archived);
}

#[test]
fn slimming_drops_the_second_copy_and_keeps_the_conversation_and_live_updates() {
    let store = Store::open_in_memory().unwrap();
    let root = chat(&store, None, CreationSource::Web);
    let subagent = chat(&store, Some(&root), CreationSource::Mcp);
    let untouched = chat(&store, None, CreationSource::Web);
    let id = &root.thread_id;
    let mut last = 0;
    for at in 2..8 {
        last = say(&store, id, "answer", at);
        say(&store, &subagent.thread_id, "finding", at);
        say(&store, &untouched.thread_id, "answer", at);
    }
    finish(&store, id, 10);
    store.archive_done(id, 10, 20).unwrap();
    let before = store.snapshot(id, 100).unwrap();
    let elsewhere = events(&store, &untouched.thread_id);

    prune(&store);
    assert_eq!(events(&store, id), 0);
    assert_eq!(events(&store, &subagent.thread_id), 0);
    assert_eq!(events(&store, &untouched.thread_id), elsewhere);
    assert_eq!(store.snapshot(id, 100).unwrap(), before);
    assert!(store.unpruned().unwrap().is_empty());
    assert!(store.replay(id, last - 1, 100).unwrap().is_none());
    assert_eq!(store.replay(id, last, 100).unwrap(), Some(Vec::new()));

    restore(&store, id);
    let next = say(&store, id, "more", 95);
    assert_eq!(store.replay(id, last, 100).unwrap().unwrap().len(), 2);
    assert_eq!(store.replay(id, next - 1, 100).unwrap().unwrap().len(), 1);
    assert!(store.replay(id, last - 1, 100).unwrap().is_none());
    assert_eq!(store.snapshot(id, 100).unwrap().1.len(), before.1.len() + 1);
}

#[test]
fn an_archived_chat_is_deleted_with_everything_under_it_unless_it_came_back() {
    let store = Store::open_in_memory().unwrap();
    let root = chat(&store, None, CreationSource::Web);
    let subagent = chat(&store, Some(&root), CreationSource::Mcp);
    let nested = chat(&store, Some(&subagent), CreationSource::Provider);
    let neighbour = chat(&store, None, CreationSource::Web);
    let id = &root.thread_id;
    finish(&store, id, 10);
    store.archive_done(id, 10, 20).unwrap();
    assert!(store.archived_since(19).unwrap().is_empty());
    assert_eq!(store.archived_since(20).unwrap(), std::slice::from_ref(id));

    restore(&store, id);
    assert!(store.delete_archived(id, 100).unwrap().is_empty());
    assert!(store.thread(id).is_ok());

    finish(&store, id, 30);
    store.archive_done(id, 30, 40).unwrap();
    assert!(store.delete_archived(id, 39).unwrap().is_empty());
    let gone = store.delete_archived(id, 40).unwrap();
    assert_eq!(gone.len(), 3);
    for id in [id, &subagent.thread_id, &nested.thread_id] {
        assert!(store.thread(id).is_err());
    }
    assert_eq!(store.thread_ids().unwrap(), [neighbour.thread_id]);
}

fn fill(store: &Store, id: &ThreadId, rows: usize) {
    let text = "x".repeat(16 * 1024);
    for at in 0..rows {
        say(store, id, &text, at as i64);
    }
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().len()
}

fn settle_file(store: &Store) {
    store
        .conn
        .locked()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
}

#[test]
fn a_new_database_gives_freed_space_back_in_small_steps() {
    let home = tempfile::tempdir().unwrap();
    let path = Store::path(home.path());
    let store = Store::open(&path).unwrap();
    let root = chat(&store, None, CreationSource::Web);
    let kept = chat(&store, None, CreationSource::Web);
    fill(&store, &root.thread_id, 1_500);
    say(&store, &kept.thread_id, "kept", 1);
    settle_file(&store);
    let full = size(&path);
    assert_eq!(store.space().unwrap(), Space::Tight);

    store.delete_thread(&root.thread_id).unwrap();
    assert_eq!(store.space().unwrap(), Space::Shrinkable);
    while store.space().unwrap() == Space::Shrinkable {
        store.release_pages().unwrap();
    }
    settle_file(&store);
    assert!(size(&path) < full, "{} is not below {full}", size(&path));
    assert_eq!(store.snapshot(&kept.thread_id, 10).unwrap().1.len(), 1);
}

#[test]
fn rebuilding_an_older_database_shrinks_it_and_an_interrupted_one_loses_nothing() {
    let home = tempfile::tempdir().unwrap();
    let path = Store::path(home.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let old = Connection::open(&path).unwrap();
    old.execute_batch("PRAGMA auto_vacuum = NONE; CREATE TABLE marker(x); DROP TABLE marker;")
        .unwrap();
    drop(old);
    let store = Store::open(&path).unwrap();
    let mode = |store: &Store| -> i64 {
        let conn = store.conn.locked();
        conn.pragma_query_value(None, "auto_vacuum", |row| row.get(0))
            .unwrap()
    };
    assert_eq!(mode(&store), 0);
    let root = chat(&store, None, CreationSource::Web);
    let kept = chat(&store, None, CreationSource::Web);
    fill(&store, &root.thread_id, 600);
    fill(&store, &kept.thread_id, 600);
    let before = store.snapshot(&kept.thread_id, 50).unwrap();
    store.delete_thread(&root.thread_id).unwrap();
    settle_file(&store);
    let full = size(&path);

    let interrupted = store.rebuild(|| false);
    assert!(interrupted.is_err() || mode(&store) == schema::INCREMENTAL);
    assert_eq!(store.snapshot(&kept.thread_id, 50).unwrap(), before);

    store.rebuild(|| true).unwrap();
    assert_eq!(mode(&store), schema::INCREMENTAL);
    assert!(size(&path) < full * 3 / 4);
    assert_eq!(store.snapshot(&kept.thread_id, 50).unwrap(), before);
}

#[test]
fn a_subagent_chat_on_another_machine_is_wrapped_up_once_after_its_parent_is_archived() {
    let store = Store::open_in_memory().unwrap();
    let root = chat(&store, None, CreationSource::Web);
    let remote = RemoteChild {
        questions: Vec::new(),
        environment_id: "studio".into(),
        thread_id: ThreadId::new(),
        run_id: TurnId::new(),
        label: "Studio".into(),
        parent_archived: false,
    };
    for request in ["first", "again"] {
        let task = DelegatedTask {
            remote_child: Some(remote.clone()),
            client_request_id: Some(request.into()),
            status: DelegationStatus::Completed,
            completed_at: Some(5),
            ..fixtures::delegated_task(&root.thread_id)
        };
        store.insert_task(&task).unwrap();
    }
    assert!(store.archived_remote_work().unwrap().is_empty());
    finish(&store, &root.thread_id, 10);
    assert_eq!(
        store.archive_done(&root.thread_id, 20, 30).unwrap().len(),
        1
    );
    assert_eq!(store.archived_remote_work().unwrap().len(), 1);
    store.wrapped_up(&remote).unwrap();
    assert!(store.archived_remote_work().unwrap().is_empty());
}
