use super::*;
use s1_protocol::ids::ClientMsgId;
use s1_protocol::model::RemoteParent;

tokio::task_local! {
    pub(crate) static PEER_SESSION: String;
    pub(crate) static REMOTE_PARENT: RemoteParent;
}

pub(super) const PROJECT_CHATS: &str = "WITH RECURSIVE under(thread_id) AS (
        SELECT thread_id FROM threads WHERE parent_thread_id = ?1 AND creation_source <> ?2
        UNION
        SELECT t.thread_id FROM threads t JOIN under ON t.parent_thread_id = under.thread_id
        WHERE t.creation_source <> ?2)";

impl Store {
    pub(crate) fn peer_session_for_thread(&self, thread: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT peer_session FROM threads WHERE thread_id=?1",
                [thread.as_str()],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatedAt {
    Bump,
    Keep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BranchName {
    Final,
    Temporary,
}

#[derive(Clone, Copy)]
pub(crate) struct Launch<'a> {
    pub command: &'a ClientMsgId,
    pub session: Option<&'a str>,
    pub digest: [u8; 32],
    pub initial: Option<&'a str>,
}

#[derive(Default)]
pub(crate) struct ThreadInitialization<'a> {
    pub strategy: Option<&'a s1_protocol::ops::WorkspaceStrategy>,
    pub initial: Option<&'a str>,
    pub link: Option<&'a s1_protocol::pull_request::ThreadPullRequestLink>,
    pub launch: Option<Launch<'a>>,
    pub side: Option<(&'a ThreadId, Option<TurnId>)>,
    pub workstream: Option<&'a s1_protocol::workstream::Workstream>,
    pub opening: Option<&'a str>,
}

fn configuration_in(conn: &Connection, id: &ThreadId) -> StoreResult<u64> {
    conn.query_row(
        "SELECT configuration_revision FROM threads WHERE thread_id = ?1",
        [id.as_str()],
        |row| row.unsigned(0),
    )
    .optional()?
    .ok_or(StoreError::NotFound("thread"))
}

pub(super) fn read_thread(conn: &Connection, id: &ThreadId) -> StoreResult<ThreadSummary> {
    conn.prepare_cached(&format!("{THREAD_SELECT} WHERE thread_id = ?1"))?
        .query_row([id.as_str()], thread_from_row)
        .optional()?
        .ok_or(StoreError::NotFound("thread"))
}

pub(super) fn patch_thread(
    conn: &Connection,
    patch: &ThreadUpdateParams,
    organizing: bool,
    at: Timestamp,
) -> StoreResult<()> {
    if patch.agent_id.is_some()
        || patch.permission_mode.is_some()
        || patch.model_id.is_some()
        || patch.effort.is_some()
        || patch.service_tier.is_some()
        || patch.interaction_mode.is_some()
    {
        super::handoff::writable(conn, &patch.thread_id)?;
    }
    conn.prepare_cached(
        "UPDATE threads SET
            title = COALESCE(?2, title),
            title_renamed = title_renamed OR ?2 IS NOT NULL,
            permission_mode = COALESCE(?3, permission_mode),
            model_id = NULLIF(COALESCE(?4, model_id), ''),
            agent_id = COALESCE(?5, agent_id),
            git_status = CASE WHEN COALESCE(?5, agent_id) = agent_id THEN git_status ELSE NULL END,
            context_report = CASE WHEN COALESCE(?5, agent_id) = agent_id THEN context_report ELSE NULL END,
            archived_at = CASE WHEN ?6 IS NULL THEN archived_at WHEN ?6 THEN ?7 ELSE NULL END,
            updated_at = CASE WHEN ?10 THEN updated_at ELSE ?7 END,
            effort = NULLIF(COALESCE(?8, effort), ''),
            service_tier = CASE WHEN ?12 IS NOT NULL THEN NULLIF(?12, '')
                WHEN (?4 IS NOT NULL AND NULLIF(?4, '') IS NOT model_id)
                  OR (?5 IS NOT NULL AND ?5 != agent_id) THEN NULL ELSE service_tier END,
            interaction_mode = COALESCE(?11, interaction_mode),
            cloud = CASE WHEN COALESCE(?5, agent_id) = agent_id THEN cloud ELSE NULL END,
            pinned_at = CASE WHEN ?9 IS NULL THEN pinned_at
                WHEN ?9 THEN COALESCE(pinned_at, MIN(?13, ?7), ?7) ELSE NULL END
         WHERE thread_id = ?1",
    )?
    .execute(params![
        patch.thread_id.as_str(),
        patch.title,
        patch.permission_mode.map(PermissionMode::as_str),
        patch.model_id,
        patch.agent_id,
        patch.archived,
        at,
        patch.effort,
        patch.pinned,
        organizing,
        patch.interaction_mode.map(InteractionMode::as_str),
        patch.service_tier,
        patch.pinned_at,
    ])?;
    Ok(())
}

pub(super) fn reopen_done(conn: &Connection, thread: &ThreadId, at: Timestamp) -> StoreResult<()> {
    conn.prepare_cached(
        "UPDATE threads SET
            reopened_at = CASE WHEN done_mark = ?3 THEN ?2 ELSE reopened_at END,
            done_mark = NULL, done_at = NULL, updated_at = ?2
         WHERE thread_id = ?1 AND done_mark IS NOT NULL",
    )?
    .execute(params![thread.as_str(), at, DoneMark::Done.as_str()])?;
    Ok(())
}

pub(super) fn has_open_work(
    conn: &Connection,
    thread: &ThreadId,
    since: Timestamp,
) -> StoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM thread_queue WHERE thread_id = ?1)
            OR EXISTS(SELECT 1 FROM pending_permissions WHERE thread_id = ?1 AND status = 'pending')
            OR EXISTS(SELECT 1 FROM turns WHERE thread_id = ?1 AND rolled_back_at IS NULL
                      AND (ended_at IS NULL OR ended_at > ?2))
            OR EXISTS(SELECT 1 FROM delegated_tasks WHERE parent_thread_id = ?1
                      AND status NOT IN ('completed', 'failed', 'interrupted', 'cancelled'))",
        params![thread.as_str(), since],
        |row| row.get(0),
    )?)
}

