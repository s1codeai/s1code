use rusqlite::{Connection, Transaction};

#[cfg(any(unix, test))]
pub(super) const SCHEMA_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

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

pub(super) const INCREMENTAL: i64 = 2;

pub fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "auto_vacuum", INCREMENTAL)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

enum Step {
    Sql(&'static str),
    Run(fn(&Transaction) -> rusqlite::Result<()>),
}

const MIGRATIONS: &[(i64, Step)] = &[
    (1, Step::Sql(SCHEMA_V1)),
    (2, Step::Sql(SCHEMA_V2)),
    (3, Step::Sql(SCHEMA_V3)),
    (4, Step::Sql(SCHEMA_V4)),
    (5, Step::Sql(SCHEMA_V5)),
    (6, Step::Sql(SCHEMA_V6)),
    (7, Step::Run(add_turn_and_pin_columns)),
    (8, Step::Sql("ALTER TABLE threads ADD COLUMN git_status TEXT;")),
    (9, Step::Sql("ALTER TABLE threads ADD COLUMN context_agent_id TEXT;
             UPDATE threads SET context_agent_id = agent_id
             WHERE agent_session_id IS NOT NULL OR EXISTS
               (SELECT 1 FROM thread_items WHERE thread_items.thread_id = threads.thread_id AND kind = 'user_msg');")),
    (10, Step::Sql("ALTER TABLE threads ADD COLUMN context_report TEXT;")),
    (11, Step::Sql("ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'workspace';")),
    (12, Step::Sql("CREATE TABLE checkpoints (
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
             ALTER TABLE threads ADD COLUMN resume_at TEXT;")),
    (13, Step::Sql("ALTER TABLE threads ADD COLUMN name_worktree_branch INTEGER NOT NULL DEFAULT 0;")),
    (14, Step::Sql("ALTER TABLE threads ADD COLUMN worktree_removed INTEGER NOT NULL DEFAULT 0;
             CREATE TABLE deleted_worktrees (
                 path TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 thread_id TEXT NOT NULL,
                 title TEXT NOT NULL
             );
             CREATE TABLE worktree_cleanup_report (
                 id INTEGER PRIMARY KEY CHECK(id = 1),
                 payload TEXT NOT NULL
             );")),
    (15, Step::Sql("CREATE TABLE worktree_claims (
                path TEXT PRIMARY KEY,
                repository TEXT NOT NULL,
                branch TEXT NOT NULL,
                lock_reason TEXT NOT NULL,
                interrupted INTEGER NOT NULL DEFAULT 0
             );")),
    (16, Step::Sql("CREATE TABLE provisioned_worktrees (
                path TEXT PRIMARY KEY,
                identity TEXT NOT NULL
             );")),
    (17, Step::Sql("ALTER TABLE threads ADD COLUMN worktree_recovery TEXT;
             ALTER TABLE provisioned_worktrees ADD COLUMN base_oid TEXT;
             ALTER TABLE provisioned_worktrees ADD COLUMN published_ref TEXT;
             ALTER TABLE worktree_claims ADD COLUMN base_oid TEXT;
             ALTER TABLE worktree_claims ADD COLUMN branch_oid TEXT;
             ALTER TABLE worktree_claims ADD COLUMN rollback_failed INTEGER NOT NULL DEFAULT 0;")),
    (18, Step::Sql("CREATE TABLE worktree_automatic_report (
                id INTEGER PRIMARY KEY CHECK(id = 1),
                payload TEXT NOT NULL
             );")),
    (19, Step::Sql("ALTER TABLE provisioned_worktrees ADD COLUMN removal_incomplete INTEGER NOT NULL DEFAULT 0")),
    (20, Step::Sql("ALTER TABLE threads ADD COLUMN worktree_setup TEXT;
            ALTER TABLE threads ADD COLUMN worktree_strategy TEXT;
            ALTER TABLE worktree_claims ADD COLUMN rename_to TEXT;")),
    (21, Step::Sql("ALTER TABLE turns ADD COLUMN stream_ms INTEGER;")),
    (22, Step::Sql("ALTER TABLE turns ADD COLUMN model_id TEXT;
             ALTER TABLE turns ADD COLUMN cache_read_tokens INTEGER;
             ALTER TABLE turns ADD COLUMN cache_write_tokens INTEGER;
             ALTER TABLE turns ADD COLUMN cache_write_1h_tokens INTEGER;
             ALTER TABLE turns ADD COLUMN cost_nanos INTEGER;")),
    (23, Step::Sql("UPDATE turns SET cost_nanos = NULL WHERE cost_nanos IS NOT NULL;
             UPDATE turns AS t SET cost_nanos = json_extract(e.payload_json, '$.usage.reported_cost_nanos')
               FROM thread_events AS e WHERE e.event_type = 'turn_ended'
                 AND e.thread_id = t.thread_id AND json_extract(e.payload_json, '$.turn_id') = t.turn_id
                 AND json_type(e.payload_json, '$.usage.reported_cost_nanos') = 'integer';")),
    (24, Step::Sql("ALTER TABLE threads ADD COLUMN service_tier TEXT;")),
    (25, Step::Sql("ALTER TABLE threads ADD COLUMN local_checkout_branch TEXT;
             UPDATE threads SET local_checkout_branch = branch WHERE worktree_path IS NULL;")),
    (26, Step::Run(add_pull_request_columns)),
    (27, Step::Sql("ALTER TABLE projects ADD COLUMN worktree_sparse_patterns_path TEXT;")),
    (28, Step::Sql("ALTER TABLE threads ADD COLUMN issues TEXT;")),
    (29, Step::Sql("ALTER TABLE trusted_devices RENAME TO client_devices;
            ALTER TABLE client_devices DROP COLUMN x25519_pub;
            ALTER TABLE client_devices ADD COLUMN proof_key TEXT;
            CREATE UNIQUE INDEX client_proof_key ON client_devices(proof_key) WHERE revoked_at IS NULL;
            CREATE TABLE pairing_links (digest TEXT PRIMARY KEY, expires_at INTEGER NOT NULL);
            CREATE TABLE auth_sessions (id TEXT PRIMARY KEY, digest TEXT NOT NULL UNIQUE, device_id TEXT NOT NULL REFERENCES client_devices(device_id), expires_at INTEGER NOT NULL);
            CREATE TABLE ws_tickets (digest TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES auth_sessions(id) ON DELETE CASCADE, audience TEXT NOT NULL, expires_at INTEGER NOT NULL);
            CREATE TABLE dpop_proofs (proof_key TEXT NOT NULL, jti TEXT NOT NULL, expires_at INTEGER NOT NULL, PRIMARY KEY(proof_key,jti));")),
    (30, Step::Sql("ALTER TABLE pairing_links ADD COLUMN scopes TEXT;
                    ALTER TABLE auth_sessions ADD COLUMN scopes TEXT;")),
    (31, Step::Sql("UPDATE pairing_links SET scopes='orchestration:read orchestration:operate settings:write providers:manage environment:maintain diagnostics:read terminal:read terminal:operate source-control:write filesystem:read filesystem:write' WHERE scopes IS NULL;
        UPDATE auth_sessions SET scopes='orchestration:read orchestration:operate settings:write providers:manage environment:maintain diagnostics:read terminal:read terminal:operate source-control:write filesystem:read filesystem:write' WHERE scopes IS NULL;
        ALTER TABLE pairing_links ALTER COLUMN scopes SET NOT NULL;
        ALTER TABLE auth_sessions ALTER COLUMN scopes SET NOT NULL;
        ALTER TABLE pairing_links ADD COLUMN id TEXT;
        UPDATE pairing_links SET id=lower(hex(randomblob(16)));
        ALTER TABLE pairing_links ALTER COLUMN id SET NOT NULL;
        CREATE UNIQUE INDEX pairing_link_id ON pairing_links(id);
        ALTER TABLE pairing_links ADD COLUMN label TEXT;
        ALTER TABLE pairing_links ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
        UPDATE pairing_links SET created_at=expires_at-300000;
        ALTER TABLE pairing_links ADD COLUMN consumed_at INTEGER;
        ALTER TABLE pairing_links ADD COLUMN revoked_at INTEGER;
        ALTER TABLE auth_sessions ADD COLUMN issued_at INTEGER NOT NULL DEFAULT 0;
        UPDATE auth_sessions SET issued_at=(SELECT paired_at FROM client_devices WHERE device_id=auth_sessions.device_id);
        ALTER TABLE auth_sessions ADD COLUMN revoked_at INTEGER;")),
    (32, Step::Sql("ALTER TABLE auth_sessions ADD COLUMN client_label TEXT;
        ALTER TABLE auth_sessions ADD COLUMN last_seen_at INTEGER;
        UPDATE auth_sessions AS s SET (client_label,last_seen_at)=(SELECT device_name,last_seen_at FROM client_devices WHERE device_id=s.device_id);
        ALTER TABLE auth_sessions ALTER COLUMN client_label SET NOT NULL;
        ALTER TABLE auth_sessions ALTER COLUMN last_seen_at SET NOT NULL;")),
    (33, Step::Sql("ALTER TABLE pairing_links ADD COLUMN connect_key TEXT;
        ALTER TABLE pairing_links ADD COLUMN connect_approval INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE auth_sessions ADD COLUMN connect_key TEXT;
        CREATE TABLE connect_policy (singleton INTEGER PRIMARY KEY CHECK(singleton=1), required INTEGER NOT NULL);
        INSERT INTO connect_policy VALUES(1,0);
        CREATE TABLE connect_devices (key TEXT PRIMARY KEY, label TEXT, requested_at INTEGER NOT NULL, state TEXT NOT NULL CHECK(state IN ('pending','approved','denied')));
        CREATE TABLE connect_replays (marker TEXT PRIMARY KEY, expires_at INTEGER NOT NULL);")),
    (34, Step::Sql("ALTER TABLE threads ADD COLUMN background TEXT;")),
    (35, Step::Sql("CREATE TABLE background_losses (
        id INTEGER PRIMARY KEY, thread_id TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
        cause TEXT NOT NULL, work TEXT NOT NULL, delivered_turn_id TEXT);
        CREATE INDEX pending_background_losses ON background_losses(thread_id) WHERE delivered_turn_id IS NULL;")),
    (36, Step::Sql("ALTER TABLE background_losses ADD COLUMN session_id TEXT;
        ALTER TABLE background_losses ADD COLUMN restart_source TEXT;
        ALTER TABLE background_losses ADD COLUMN cut_short INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE turns ADD COLUMN restart_losses INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE turns ADD COLUMN stop_requested INTEGER NOT NULL DEFAULT 0;
        CREATE INDEX turns_by_thread ON turns(thread_id);
        CREATE INDEX restart_sources ON background_losses(thread_id) WHERE restart_source IS NOT NULL;")),
    (37, Step::Sql("ALTER TABLE threads ADD COLUMN title_renamed INTEGER NOT NULL DEFAULT 0;")),
    (38, Step::Sql("CREATE TABLE review_guides (
        host TEXT COLLATE NOCASE NOT NULL, repository TEXT COLLATE NOCASE NOT NULL,
        number INTEGER NOT NULL, head_sha TEXT NOT NULL, generated_at INTEGER NOT NULL,
        guide_json TEXT NOT NULL, PRIMARY KEY(host, repository, number, head_sha));")),
    (39, Step::Sql("ALTER TABLE threads ADD COLUMN latest_user_message_at INTEGER;
        WITH messages AS (
            SELECT thread_id, json_extract(payload_json, '$.created_at') AS sent_at
            FROM thread_items WHERE kind = 'user_msg'
              AND json_extract(payload_json, '$.delegated_from') IS NULL
              AND COALESCE(json_extract(payload_json, '$.client_msg_id'), '') NOT GLOB 's1-wake:*'
            UNION ALL
            SELECT thread_id, created_at FROM thread_queue
            WHERE json_extract(payload_json, '$.delegated_from') IS NULL
              AND COALESCE(client_msg_id, '') NOT GLOB 's1-wake:*'
        )
        UPDATE threads SET latest_user_message_at = latest.sent_at
        FROM (SELECT thread_id, max(sent_at) AS sent_at FROM messages GROUP BY thread_id) AS latest
        WHERE threads.thread_id = latest.thread_id;")),
    (40, Step::Sql("ALTER TABLE threads ADD COLUMN organization_revision INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE threads ADD COLUMN configuration_revision INTEGER NOT NULL DEFAULT 0;
        CREATE TRIGGER thread_organization AFTER UPDATE OF pinned_at,title ON threads
        WHEN OLD.pinned_at IS NOT NEW.pinned_at OR OLD.title IS NOT NEW.title
        BEGIN UPDATE threads SET organization_revision = organization_revision + 1 WHERE thread_id=NEW.thread_id; END;
        CREATE TRIGGER thread_configuration AFTER UPDATE OF agent_id,permission_mode,interaction_mode,model_id,effort,service_tier ON threads
        WHEN OLD.agent_id IS NOT NEW.agent_id OR OLD.permission_mode IS NOT NEW.permission_mode
        OR OLD.interaction_mode IS NOT NEW.interaction_mode OR OLD.model_id IS NOT NEW.model_id
        OR OLD.effort IS NOT NEW.effort OR OLD.service_tier IS NOT NEW.service_tier
        BEGIN UPDATE threads SET configuration_revision = configuration_revision + 1 WHERE thread_id=NEW.thread_id; END;
        CREATE TABLE launches(command_id TEXT PRIMARY KEY, digest BLOB NOT NULL, thread_id TEXT NOT NULL);
        CREATE TABLE dispatches(thread_id TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
            client_msg_id TEXT NOT NULL, digest BLOB NOT NULL, item_id TEXT NOT NULL UNIQUE,
            configuration INTEGER NOT NULL, PRIMARY KEY(thread_id,client_msg_id));")),
    (41, Step::Sql("ALTER TABLE dispatches ADD COLUMN session_id TEXT;")),
    (42, Step::Sql("CREATE TABLE attachment_uploads (
        attachment_id TEXT PRIMARY KEY, token TEXT UNIQUE,
        session_id TEXT NOT NULL REFERENCES auth_sessions(id) ON DELETE CASCADE,
        attachment TEXT NOT NULL, size_bytes INTEGER NOT NULL,
        expires_at INTEGER NOT NULL, stored_at INTEGER);
        CREATE INDEX attachment_uploads_by_session ON attachment_uploads(session_id);")),
    (43, Step::Run(identify_standard_access)),
    (44, Step::Sql("CREATE TABLE native_children (
        parent_thread_id TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
        agent_id TEXT NOT NULL, session_id TEXT NOT NULL, launch_key TEXT NOT NULL,
        child_thread_id TEXT NOT NULL UNIQUE REFERENCES threads(thread_id) ON DELETE CASCADE,
        PRIMARY KEY(parent_thread_id,agent_id,session_id,launch_key));")),
    (45, Step::Run(retire_screen_access)),
    (46, Step::Sql("CREATE TABLE viewed_images (
        thread_id TEXT NOT NULL, item_id TEXT NOT NULL, mime_type TEXT NOT NULL, data BLOB NOT NULL,
        PRIMARY KEY(thread_id, item_id),
        FOREIGN KEY(thread_id, item_id) REFERENCES thread_items(thread_id, item_id) ON DELETE CASCADE);")),
    (47, Step::Sql("ALTER TABLE projects ADD COLUMN tracked_folders TEXT NOT NULL DEFAULT '[]';")),
    (48, Step::Sql("ALTER TABLE turns ADD COLUMN stream_tokens INTEGER;")),
    (49, Step::Sql("ALTER TABLE threads ADD COLUMN cloud TEXT;")),
    (50, Step::Sql("ALTER TABLE pairing_links ADD COLUMN issuer_session TEXT REFERENCES auth_sessions(id) ON DELETE CASCADE;")),
    (51, Step::Sql("ALTER TABLE delegated_tasks ADD COLUMN remote_child TEXT;
        ALTER TABLE delegated_tasks ADD COLUMN remote_stop TEXT;
        CREATE INDEX delegated_remote_open ON delegated_tasks(task_id)
            WHERE remote_child IS NOT NULL AND completed_at IS NULL;")),
    (52, Step::Sql("ALTER TABLE threads ADD COLUMN handoff TEXT;
        ALTER TABLE threads ADD COLUMN handoff_key TEXT;
        CREATE INDEX handoff_active ON threads(thread_id) WHERE handoff IS NOT NULL;")),
    (53, Step::Sql("ALTER TABLE threads ADD COLUMN moved_branches TEXT;")),
    (54, Step::Run(reconcile_thread_origins)),
    (55, Step::Sql("ALTER TABLE auth_sessions ADD COLUMN peer_access TEXT;")),
    (56, Step::Sql("ALTER TABLE threads ADD COLUMN remote_parent TEXT;")),
    (57, Step::Run(rename_done_columns)),
    (58, Step::Sql("ALTER TABLE threads ADD COLUMN events_pruned_to INTEGER NOT NULL DEFAULT 0;")),
    (59, Step::Sql("CREATE TABLE workstreams (
        thread_id TEXT PRIMARY KEY REFERENCES threads(thread_id) ON DELETE CASCADE,
        icon TEXT, color TEXT, child_model TEXT, fallback_model TEXT, child_permission TEXT NOT NULL,
        child_limit INTEGER NOT NULL, paused INTEGER NOT NULL DEFAULT 0,
        auto_memory INTEGER NOT NULL DEFAULT 1, revision INTEGER NOT NULL DEFAULT 0,
        seen_at INTEGER NOT NULL DEFAULT 0, tidied_on TEXT);
        CREATE TABLE workstream_changes (
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        revision INTEGER NOT NULL, kind TEXT NOT NULL, path TEXT NOT NULL, text TEXT NOT NULL,
        before TEXT, after TEXT, author TEXT NOT NULL, source_thread_id TEXT,
        created_at INTEGER NOT NULL, PRIMARY KEY(workstream_id, revision));
        CREATE TABLE workstream_files (
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        path TEXT NOT NULL COLLATE NOCASE, author TEXT, source_thread_id TEXT,
        pinned INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(workstream_id, path));
        CREATE TABLE workstream_posts (
        post_id TEXT PRIMARY KEY,
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        thread_id TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
        kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT, files TEXT NOT NULL,
        pull_request TEXT, options TEXT NOT NULL, answered INTEGER NOT NULL DEFAULT 0,
        day TEXT NOT NULL, created_at INTEGER NOT NULL, at INTEGER NOT NULL);
        CREATE INDEX workstream_posts_by_time ON workstream_posts(workstream_id, at);
        CREATE INDEX workstream_posts_by_thread ON workstream_posts(thread_id, at);
        CREATE TABLE workstream_replies (
        reply_id INTEGER PRIMARY KEY AUTOINCREMENT,
        post_id TEXT NOT NULL REFERENCES workstream_posts(post_id) ON DELETE CASCADE,
        text TEXT NOT NULL, at INTEGER NOT NULL);
        CREATE INDEX workstream_replies_by_post ON workstream_replies(post_id);
        CREATE TABLE workstream_days (
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        day TEXT NOT NULL, summary TEXT NOT NULL, PRIMARY KEY(workstream_id, day));
        CREATE TABLE workstream_routines (
        routine_id TEXT PRIMARY KEY,
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        thread_id TEXT REFERENCES threads(thread_id) ON DELETE SET NULL,
        name TEXT NOT NULL, prompt TEXT NOT NULL, schedule TEXT NOT NULL,
        enabled INTEGER NOT NULL, quiet INTEGER NOT NULL, next_at INTEGER,
        created_at INTEGER NOT NULL);
        CREATE TABLE workstream_runs (
        run_id INTEGER PRIMARY KEY AUTOINCREMENT,
        routine_id TEXT NOT NULL REFERENCES workstream_routines(routine_id) ON DELETE CASCADE,
        item_id TEXT, status TEXT NOT NULL, summary TEXT, at INTEGER NOT NULL);
        CREATE TABLE workstream_fallbacks (
        thread_id TEXT PRIMARY KEY REFERENCES threads(thread_id) ON DELETE CASCADE,
        selection TEXT NOT NULL, until INTEGER);
        ALTER TABLE delegated_tasks ADD COLUMN after TEXT;
        ALTER TABLE delegated_tasks ADD COLUMN quiet_at INTEGER;")),
    (60, Step::Sql("ALTER TABLE workstream_posts ADD COLUMN context TEXT NOT NULL DEFAULT '{}';
        ALTER TABLE workstream_posts ADD COLUMN stepped INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE workstream_posts ADD COLUMN step_thread_id TEXT;
        ALTER TABLE workstream_posts ADD COLUMN vote TEXT;
        ALTER TABLE workstream_posts ADD COLUMN lesson TEXT;
        ALTER TABLE workstream_posts ADD COLUMN told INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE workstream_posts ADD COLUMN lesson_state TEXT;
        ALTER TABLE workstream_posts ADD COLUMN lesson_turn INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE workstreams ADD COLUMN summed_on TEXT;
        ALTER TABLE workstreams ADD COLUMN looked_around_at INTEGER;
        DROP TABLE workstream_days;
        CREATE TABLE workstream_watches (
        watch_id TEXT PRIMARY KEY,
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        kind TEXT NOT NULL, origin TEXT NOT NULL, enabled INTEGER NOT NULL,
        repository TEXT, place TEXT, waits TEXT NOT NULL DEFAULT '[]',
        since INTEGER NOT NULL, failing INTEGER NOT NULL DEFAULT 0, looked_at INTEGER,
        held_back INTEGER NOT NULL DEFAULT 0, blocked TEXT, created_at INTEGER NOT NULL);
        CREATE UNIQUE INDEX workstream_watches_once
        ON workstream_watches(workstream_id, kind, ifnull(repository, '') COLLATE NOCASE);")),
    (61, Step::Sql("CREATE TABLE connect_devices_before AS SELECT key,label,requested_at,state FROM connect_devices;
        DROP TABLE connect_devices;
        CREATE TABLE connect_devices (key TEXT PRIMARY KEY, label TEXT, requested_at INTEGER NOT NULL,
            state TEXT NOT NULL CHECK(state IN ('pending','approved','denied','removed','asking')));
        INSERT INTO connect_devices SELECT key,label,requested_at,state FROM connect_devices_before;
        DROP TABLE connect_devices_before;
        INSERT OR IGNORE INTO connect_devices SELECT d.proof_key,NULLIF(d.device_name,'S1 Connect'),d.paired_at,'approved' FROM client_devices d
            WHERE d.proof_key IS NOT NULL AND d.revoked_at IS NULL AND EXISTS (SELECT 1 FROM auth_sessions s
                WHERE s.device_id=d.device_id AND s.connect_key IS NOT NULL AND s.revoked_at IS NULL);
        ALTER TABLE connect_policy ADD COLUMN account TEXT;
        ALTER TABLE connect_policy ADD COLUMN sharing INTEGER;
        ALTER TABLE connect_policy ADD COLUMN agents TEXT NOT NULL DEFAULT 'ask';
        ALTER TABLE client_devices ADD COLUMN machine_id TEXT;
        ALTER TABLE client_devices ADD COLUMN scopes TEXT;
        ALTER TABLE auth_sessions ADD COLUMN machine_id TEXT;")),
    (62, Step::Sql("ALTER TABLE workstreams ADD COLUMN work_models TEXT NOT NULL DEFAULT '{}';
        ALTER TABLE delegated_tasks ADD COLUMN work TEXT;")),
    (63, Step::Sql("ALTER TABLE workstream_files ADD COLUMN file_id TEXT NOT NULL DEFAULT '';
        UPDATE workstream_files SET file_id = lower(hex(randomblob(8)));")),
    (64, Step::Sql("ALTER TABLE threads ADD COLUMN run_started_at INTEGER;
        ALTER TABLE threads ADD COLUMN replied_at INTEGER;
        WITH runs AS (
            SELECT thread_id, max(started_at) AS started, max(ended_at) AS ended
            FROM turns WHERE rolled_back_at IS NULL GROUP BY thread_id
        )
        UPDATE threads SET run_started_at = runs.started, replied_at = runs.ended
        FROM runs WHERE runs.thread_id = threads.thread_id;")),
    (65, Step::Sql("CREATE TABLE workstream_tasks (
        task_id TEXT PRIMARY KEY,
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        title TEXT NOT NULL, stage TEXT NOT NULL, body TEXT NOT NULL, said TEXT NOT NULL,
        mine TEXT NOT NULL, area TEXT NOT NULL, after TEXT NOT NULL, weight TEXT,
        reads INTEGER NOT NULL, place INTEGER NOT NULL, question TEXT, stuck TEXT, summary TEXT,
        written INTEGER NOT NULL, note_id TEXT, note_text TEXT, rounds INTEGER NOT NULL,
        created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
        CREATE INDEX workstream_tasks_by_stage ON workstream_tasks(workstream_id, stage, updated_at);
        CREATE TABLE workstream_task_runs (
        run_id INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id TEXT NOT NULL REFERENCES workstream_tasks(task_id) ON DELETE CASCADE,
        thread_id TEXT NOT NULL REFERENCES threads(thread_id) ON DELETE CASCADE,
        review INTEGER NOT NULL, nudged INTEGER NOT NULL DEFAULT 0,
        closed INTEGER NOT NULL DEFAULT 0, head TEXT, report TEXT NOT NULL,
        created_at INTEGER NOT NULL);
        CREATE INDEX workstream_task_runs_by_task ON workstream_task_runs(task_id);
        CREATE INDEX workstream_task_runs_by_thread ON workstream_task_runs(thread_id);
        CREATE TABLE workstream_task_log (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id TEXT NOT NULL REFERENCES workstream_tasks(task_id) ON DELETE CASCADE,
        kind TEXT NOT NULL, text TEXT, thread_id TEXT, author TEXT NOT NULL, at INTEGER NOT NULL);
        CREATE INDEX workstream_task_log_by_task ON workstream_task_log(task_id);")),
    (66, Step::Sql("ALTER TABLE workstream_tasks ADD COLUMN passed TEXT;
        ALTER TABLE workstreams ADD COLUMN went_on INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE workstreams ADD COLUMN goal TEXT;")),
    (67, Step::Sql("ALTER TABLE workstreams ADD COLUMN muted_topics TEXT NOT NULL DEFAULT '[]';
        UPDATE workstream_posts SET context = json_set(context, '$.topic',
            CASE watches.kind WHEN 'peer' THEN 'peers' ELSE 'tools' END)
        FROM workstream_watches watches
        WHERE watches.watch_id = json_extract(context, '$.source.watch_id')
          AND watches.kind IN ('peer', 'upstream');")),
    (68, Step::Sql("ALTER TABLE workstreams ADD COLUMN subjects TEXT;
        ALTER TABLE workstreams ADD COLUMN thought_of TEXT;
        ALTER TABLE workstreams ADD COLUMN tidied_memory TEXT;
        ALTER TABLE workstreams ADD COLUMN asked_on TEXT;
        ALTER TABLE workstreams ADD COLUMN asked INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE workstream_posts ADD COLUMN opened INTEGER NOT NULL DEFAULT 0;
        UPDATE workstream_posts SET pull_request =
            coalesce(json_extract(context, '$.card.url'), json_extract(context, '$.link.url'))
        WHERE kind = 'update' AND pull_request IS NULL
          AND coalesce(json_extract(context, '$.card.url'), json_extract(context, '$.link.url'))
            GLOB 'https://github.com/*/*/pull/[0-9]*';
        CREATE INDEX workstream_posts_by_pull ON workstream_posts(workstream_id)
        WHERE pull_request IS NOT NULL;
        ALTER TABLE workstream_watches ADD COLUMN address TEXT;
        ALTER TABLE workstream_watches ADD COLUMN topic TEXT;
        DROP INDEX workstream_watches_once;
        CREATE UNIQUE INDEX workstream_watches_once ON workstream_watches(
            workstream_id, kind, coalesce(repository, address, '') COLLATE NOCASE);
        CREATE TABLE workstream_read (
        workstream_id TEXT NOT NULL REFERENCES workstreams(thread_id) ON DELETE CASCADE,
        key TEXT NOT NULL, at INTEGER NOT NULL,
        PRIMARY KEY(workstream_id, key)) WITHOUT ROWID;")),
];

fn rename_done_columns(tx: &Transaction) -> rusqlite::Result<()> {
    for (old, new) in [
        ("settled_override", "done_mark"),
        ("settled_at", "done_at"),
        ("unsettled_at", "reopened_at"),
    ] {
        if has_column(tx, "threads", old)? {
            tx.execute_batch(&format!("ALTER TABLE threads RENAME COLUMN {old} TO {new}"))?;
        }
    }
    if has_column(tx, "threads", "done_mark")? {
        tx.execute_batch(
            "UPDATE threads SET done_mark = CASE done_mark WHEN 'settled' THEN 'done' ELSE 'open' END
             WHERE done_mark IS NOT NULL",
        )?;
    }
    Ok(())
}

fn reconcile_thread_origins(tx: &Transaction) -> rusqlite::Result<()> {
    for column in ["peer_session", "cloud"] {
        if !has_column(tx, "threads", column)? {
            tx.execute_batch(&format!("ALTER TABLE threads ADD COLUMN {column} TEXT"))?;
        }
    }
    Ok(())
}

fn retire_screen_access(tx: &Transaction) -> rusqlite::Result<()> {
    for table in ["auth_sessions", "pairing_links"] {
        let mut read = tx.prepare(&format!("SELECT id, scopes FROM {table}"))?;
        let rows = read.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, scopes) = row?;
            let remaining = scopes
                .split_ascii_whitespace()
                .filter(|scope| !matches!(*scope, "preview:read" | "preview:operate"))
                .collect::<Vec<_>>()
                .join(" ");
            if remaining.is_empty() {
                tx.execute(&format!("DELETE FROM {table} WHERE id=?1"), [id])?;
            } else if remaining != scopes {
                tx.execute(
                    &format!("UPDATE {table} SET scopes=?1 WHERE id=?2"),
                    (remaining, id),
                )?;
            }
        }
    }
    Ok(())
}

fn identify_standard_access(tx: &Transaction) -> rusqlite::Result<()> {
    const BEFORE_BROWSER: &str = "orchestration:read orchestration:operate settings:write providers:manage relay:read relay:write access:read access:write environment:maintain diagnostics:read terminal:read terminal:operate source-control:write filesystem:read filesystem:write";
    const WITH_BROWSER: &str = "orchestration:read orchestration:operate settings:write providers:manage relay:read relay:write access:read access:write environment:maintain diagnostics:read terminal:read terminal:operate preview:read preview:operate source-control:write filesystem:read filesystem:write";
    const FIRST_BROWSER_RELEASE_MS: i64 = 1_797_534_669_000;
    for (table, issued) in [
        ("pairing_links", "created_at"),
        ("auth_sessions", "issued_at"),
    ] {
        tx.execute_batch(&format!(
            "ALTER TABLE {table} ADD COLUMN standard_access INTEGER NOT NULL DEFAULT 0;"
        ))?;
        tx.execute(
            &format!(
                "UPDATE {table} SET standard_access=1 WHERE revoked_at IS NULL AND
                (scopes=?1 OR (scopes=?2 AND (connect_key IS NOT NULL OR {issued}<?3)))"
            ),
            (WITH_BROWSER, BEFORE_BROWSER, FIRST_BROWSER_RELEASE_MS),
        )?;
    }
    Ok(())
}

pub fn migrate(conn: &mut Connection) -> rusqlite::Result<i64> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let repair_v3 = version == 3 && !has_delegated_tasks(conn)?;
    for (target, step) in MIGRATIONS {
        if version < *target || (*target == 3 && repair_v3) {
            apply(conn, *target, step)?;
        }
    }
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
}

fn has_delegated_tasks(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'delegated_tasks')",
        [],
        |row| row.get::<_, bool>(0),
    )
}

fn apply(conn: &mut Connection, target: i64, step: &Step) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    match step {
        Step::Sql(sql) => tx.execute_batch(sql)?,
        Step::Run(run) => run(&tx)?,
    }
    tx.pragma_update(None, "user_version", target)?;
    tx.commit()
}

fn add_turn_and_pin_columns(tx: &Transaction) -> rusqlite::Result<()> {
    for (table, column) in [
        ("threads", "pinned_at"),
        ("turns", "context_tokens"),
        ("turns", "context_window"),
    ] {
        if !has_column(tx, table, column)? {
            tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} INTEGER"))?;
        }
    }
    Ok(())
}

fn has_column(tx: &Transaction, table: &str, column: &str) -> rusqlite::Result<bool> {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
        [table, column],
        |r| r.get(0),
    )
}

fn add_pull_request_columns(tx: &Transaction) -> rusqlite::Result<()> {
    if !has_column(tx, "threads", "local_checkout_branch")? {
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN local_checkout_branch TEXT;
            UPDATE threads SET local_checkout_branch = branch WHERE worktree_path IS NULL;",
        )?;
    }
    if !has_column(tx, "threads", "pull_requests")? {
        tx.execute_batch("ALTER TABLE threads ADD COLUMN pull_requests TEXT;")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_pairings_follow_the_host_without_reissuing_credentials() {
        use crate::store::Store;
        use s1_protocol::remote::{Grants, Scope};

        let mut conn = Connection::open_in_memory().unwrap();
        for (version, step) in MIGRATIONS.iter().take_while(|(v, _)| *v <= 42) {
            apply(&mut conn, *version, step).unwrap();
        }
        let previous = "orchestration:read orchestration:operate settings:write providers:manage relay:read relay:write access:read access:write environment:maintain diagnostics:read terminal:read terminal:operate source-control:write filesystem:read filesystem:write";
        let now = 1_797_551_000_000_i64;
        let expires = now + 60_000;
        conn.execute("INSERT INTO client_devices(device_id,device_name,paired_at,last_seen_at,proof_key) VALUES('laptop','MBP',1,1,'proof')", []).unwrap();
        let standard = Grants::standard();
        let read_only = Grants::read_only().encode();
        for (name, scopes, key, issued) in [
            ("direct", previous, None, 1),
            ("connect", previous, Some("proof"), now),
            ("limited", "orchestration:read settings:write", None, 1),
            ("observer", "orchestration:read preview:read", None, now),
            ("readonly", read_only.as_str(), Some("proof"), now),
            ("restricted", previous, None, now),
            ("revoked", previous, Some("proof"), 1),
        ] {
            conn.execute("INSERT INTO auth_sessions(id,digest,device_id,client_label,expires_at,issued_at,last_seen_at,scopes,connect_key)
                VALUES(?1,?1,'laptop',?1,?4,?5,?5,?2,?3)", (name,scopes,key,expires,issued)).unwrap();
            conn.execute(
                "INSERT INTO pairing_links(id,digest,created_at,expires_at,scopes,connect_key)
                VALUES(?1,?1,?5,?4,?2,?3)",
                (name, scopes, key, expires, issued),
            )
            .unwrap();
        }
        conn.execute_batch(
            "UPDATE auth_sessions SET revoked_at=1 WHERE id='revoked';
            UPDATE pairing_links SET revoked_at=1 WHERE id='revoked';",
        )
        .unwrap();
        let store = Store::from_connection(conn).unwrap();
        let view = store
            .access_snapshot(None, &standard, now, &|_| false)
            .unwrap();
        let proof = |jti: String| crate::remote::Proof {
            key: "proof".into(),
            jti,
            expires,
        };
        assert!(!view.links.iter().any(|link| link.id == "revoked"));
        assert!(
            store
                .ticket(
                    "revoked",
                    "no",
                    Some(&proof("no".into())),
                    now,
                    expires,
                    false
                )
                .is_err()
        );
        for name in [
            "connect",
            "direct",
            "limited",
            "observer",
            "readonly",
            "restricted",
        ] {
            let session = view
                .clients
                .iter()
                .find(|client| client.id == name)
                .unwrap();
            let link = view.links.iter().find(|link| link.id == name);
            assert_eq!(link.is_none(), matches!(name, "connect" | "readonly"));
            assert!(link.is_none_or(|link| session.scopes == link.scopes));
            if name == "observer" {
                assert_eq!(session.scopes, [Scope::Read]);
            }
            let expected = matches!(name, "connect" | "direct");
            assert_eq!(
                session.scopes.contains(&Scope::PreviewForward),
                expected,
                "{name}"
            );
            assert!(!session.scopes.contains(&Scope::RelayConfigure));
            store
                .ticket(
                    name,
                    name,
                    Some(&proof(format!("ticket-{name}"))),
                    now,
                    expires,
                    false,
                )
                .unwrap();
            let admitted = store
                .admit(name, Some(&proof(format!("socket-{name}"))), now, false)
                .unwrap();
            assert_eq!(admitted.grants.scopes(), session.scopes);
            assert_eq!(admitted.grants == standard, expected);
        }
        assert_eq!(
            store
                .renew("direct", &proof("renew".into()), None, None, now, expires)
                .unwrap(),
            standard
        );
    }

    #[test]
    fn migration_recovers_user_sends_including_queued_follow_ups() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(r#"
            INSERT INTO projects(project_id,name,workspace_root,created_at,updated_at) VALUES ('p','p','/p',1,1);
            INSERT INTO threads(thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at)
            VALUES ('a','p','a','fake','auto','idle',1,10), ('b','p','b','fake','auto','idle',1,11);
            INSERT INTO thread_items VALUES
                ('a','1','t','user_msg','{"created_at":2}',1,1),
                ('a','2','t','user_msg','{"created_at":3,"delegated_from":{}}',2,2),
                ('a','3','t','user_msg','{"created_at":4,"client_msg_id":"s1-wake:task"}',3,3),
                ('a','4','t','agent_msg','{"created_at":5}',4,4);
            INSERT INTO thread_queue VALUES ('q','b','follow_up','cm_1','{}',6),
                                            ('r','b','user_msg','s1-wake:pr','{}',7);
            PRAGMA user_version = 1;
        "#).unwrap();
        migrate(&mut conn).unwrap();
        let latest = |id: &str| {
            conn.query_row(
                "SELECT latest_user_message_at FROM threads WHERE thread_id = ?1",
                [id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(latest("a"), 2);
        assert_eq!(latest("b"), 6);
    }

    #[test]
    fn finished_chats_stay_done_after_the_columns_are_renamed() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (target, step) in MIGRATIONS.iter().filter(|(target, _)| *target < 57) {
            apply(&mut conn, *target, step).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO projects(project_id,name,workspace_root,created_at,updated_at) VALUES ('p','p','/p',1,1);
             INSERT INTO threads(thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at,
                                 settled_override,settled_at,unsettled_at)
             VALUES ('done','p','','fake','auto','idle',1,1,'settled',7,NULL),
                    ('back','p','','fake','auto','idle',1,1,'active',NULL,8),
                    ('open','p','','fake','auto','idle',1,1,NULL,NULL,NULL);",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let row = |id: &str| {
            conn.query_row(
                "SELECT done_mark, done_at, reopened_at FROM threads WHERE thread_id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                },
            )
            .unwrap()
        };
        assert_eq!(row("done"), (Some("done".into()), Some(7), None));
        assert_eq!(row("back"), (Some("open".into()), None, Some(8)));
        assert_eq!(row("open"), (None, None, None));
    }

    #[test]
    fn every_file_of_a_project_gets_an_id_of_its_own() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (target, step) in MIGRATIONS.iter().filter(|(target, _)| *target < 63) {
            apply(&mut conn, *target, step).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO projects(project_id,name,workspace_root,created_at,updated_at) VALUES ('p','p','/p',1,1);
             INSERT INTO threads(thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at)
             VALUES ('lead','p','','fake','auto','idle',1,1);
             INSERT INTO workstreams(thread_id,child_permission,child_limit) VALUES ('lead','auto',4);
             INSERT INTO workstream_files(workstream_id,path,pinned) VALUES ('lead','a.html',1), ('lead','b.html',0);",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let (ids, pinned): (i64, i64) = conn
            .query_row(
                "SELECT count(DISTINCT file_id), sum(pinned) FROM workstream_files WHERE length(file_id) = 16",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((ids, pinned), (2, 1));
    }

    #[test]
    fn earlier_runs_give_a_chat_its_times() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (target, step) in MIGRATIONS.iter().filter(|(target, _)| *target < 64) {
            apply(&mut conn, *target, step).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO projects(project_id,name,workspace_root,created_at,updated_at) VALUES ('p','p','/p',1,1);
             INSERT INTO threads(thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at)
             VALUES ('ran','p','','fake','auto','running',1,1), ('new','p','','fake','auto','idle',1,1);
             INSERT INTO turns(turn_id,thread_id,trigger,started_at,ended_at)
             VALUES ('a','ran','user',2,5), ('b','ran','user',7,NULL);
             INSERT INTO turns(turn_id,thread_id,trigger,started_at,ended_at,rolled_back_at)
             VALUES ('c','ran','user',8,9,10);",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let times = |id: &str| -> (Option<i64>, Option<i64>) {
            conn.query_row(
                "SELECT run_started_at, replied_at FROM threads WHERE thread_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(times("ran"), (Some(7), Some(5)));
        assert_eq!(times("new"), (None, None));
    }

    #[test]
    fn earlier_news_belongs_to_the_topic_of_its_source() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (target, step) in MIGRATIONS.iter().filter(|(target, _)| *target < 67) {
            apply(&mut conn, *target, step).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO projects(project_id,name,workspace_root,created_at,updated_at) VALUES ('p','p','/p',1,1);
             INSERT INTO threads(thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at)
             VALUES ('t','p','','fake','auto','idle',1,1);
             INSERT INTO workstreams(thread_id,child_permission,child_limit) VALUES ('t','auto',4);
             INSERT INTO workstream_watches(watch_id,workstream_id,kind,origin,enabled,repository,since,created_at)
             VALUES ('peer','t','peer','found',1,'a/b',1,1), ('up','t','upstream','project',1,NULL,1,1), ('own','t','repository','project',1,'e/f',1,1);
             INSERT INTO workstream_posts(post_id,workstream_id,thread_id,kind,title,files,options,day,created_at,at,context)
             VALUES ('a','t','t','update','A','[]','[]','2026-12-30',1,1,'{\"source\":{\"watch_id\":\"peer\",\"name\":\"a/b\"}}'),
                    ('b','t','t','update','B','[]','[]','2026-12-30',2,2,'{\"source\":{\"watch_id\":\"up\",\"name\":\"c/d\"}}'),
                    ('c','t','t','update','C','[]','[]','2026-12-30',3,3,'{\"source\":{\"watch_id\":\"own\",\"name\":\"e/f\"}}'),
                    ('d','t','t','update','D','[]','[]','2026-12-30',4,4,'{}');",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let topic = |id: &str| -> Option<String> {
            conn.query_row(
                "SELECT json_extract(context, '$.topic') FROM workstream_posts WHERE post_id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(topic("a").as_deref(), Some("peers"));
        assert_eq!(topic("b").as_deref(), Some("tools"));
        assert_eq!((topic("c"), topic("d")), (None, None));
    }

    #[test]
    fn earlier_posts_that_show_a_pull_request_are_about_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (target, step) in MIGRATIONS.iter().filter(|(target, _)| *target < 68) {
            apply(&mut conn, *target, step).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO projects(project_id,name,workspace_root,created_at,updated_at) VALUES ('p','p','/p',1,1);
             INSERT INTO threads(thread_id,project_id,title,agent_id,permission_mode,status,created_at,updated_at)
             VALUES ('t','p','','fake','auto','idle',1,1);
             INSERT INTO workstreams(thread_id,child_permission,child_limit) VALUES ('t','auto',4);
             INSERT INTO workstream_posts(post_id,workstream_id,thread_id,kind,title,pull_request,files,options,day,created_at,at,context)
             VALUES ('link','t','t','update','A',NULL,'[]','[]','2026-12-30',1,1,'{\"link\":{\"url\":\"https://github.com/a/b/pull/7\",\"title\":\"x\"}}'),
                    ('card','t','t','update','B',NULL,'[]','[]','2026-12-30',2,2,'{\"card\":{\"type\":\"page\",\"url\":\"https://github.com/a/b/pull/8\",\"title\":\"x\"}}'),
                    ('issue','t','t','update','C',NULL,'[]','[]','2026-12-30',3,3,'{\"link\":{\"url\":\"https://github.com/a/b/issues/9\",\"title\":\"x\"}}'),
                    ('idea','t','t','idea','D',NULL,'[]','[]','2026-12-30',4,4,'{\"link\":{\"url\":\"https://github.com/a/b/pull/7\",\"title\":\"x\"}}'),
                    ('own','t','t','update','E','https://github.com/a/b/pull/1','[]','[]','2026-12-30',5,5,'{}');",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let about = |id: &str| -> Option<String> {
            conn.query_row(
                "SELECT pull_request FROM workstream_posts WHERE post_id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
        };
        let pull = |number: u32| Some(format!("https://github.com/a/b/pull/{number}"));
        assert_eq!(
            (about("link"), about("card"), about("own")),
            (pull(7), pull(8), pull(1))
        );
        assert_eq!((about("issue"), about("idea")), (None, None));
    }

    #[test]
    fn upgrades_both_version_25_thread_tables() {
        for (column, value) in [("local_checkout_branch", "topic"), ("pull_requests", "[]")] {
            let mut conn = Connection::open_in_memory().unwrap();
            conn.execute_batch(&format!(
                "CREATE TABLE projects (project_id TEXT);
                 CREATE TABLE trusted_devices (device_id TEXT PRIMARY KEY, device_name TEXT NOT NULL,
                     x25519_pub BLOB NOT NULL, paired_at INTEGER NOT NULL, last_seen_at INTEGER NOT NULL, revoked_at INTEGER);
                 CREATE TABLE threads (thread_id TEXT, branch TEXT, worktree_path TEXT, {column} TEXT);
                 CREATE TABLE thread_items (thread_id TEXT, kind TEXT, payload_json TEXT);
                 CREATE TABLE thread_queue (thread_id TEXT, client_msg_id TEXT, created_at INTEGER, payload_json TEXT);
                 CREATE TABLE turns (thread_id TEXT, started_at INTEGER, ended_at INTEGER, rolled_back_at INTEGER);
                 INSERT INTO threads (branch, {column}) VALUES ('topic', '{value}');
                 {SCHEMA_V3}
                 PRAGMA user_version = 25;"
            ))
            .unwrap();
            assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
            let (branch, associations): (String, Option<String>) = conn
                .query_row(
                    "SELECT local_checkout_branch, pull_requests FROM threads",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(branch, "topic");
            assert_eq!(
                associations.as_deref(),
                (column == "pull_requests").then_some("[]")
            );
        }
    }

    #[test]
    fn local_work_and_pairings_survive_each_machine_link_migration() -> anyhow::Result<()> {
        use crate::store::Store;
        use s1_protocol::ids::{TaskId, ThreadId};
        let grants = |db: &Connection| {
            db.query_row(
                "SELECT s.scopes, s.standard_access, p.scopes, p.standard_access
                 FROM auth_sessions s, pairing_links p
                 WHERE s.id='fixture-session' AND p.digest='fixture-grant'",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, bool>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, bool>(3)?,
                    ))
                },
            )
        };
        let released = (48..=SCHEMA_VERSION).map(|version| (version, false));
        let preview = (49..=53).map(|version| (version, true));
        for (stopped_at, peer_preview) in released.chain(preview) {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("fixture.sqlite3");
            std::fs::write(
                &path,
                include_bytes!("../../tests/fixtures/schema-v48.sqlite3"),
            )?;
            let mut db = Connection::open(&path)?;
            configure(&db)?;
            let original = grants(&db)?;
            for (version, step) in MIGRATIONS
                .iter()
                .filter(|(v, _)| *v > 48 && *v <= stopped_at)
            {
                if *version == 49 && peer_preview {
                    apply(
                        &mut db,
                        *version,
                        &Step::Sql("ALTER TABLE threads ADD COLUMN peer_session TEXT;"),
                    )?;
                } else {
                    apply(&mut db, *version, step)?;
                }
            }
            let cloud = !peer_preview && stopped_at >= 49;
            let url = "https://example.invalid/run-1";
            if cloud {
                db.execute(
                    "UPDATE threads SET cloud=json_object('url',?1) WHERE thread_id='fixture-thread'",
                    [url],
                )?;
            }
            assert_eq!(
                db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?,
                stopped_at
            );
            drop(db);

            let store = Store::open(&path)?;
            let id = ThreadId::from_raw("fixture-thread");
            let thread = store.thread(&id)?;
            assert!(thread.handoff.is_none());
            assert_eq!(
                thread.cloud.and_then(|run| run.url).as_deref(),
                cloud.then_some(url)
            );
            assert!(store.peer_session_for_thread(&id)?.is_none());
            assert!(store.moved_branches(&id)?.is_empty());
            let task = store
                .task(&TaskId::from_raw("fixture-local-task"))?
                .unwrap();
            assert_eq!(task.summary.as_deref(), Some("Local review finished"));
            assert!(task.remote_child.is_none() && task.remote_stop.is_none());
            drop(store);

            let mut db = Connection::open(&path)?;
            configure(&db)?;
            assert_eq!(migrate(&mut db)?, SCHEMA_VERSION);
            assert_eq!(grants(&db)?, original);
            let access: Option<String> = db.query_row(
                "SELECT peer_access FROM auth_sessions WHERE id='fixture-session'",
                [],
                |row| row.get(0),
            )?;
            assert!(access.is_none());
            assert_eq!(
                db.execute("DELETE FROM auth_sessions WHERE id='fixture-session'", [])?,
                1
            );
            assert!(db.query_row(
                "SELECT issuer_session IS NULL FROM pairing_links WHERE digest='fixture-grant'",
                [],
                |r| r.get::<_, bool>(0)
            )?);
            assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
            assert_eq!(
                db.pragma_query_value(None, "integrity_check", |r| r.get::<_, String>(0))?,
                "ok"
            );
        }
        Ok(())
    }

    #[test]
    fn a_machine_link_preview_keeps_the_handoff_and_its_grant_on_upgrade() -> anyhow::Result<()> {
        use crate::store::Store;
        use s1_protocol::ids::ThreadId;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fixture.sqlite3");
        std::fs::write(
            &path,
            include_bytes!("../../tests/fixtures/schema-v53.sqlite3"),
        )?;
        let id = ThreadId::from_raw("fixture-thread");
        for _ in 0..2 {
            let store = Store::open(&path)?;
            let thread = store.thread(&id)?;
            assert!(thread.cloud.is_none());
            assert_eq!(thread.handoff.unwrap().id, "move-synthetic");
            assert_eq!(
                store.peer_session_for_thread(&id)?.as_deref(),
                Some("fixture-session")
            );
            assert_eq!(store.moved_branches(&id)?, ["review/topic"]);
            drop(store);
            let db = Connection::open(&path)?;
            let issuer: String = db.query_row(
                "SELECT issuer_session FROM pairing_links WHERE digest='fixture-grant'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(issuer, "fixture-session");
            assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
        }
        Ok(())
    }

    #[test]
    fn a_project_and_its_tasks_start_without_a_weight_table() -> anyhow::Result<()> {
        use crate::store::Store;
        use s1_protocol::ids::{TaskId, ThreadId};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fixture.sqlite3");
        std::fs::write(
            &path,
            include_bytes!("../../tests/fixtures/schema-v61.sqlite3"),
        )?;
        let store = Store::open(&path)?;
        let stream = store
            .thread(&ThreadId::from_raw("lead"))?
            .workstream
            .unwrap();
        assert!(stream.work_models.is_empty());
        assert_eq!(stream.child_model.unwrap().agent_id, "codex");
        assert!(
            store
                .task(&TaskId::from_raw("task"))?
                .unwrap()
                .work
                .is_none()
        );
        let chat = store.thread(&ThreadId::from_raw("chat"))?;
        assert!(chat.project_chat.unwrap().work.is_none());
        Ok(())
    }

    #[test]
    fn a_stored_reason_nobody_knows_is_an_error() -> anyhow::Result<()> {
        use crate::store::Store;
        use s1_protocol::ids::TaskId;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fixture.sqlite3");
        std::fs::write(
            &path,
            include_bytes!("../../tests/fixtures/schema-v61.sqlite3"),
        )?;
        drop(Store::open(&path)?);
        Connection::open(&path)?.execute(
            "UPDATE delegated_tasks SET work = '{\"row\":\"heavy\",\"reason\":\"mood\"}'",
            [],
        )?;
        let store = Store::open(&path)?;
        assert!(store.task(&TaskId::from_raw("task")).is_err());
        Ok(())
    }

    #[test]
    fn migrates_checked_in_databases_to_latest() {
        for (version, fixture) in [
            (
                34,
                include_bytes!("../../tests/fixtures/schema-v34.sqlite3").as_slice(),
            ),
            (
                30,
                include_bytes!("../../tests/fixtures/schema-v30.sqlite3").as_slice(),
            ),
            (
                29,
                include_bytes!("../../tests/fixtures/schema-v29.sqlite3").as_slice(),
            ),
            (
                24,
                include_bytes!("../../tests/fixtures/schema-v24.sqlite3").as_slice(),
            ),
            (
                7,
                include_bytes!("../../tests/fixtures/schema-v7.sqlite3").as_slice(),
            ),
            (
                8,
                include_bytes!("../../tests/fixtures/schema-v8.sqlite3").as_slice(),
            ),
            (
                9,
                include_bytes!("../../tests/fixtures/schema-v9.sqlite3").as_slice(),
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
            let folders: String = conn
                .query_row(
                    "SELECT tracked_folders FROM projects WHERE project_id = 'fixture-project'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(folders, "[]");
            if version == 30 {
                let migrated_session:bool=conn.query_row("SELECT s.client_label=d.device_name AND s.last_seen_at=d.last_seen_at AND s.issued_at=d.paired_at FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id WHERE s.id='fixture-session'",[],|r|r.get(0)).unwrap();
                assert!(migrated_session);
                let scopes: String = conn
                    .query_row(
                        "SELECT scopes FROM pairing_links WHERE digest='fixture-grant'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                let grants = s1_protocol::remote::Grants::parse(&scopes).unwrap();
                assert!(grants.contains(s1_protocol::remote::Scope::Operate));
                assert!(!grants.contains(s1_protocol::remote::Scope::AccessWrite));
                assert!(
                    conn.execute("UPDATE pairing_links SET scopes=NULL", [])
                        .is_err()
                );
            }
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
            if version == 34 {
                assert_eq!(thread.background[0].task_id, "fixture-job");
                store.reconcile(1234).unwrap();
                store.reconcile(5678).unwrap();
                assert!(
                    store
                        .thread(&thread.thread_id)
                        .unwrap()
                        .background
                        .is_empty()
                );
                let note = store.background_note(&thread.thread_id).unwrap().unwrap();
                assert_eq!(note.text.matches("- monitor: fixture-job").count(), 1);
            }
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
    fn migration_versions_are_contiguous() {
        let versions: Vec<i64> = MIGRATIONS.iter().map(|(version, _)| *version).collect();
        assert_eq!(versions, (1..=SCHEMA_VERSION).collect::<Vec<_>>());
    }

    #[test]
    fn migration_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        let schema_revision = |conn: &Connection| {
            conn.pragma_query_value(None, "schema_version", |r| r.get::<_, i64>(0))
                .unwrap()
        };
        let first = schema_revision(&conn);
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(schema_revision(&conn), first);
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
