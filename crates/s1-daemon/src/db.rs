use rusqlite::Connection;

pub const SCHEMA_VERSION: i64 = 24;

const SCHEMA_V2: &str = "ALTER TABLE threads ADD COLUMN effort TEXT;";

const SCHEMA_V3: &str = r#"
DROP TABLE IF EXISTS delegations;
CREATE TABLE delegated_tasks (
    task_id               TEXT PRIMARY KEY,
    parent_thread_id      TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    parent_run_id         TEXT,
    child_thread_id       TEXT REFERENCES threads(thread_id) ON DELETE SET NULL,
    title                 TEXT NOT NULL,
    task                  TEXT NOT NULL,
    role                  TEXT,
    isolation             TEXT NOT NULL,
    mode                  TEXT NOT NULL,
    provider_instance_id  TEXT NOT NULL,
    model                 TEXT,
    options_json          TEXT NOT NULL,
    runtime_mode          TEXT NOT NULL,
    interaction_mode      TEXT NOT NULL,
    status                TEXT NOT NULL,
    completion_wake       TEXT NOT NULL,
    completion_delivery   TEXT,
    summary               TEXT,
    client_request_id     TEXT,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL,
    completed_at          INTEGER,
    UNIQUE (parent_thread_id, client_request_id)
);
CREATE INDEX delegated_tasks_child ON delegated_tasks(child_thread_id);
"#;

const SCHEMA_V4: &str = r#"
ALTER TABLE threads DROP COLUMN orchestration_enabled;
ALTER TABLE threads ADD COLUMN interaction_mode TEXT NOT NULL DEFAULT 'default';
"#;

const SCHEMA_V5: &str = r#"
ALTER TABLE thread_queue ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE thread_queue SET position = rowid;
ALTER TABLE turns ADD COLUMN fresh_context INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turns ADD COLUMN output_schema TEXT;
ALTER TABLE turns ADD COLUMN output_json TEXT;
ALTER TABLE turns ADD COLUMN output_submitted_at INTEGER;
CREATE TABLE mcp_receipts (
    command_id   TEXT PRIMARY KEY,
    result_json  TEXT NOT NULL,
    created_at   INTEGER NOT NULL
);
"#;

const SCHEMA_V6: &str = r#"
ALTER TABLE threads ADD COLUMN created_by TEXT NOT NULL DEFAULT 'user';
ALTER TABLE threads ADD COLUMN creation_source TEXT NOT NULL DEFAULT 'web';
UPDATE threads SET created_by = 'agent', creation_source = 'mcp' WHERE parent_thread_id IS NOT NULL;
ALTER TABLE threads ADD COLUMN pin_order_key TEXT;
ALTER TABLE threads ADD COLUMN settled_override TEXT;
ALTER TABLE threads ADD COLUMN settled_at INTEGER;
ALTER TABLE threads ADD COLUMN unsettled_at INTEGER;
ALTER TABLE threads ADD COLUMN snoozed_until INTEGER;
ALTER TABLE threads ADD COLUMN snoozed_at INTEGER;
ALTER TABLE threads ADD COLUMN last_snooze_wake_at INTEGER;
ALTER TABLE threads ADD COLUMN last_visited_at INTEGER;
CREATE TABLE context_transfers (
    transfer_id       TEXT PRIMARY KEY,
    kind              TEXT NOT NULL,
    source_thread_id  TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    target_thread_id  TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    source_run_id     TEXT,
    status            TEXT NOT NULL,
    error             TEXT,
    created_by        TEXT NOT NULL,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);
CREATE INDEX context_transfers_source ON context_transfers(source_thread_id);
CREATE INDEX context_transfers_target ON context_transfers(target_thread_id);
"#;

const SCHEMA_V1: &str = r#"
CREATE TABLE trusted_devices (
    device_id     TEXT PRIMARY KEY,
    device_name   TEXT NOT NULL,
    x25519_pub    BLOB NOT NULL,
    paired_at     INTEGER NOT NULL,
    last_seen_at  INTEGER NOT NULL,
    revoked_at    INTEGER
);