pub(super) fn drop_thread(tx: &rusqlite::Transaction<'_>, id: &ThreadId) -> StoreResult<()> {
    checkpoints::queue_cleanups(tx, "t.thread_id = ?1", id.as_str())?;
    tx.execute(
        "INSERT OR REPLACE INTO deleted_worktrees(path, project_id, thread_id, title)
         SELECT worktree_path, project_id, thread_id, title FROM threads
         WHERE thread_id = ?1 AND worktree_path IS NOT NULL AND worktree_removed = 0",
        [id.as_str()],
    )?;
    match tx.execute("DELETE FROM threads WHERE thread_id = ?1", [id.as_str()])? {
        0 => Err(StoreError::NotFound("thread")),
        _ => Ok(()),
    }
}

impl Store {
    pub(crate) fn native_child(
        &self,
        parent: &ThreadSummary,
        launch_key: &str,
        title: String,
        model: Option<String>,
        at: Timestamp,
    ) -> StoreResult<ThreadSummary> {
        let id = parent.thread_id.as_str();
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let session: Option<String> = tx.query_row(
            "SELECT agent_session_id FROM threads WHERE thread_id = ?1",
            [id],
            |row| row.get(0),
        )?;
        if let Some(child) = tx.query_row(
            "SELECT child_thread_id FROM native_children WHERE parent_thread_id=?1 AND agent_id=?2
             AND session_id=?3 AND launch_key=?4",
            params![id,parent.agent_id,session,launch_key], |row| row.get::<_,String>(0),
        ).optional()? {
            return read_thread(&tx, &ThreadId::from(child));
        }
        let new = NewThread {
            title,
            model_id: model.or(parent.model_id.clone()),
            effort: None,
            service_tier: None,
            ..NewThread::child_of(parent, Actor::Agent, CreationSource::Provider)
        };
        let mut child = new.summary(ThreadId::new(), at);
        child.worktree_path.clone_from(&parent.worktree_path);
        child.branch.clone_from(&parent.branch);
        insert_thread(&tx, &child, BranchName::Final, None)?;
        if let Some(session) = session {
            tx.execute(
                "INSERT INTO native_children(parent_thread_id,agent_id,session_id,launch_key,child_thread_id)
                 VALUES(?1,?2,?3,?4,?5)",
                params![id,parent.agent_id,session,launch_key,child.thread_id.as_str()],
            )?;
        }
        tx.commit()?;
        Ok(child)
    }

