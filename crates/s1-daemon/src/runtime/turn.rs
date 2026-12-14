use super::*;

const CONTINUE_PROMPT: &str = "Continue where you left off. Your last turn was cut short, so a command or other action it started may have finished or may still be running. Before you repeat one that changes state, confirm it did not take effect and is not still running; if you cannot tell, say so instead of repeating it.";

impl Runtime {
    pub(super) async fn start_next(&mut self) {
        let restart = match self.store().pending_turn(&self.thread_id) {
            Ok(None) if self.rejected.is_empty() => return,
            Ok(pending) => pending == Some(TurnTrigger::Restart),
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "pending turn lookup failed");
                return;
            }
        };
        let Ok((path, checkout)) = self.shared.reserve_thread(&self.thread_id).await else {
            return;
        };
        let Ok(thread) = self.store().thread(&self.thread_id) else {
            return;
        };
        if thread.worktree_setup.is_some() {
            return;
        }
        if checkout_missing(&thread, &path)
            && let Some(engine) = self.shared.engine.upgrade()
            && engine
                .restore_reserved_worktree(
                    &self.thread_id,
                    crate::worktree::recovery::RestoreRequest::Automatic,
                )
                .await
                .is_err()
        {
            return;
        }
        if restart {
            let enabled = self.shared.launcher.can_continue_after_restart(&thread);
            match self
                .store()
                .start_restart_turn(&self.thread_id, enabled, now_ms())
            {
                Ok(Some(turn)) => {
                    self.start_turn(Next::Restart(turn), checkout).await;
                    return;
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::error!(thread = %self.thread_id, %error, "restart admission failed");
                    return;
                }
            }
        }
        if !self.rejected.is_empty() {
            let rejected = std::mem::take(&mut self.rejected);
            let wake = rejected.iter().all(|steer| steer.wake);
            let (texts, attachments): (Vec<_>, Vec<_>) = rejected
                .into_iter()
                .map(|steer| (steer.text, steer.attachments))
                .unzip();
            let carried = RejectedSteer {
                text: texts.join("\n\n"),
                attachments: attachments.into_iter().flatten().collect(),
                wake,
            };
            self.start_turn(Next::Rejected(carried), checkout).await;
            return;
        }
        let entry = match self.store().next_queued(&self.thread_id) {
            Ok(Some(entry)) => entry,
            Ok(None) => return,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "queue read failed: {err}");
                return;
            }
        };
        self.start_turn(Next::Queued(Box::new(entry)), checkout)
            .await;
    }

    pub(super) async fn start_turn(
        &mut self,
        next: Next,
        checkout: tokio::sync::OwnedMutexGuard<()>,
    ) {
        let Some((turn_id, trigger, at)) = self.prepare_turn(&next) else {
            if let Next::Rejected(carried) = next {
                self.rejected.push(carried);
            }
            return;
        };
        self.announce_turn(&turn_id, trigger, at);
        let wake = match &next {
            Next::Restart(..) => true,
            Next::Queued(entry) => crate::mcp::wake::is_wake(entry),
            Next::Rejected(carried) => carried.wake,
        };
        self.steered_wakes.clear();
        let (mut text, attachments) = match next {
            Next::Restart(turn) => {
                self.system_item(&turn_id, SystemCode::RestartContinuation, Map::new());
                let text = if turn.cut_short {
                    CONTINUE_PROMPT.to_owned()
                } else {
                    String::new()
                };
                (text, Vec::new())
            }
            Next::Queued(entry) => {
                if !self.deliver_message(&entry, &turn_id, at) {
                    self.finish_turn(&turn_id, StopReason::Failed, Usage::default());
                    return;
                }
                (
                    crate::mcp::prompt::provider_text(&entry, |id| self.context_thread(id)),
                    self.saved_attachments(&entry),
                )
            }
            Next::Rejected(carried) => (carried.text, carried.attachments),
        };
        self.set_status(ThreadStatus::Running);
        self.turn = Some(turn_id.clone());
        self.output_window = None;
        drop(checkout);
        if !wake
            && let Some(branch) = crate::worktree::branch_naming::rename_first_branch(
                &self.shared,
                &self.thread_id,
                &turn_id,
                &text,
                &attachments,
            )
            .await
        {
            self.system_item(
                &turn_id,
                SystemCode::BranchNotRenamed,
                Map::from_iter([("branch".into(), json!(branch))]),
            );
        }
        if let Err((error, code)) = self.ensure_conn().await {
            let mut params = Map::new();
            params.insert("error".into(), json!(error.code.as_str()));
            for (k, v) in error.params {
                params.insert(k, v);
            }
            self.system_item(&turn_id, code, params);
            self.finish_turn(&turn_id, StopReason::Failed, Usage::default());
            return;
        }
        match crate::mcp::context_transfer::transferred_context(self.store(), &self.thread_id) {
            Ok(Some(context)) => {
                text = format!("{}\n\n{text}", context.text);
                if context.side_chat {
                    self.system_item(&turn_id, SystemCode::SideChatContext, Map::new());
                }
            }
            Ok(None) => {}
            Err(err) => tracing::warn!(thread = %self.thread_id, "context transfer failed: {err}"),
        }
        self.remember_local_branch().await;
        self.checkpoint_baseline(&turn_id).await;
        self.send_initial_prompt(text, attachments, wake);
    }

    fn prepare_turn(&mut self, next: &Next) -> Option<(TurnId, TurnTrigger, Timestamp)> {
        let (turn_id, fresh, schema) = match next {
            Next::Restart(turn) => return Some((turn.id.clone(), TurnTrigger::Restart, turn.at)),
            Next::Queued(entry) => (
                entry.turn_id.clone(),
                entry.fresh_context,
                entry.output_schema.as_ref(),
            ),
            Next::Rejected(..) => (TurnId::new(), false, None),
        };
        if fresh {
            self.reset_driver();
        }
        self.seed_own_history();
        let at = now_ms();
        if let Err(err) = self
            .store()
            .start_turn(&self.thread_id, &turn_id, TurnTrigger::User, at)
            .and_then(|()| self.store().record_turn_request(&turn_id, fresh, schema))
        {
            tracing::error!(thread = %self.thread_id, "turn insert failed: {err}");
            return None;
        }
        Some((turn_id, TurnTrigger::User, at))
    }

    fn send_initial_prompt(
        &mut self,
        mut text: String,
        attachments: Vec<SavedAttachment>,
        wake: bool,
    ) {
        let note = match self.store().background_note(&self.thread_id) {
            Ok(_) if attachments.is_empty() && maintenance_command(&text) => None,
            Ok(note) => note,
            Err(error) => {
                tracing::error!(thread = %self.thread_id, %error, "background note read failed");
                self.end_turn(
                    StopReason::Failed,
                    Some((SystemCode::AgentError, error.to_string())),
                    Usage::default(),
                );
                return;
            }
        };
        if let Some(note) = &note {
            text = if text.is_empty() {
                note.text.clone()
            } else {
                format!("{}\n\n{text}", note.text)
            };
        }
        if self.driver(DriverCommand::Prompt {
            text,
            attachments,
            wake,
        }) {
            self.background_note = note;
        } else {
            self.on_driver_closed();
        }
    }

    pub(super) async fn ensure_conn(&mut self) -> Result<(), (RpcError, SystemCode)> {
        let thread = self
            .store()
            .thread(&self.thread_id)
            .map_err(|e| (e.into(), SystemCode::AgentError))?;
        if self
            .shared
            .engine
            .upgrade()
            .is_some_and(|engine| engine.auth_in_progress(&thread.agent_id))
        {
            return Err((RpcError::new(ErrorCode::ThreadBusy), SystemCode::AgentError));
        }
        self.enter_workspace(&thread)?;
        let Some(spec) = self.shared.launcher.spec(&thread.agent_id) else {
            return Err((
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", thread.agent_id),
                SystemCode::AgentNotFound,
            ));
        };
        if !self.shared.launcher.is_enabled(&thread.agent_id) {
            return Err((
                RpcError::new(ErrorCode::AgentDisabled).with("agent_id", thread.agent_id),
                SystemCode::AgentDisabled,
            ));
        }
        let work = self.shared.launcher.provider_work(&thread.agent_id).await;
        let installation_revision = work.revision();
        self.provider_work = Some(work);
        if let Some(conn) = &self.conn {
            if conn.installation_revision == installation_revision {
                return Ok(());
            }
            self.drop_conn(Some(LossCause::Exit));
        }
        let mut config = self.session_config(&thread, spec.kind);
        if config.mcp.is_some() {
            let has_forge = if let Some(engine) = self.shared.engine.upgrade() {
                engine.github_repository(&thread.thread_id).await.is_some()
            } else {
                false
            };
            if !has_forge {
                config
                    .instructions
                    .retain(|instruction| instruction.key != "pull_request_linking");
            }
        }
        let Some(start) = self.shared.launcher.start(&thread.agent_id, config) else {
            return Err((
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", thread.agent_id.clone()),
                SystemCode::AgentNotFound,
            ));
        };
        let handle = start
            .await
            .map_err(|error| start_failure(&thread.agent_id, &error))?;
        self.conn = Some(Conn {
            installation_revision,
            agent_id: thread.agent_id.clone(),
            steer: self
                .shared
                .launcher
                .capabilities(&thread.agent_id)
                .is_some_and(|c| c.steer),
            commands: handle.commands,
            events: handle.events,
        });
        self.shared.mcp.rosters.open(&self.thread_id);
        Ok(())
    }

    pub(super) fn enter_workspace(
        &mut self,
        thread: &ThreadSummary,
    ) -> Result<(), (RpcError, SystemCode)> {
        if thread.worktree_removed
            || thread
                .worktree_path
                .as_deref()
                .is_some_and(|path| !Path::new(path).is_dir())
        {
            return Err((
                RpcError::not_found("worktree", &self.thread_id),
                SystemCode::AgentError,
            ));
        }
        if let Some(path) = &thread.worktree_path {
            self.cwd = PathBuf::from(path);
        } else if let Ok(project) = self.store().project(&thread.project_id) {
            self.cwd = PathBuf::from(project.workspace_root);
        }
        Ok(())
    }

    pub(super) fn session_config(&self, thread: &ThreadSummary, kind: AgentKind) -> SessionConfig {
        let (mcp, instructions) = match self.shared.mcp.mount(thread, kind) {
            Some(mount) => (Some(mount.server), mount.instructions),
            None => (None, Vec::new()),
        };
        SessionConfig {
            thread_key: self.thread_id.to_string(),
            cwd: self.cwd.clone(),
            env: Env::new(),
            program: String::new(),
            args: Vec::new(),
            mode: thread.permission_mode,
            resume: self.store().agent_session(&self.thread_id).ok().flatten(),
            resume_at: self.store().resume_at(&self.thread_id).ok().flatten(),
            model: thread.model_id.clone(),
            effort: thread.effort.clone(),
            service_tier: thread.service_tier.clone(),
            title: Some(thread.title.clone()).filter(|t| !t.is_empty()),
            client_name: CLIENT_NAME.into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            mcp,
            instructions,
            interaction_mode: thread.interaction_mode,
            auto_compact: true,
        }
    }

    pub(super) fn steer(&mut self) {
        let Some(turn_id) = self.turn.clone() else {
            return;
        };
        if self.conn.as_ref().is_none_or(|conn| !conn.steer) || self.interrupting {
            return;
        }
        let project_id = match self.store().thread(&self.thread_id) {
            Ok(thread) => thread.project_id,
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "thread read failed: {err}");
                return;
            }
        };
        if self
            .shared
            .launcher
            .settings()
            .get()
            .project_follow_up(&project_id)
            != FollowUp::Steer
        {
            return;
        }
        loop {
            let entry = match self.store().next_queued(&self.thread_id) {
                Ok(Some(entry)) if !entry.own_turn => entry,
                Ok(_) => return,
                Err(err) => {
                    tracing::error!(thread = %self.thread_id, "queue read failed: {err}");
                    return;
                }
            };
            if !self.deliver_into_turn(entry, &turn_id) {
                return;
            }
        }
    }

    pub(super) fn steer_queued(&mut self, queued: &TurnId) {
        let Some(turn_id) = self.turn.clone() else {
            return;
        };
        if self.conn.as_ref().is_none_or(|conn| !conn.steer) {
            return;
        }
        match self.store().queued_run(&self.thread_id, queued) {
            Ok(Some(entry)) => {
                self.deliver_into_turn(entry, &turn_id);
            }
            Ok(None) => {}
            Err(err) => tracing::error!(thread = %self.thread_id, "queue read failed: {err}"),
        }
    }

    pub(super) fn context_thread(&self, id: &str) -> Option<crate::runtime::context::ThreadRecord> {
        self.store()
            .thread(&ThreadId::from_raw(id))
            .ok()
            .map(|thread| crate::runtime::context::ThreadRecord {
                thread_id: thread.thread_id.to_string(),
                title: thread.title,
                environment_id: crate::mcp::LOCAL_ENVIRONMENT.into(),
            })
    }

    pub(super) fn saved_attachments(&self, entry: &QueuedMessage) -> Vec<SavedAttachment> {
        let dir = self.shared.mcp.attachments.dir();
        entry
            .attachments
            .iter()
            .map(|attachment| SavedAttachment {
                path: crate::attachments::path_of(&dir, attachment),
                attachment: attachment.clone(),
            })
            .collect()
    }

    pub(super) fn deliver_message(&self, entry: &QueuedMessage, turn_id: &TurnId, at: i64) -> bool {
        match self.store().deliver_queued(entry, turn_id, at) {
            Ok(events) => {
                for (seq, event) in events {
                    self.shared.hub.publish_thread(&self.thread_id, seq, &event);
                }
                true
            }
            Err(err) => {
                tracing::error!(thread = %self.thread_id, "deliver failed: {err}");
                false
            }
        }
    }

    pub(super) fn deliver_into_turn(&mut self, entry: QueuedMessage, turn_id: &TurnId) -> bool {
        let text = crate::mcp::prompt::provider_text(&entry, |id| self.context_thread(id));
        if !self.deliver_message(&entry, turn_id, now_ms()) {
            return false;
        }
        self.shared.mcp.notices.status_changed();
        self.end_stream();
        let attachments = self.saved_attachments(&entry);
        let wake = crate::mcp::wake::is_wake(&entry);
        if wake {
            self.steered_wakes.push(text.clone());
        } else if entry.delegated_from.is_none() {
            self.cancel_secrets();
        }
        self.driver(DriverCommand::Prompt {
            text,
            attachments,
            wake,
        })
    }

    pub(super) fn take_steered_wake(&mut self, text: &str) -> bool {
        let steered = self.steered_wakes.iter().position(|wake| wake == text);
        steered
            .map(|index| self.steered_wakes.remove(index))
            .is_some()
    }

    pub(super) fn end_turn(
        &mut self,
        stop: StopReason,
        failure: Option<(SystemCode, String)>,
        mut usage: Usage,
    ) {
        if usage.stream_ms.is_none() {
            usage.stream_ms = self
                .output_window
                .take()
                .map(|(first, last)| last.duration_since(first).as_millis() as u64)
                .filter(|ms| *ms > 0);
        }
        self.output_window = None;
        self.end_stream();
        self.flush();
        let Some(turn) = self.turn_id() else {
            return;
        };
        self.cancel_permissions(PermissionOutcome::Cancelled);
        self.cancel_questions();
        self.cancel_secrets();
        if let Some((code, text)) = failure {
            self.system_item(&turn, code, detail(&text));
        }
        self.finish_turn(&turn, stop, usage);
    }

    pub(super) fn finish_turn(&mut self, turn: &TurnId, stop: StopReason, mut usage: Usage) {
        let at = now_ms();
        match self.store().end_turn(turn, stop, usage.clone(), at) {
            Ok(model) => usage.model_id = model,
            Err(err) => tracing::error!(thread = %self.thread_id, "turn end save failed: {err}"),
        }
        if let Some(note) = self.background_note.take()
            && !matches!(stop, StopReason::Failed | StopReason::Cancelled)
            && let Err(error) = self
                .store()
                .delivered_background_note(&self.thread_id, turn, note)
        {
            tracing::error!(thread = %self.thread_id, %error, "background note delivery save failed");
        }
        self.capture_checkpoint(turn);
        let shared = self.shared.clone();
        let thread = self.thread_id.clone();
        #[cfg(windows)]
        let reservation = (
            self.cwd.clone(),
            shared.checkout_lock(&self.cwd).try_lock_owned().ok(),
        );
        tokio::spawn(async move {
            #[cfg(windows)]
            let result = {
                let guard = match reservation {
                    (_, Some(guard)) => guard,
                    (cwd, None) => shared.checkout_lock(&cwd).lock_owned().await,
                };
                crate::git::thread_status::refresh_thread_reserved(&shared, &thread, Some(guard))
                    .await
            };
            #[cfg(not(windows))]
            let result = crate::git::thread_status::refresh_thread(&shared, &thread).await;
            if let Err(error) = result {
                tracing::debug!(%thread, "unable to refresh Git status: {error}");
            }
        });
        if let Some((item_id, entries)) = self.plan.take() {
            let item = plan_item(item_id, turn.clone(), ItemStatus::Completed, entries, at);
            self.emit(ThreadEvent::Plan { item });
        }
        self.emit(ThreadEvent::TurnEnded {
            turn_id: turn.clone(),
            stop_reason: stop,
            at,
            usage,
        });
        self.turn = None;
        self.provider_work = None;
        self.interrupting = false;
        if std::mem::take(&mut self.mirroring) {
            self.report_to_parent(stop);
        }
        self.tools.retain(|_, tool| tool.background);
        self.ended_text.clear();
        self.dirty_tools.clear();
        self.approved_tools.clear();
        if std::mem::take(&mut self.reload_pending) {
            self.drop_conn(Some(LossCause::Exit));
        }
        self.set_status(match stop {
            StopReason::Cancelled => ThreadStatus::Cancelled,
            StopReason::Failed => ThreadStatus::Failed,
            StopReason::EndTurn
            | StopReason::MaxTokens
            | StopReason::MaxTurnRequests
            | StopReason::Refusal => ThreadStatus::Completed,
        });
        self.shared.worktree_sizes.invalidate(&self.cwd);
        self.request_checkout_cleanup();
        self.shared.mcp.notices.turn_ended(&self.thread_id, stop);
    }

    pub(super) async fn checkpoint_baseline(&self, turn: &TurnId) {
        match self.store().turn_ordinal(turn) {
            Ok((thread, ordinal)) => {
                self.shared
                    .checkpoints
                    .baseline(self.store(), &thread, &self.cwd, ordinal.saturating_sub(1))
                    .await;
            }
            Err(err) => {
                tracing::warn!(thread = %self.thread_id, "checkpoint turn lookup failed: {err}")
            }
        }
    }

    pub(super) fn capture_checkpoint(&self, turn: &TurnId) {
        self.shared.checkpoints.spawn_capture(
            self.shared.store.clone(),
            turn.clone(),
            self.cwd.clone(),
        );
    }

    pub(super) async fn roll_back(
        &mut self,
        params: &s1_protocol::checkpoint::CheckpointRollbackParams,
    ) -> Result<s1_protocol::checkpoint::CheckpointRollbackResult, RpcError> {
        let (_, _reservation) = self.shared.reserve_thread(&self.thread_id).await?;
        if self.turn.is_some() || self.store().queue_len(&self.thread_id)? > 0 {
            return Err(RpcError::new(ErrorCode::ThreadBusy));
        }
        let shared = self.shared.clone();
        let thread = self.thread_id.clone();
        let current = shared.store.thread(&thread)?;
        if current.worktree_removed {
            return Err(RpcError::not_found("worktree", &thread));
        }
        let cwd = match current.worktree_path {
            Some(path) => PathBuf::from(path),
            None => PathBuf::from(shared.store.project(&current.project_id)?.workspace_root),
        };
        crate::checkpoint::rollback::roll_back(&shared, &thread, &cwd, params, || {
            self.reset_driver()
        })
        .await
    }
}

impl Runtime {
    async fn remember_local_branch(&self) {
        if let Ok(thread) = self.store().thread(&self.thread_id)
            && thread.worktree_path.is_none()
            && let Ok(path) = self.shared.checkout_path(&self.thread_id)
            && let Some(branch) = crate::git::repo::current_branch(&path).await
            && let Err(error) = self
                .store()
                .remember_local_checkout_branch(&self.thread_id, Some(&branch))
        {
            tracing::warn!(thread = %self.thread_id, %error, "could not remember the thread's checkout branch");
        }
    }
}

pub(super) fn start_failure(agent_id: &str, error: &StartError) -> (RpcError, SystemCode) {
    let (code, system) = match error {
        StartError::NotInstalled(_) => {
            return (
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", agent_id.to_owned()),
                SystemCode::AgentNotInstalled,
            );
        }
        StartError::AuthRequired(_) => {
            (ErrorCode::AgentAuthRequired, SystemCode::AgentAuthRequired)
        }
        StartError::Failed(_) => (ErrorCode::AgentStartFailed, SystemCode::AgentError),
    };
    (
        RpcError::new(code)
            .with("agent_id", agent_id.to_owned())
            .with("detail", error.to_string()),
        system,
    )
}