CREATE TABLE projects (
    project_id        TEXT PRIMARY KEY,
    name              TEXT NOT NULL,
    workspace_root    TEXT NOT NULL UNIQUE,
    default_agent_id  TEXT,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);

CREATE TABLE threads (
    thread_id              TEXT PRIMARY KEY,
    project_id             TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
    parent_thread_id       TEXT REFERENCES threads(thread_id) ON DELETE SET NULL,
    title                  TEXT NOT NULL,
    agent_id               TEXT NOT NULL,
    model_id               TEXT,
    permission_mode        TEXT NOT NULL,
    orchestration_enabled  INTEGER NOT NULL DEFAULT 0,
    agent_session_id       TEXT,
    status                 TEXT NOT NULL,
    worktree_path          TEXT,
    branch                 TEXT,
    last_seq               INTEGER NOT NULL DEFAULT 0,
    archived_at            INTEGER,
    created_at             INTEGER NOT NULL,
    updated_at             INTEGER NOT NULL
);

CREATE TABLE thread_events (
    thread_id     TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    seq           INTEGER NOT NULL,
    event_type    TEXT NOT NULL,
    item_id       TEXT,
    payload_json  TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    PRIMARY KEY (thread_id, seq)
);

CREATE TABLE thread_items (
    thread_id     TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    item_id       TEXT NOT NULL,
    turn_id       TEXT NOT NULL,
    kind          TEXT NOT NULL,
    payload_json  TEXT NOT NULL,
    first_seq     INTEGER NOT NULL,
    last_seq      INTEGER NOT NULL,
    PRIMARY KEY (thread_id, item_id)
);

CREATE TABLE turns (
    turn_id        TEXT PRIMARY KEY,
    thread_id      TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    trigger        TEXT NOT NULL,
    stop_reason    TEXT,
    input_tokens   INTEGER,
    output_tokens  INTEGER,
    started_at     INTEGER NOT NULL,
    ended_at       INTEGER
);

CREATE TABLE thread_queue (
    queue_id       TEXT PRIMARY KEY,
    thread_id      TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    kind           TEXT NOT NULL,
    client_msg_id  TEXT,
    payload_json   TEXT NOT NULL,
    created_at     INTEGER NOT NULL,
    UNIQUE (thread_id, client_msg_id)
);

CREATE TABLE delegations (
    task_id           TEXT PRIMARY KEY,
    parent_thread_id  TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    child_thread_id   TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    agent_id          TEXT NOT NULL,
    prompt            TEXT NOT NULL,
    access            TEXT NOT NULL,
    isolation         TEXT NOT NULL,
    depth             INTEGER NOT NULL,
    permission_mode   TEXT NOT NULL,
    status            TEXT NOT NULL,
    final_summary     TEXT,
    artifact_path     TEXT,
    created_at        INTEGER NOT NULL,
    completed_at      INTEGER
);

CREATE TABLE pending_permissions (
    request_id    TEXT PRIMARY KEY,
    thread_id     TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
    tool_key      TEXT,
    kind          TEXT NOT NULL,
    scope_key     TEXT,
    detail_json   TEXT NOT NULL,
    status        TEXT NOT NULL,
    resolved_by   TEXT,
    created_at    INTEGER NOT NULL,
    resolved_at   INTEGER
);

CREATE INDEX idx_threads_parent ON threads(parent_thread_id);
CREATE INDEX idx_events_item ON thread_events(thread_id, item_id);
CREATE INDEX idx_items_order ON thread_items(thread_id, first_seq);
CREATE INDEX idx_pending_status ON pending_permissions(status);
CREATE INDEX idx_queue_order ON thread_queue(thread_id, created_at);
"#;

pub fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