    pub fn create_thread(&self, new: NewThread, at: Timestamp) -> StoreResult<ThreadSummary> {
        self.create_thread_at(
            new,
            at,
            None,
            None,
            BranchName::Final,
            ThreadInitialization::default(),
        )
    }

    pub(crate) fn create_thread_at(
        &self,
        new: NewThread,
        at: Timestamp,
        worktree_path: Option<String>,
        branch: Option<String>,
        branch_name: BranchName,
        initialization: ThreadInitialization<'_>,
    ) -> StoreResult<ThreadSummary> {
        let ThreadInitialization {
            strategy,
            initial,
            link,
            launch,
            side,
            workstream,
            opening,
        } = initialization;
        let initial = launch.and_then(|l| l.initial).or(initial);
        let pull_requests = link.cloned().into_iter().collect();
        let mut thread = new.summary(ThreadId::new(), at);
        thread.local_checkout_branch = (worktree_path.is_none() && side.is_none())
            .then(|| branch.clone())
            .flatten();
        thread.worktree_path = worktree_path;
        thread.branch = branch;
        thread.pull_requests = pull_requests;
        thread.worktree_setup =
            strategy.map(|_| s1_protocol::worktree::WorktreeSetup::FetchingBase);
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        insert_thread(&tx, &thread, branch_name, strategy)?;
        if let Some(workstream) = workstream {
            super::workstreams::write(&tx, &thread.thread_id, workstream)?;
            thread.workstream = Some(Box::new(workstream.clone()));
        }
        if let Some((parent, source_run)) = side {
            let transfer = ContextTransfer::pending(
                s1_protocol::task::TransferKind::SideChat,
                parent,
                &thread.thread_id,
                source_run,
                Actor::User,
                at,
            );
            Self::insert_transfer_in(&tx, &transfer)?;
        }
        if let Some(receipt) = launch {
            tx.execute(
                "INSERT INTO launches(command_id,digest,thread_id) VALUES(?1,?2,?3)",
                params![
                    receipt.command.as_str(),
                    receipt.digest,
                    thread.thread_id.as_str()
                ],
            )?;
        }
        if let Some(text) = initial.filter(|text| !text.trim().is_empty()) {
            let key = s1_protocol::ids::ClientMsgId::initial(&thread.thread_id);
            let message = NewMessage {
                show_pending: true,
                dispatch: launch.map(|l| Dispatch {
                    configuration: 0,
                    digest: l.digest,
                    session: l.session.map(str::to_owned),
                }),
                ..NewMessage::text(text)
            };
            if let Enqueued::New(_, Some(seq)) =
                Self::enqueue_in(&tx, &thread.thread_id, &key, message, at)?
            {
                thread.last_seq = seq;
                thread.latest_user_message_at = Some(at);
            }
        }
        if let Some(text) = opening {
            let message = NewMessage {
                own_turn: true,
                ..NewMessage::text(text)
            };
            let key = s1_protocol::ids::ClientMsgId::opening();
            Self::enqueue_in(&tx, &thread.thread_id, &key, message, at)?;
        }
        tx.commit()?;
        Ok(thread)
    }

    pub fn thread(&self, id: &ThreadId) -> StoreResult<ThreadSummary> {
        read_thread(&self.conn.locked(), id)
    }

    pub(crate) fn thread_workspace(&self, thread_id: &ThreadId) -> Result<PathBuf, RpcError> {
        let thread = self.thread(thread_id)?;
        if thread.worktree_setup.is_some() {
            return Err(ErrorCode::ThreadBusy.into());
        }
        if thread.worktree_removed {
            return Err(RpcError::not_found("worktree", thread_id));
        }
        let project = self.project(&thread.project_id)?;
        match thread.worktree_path {
            Some(path) if !path.is_empty() => Ok(PathBuf::from(path)),
            _ => Ok(PathBuf::from(project.workspace_root)),
        }
    }

    pub fn threads(&self) -> StoreResult<Vec<ThreadSummary>> {
        Self::all_threads(&self.conn.locked())
    }

    pub(super) fn all_threads(conn: &Connection) -> StoreResult<Vec<ThreadSummary>> {
        row::list(
            conn,
            &format!("{THREAD_SELECT} ORDER BY created_at"),
            [],
            thread_from_row,
        )
    }

    pub(crate) fn project_threads(&self, project: &ProjectId) -> StoreResult<Vec<ThreadSummary>> {
        row::list(
            &self.conn.locked(),
            &format!("{THREAD_SELECT} WHERE project_id = ?1 ORDER BY created_at"),
            [project.as_str()],
            thread_from_row,
        )
    }

    pub(crate) fn listed_threads(
        &self,
        project: Option<&ProjectId>,
        include_children: bool,
    ) -> StoreResult<Vec<ThreadSummary>> {
        row::list(
            &self.conn.locked(),
            &format!(
                "{THREAD_SELECT} WHERE archived_at IS NULL AND (?1 IS NULL OR project_id = ?1)
                 AND json_extract(handoff, '$.phase') IS NOT 'moved'
                 AND (?2 OR parent_thread_id IS NULL) ORDER BY created_at"
            ),
            params![project.map(ProjectId::as_str), include_children],
            thread_from_row,
        )
    }

    pub(crate) fn project_chats(&self, parent: &ThreadId) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            &format!("{PROJECT_CHATS} SELECT thread_id FROM under"),
            params![parent.as_str(), CreationSource::SideChat.as_str()],
        )
    }

    pub(crate) fn side_chats(&self, parent: &ThreadId) -> StoreResult<Vec<ThreadSummary>> {
        row::list(
            &self.conn.locked(),
            &format!(
                "{THREAD_SELECT} WHERE parent_thread_id = ?1 AND creation_source = ?2 ORDER BY created_at"
            ),
            params![parent.as_str(), CreationSource::SideChat.as_str()],
            thread_from_row,
        )
    }

    pub fn agent_session(&self, id: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT agent_session_id FROM threads WHERE thread_id = ?1 AND context_agent_id = agent_id",
                [id.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }

    pub fn set_agent_session(&self, id: &ThreadId, session: Option<&str>) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE threads SET agent_session_id = ?2 WHERE thread_id = ?1",
            params![id.as_str(), session],
        )?;
        Ok(())
    }

    pub fn set_status(
        &self,
        id: &ThreadId,
        status: ThreadStatus,
        at: Timestamp,
    ) -> StoreResult<ThreadSummary> {
        let changed = self.conn.locked().execute(
            "UPDATE threads SET status = ?2, updated_at = ?3 WHERE thread_id = ?1",
            params![id.as_str(), status.as_str(), at],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("thread"));
        }
        self.thread(id)
    }

    pub(crate) fn note_reply(&self, id: &ThreadId, at: Timestamp) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE threads SET replied_at = ?2 WHERE thread_id = ?1",
            params![id.as_str(), at],
        )?;
        Ok(())
    }

    pub fn set_background(
        &self,
        id: &ThreadId,
        background: &[s1_protocol::task::BackgroundWork],
    ) -> StoreResult<Option<ThreadSummary>> {
        let value = (!background.is_empty())
            .then(|| serde_json::to_string(background))
            .transpose()?;
        let changed = self.conn.locked().execute(
            "UPDATE threads SET background = ?2 WHERE thread_id = ?1 AND background IS NOT ?2",
            params![id.as_str(), value],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        self.thread(id).map(Some)
    }

    pub fn set_cloud(
        &self,
        id: &ThreadId,
        run: &s1_protocol::model::CloudRun,
    ) -> StoreResult<ThreadSummary> {
        self.conn.locked().execute(
            "UPDATE threads SET cloud = ?2 WHERE thread_id = ?1",
            params![id.as_str(), serde_json::to_string(run)?],
        )?;
        self.thread(id)
    }

    pub(crate) fn has_thread(&self, id: &ThreadId) -> StoreResult<bool> {
        Ok(self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM threads WHERE thread_id = ?1)",
            [id.as_str()],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn cloud_host(&self, id: &ThreadId) -> StoreResult<Option<ThreadId>> {
        let mut thread = self.thread(id)?;
        let mut parents = std::collections::BTreeSet::new();
        while let Some(parent) = thread.provider_workspace_parent() {
            if !parents.insert(parent.clone()) {
                return Err(StoreError::ThreadChanged);
            }
            thread = self.thread(parent)?;
        }
        Ok(thread.cloud.map(|_| thread.thread_id))
    }

    pub(crate) fn works_on_cloud_machine(&self, id: &ThreadId) -> StoreResult<bool> {
        let Some(host) = self.cloud_host(id)? else {
            return Ok(false);
        };
        Ok(self
            .thread(&host)?
            .cloud
            .is_some_and(|run| run.url.is_some()))
    }

    pub(crate) fn cloud_children(&self, id: &ThreadId) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            "SELECT thread_id FROM threads WHERE parent_thread_id = ?1 AND cloud IS NOT NULL ORDER BY created_at DESC",
            [id.as_str()],
        )
    }

    pub fn set_git_status(
        &self,
        id: &ThreadId,
        status: Option<&GitStatus>,
    ) -> StoreResult<Option<ThreadSummary>> {
        let value = status.map(serde_json::to_string).transpose()?;
        let changed = self.conn.locked().execute(
            "UPDATE threads SET git_status = ?2 WHERE thread_id = ?1 AND git_status IS NOT ?2",
            params![id.as_str(), value],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        self.thread(id).map(Some)
    }

    pub(crate) fn update_issues<T>(
        &self,
        id: &ThreadId,
        update: impl FnOnce(&mut ThreadSummary) -> T,
    ) -> StoreResult<(T, Option<ThreadSummary>)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let mut thread = read_thread(&tx, id)?;
        let previous = thread.issues.clone();
        let result = update(&mut thread);
        let changed = previous != thread.issues;
        if changed {
            tx.execute(
                "UPDATE threads SET issues = ?2 WHERE thread_id = ?1",
                params![id.as_str(), serde_json::to_string(&thread.issues)?],
            )?;
        }
        tx.commit()?;
        Ok((result, changed.then_some(thread)))
    }

    pub(crate) fn update_pull_requests<T>(
        &self,
        id: &ThreadId,
        update: impl FnOnce(&mut ThreadSummary) -> T,
    ) -> StoreResult<(T, Option<ThreadSummary>)> {
        self.update_pull_requests_with_wake(id, 0, |thread| (update(thread), None))
    }

    pub(crate) fn update_pull_requests_with_wake<T>(
        &self,
        id: &ThreadId,
        at: Timestamp,
        update: impl FnOnce(&mut ThreadSummary) -> (T, Option<String>),
    ) -> StoreResult<(T, Option<ThreadSummary>)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let mut thread = read_thread(&tx, id)?;
        let previous = thread.pull_requests.clone();
        let previous_status = thread.git_status.clone();
        let (result, wake) = update(&mut thread);
        let changed = previous != thread.pull_requests || previous_status != thread.git_status;
        if changed {
            tx.execute(
                "UPDATE threads SET pull_requests = ?2, git_status = ?3 WHERE thread_id = ?1",
                params![
                    id.as_str(),
                    serde_json::to_string(&thread.pull_requests)?,
                    thread
                        .git_status
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?
                ],
            )?;
        }
        if let Some(text) = wake {
            let key = ClientMsgId::from_raw(format!(
                "{}pr:{}",
                crate::mcp::wake::WAKE_CLIENT_PREFIX,
                ClientMsgId::new(),
            ));
            Self::enqueue_in(&tx, id, &key, NewMessage::text(text), at)?;
        }
        tx.commit()?;
        Ok((result, changed.then_some(thread)))
    }

    pub(crate) fn record_git_status(
        &self,
        expected: &ThreadSummary,
        branch: Option<&str>,
        status: Option<&GitStatus>,
    ) -> StoreResult<Option<ThreadSummary>> {
        let value = status.map(serde_json::to_string).transpose()?;
        let revision = expected
            .git_status
            .as_ref()
            .and_then(|status| status.refs_revision)
            .map(i64::try_from)
            .transpose()
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        let changed = self.conn.locked().execute(
            "UPDATE threads SET git_status = ?4, branch = ?5,
                 name_worktree_branch = CASE WHEN branch IS ?5 THEN name_worktree_branch ELSE 0 END
             WHERE thread_id = ?1 AND worktree_path IS ?2 AND branch IS ?3 AND worktree_removed = 0
               AND json_extract(git_status, '$.refs_revision') IS ?6
               AND (git_status IS NOT ?4 OR branch IS NOT ?5)",
            params![
                expected.thread_id.as_str(),
                expected.worktree_path,
                expected.branch,
                value,
                branch,
                revision
            ],
        )?;
        (changed != 0)
            .then(|| self.thread(&expected.thread_id))
            .transpose()
    }

    pub fn set_context_report(
        &self,
        id: &ThreadId,
        report: Option<&ContextReport>,
    ) -> StoreResult<ThreadSummary> {
        let value = report.map(serde_json::to_string).transpose()?;
        self.conn.locked().execute(
            "UPDATE threads SET context_report = ?2 WHERE thread_id = ?1",
            params![id.as_str(), value],
        )?;
        self.thread(id)
    }

    pub fn context_report(&self, id: &ThreadId) -> StoreResult<Option<ContextReport>> {
        let text: Option<String> = self
            .conn
            .locked()
            .query_row(
                "SELECT context_report FROM threads WHERE thread_id = ?1",
                params![id.as_str()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound("thread"))?;
        Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
    }

    pub fn update_thread(
        &self,
        patch: &ThreadUpdateParams,
        session: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<ThreadSummary> {
        let configures = patch.agent_id.is_some()
            || patch.permission_mode.is_some()
            || patch.interaction_mode.is_some()
            || patch.model_id.is_some()
            || patch.effort.is_some()
            || patch.service_tier.is_some();
        let mut conn = self.conn.locked();
        if configures {
            let tx = conn.transaction()?;
            let configuration = configuration_in(&tx, &patch.thread_id)?;
            patch_thread(&tx, patch, false, at)?;
            Self::carry_dispatches(&tx, &patch.thread_id, session, configuration)?;
            tx.commit()?;
        } else {
            let organizing =
                (patch.pinned.is_some() || patch.archived.is_some()) && patch.title.is_none();
            patch_thread(&conn, patch, organizing, at)?;
        }
        drop(conn);
        self.thread(&patch.thread_id)
    }

    pub(crate) fn set_generated_title(
        &self,
        id: &ThreadId,
        title: &str,
        at: Timestamp,
    ) -> StoreResult<Option<ThreadSummary>> {
        let changed = self.conn.locked().execute(
            "UPDATE threads SET title = ?2, title_renamed = 0, updated_at = ?3
             WHERE thread_id = ?1 AND title != ?2 AND archived_at IS NULL",
            params![id.as_str(), title, at],
        )?;
        (changed > 0).then(|| self.thread(id)).transpose()
    }

    pub(crate) fn discard_unused_side(&self, id: &ThreadId) -> StoreResult<bool> {
        let removed = self.conn.locked().execute(
            "DELETE FROM threads WHERE thread_id = ?1 AND creation_source = ?2
                AND last_seq = 0 AND archived_at IS NULL AND worktree_setup IS NULL
                AND NOT EXISTS (SELECT 1 FROM thread_queue WHERE thread_id = ?1)
                AND NOT EXISTS (SELECT 1 FROM turns WHERE thread_id = ?1)
                AND NOT EXISTS (SELECT 1 FROM threads WHERE parent_thread_id = ?1)",
            params![id.as_str(), CreationSource::SideChat.as_str()],
        )?;
        Ok(removed > 0)
    }

    pub fn delete_thread(&self, id: &ThreadId) -> StoreResult<Vec<ThreadId>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if setup_busy(&tx, "thread_id", id.as_str())? {
            return Err(StoreError::ThreadBusy);
        }
        let children: Vec<ThreadId> = {
            row::ids(
                &tx,
                "SELECT thread_id FROM threads WHERE parent_thread_id = ?1",
                [id.as_str()],
            )?
        };
        drop_thread(&tx, id)?;
        tx.commit()?;
        Ok(children)
    }

    pub fn set_organization(
        &self,
        thread: &ThreadId,
        organization: &Organization,
        updated_at: UpdatedAt,
        at: Timestamp,
    ) -> StoreResult<ThreadSummary> {
        Self::write_organization(&self.conn.locked(), thread, organization, updated_at, at)
    }

    pub(crate) fn auto_done_if_idle(
        &self,
        expected: &ThreadSummary,
        organization: &Organization,
        activity: Timestamp,
    ) -> StoreResult<Option<ThreadSummary>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let id = &expected.thread_id;
        if has_open_work(&tx, id, activity)? || read_thread(&tx, id)? != *expected {
            return Ok(None);
        }
        let updated = Self::write_organization(&tx, id, organization, UpdatedAt::Keep, activity)?;
        tx.commit()?;
        Ok(Some(updated))
    }

    fn write_organization(
        conn: &Connection,
        thread: &ThreadId,
        organization: &Organization,
        updated_at: UpdatedAt,
        at: Timestamp,
    ) -> StoreResult<ThreadSummary> {
        conn.execute(
            "UPDATE threads SET pinned_at = ?2, pin_order_key = ?3, done_mark = ?4,
                 done_at = ?5, reopened_at = ?6, snoozed_until = ?7, snoozed_at = ?8,
                 last_snooze_wake_at = ?9, last_visited_at = ?10,
                 updated_at = CASE WHEN ?11 THEN ?12 ELSE updated_at END
             WHERE thread_id = ?1",
            params![
                thread.as_str(),
                organization.pinned_at,
                organization.pin_order_key,
                organization.done_mark.map(DoneMark::as_str),
                organization.done_at,
                organization.reopened_at,
                organization.snoozed_until,
                organization.snoozed_at,
                organization.last_snooze_wake_at,
                organization.last_visited_at,
                updated_at == UpdatedAt::Bump,
                at
            ],
        )?;
        read_thread(conn, thread)
    }

    pub fn smallest_pin_order_key(&self) -> StoreResult<Option<String>> {
        Ok(self.conn.locked().query_row(
            "SELECT MIN(pin_order_key) FROM threads WHERE pinned_at IS NOT NULL",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn set_branch(&self, thread: &ThreadId, branch: Option<&str>) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE threads SET branch = ?2 WHERE thread_id = ?1",
            params![thread.as_str(), branch],
        )?;
        Ok(())
    }

    pub(crate) fn remember_local_checkout_branch(
        &self,
        id: &ThreadId,
        branch: Option<&str>,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE threads SET local_checkout_branch = ?2
             WHERE thread_id = ?1 AND worktree_path IS NULL AND local_checkout_branch IS NOT ?2",
            params![id.as_str(), branch],
        )?;
        Ok(())
    }

    pub(crate) fn select_thread_branch(
        &self,
        id: &ThreadId,
        expected_path: Option<&str>,
        path: Option<&str>,
        branch: Option<&str>,
    ) -> StoreResult<Option<ThreadSummary>> {
        let changed = self.conn.locked().execute(
            "UPDATE threads SET worktree_path = ?3, branch = ?4,
                local_checkout_branch = CASE WHEN ?3 IS NULL THEN ?4 ELSE NULL END,
                git_status = CASE WHEN worktree_path IS ?3 AND branch IS ?4 THEN git_status ELSE NULL END,
                name_worktree_branch = CASE WHEN worktree_path IS ?3 AND branch IS ?4 THEN name_worktree_branch ELSE 0 END
             WHERE thread_id = ?1 AND worktree_path IS ?2 AND worktree_removed = 0
                AND worktree_setup IS NULL AND archived_at IS NULL",
            params![id.as_str(), expected_path, path, branch],
        )?;
        (changed != 0).then(|| self.thread(id)).transpose()
    }

    pub(crate) fn claim_branch_naming(
        &self,
        thread: &ThreadId,
        path: &str,
        branch: &str,
    ) -> StoreResult<bool> {
        self.conn.locked().execute(
            "UPDATE threads SET name_worktree_branch = 0
             WHERE thread_id = ?1 AND worktree_path = ?2 AND branch = ?3 AND name_worktree_branch = 1",
            params![thread.as_str(), path, branch],
        ).map(|changed| changed != 0).map_err(Into::into)
    }

    pub(crate) fn rename_workspace_branch(
        &self,
        thread: &ThreadId,
        path: &str,
        expected: &str,
        replacement: &str,
    ) -> StoreResult<Option<ThreadSummary>> {
        let changed = self.conn.locked().execute(
            "UPDATE threads SET branch = ?4, git_status = NULL, name_worktree_branch = 0
             WHERE thread_id = ?1 AND worktree_path = ?2 AND branch = ?3",
            params![thread.as_str(), path, expected, replacement],
        )?;
        (changed != 0).then(|| self.thread(thread)).transpose()
    }

    pub(crate) fn attach_local_worktree(
        &self,
        thread: &ThreadId,
        path: &str,
        branch: &str,
    ) -> StoreResult<Option<ThreadSummary>> {
        let changed = self.conn.locked().execute(
            "UPDATE threads SET worktree_path = ?2, branch = ?3, git_status = NULL
             WHERE thread_id = ?1 AND worktree_path IS NULL AND archived_at IS NULL AND worktree_removed = 0",
            params![thread.as_str(), path, branch],
        )?;
        (changed != 0).then(|| self.thread(thread)).transpose()
    }

    pub fn set_worktree(
        &self,
        thread: &ThreadId,
        worktree_path: &str,
        branch: Option<&str>,
    ) -> StoreResult<ThreadSummary> {
        self.conn.locked().execute(
            "UPDATE threads SET worktree_path = ?2, branch = ?3,
                git_status = CASE WHEN worktree_path IS ?2 THEN git_status ELSE NULL END,
                name_worktree_branch = CASE WHEN worktree_path IS ?2 THEN name_worktree_branch ELSE 0 END,
                worktree_removed = CASE WHEN worktree_path IS ?2 THEN worktree_removed ELSE 0 END,
                worktree_recovery = CASE WHEN worktree_path IS ?2 THEN worktree_recovery ELSE NULL END
             WHERE thread_id = ?1",
            params![thread.as_str(), worktree_path, branch],
        )?;
        self.thread(thread)
    }

    pub fn inherit_checkout(
        &self,
        child: &ThreadId,
        parent: &ThreadSummary,
    ) -> StoreResult<ThreadSummary> {
        match parent.worktree_path.as_deref().filter(|p| !p.is_empty()) {
            Some(path) => self.set_worktree(child, path, parent.branch.as_deref()),
            None => {
                self.set_branch(child, parent.branch.as_deref())?;
                self.thread(child)
            }
        }
    }
}