pub fn migrate(conn: &mut Connection) -> rusqlite::Result<i64> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA_V1)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
    }
    if version < 2 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA_V2)?;
        tx.pragma_update(None, "user_version", 2)?;
        tx.commit()?;
    }
    let main_v3 = version == 3 && !conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'delegated_tasks')",
        [],
        |row| row.get::<_, bool>(0),
    )?;
    if version < 3 || main_v3 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA_V3)?;
        tx.pragma_update(None, "user_version", 3)?;
        tx.commit()?;
    }
    if version < 4 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA_V4)?;
        tx.pragma_update(None, "user_version", 4)?;
        tx.commit()?;
    }
    if version < 5 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA_V5)?;
        tx.pragma_update(None, "user_version", 5)?;
        tx.commit()?;
    }
    if version < 6 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA_V6)?;
        tx.pragma_update(None, "user_version", 6)?;
        tx.commit()?;
    }
    if version < 7 {
        let tx = conn.transaction()?;
        for (table, column) in [
            ("threads", "pinned_at"),
            ("turns", "context_tokens"),
            ("turns", "context_window"),
        ] {
            let present: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
                [table, column],
                |r| r.get(0),
            )?;
            if !present {
                tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} INTEGER"))?;
            }
        }
        tx.pragma_update(None, "user_version", 7)?;
        tx.commit()?;
    }
    if version < 8 {
        let tx = conn.transaction()?;
        tx.execute_batch("ALTER TABLE threads ADD COLUMN git_status TEXT;")?;
        tx.pragma_update(None, "user_version", 8)?;
        tx.commit()?;
    }
    if version < 9 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN context_agent_id TEXT;
             UPDATE threads SET context_agent_id = agent_id
             WHERE agent_session_id IS NOT NULL OR EXISTS
               (SELECT 1 FROM thread_items WHERE thread_items.thread_id = threads.thread_id AND kind = 'user_msg');",
        )?;
        tx.pragma_update(None, "user_version", 9)?;
        tx.commit()?;
    }
    if version < 10 {
        let tx = conn.transaction()?;
        tx.execute_batch("ALTER TABLE threads ADD COLUMN context_report TEXT;")?;
        tx.pragma_update(None, "user_version", 10)?;
        tx.commit()?;
    }
    if version < 11 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'workspace';",
        )?;
        tx.pragma_update(None, "user_version", 11)?;
        tx.commit()?;
    }
    if version < 12 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE checkpoints (
                thread_id   TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
                ordinal     INTEGER NOT NULL,
                turn_id     TEXT,
                status      TEXT NOT NULL,
                files_json  TEXT NOT NULL DEFAULT '[]',
                captured_at INTEGER NOT NULL,
                PRIMARY KEY (thread_id, ordinal)
            );
             CREATE TABLE checkpoint_cleanups (
                thread_id      TEXT PRIMARY KEY,
                worktree_path  TEXT,
                workspace_root TEXT NOT NULL
            );
             ALTER TABLE turns ADD COLUMN agent_id TEXT;
             ALTER TABLE turns ADD COLUMN native_turn_id TEXT;
             ALTER TABLE turns ADD COLUMN rolled_back_at INTEGER;
             ALTER TABLE threads ADD COLUMN resume_at TEXT;",
        )?;
        tx.pragma_update(None, "user_version", 12)?;
        tx.commit()?;
    }
    if version < 13 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN name_worktree_branch INTEGER NOT NULL DEFAULT 0;",
        )?;
        tx.pragma_update(None, "user_version", 13)?;
        tx.commit()?;
    }
    if version < 14 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN worktree_removed INTEGER NOT NULL DEFAULT 0;
             CREATE TABLE deleted_worktrees (
                 path TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 thread_id TEXT NOT NULL,
                 title TEXT NOT NULL
             );
             CREATE TABLE worktree_cleanup_report (
                 id INTEGER PRIMARY KEY CHECK(id = 1),
                 payload TEXT NOT NULL
             );",
        )?;
        tx.pragma_update(None, "user_version", 14)?;
        tx.commit()?;
    }
    if version < 15 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE worktree_claims (
                path TEXT PRIMARY KEY,
                repository TEXT NOT NULL,
                branch TEXT NOT NULL,
                lock_reason TEXT NOT NULL,
                interrupted INTEGER NOT NULL DEFAULT 0
             );",
        )?;
        tx.pragma_update(None, "user_version", 15)?;
        tx.commit()?;
    }
    if version < 16 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE provisioned_worktrees (
                path TEXT PRIMARY KEY,
                identity TEXT NOT NULL
             );",
        )?;
        tx.pragma_update(None, "user_version", 16)?;
        tx.commit()?;
    }
    if version < 17 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN worktree_recovery TEXT;
             ALTER TABLE provisioned_worktrees ADD COLUMN base_oid TEXT;
             ALTER TABLE provisioned_worktrees ADD COLUMN published_ref TEXT;
             ALTER TABLE worktree_claims ADD COLUMN base_oid TEXT;
             ALTER TABLE worktree_claims ADD COLUMN branch_oid TEXT;
             ALTER TABLE worktree_claims ADD COLUMN rollback_failed INTEGER NOT NULL DEFAULT 0;",
        )?;
        tx.pragma_update(None, "user_version", 17)?;
        tx.commit()?;
    }
    if version < 18 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE worktree_automatic_report (
                id INTEGER PRIMARY KEY CHECK(id = 1),
                payload TEXT NOT NULL
             );",
        )?;
        tx.pragma_update(None, "user_version", 18)?;
        tx.commit()?;
    }
    if version < 19 {
        let tx = conn.transaction()?;
        tx.execute(
            "ALTER TABLE provisioned_worktrees ADD COLUMN removal_incomplete INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
        tx.pragma_update(None, "user_version", 19)?;
        tx.commit()?;
    }
    if version < 20 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN worktree_setup TEXT;
            ALTER TABLE threads ADD COLUMN worktree_strategy TEXT;
            ALTER TABLE worktree_claims ADD COLUMN rename_to TEXT;",
        )?;
        tx.pragma_update(None, "user_version", 20)?;
        tx.commit()?;
    }
    if version < 21 {
        let tx = conn.transaction()?;
        tx.execute_batch("ALTER TABLE turns ADD COLUMN stream_ms INTEGER;")?;
        tx.pragma_update(None, "user_version", 21)?;
        tx.commit()?;
    }
    if version < 22 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE turns ADD COLUMN model_id TEXT;
             ALTER TABLE turns ADD COLUMN cache_read_tokens INTEGER;
             ALTER TABLE turns ADD COLUMN cache_write_tokens INTEGER;
             ALTER TABLE turns ADD COLUMN cache_write_1h_tokens INTEGER;
             ALTER TABLE turns ADD COLUMN cost_nanos INTEGER;",
        )?;
        tx.pragma_update(None, "user_version", 22)?;
        tx.commit()?;
    }
    if version < 23 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "UPDATE turns SET cost_nanos = NULL WHERE cost_nanos IS NOT NULL;
             UPDATE turns AS t SET cost_nanos = json_extract(e.payload_json, '$.usage.reported_cost_nanos')
               FROM thread_events AS e WHERE e.event_type = 'turn_ended'
                 AND e.thread_id = t.thread_id AND json_extract(e.payload_json, '$.turn_id') = t.turn_id
                 AND json_type(e.payload_json, '$.usage.reported_cost_nanos') = 'integer';",
        )?;
        tx.pragma_update(None, "user_version", 23)?;
        tx.commit()?;
    }
    if version < 24 {
        let tx = conn.transaction()?;
        tx.execute_batch("ALTER TABLE threads ADD COLUMN service_tier TEXT;")?;
        tx.pragma_update(None, "user_version", 24)?;
        tx.commit()?;
    }
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_checked_in_databases_to_latest() {
        for (version, fixture) in [
            (
                7,
                include_bytes!("../tests/fixtures/schema-v7.sqlite3").as_slice(),
            ),
            (
                8,
                include_bytes!("../tests/fixtures/schema-v8.sqlite3").as_slice(),
            ),
            (
                9,
                include_bytes!("../tests/fixtures/schema-v9.sqlite3").as_slice(),
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("fixture.sqlite3");
            std::fs::write(&path, fixture).unwrap();
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            let before: i64 = conn
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            assert_eq!(before, version);
            let columns = |conn: &Connection| {
                conn.query_row(
                    "SELECT type FROM pragma_table_info('threads') WHERE name = 'git_status'",
                    [],
                    |row| row.get::<_, String>(0),
                )
            };
            if version == 7 {
                assert!(matches!(
                    columns(&conn),
                    Err(rusqlite::Error::QueryReturnedNoRows)
                ));
                conn.execute(
                    "INSERT INTO threads
                     (thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at,agent_session_id)
                     VALUES ('fixture-thread','fixture-project','Git snapshot','fake','approval-required','completed',1,1,'old-session')",
                    [],
                ).unwrap();
            } else {
                assert_eq!(columns(&conn).unwrap(), "TEXT");
            }
            if version == 8 {
                conn.execute(
                    "UPDATE threads SET agent_session_id = 'old-session' WHERE thread_id = 'fixture-thread'",
                    [],
                ).unwrap();
            }
            assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
            assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
            assert_eq!(columns(&conn).unwrap(), "TEXT");
            let report: String = conn
                .query_row(
                    "SELECT type FROM pragma_table_info('threads') WHERE name = 'context_report'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(report, "TEXT");
            if version < 9 {
                let owner: String = conn
                    .query_row(
                        "SELECT context_agent_id FROM threads WHERE thread_id = 'fixture-thread'",
                        [],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(owner, "fake");
            }
            let integrity: String = conn
                .pragma_query_value(None, "integrity_check", |row| row.get(0))
                .unwrap();
            assert_eq!(integrity, "ok");
            let name: String = conn
                .query_row(
                    "SELECT name FROM projects WHERE project_id = 'fixture-project'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(name, "Migration fixture");
            drop(conn);
            let store = crate::store::Store::open(&path).unwrap();
            let thread = store
                .thread(&s1_protocol::ids::ThreadId::from_raw("fixture-thread"))
                .unwrap();
            assert_eq!(thread.title, "Git snapshot");
            assert_eq!(
                store
                    .project(&s1_protocol::ids::ProjectId::from_raw("fixture-project"))
                    .unwrap()
                    .kind,
                s1_protocol::model::ProjectKind::Workspace
            );
            assert_eq!(
                thread.git_status,
                (version >= 8).then(|| {
                    s1_protocol::model::GitStatus {
                        branch: Some("main".into()),
                        dirty_files: 1,
                        ..Default::default()
                    }
                })
            );
        }
    }

    #[test]
    fn v1_database_gains_effort_column() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        conn.execute("UPDATE threads SET effort = 'high'", [])
            .unwrap();
    }

    #[test]
    fn v2_database_gains_pin_and_context_columns() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(SCHEMA_V2).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        conn.execute("UPDATE threads SET pinned_at = 1", [])
            .unwrap();
        conn.execute(
            "UPDATE turns SET context_tokens = 1, context_window = 2",
            [],
        )
        .unwrap();
    }

    #[test]
    fn both_version_three_layouts_upgrade_without_losing_pins() {
        for schema in [
            SCHEMA_V3,
            "ALTER TABLE threads ADD COLUMN pinned_at INTEGER; ALTER TABLE turns ADD COLUMN context_tokens INTEGER; ALTER TABLE turns ADD COLUMN context_window INTEGER;",
        ] {
            let mut conn = Connection::open_in_memory().unwrap();
            conn.execute_batch(SCHEMA_V1).unwrap();
            conn.execute_batch(SCHEMA_V2).unwrap();
            conn.execute_batch(schema).unwrap();
            conn.execute_batch("INSERT INTO projects(project_id,name,workspace_root,created_at,updated_at) VALUES ('p','p','/p',1,1); INSERT INTO threads(thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at) VALUES('t','p','t','fake','auto','idle',1,1)").unwrap();
            let expected = if schema == SCHEMA_V3 {
                None
            } else {
                conn.execute("UPDATE threads SET pinned_at=42", []).unwrap();
                Some(42)
            };
            conn.pragma_update(None, "user_version", 3).unwrap();
            assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
            assert_eq!(
                conn.query_row("SELECT pinned_at FROM threads", [], |r| r
                    .get::<_, Option<i64>>(0))
                    .unwrap(),
                expected
            );
            conn.execute("UPDATE turns SET context_tokens=1,context_window=2", [])
                .unwrap();
            conn.execute("DELETE FROM delegated_tasks", []).unwrap();
        }
    }

    #[test]
    fn migration_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 18);
        let effort: i64 = conn
            .query_row(
                "SELECT count(*) FROM pragma_table_info('threads') WHERE name = 'effort'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(effort, 1);
        let fk: i64 = conn
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }
}