impl NewThread {
    pub(crate) fn summary(self, id: ThreadId, at: Timestamp) -> ThreadSummary {
        ThreadSummary {
            thread_id: id,
            project_id: self.project_id,
            parent_thread_id: self.parent_thread_id,
            remote_parent: REMOTE_PARENT.try_with(Clone::clone).ok(),
            delegation_result: None,
            cloud: None,
            workstream: None,
            awaiting_slot: false,
            project_chat: None,
            title: self.title,
            agent_id: self.agent_id,
            model_id: self.model_id,
            effort: self.effort,
            service_tier: self.service_tier,
            permission_mode: self.permission_mode,
            interaction_mode: self.interaction_mode,
            created_by: self.created_by,
            creation_source: self.creation_source,
            organization: Organization::default(),
            status: ThreadStatus::Idle,
            last_seq: 0,
            local_checkout_branch: None,
            worktree_path: None,
            worktree_removed: false,
            handoff: None,
            worktree_recovery: None,
            worktree_setup: None,
            branch: None,
            git_status: None,
            pull_requests: Vec::new(),
            issues: Vec::new(),
            context_updated_at: None,
            pending_request: None,
            background: Vec::new(),
            archived: false,
            archived_at: None,
            created_at: at,
            latest_user_message_at: None,
            run_started_at: None,
            replied_at: None,
            updated_at: at,
        }
    }
}
pub(super) fn insert_thread(
    tx: &rusqlite::Transaction<'_>,
    thread: &ThreadSummary,
    branch_name: BranchName,
    strategy: Option<&s1_protocol::ops::WorkspaceStrategy>,
) -> StoreResult<()> {
    tx.execute(
            "INSERT INTO threads (thread_id, project_id, parent_thread_id, title, agent_id, model_id,
                permission_mode, interaction_mode, status, created_at, updated_at, effort,
                created_by, creation_source, worktree_path, branch, name_worktree_branch, worktree_setup, worktree_strategy, service_tier, local_checkout_branch, pull_requests, peer_session, remote_parent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21,
                  COALESCE(?22, (SELECT peer_session FROM threads WHERE thread_id=?3)), ?23)",
            params![
                thread.thread_id.as_str(),
                thread.project_id.as_str(),
                thread.parent_thread_id.as_ref().map(|t| t.as_str()),
                thread.title,
                thread.agent_id,
                thread.model_id,
                thread.permission_mode.as_str(),
                thread.interaction_mode.as_str(),
                thread.status.as_str(),
                thread.created_at,
                thread.effort,
                thread.created_by.as_str(),
                thread.creation_source.as_str(),
                thread.worktree_path,
                thread.branch,
                branch_name == BranchName::Temporary,
                thread.worktree_setup.map(|stage| stage.as_str()),
                strategy.map(serde_json::to_string).transpose()?,
                thread.service_tier,
                thread.local_checkout_branch,
                (!thread.pull_requests.is_empty())
                    .then(|| serde_json::to_string(&thread.pull_requests))
                    .transpose()?,
                PEER_SESSION.try_with(Clone::clone).ok(),
                thread
                    .remote_parent
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
            ],
        )?;
    Ok(())
}
